//! M3U import: streamed download (or text in memory) → [`M3uParser`].
//!
//! Gzip- and xz-compressed files (`.m3u.gz`, `.m3u.xz`, served without
//! `Content-Encoding`) are detected by their magic bytes. Classification after
//! parsing keeps failures apart from empty playlists: an HLS manifest,
//! HTML/JSON error pages and all-malformed files are [`ParseProblem`]s; only a
//! well-formed playlist without entries is [`ImportError::Empty`].

use iptv_core::import_limits::{DecodeBuffer, ImportLimits, LimitExceeded, LimitKind};
use std::{borrow::Cow, collections::HashSet, io::Write};

use flate2::write::MultiGzDecoder;
use iptv_providers::content_url::LoopbackOrigin;
use iptv_providers::m3u::{M3uParser, M3uPlaylist};
use iptv_providers::model::{Channel, ContentKind, M3uSourceConfig, StreamLocator};
use iptv_providers::{GroupId, HttpRequest};
use lzma_rust2::{Action, Status, XzStream};

use crate::cancel::{CancelToken, check};
use crate::catalog::{Catalog, SourceMeta};
use crate::ctx::Ctx;
use crate::error::{ImportError, ParseProblem, Step};
use crate::fetch::Fetch;
use crate::progress::{Phase, Progress, ProgressSink, REPORT_EVERY_BYTES};

/// Leading decoded bytes kept to recognize HTML/JSON bodies.
const SNIFF: usize = 512;
const GZIP_MAGIC: [u8; 2] = [0x1f, 0x8b];
const XZ_MAGIC: [u8; 6] = [0xfd, 0x37, 0x7a, 0x58, 0x5a, 0x00];
/// Decoder memory cap for untrusted XZ playlists (128 MiB).
const XZ_MEM_LIMIT_KB: u32 = 128 * 1024;
const XZ_OUT_SLICE: usize = 16 * 1024;

struct M3uXzDecoder {
    stream: XzStream,
    out_buf: Vec<u8>,
    decoded: u64,
    limit: u64,
}

impl M3uXzDecoder {
    fn new(limit: u64) -> Self {
        Self {
            stream: XzStream::new_mem_limit(true, XZ_MEM_LIMIT_KB),
            out_buf: vec![0u8; XZ_OUT_SLICE],
            decoded: 0,
            limit,
        }
    }

    fn process(
        &mut self,
        mut input: &[u8],
        action: Action,
        sniff: &mut Vec<u8>,
        parser: &mut M3uParser,
    ) -> Result<(), ImportError> {
        loop {
            let remaining = self.limit.saturating_sub(self.decoded);
            let cap = remaining.saturating_add(1).min(XZ_OUT_SLICE as u64) as usize;
            let res = self
                .stream
                .process(input, &mut self.out_buf[..cap], action)
                .map_err(xz_error)?;
            input = &input[res.bytes_consumed..];
            if res.bytes_produced > 0 {
                self.decoded = self.decoded.saturating_add(res.bytes_produced as u64);
                LimitExceeded::check(LimitKind::DecodedBytes, self.decoded, self.limit)
                    .map_err(limit_error)?;
                text(sniff, parser, &self.out_buf[..res.bytes_produced])?;
            }
            if res.status == Status::StreamEnd {
                if !input.is_empty() {
                    return Err(xz_error(std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        "trailing data after XZ stream",
                    )));
                }
                return Ok(());
            }
            if res.bytes_consumed == 0 && res.bytes_produced == 0 {
                if action == Action::Finish {
                    return Err(xz_error(std::io::Error::new(
                        std::io::ErrorKind::UnexpectedEof,
                        "unexpected end of XZ stream",
                    )));
                }
                return Ok(());
            }
        }
    }
}

enum M3uStage {
    Detect,
    Plain,
    Gzip(Box<MultiGzDecoder<DecodeBuffer>>),
    Xz(Box<M3uXzDecoder>),
}

fn detect_ready(head: &[u8]) -> bool {
    if head.len() >= XZ_MAGIC.len() {
        return true;
    }
    if head.len() >= GZIP_MAGIC.len() && head.starts_with(&GZIP_MAGIC) {
        return true;
    }
    let could_be_gzip = head.len() < GZIP_MAGIC.len() && GZIP_MAGIC.starts_with(head);
    let could_be_xz = XZ_MAGIC.starts_with(head);
    !could_be_gzip && !could_be_xz
}

/// Decodes (optionally gzip or xz) and parses a playlist fed in chunks.
pub(crate) struct M3uFeeder {
    parser: M3uParser,
    head: Vec<u8>,
    stage: M3uStage,
    sniff: Vec<u8>,
    /// Channels moved out of the parser as they complete (progress counts).
    taken: Vec<Channel>,
    limits: ImportLimits,
    bytes: u64,
    parsed: u64,
    unusable_streams: usize,
    usable_groups: HashSet<GroupId>,
}

impl M3uFeeder {
    pub fn new(limits: ImportLimits) -> Self {
        Self {
            parser: M3uParser::with_limits(limits),
            limits,
            bytes: 0,
            parsed: 0,
            unusable_streams: 0,
            usable_groups: HashSet::new(),
            head: Vec::new(),
            stage: M3uStage::Detect,
            sniff: Vec::new(),
            taken: Vec::new(),
        }
    }

    /// Feeds raw bytes; returns the number of channels parsed so far.
    pub fn push(&mut self, bytes: &[u8]) -> Result<u64, ImportError> {
        self.bytes = self.bytes.saturating_add(bytes.len() as u64);
        LimitExceeded::check(LimitKind::InputBytes, self.bytes, self.limits.input_bytes)
            .map_err(limit_error)?;
        if !matches!(self.stage, M3uStage::Detect) {
            self.decoded(bytes)?;
        } else {
            self.head.extend_from_slice(bytes);
            if detect_ready(&self.head) {
                self.decide();
                let head = std::mem::take(&mut self.head);
                self.decoded(&head)?;
            }
        }
        let mut completed = self.parser.take_channels();
        self.unusable_streams += retain_usable_streams(&mut completed, &mut self.usable_groups);
        self.parsed += completed.len() as u64;
        self.taken.append(&mut completed);
        Ok(self.parsed)
    }

    fn decide(&mut self) {
        self.stage = if self.head.starts_with(&GZIP_MAGIC) {
            M3uStage::Gzip(Box::new(MultiGzDecoder::new(DecodeBuffer::new(
                self.limits.decoded_bytes,
            ))))
        } else if self.head.starts_with(&XZ_MAGIC) {
            M3uStage::Xz(Box::new(M3uXzDecoder::new(self.limits.decoded_bytes)))
        } else {
            M3uStage::Plain
        };
    }

    fn decoded(&mut self, bytes: &[u8]) -> Result<(), ImportError> {
        match &mut self.stage {
            M3uStage::Detect => unreachable!(),
            M3uStage::Plain => text(&mut self.sniff, &mut self.parser, bytes)?,
            M3uStage::Gzip(gz) => {
                // Small slices bound the inflated buffer.
                for piece in bytes.chunks(16 * 1024) {
                    gz.write_all(piece).map_err(|e| {
                        gz.get_ref()
                            .limit_error()
                            .map_or_else(|| gzip_error(e), limit_error)
                    })?;
                    let out = gz.get_mut().take();
                    text(&mut self.sniff, &mut self.parser, &out)?;
                }
            }
            M3uStage::Xz(xz) => {
                xz.process(bytes, Action::Run, &mut self.sniff, &mut self.parser)?;
            }
        }
        Ok(())
    }

    pub fn finish(mut self) -> Result<(M3uPlaylist, Vec<u8>, usize), ImportError> {
        if matches!(self.stage, M3uStage::Detect) {
            self.decide();
            let head = std::mem::take(&mut self.head);
            self.decoded(&head)?;
        }
        match std::mem::replace(&mut self.stage, M3uStage::Plain) {
            M3uStage::Gzip(mut gz) => {
                gz.try_finish().map_err(|e| {
                    gz.get_ref()
                        .limit_error()
                        .map_or_else(|| gzip_error(e), limit_error)
                })?;
                let out = gz.get_mut().take();
                text(&mut self.sniff, &mut self.parser, &out)?;
            }
            M3uStage::Xz(mut xz) => {
                xz.process(&[], Action::Finish, &mut self.sniff, &mut self.parser)?;
            }
            M3uStage::Detect | M3uStage::Plain => {}
        }
        let mut playlist = self.parser.finish();
        if let Some(error) = playlist.error {
            return Err(limit_error(error));
        }
        self.unusable_streams +=
            retain_usable_streams(&mut playlist.channels.items, &mut self.usable_groups);
        playlist
            .groups
            .retain(|group| self.usable_groups.contains(&group.id));
        self.taken.append(&mut playlist.channels.items);
        playlist.channels.items = self.taken;
        Ok((playlist, self.sniff, self.unusable_streams))
    }
}

/// Discard unsupported protocols and malformed remote addresses before they
/// reach a private stage. Explicit local destinations still reach the existing
/// fatal destination-policy checks, as do private HTTP(S) hosts.
fn retain_usable_streams(
    channels: &mut Vec<Channel>,
    usable_groups: &mut HashSet<GroupId>,
) -> usize {
    let before = channels.len();
    channels.retain(|channel| {
        let StreamLocator::Url { url, .. } = &channel.stream else {
            return true;
        };
        // Match URL parsing's C0/space trimming and embedded tab/line-break
        // removal when recognizing local destinations, without changing the URL.
        let trimmed = url.trim_matches(|ch| ch <= ' ');
        let normalized = if trimmed.contains(['\t', '\r', '\n']) {
            Cow::Owned(trimmed.replace(['\t', '\r', '\n'], ""))
        } else {
            Cow::Borrowed(trimmed)
        };
        let value = normalized.as_ref();
        let bytes = value.as_bytes();
        let drive_path =
            bytes.first().is_some_and(u8::is_ascii_alphabetic) && bytes.get(1) == Some(&b':');
        let file_url = value
            .get(..5)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("file:"));
        let relative_path = ["./", "../", ".\\", "..\\", "~/", "~\\"]
            .iter()
            .any(|prefix| value.starts_with(prefix));
        if value.starts_with(['/', '\\']) || drive_path || file_url || relative_path {
            return true;
        }
        url::Url::parse(value)
            .is_ok_and(|parsed| matches!(parsed.scheme(), "http" | "https" | "file"))
    });
    for group in channels.iter().flat_map(|channel| &channel.groups) {
        if !usable_groups.contains(group) {
            usable_groups.insert(group.clone());
        }
    }
    before - channels.len()
}

/// Decoded playlist text: keep the first bytes for sniffing, then parse.
fn limit_error(error: LimitExceeded) -> ImportError {
    ImportError::Limit {
        step: Step::Playlist,
        error,
    }
}

fn text(sniff: &mut Vec<u8>, parser: &mut M3uParser, bytes: &[u8]) -> Result<(), ImportError> {
    if sniff.len() < SNIFF {
        let n = (SNIFF - sniff.len()).min(bytes.len());
        sniff.extend_from_slice(&bytes[..n]);
    }
    parser.try_feed(bytes).map_err(limit_error)
}

fn gzip_error(e: std::io::Error) -> ImportError {
    ImportError::parse(
        Step::Playlist,
        ParseProblem::Decode(format!("corrupt gzip playlist: {e}")),
    )
}

fn xz_error(e: std::io::Error) -> ImportError {
    ImportError::parse(
        Step::Playlist,
        ParseProblem::Decode(format!("corrupt xz playlist: {e}")),
    )
}

/// Turns a parsed playlist into a catalog, or explains why it is not one.
fn into_catalog(
    mut playlist: M3uPlaylist,
    sniff: &[u8],
    stats: crate::catalog::ImportStats,
    allow_private_fixture: bool,
    loopback: Option<&LoopbackOrigin>,
    emitted: u64,
    unusable_streams: usize,
) -> Result<Catalog, ImportError> {
    let fail = |p| Err(ImportError::parse(Step::Playlist, p));
    let head = String::from_utf8_lossy(sniff);
    let head = head.trim_start_matches('\u{feff}').trim_start();
    let dropped_guides = crate::catalog::limit_header_guides(&mut playlist.header);
    let header = &playlist.header;
    if header.looks_like_hls {
        return fail(ParseProblem::HlsManifest);
    }
    if !header.declared {
        if head.is_empty() {
            return Err(ImportError::Empty {
                step: Step::Playlist,
            });
        }
        // Without `#EXTM3U` every non-comment line is read as a URL, so an
        // error page would otherwise "parse".
        let any_url = playlist.channels.items.iter().any(|c| match &c.stream {
            StreamLocator::Url { url, .. } => url.contains("://"),
            _ => false,
        });
        if head.starts_with(['<', '{', '[']) || (!any_url && emitted == 0) {
            return fail(ParseProblem::NotAPlaylist);
        }
    }
    let channels = &playlist.channels;
    if channels.items.is_empty() && emitted == 0 {
        let skipped = channels.skipped + unusable_streams;
        return if skipped > 0 {
            fail(ParseProblem::NoUsableEntries { skipped })
        } else {
            Err(ImportError::Empty {
                step: Step::Playlist,
            })
        };
    }
    if !allow_private_fixture {
        for url in &playlist.header.epg_urls {
            iptv_providers::content_url::validate(url).map_err(|_| {
                ImportError::InvalidConfig(
                    "playlist guide URL must name a public HTTP(S) host".into(),
                )
            })?;
        }
        for channel in &playlist.channels.items {
            validate_channel_stream(&channel.stream, loopback)?;
        }
    }
    let mut catalog = Catalog::new(SourceMeta::M3u {
        header: playlist.header,
    });
    catalog.warn_guide_limit(dropped_guides);
    catalog.stats = stats;
    if unusable_streams > 0 {
        catalog.stats.skipped += unusable_streams;
        catalog.warn(
            Step::Playlist,
            format!("skipped {unusable_streams} malformed or unsupported stream URLs"),
        );
    }
    catalog.stats.content_items = emitted + playlist.channels.items.len() as u64;
    catalog.groups = playlist.groups;
    catalog.channels = catalog.absorb(Step::Playlist, None, playlist.channels);
    Ok(catalog)
}

fn validate_channel_stream(
    stream: &StreamLocator,
    loopback: Option<&LoopbackOrigin>,
) -> Result<(), ImportError> {
    if let StreamLocator::Url { url, .. } = stream
        && loopback.is_some_and(|origin| origin.contains(url))
    {
        return Ok(());
    }
    crate::validate_stream(stream)
}

/// Imports an M3U playlist from its URL (or a `file://`/absolute path the
/// adapter can read). The configured User-Agent and Referer are sent.
pub(crate) async fn import_m3u<F: Fetch, P: ProgressSink>(
    ctx: &mut Ctx<'_, F, P>,
    config: &M3uSourceConfig,
) -> Result<Catalog, ImportError> {
    let location = config.location.expose().trim();
    if location.is_empty() {
        return Err(ImportError::InvalidConfig(
            "playlist address is required".into(),
        ));
    }
    let mut req = HttpRequest::get(location);
    req.picked_file = true;
    if let Some(ua) = config
        .user_agent
        .as_deref()
        .map(str::trim)
        .filter(|u| !u.is_empty())
    {
        req = req.with_header("User-Agent", ua);
    }
    if let Some(r) = config
        .referrer
        .as_deref()
        .map(str::trim)
        .filter(|r| !r.is_empty())
    {
        req = req.with_header("Referer", r);
    }
    ctx.phase(Phase::Playlist);
    let mut feeder = M3uFeeder::new(ctx.limits);
    let mut sink = ctx.catalog_sink.take();
    if let Some(s) = &mut sink {
        s.begin_step()
            .map_err(|e| ImportError::Storage(e.to_string()))?;
    }
    #[cfg(not(debug_assertions))]
    let allow_private_fixture = false;
    #[cfg(debug_assertions)]
    let allow_private_fixture = ctx.allow_private_fixture;
    let picked_loopback = LoopbackOrigin::picked_playlist(location);
    let mut loopback = None;
    let mut emitted = 0;
    ctx.stream(
        Step::Playlist,
        Phase::Playlist,
        req,
        |chunk, same_request_origin| {
            loopback = picked_loopback.as_ref().filter(|_| same_request_origin);
            let count = feeder.push(chunk)?;
            if let Some(s) = &mut sink {
                for channel in std::mem::take(&mut feeder.taken) {
                    if !allow_private_fixture {
                        validate_channel_stream(&channel.stream, loopback)?;
                    }
                    s.push(crate::CatalogRow::Channel(channel))
                        .map_err(|e| ImportError::Storage(e.to_string()))?;
                    emitted += 1;
                }
            }
            Ok(count)
        },
    )
    .await?;
    let (playlist, sniff, unusable_streams) = feeder.finish()?;
    let mut catalog = into_catalog(
        playlist,
        &sniff,
        ctx.stats.clone(),
        allow_private_fixture,
        loopback,
        emitted,
        unusable_streams,
    )?;
    if let Some(s) = &mut sink {
        for group in std::mem::take(&mut catalog.groups) {
            s.push(crate::CatalogRow::Group(group))
                .map_err(|e| ImportError::Storage(e.to_string()))?;
        }
        for channel in std::mem::take(&mut catalog.channels) {
            s.push(crate::CatalogRow::Channel(channel))
                .map_err(|e| ImportError::Storage(e.to_string()))?;
        }
        s.end_step(true)
            .map_err(|e| ImportError::Storage(e.to_string()))?;
    }
    ctx.catalog_sink = sink;
    report_done(ctx.progress, catalog.stats.content_items as usize);
    Ok(catalog)
}

fn report_done(progress: &mut impl ProgressSink, channels: usize) {
    let mut p = Progress::phase(Phase::Items(ContentKind::Live));
    p.items = channels as u64;
    progress.report(&p);
    progress.report(&Progress::phase(Phase::Done));
}

/// Imports a playlist already in memory (a picked file, the clipboard).
/// Synchronous; checks `cancel` every 256 KiB.
pub fn import_m3u_text(
    bytes: &[u8],
    progress: &mut impl ProgressSink,
    cancel: &CancelToken,
) -> Result<Catalog, ImportError> {
    let mut feeder = M3uFeeder::new(ImportLimits::default());
    let mut p = Progress::phase(Phase::Playlist);
    p.total_bytes = Some(bytes.len() as u64);
    for chunk in bytes.chunks(REPORT_EVERY_BYTES as usize) {
        check(cancel)?;
        p.items = feeder.push(chunk)?;
        p.bytes += chunk.len() as u64;
        progress.report(&p);
    }
    let (playlist, sniff, unusable_streams) = feeder.finish()?;
    let stats = crate::catalog::ImportStats {
        bytes: bytes.len() as u64,
        ..Default::default()
    };
    let catalog = into_catalog(playlist, &sniff, stats, false, None, 0, unusable_streams)?;
    report_done(progress, catalog.channels.len());
    Ok(catalog)
}
