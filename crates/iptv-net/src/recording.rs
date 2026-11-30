//! Bounded MPEG-TS recorder. All media requests pass through the playback relay,
//! including manifest children: the recorder cannot bypass its header/DNS policy.
use crate::playback::{PlaybackPolicy, PlaybackRelay};
use std::io::{Seek, SeekFrom, Write};
use std::{future::Future, path::Path, time::Duration};

mod writer;
pub use writer::CaptureFile;

const STALL_TOLERANCE: Duration = Duration::from_secs(30);

/// Retain this state across in-process retries of the same recording spool.
/// Sequence state deliberately contains no provider URLs or segment-URI history.
#[derive(Debug, Default)]
pub struct CaptureState {
    next_hls_sequence: Option<u64>,
    continuing_hls: bool,
    /// The playlist said it is complete (`#EXT-X-ENDLIST`): nothing follows.
    hls_ended: bool,
}
impl CaptureState {
    /// A live HLS read that knows its next segment, so another read resumes
    /// exactly there instead of at a new live edge.
    pub(crate) fn resumes_hls(&self) -> bool {
        self.continuing_hls && self.next_hls_sequence.is_some() && !self.hls_ended
    }
    /// Resume after the segment that was cut short, rather than sending its
    /// beginning a second time.
    pub(crate) fn skip_segment(&mut self) {
        self.next_hls_sequence = self.next_hls_sequence.and_then(|next| next.checked_add(1));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Network,
    Unsupported,
    Storage,
    Limit,
    Gap,
}
impl Failure {
    pub fn message(self) -> &'static str {
        match self {
            Self::Network => "The recording stream ended or could not be read",
            Self::Unsupported => "Recording supports MPEG-TS and unencrypted MPEG-TS HLS streams",
            Self::Storage => "The recording could not be written; check storage space",
            Self::Limit => "The recording reached its storage limit",
            Self::Gap => "The stream skipped media segments; the recording is incomplete",
        }
    }
}

/// Convenience capture. For cancelable recording/finalization use [`CaptureFile`]
/// outside the canceled future and await its finish acknowledgement.
pub async fn capture(
    url: &str,
    headers: &[(String, String)],
    policy: PlaybackPolicy,
    path: &Path,
    max_bytes: u64,
) -> Result<(), Failure> {
    capture_inner(
        url,
        headers,
        policy,
        path,
        max_bytes,
        false,
        &mut CaptureState::default(),
    )
    .await
}

/// Resume a private TS spool after a connection/process interruption. Only whole
/// transport packets are retained. The caller must mark the resulting gap.
pub async fn capture_resume(
    url: &str,
    headers: &[(String, String)],
    policy: PlaybackPolicy,
    path: &Path,
    max_bytes: u64,
) -> Result<(), Failure> {
    capture_resume_with_state(
        url,
        headers,
        policy,
        path,
        max_bytes,
        &mut CaptureState::default(),
    )
    .await
}

/// Reuse `state` for every retry within one recording. A cold process has no
/// sequence proof and must still mark recovered media as interrupted.
pub async fn capture_resume_with_state(
    url: &str,
    headers: &[(String, String)],
    policy: PlaybackPolicy,
    path: &Path,
    max_bytes: u64,
    state: &mut CaptureState,
) -> Result<(), Failure> {
    capture_inner(url, headers, policy, path, max_bytes, true, state).await
}
async fn capture_inner(
    url: &str,
    headers: &[(String, String)],
    policy: PlaybackPolicy,
    path: &Path,
    max_bytes: u64,
    resume: bool,
    state: &mut CaptureState,
) -> Result<(), Failure> {
    let relay =
        PlaybackRelay::start_with_policy(url, headers, policy).map_err(|_| Failure::Network)?;
    let client = client()?;
    let mut writer = CaptureFile::open(path, max_bytes, resume).await?;
    let result = receive(&client, &relay, &mut writer, state).await;
    writer.finish().await?;
    result
}

/// Capture shares the incoming owner; no request, header update or provider
/// connection is created when attaching or detaching this consumer.
pub async fn capture_shared(
    input: &crate::live::LiveInput,
    path: &Path,
    max_bytes: u64,
) -> Result<(), Failure> {
    let mut writer = CaptureFile::open(path, max_bytes, true).await?;
    let result = writer.capture_shared(input).await;
    writer.finish().await?;
    result
}

impl CaptureFile {
    /// Receive into this spool; dropping this future stops input, not accepted writes.
    pub async fn capture_stream(
        &mut self,
        url: &str,
        headers: &[(String, String)],
        policy: PlaybackPolicy,
        state: &mut CaptureState,
    ) -> Result<(), Failure> {
        let relay =
            PlaybackRelay::start_with_policy(url, headers, policy).map_err(|_| Failure::Network)?;
        receive(&client()?, &relay, self, state).await
    }

    /// Attach to shared ingest without creating another provider connection.
    pub async fn capture_shared(&mut self, input: &crate::live::LiveInput) -> Result<(), Failure> {
        let mut reader = input.subscribe();
        loop {
            let bytes = reader.next().await?;
            self.write(&bytes).await?;
        }
    }
}

/// Opens retained private media without following symlinks/reparse points.
/// Used on file workers for finalization verification, never on an async executor.
pub fn open_retained(path: &Path) -> std::io::Result<std::fs::File> {
    crate::file::open_private_regular(path, crate::file::PrivateAccess::Read).map(|(file, _)| file)
}

fn writer(path: &Path, max_bytes: u64, resume: bool) -> Result<Writer, Failure> {
    use crate::file::{PrivateAccess, open_private_regular};
    if max_bytes == 0 {
        return Err(Failure::Limit);
    }
    let opened = if resume {
        match open_private_regular(path, PrivateAccess::Resume) {
            Ok(opened) => Ok(opened),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                open_private_regular(path, PrivateAccess::Create)
            }
            Err(error) => Err(error),
        }
    } else {
        open_private_regular(path, PrivateAccess::Create)
    };
    let (mut file, metadata) = opened.map_err(|_| Failure::Storage)?;
    // Metadata belongs to the opened descriptor, never an earlier pathname.
    let bytes = metadata.len() / 188 * 188;
    if bytes >= max_bytes {
        return Err(Failure::Limit);
    }
    file.set_len(bytes).map_err(|_| Failure::Storage)?;
    // Windows append-only handles cannot truncate torn packets. One claimed
    // capture owns this spool, so a writable handle plus seek is portable.
    file.seek(SeekFrom::End(0)).map_err(|_| Failure::Storage)?;
    Ok(Writer {
        file,
        bytes,
        max_bytes,
    })
}

/// The largest HLS segment accepted.
const SEGMENT_LIMIT: usize = 32 * 1024 * 1024;

/// Bounded sink used by file capture and live fanout. File owners acknowledge
/// shutdown separately before finalization.
pub(crate) trait Sink {
    fn accepts_master_playlist(&self) -> bool {
        true
    }
    /// Whether an HLS segment is written only once it has fully arrived. A
    /// file buffers it, so cancellation cannot leave half a segment there;
    /// live fanout takes its packets as they arrive, so a player's first
    /// packets never wait for the rest of the live edge's segment.
    fn buffers_segments(&self) -> bool {
        true
    }
    /// How many segments before a live playlist's newest one a fresh read
    /// starts. A recording starts at the newest, so it begins "now"; a player
    /// starts further back, so a late segment drains its buffer instead of
    /// interrupting the picture.
    fn live_start_back(&self) -> usize {
        0
    }
    /// A whole HLS segment (or a TS stream's first packets) passed its checks.
    fn segment_complete(&mut self) {}
    fn write(&mut self, bytes: &[u8]) -> impl Future<Output = Result<(), Failure>> + Send;
}

pub(crate) async fn receive(
    client: &reqwest::Client,
    relay: &PlaybackRelay,
    writer: &mut impl Sink,
    state: &mut CaptureState,
) -> Result<(), Failure> {
    let mut response = get(client, relay, relay.url()).await?;
    let mut head = Vec::new();
    while head.len() < 188 {
        let Some(chunk) = response.chunk().await.map_err(|_| Failure::Network)? else {
            break;
        };
        head.extend_from_slice(&chunk);
        if head.len() > 2 * 1024 * 1024 {
            return Err(Failure::Unsupported);
        }
    }
    if head.starts_with(b"#EXTM3U") {
        while let Some(chunk) = response.chunk().await.map_err(|_| Failure::Network)? {
            if head.len() + chunk.len() > 2 * 1024 * 1024 {
                return Err(Failure::Unsupported);
            }
            head.extend_from_slice(&chunk);
        }
        hls(client, relay, head, writer, state).await?;
    } else {
        *state = CaptureState::default();
        if head.first() != Some(&0x47) || head.len() < 188 {
            return Err(Failure::Unsupported);
        }
        writer.write(&head).await?;
        writer.segment_complete();
        while let Some(chunk) = response.chunk().await.map_err(|_| Failure::Network)? {
            writer.write(&chunk).await?;
        }
    }
    // Live input EOF before the requested deadline is never a successful full recording.
    Err(Failure::Network)
}

pub(crate) fn client() -> Result<reqwest::Client, Failure> {
    crate::system_dns(reqwest::Client::builder())
        .tls_backend_preconfigured(crate::tls::client_config(&[]).map_err(|_| Failure::Network)?)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(30))
        .build()
        .map_err(|_| Failure::Network)
}

async fn get(
    client: &reqwest::Client,
    relay: &PlaybackRelay,
    url: &str,
) -> Result<reqwest::Response, Failure> {
    if !relay.owns_url(url) {
        return Err(Failure::Unsupported);
    }
    let response = client.get(url).send().await.map_err(|error| {
        let why = if error.is_timeout() {
            "timed out"
        } else if error.is_connect() {
            "could not connect"
        } else {
            "failed"
        };
        log::info!("iptv stream: a provider request {why}");
        Failure::Network
    })?;
    let status = response.status();
    if !status.is_success() {
        // The relay answers 502 when it could not reach the provider; it logs why.
        log::info!(
            "iptv stream: a provider request got HTTP {}",
            status.as_u16()
        );
        return Err(Failure::Network);
    }
    Ok(response)
}
struct Writer {
    file: std::fs::File,
    bytes: u64,
    max_bytes: u64,
}
impl Writer {
    fn write_blocking(&mut self, bytes: &[u8]) -> Result<(), Failure> {
        if self.bytes.saturating_add(bytes.len() as u64) > self.max_bytes {
            return Err(Failure::Limit);
        }
        self.file.write_all(bytes).map_err(|_| Failure::Storage)?;
        self.bytes += bytes.len() as u64;
        Ok(())
    }
}

struct Playlist {
    variant: Option<String>,
    segments: Vec<(u64, String)>,
    /// The wait before reloading a playlist that brought nothing new.
    wait: Duration,
    /// The wait before reloading one that brought new segments.
    advanced_wait: Duration,
    target_duration: Duration,
    ended: bool,
}
impl Playlist {
    fn stall_allowance(&self) -> Duration {
        // One advertised segment may elapse before the live playlist advances.
        // Keep a fixed grace period for publication/network jitter as well.
        self.target_duration + STALL_TOLERANCE
    }
}
fn playlist(bytes: &[u8]) -> Result<Playlist, Failure> {
    let text = std::str::from_utf8(bytes).map_err(|_| Failure::Unsupported)?;
    if !text.starts_with("#EXTM3U") {
        return Err(Failure::Unsupported);
    }
    let mut p = Playlist {
        variant: None,
        segments: vec![],
        wait: Duration::from_secs(2),
        advanced_wait: Duration::from_secs(2),
        target_duration: Duration::ZERO,
        ended: false,
    };
    let mut sequence = 0;
    let mut variant = false;
    for line in text.lines().map(str::trim) {
        if let Some(value) = line.strip_prefix("#EXT-X-MEDIA-SEQUENCE:") {
            sequence = value.parse().map_err(|_| Failure::Unsupported)?;
        } else if let Some(value) = line.strip_prefix("#EXT-X-TARGETDURATION:") {
            let secs: u64 = value.parse().map_err(|_| Failure::Unsupported)?;
            p.target_duration = Duration::from_secs(secs);
            if secs == 0 || p.target_duration.checked_add(STALL_TOLERANCE).is_none() {
                return Err(Failure::Unsupported);
            }
            // RFC 8216 §6.3.4: wait one target duration after a playlist
            // changed, half of one after it did not, both measured from when
            // the previous load began.
            // Never sooner than a second; the stall allowance bounds them.
            p.wait = (p.target_duration / 2).max(Duration::from_secs(1));
            p.advanced_wait = p.target_duration;
        } else if let Some(attributes) = line.strip_prefix("#EXT-X-MEDIA:") {
            if !crate::playback::in_band_closed_captions(attributes) {
                return Err(Failure::Unsupported);
            }
        } else if line.starts_with("#EXT-X-STREAM-INF:") {
            variant = true;
        } else if line.starts_with("#EXT-X-MAP:")
            || line.starts_with("#EXT-X-BYTERANGE:")
            || line.starts_with("#EXT-X-SESSION-KEY:")
            || (line.starts_with("#EXT-X-KEY:") && line != "#EXT-X-KEY:METHOD=NONE")
        {
            return Err(Failure::Unsupported);
        } else if line == "#EXT-X-ENDLIST" {
            p.ended = true;
        } else if !line.is_empty() && !line.starts_with('#') {
            if variant {
                if p.variant.is_none() {
                    p.variant = Some(line.into());
                }
                variant = false;
            } else {
                p.segments.push((sequence, line.into()));
                sequence = sequence.checked_add(1).ok_or(Failure::Unsupported)?;
            }
        }
    }
    Ok(p)
}
async fn manifest(
    client: &reqwest::Client,
    relay: &PlaybackRelay,
    url: &str,
) -> Result<Vec<u8>, Failure> {
    let mut response = get(client, relay, url).await?;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| Failure::Network)? {
        if bytes.len() + chunk.len() > 2 * 1024 * 1024 {
            return Err(Failure::Unsupported);
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}
/// Bound the whole reload (poll wait and HTTP fetch) by the last media progress,
/// so repeated successful downloads of an unchanged playlist cannot keep it alive.
async fn reload(
    playlist: &Playlist,
    last_progress: tokio::time::Instant,
    wait: Duration,
    fetch: impl Future<Output = Result<Vec<u8>, Failure>>,
) -> Result<Vec<u8>, Failure> {
    let deadline = last_progress
        .checked_add(playlist.stall_allowance())
        .ok_or(Failure::Unsupported)?;
    tokio::time::timeout_at(deadline, async {
        tokio::time::sleep(wait).await;
        fetch.await
    })
    .await
    .map_err(|_| Failure::Network)?
}

/// Takes one HLS segment's packets as they arrive. The body is always read
/// to its end into a queue bounded by [`SEGMENT_LIMIT`] while `writer` takes
/// them at its consumers' pace, so a paused player cannot leave the
/// provider's response open until its read timeout ends the input; between
/// segments, the next one waits for the consumers as before.
async fn stream_segment(
    mut response: reqwest::Response,
    writer: &mut impl Sink,
) -> Result<(), Failure> {
    let queue = std::sync::Mutex::new((std::collections::VecDeque::new(), false));
    let arrived = tokio::sync::Notify::new();
    let lock = || {
        queue
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    };
    let receive = async {
        let mut size = 0usize;
        while let Some(chunk) = response.chunk().await.map_err(|_| Failure::Network)? {
            if chunk.len() > SEGMENT_LIMIT - size {
                return Err(Failure::Limit);
            }
            size += chunk.len();
            lock().0.push_back(chunk);
            arrived.notify_one();
        }
        if size < 188 || !size.is_multiple_of(188) {
            return Err(Failure::Unsupported);
        }
        lock().1 = true;
        arrived.notify_one();
        Ok(())
    };
    let deliver = async {
        loop {
            let next = {
                let mut queue = lock();
                match queue.0.pop_front() {
                    None if queue.1 => return Ok(()),
                    next => next,
                }
            };
            // The sink checks each whole packet's sync byte as it arrives.
            match next {
                Some(chunk) => writer.write(&chunk).await?,
                None => arrived.notified().await,
            }
        }
    };
    tokio::try_join!(receive, deliver).map(|_| ())
}

async fn hls(
    client: &reqwest::Client,
    relay: &PlaybackRelay,
    mut bytes: Vec<u8>,
    writer: &mut impl Sink,
    state: &mut CaptureState,
) -> Result<(), Failure> {
    let mut url = relay.url().to_owned();
    // Bound nested master playlists and never accumulate a segment-URI history.
    for _ in 0..4 {
        let p = playlist(&bytes)?;
        let Some(variant) = p.variant else { break };
        if !writer.accepts_master_playlist() {
            return Err(Failure::Unsupported);
        }
        url = variant;
        bytes = manifest(client, relay, &url).await?;
    }
    let mut last_progress = tokio::time::Instant::now();
    // When the playlist in `bytes` began loading (its first load just ended).
    let mut loaded_at = tokio::time::Instant::now();
    loop {
        let p = playlist(&bytes)?;
        let mut advanced = false;
        if p.variant.is_some() || p.segments.is_empty() {
            return Err(Failure::Unsupported);
        }
        // Start near the live edge, rather than silently recording the entire rewind window.
        let first = if state.next_hls_sequence.is_none() && !state.continuing_hls && !p.ended {
            let back = writer.live_start_back().min(p.segments.len() - 1);
            p.segments[p.segments.len() - 1 - back].0
        } else {
            p.segments[0].0
        };
        state.continuing_hls = true;
        let expected = *state.next_hls_sequence.get_or_insert(first);
        if p.segments[0].0 > expected {
            // The missing interval is reported once; the next attempt resumes
            // at the earliest still-available segment, rather than skipping to
            // another live edge or remaining permanently behind the window.
            state.next_hls_sequence = None;
            return Err(Failure::Gap);
        }
        for (sequence, segment) in &p.segments {
            let sequence = *sequence;
            if sequence < state.next_hls_sequence.unwrap() {
                continue;
            }
            if sequence != state.next_hls_sequence.unwrap() {
                state.next_hls_sequence = None;
                return Err(Failure::Gap);
            }
            let mut response = get(client, relay, segment).await?;
            if writer.buffers_segments() {
                // Buffer one bounded segment, so cancellation cannot leave half a segment in the file.
                let mut data = Vec::new();
                while let Some(chunk) = response.chunk().await.map_err(|_| Failure::Network)? {
                    if data.len() + chunk.len() > SEGMENT_LIMIT {
                        return Err(Failure::Limit);
                    }
                    data.extend_from_slice(&chunk);
                }
                if data.len() < 188
                    || data.len() % 188 != 0
                    || !data
                        .as_chunks::<188>()
                        .0
                        .iter()
                        .all(|packet| packet[0] == 0x47)
                {
                    return Err(Failure::Unsupported);
                }
                writer.write(&data).await?;
            } else {
                stream_segment(response, writer).await?;
            }
            writer.segment_complete();
            advanced = true;
            last_progress = tokio::time::Instant::now();
            state.next_hls_sequence = sequence.checked_add(1);
            if state.next_hls_sequence.is_none() {
                return Err(Failure::Unsupported);
            }
        }
        if p.ended {
            state.hls_ended = true;
            return Err(Failure::Network);
        }
        let wait = if advanced { p.advanced_wait } else { p.wait };
        let wait = (loaded_at + wait).saturating_duration_since(tokio::time::Instant::now());
        loaded_at = tokio::time::Instant::now() + wait;
        bytes = reload(&p, last_progress, wait, manifest(client, relay, &url)).await?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn in_band_caption_metadata_is_not_an_external_rendition() {
        for attributes in [
            "TYPE=CLOSED-CAPTIONS,GROUP-ID=\"captions\",NAME=\"English, SDH\",INSTREAM-ID=\"CC1\"",
            "NAME=\"English, TYPE=AUDIO\",INSTREAM-ID=\"CC1\",TYPE=CLOSED-CAPTIONS",
        ] {
            assert!(
                playlist(format!("#EXTM3U\n#EXT-X-MEDIA:{attributes}\na.ts\n").as_bytes()).is_ok()
            );
        }
        for attributes in [
            "TYPE=AUDIO,URI=\"audio.m3u8\"",
            "TYPE=SUBTITLES,URI=\"subtitles.m3u8\"",
            "TYPE=VIDEO",
            "TYPE=CLOSED-CAPTIONS,URI=\"\"",
            "TYPE=CLOSED-CAPTIONS,uri=\"external.m3u8\"",
            "TYPE=CLOSED-CAPTIONS,TYPE=AUDIO",
            "TYPE=CLOSED-CAPTIONS,type=AUDIO",
            "NAME=\"TYPE=CLOSED-CAPTIONS\",TYPE=AUDIO",
            "TYPE=\"CLOSED-CAPTIONS\"",
            "TYPE=CLOSED-CAPTIONS,NAME=\"unterminated",
            "TYPE=CLOSED-CAPTIONS,NAME=\"English\"garbage",
        ] {
            assert!(
                matches!(
                    playlist(format!("#EXTM3U\n#EXT-X-MEDIA:{attributes}\na.ts\n").as_bytes()),
                    Err(Failure::Unsupported)
                ),
                "accepted {attributes}"
            );
        }
    }

    #[test]
    fn target_duration_is_retained_and_stall_budgets_cannot_overflow() {
        let long = playlist(b"#EXTM3U\n#EXT-X-TARGETDURATION:60\na.ts\n").unwrap();
        assert_eq!(long.target_duration, Duration::from_secs(60));
        assert_eq!(long.stall_allowance(), Duration::from_secs(90));
        let short = playlist(b"#EXTM3U\n#EXT-X-TARGETDURATION:2\na.ts\n").unwrap();
        assert_eq!(short.stall_allowance(), Duration::from_secs(32));
        let missing = playlist(b"#EXTM3U\na.ts\n").unwrap();
        assert_eq!(missing.stall_allowance(), Duration::from_secs(30));
        for duration in ["0", "-1", "18446744073709551615", "not-a-duration"] {
            assert!(matches!(
                playlist(format!("#EXTM3U\n#EXT-X-TARGETDURATION:{duration}\na.ts\n").as_bytes()),
                Err(Failure::Unsupported)
            ));
        }
    }

    #[test]
    fn reloads_wait_a_target_after_new_segments_and_half_after_none() {
        let ten = playlist(b"#EXTM3U\n#EXT-X-TARGETDURATION:10\na.ts\n").unwrap();
        assert_eq!(ten.advanced_wait, Duration::from_secs(10));
        assert_eq!(ten.wait, Duration::from_secs(5));
        // Long segments are not reloaded sooner than the RFC allows.
        let long = playlist(b"#EXTM3U\n#EXT-X-TARGETDURATION:60\na.ts\n").unwrap();
        assert_eq!(long.advanced_wait, Duration::from_secs(60));
        assert_eq!(long.wait, Duration::from_secs(30));
        let odd = playlist(b"#EXTM3U\n#EXT-X-TARGETDURATION:7\na.ts\n").unwrap();
        assert_eq!(odd.wait, Duration::from_millis(3500));
        let short = playlist(b"#EXTM3U\n#EXT-X-TARGETDURATION:1\na.ts\n").unwrap();
        assert_eq!(
            (short.advanced_wait, short.wait),
            (Duration::from_secs(1), Duration::from_secs(1))
        );
    }

    #[tokio::test(start_paused = true)]
    async fn long_segments_survive_old_timeout_but_unchanged_manifests_are_bounded() {
        let p = playlist(b"#EXTM3U\n#EXT-X-TARGETDURATION:60\na.ts\n").unwrap();
        let progress = tokio::time::Instant::now();
        // A healthy 60-second segment can be published after the old 30-second
        // cutoff, with publication jitter. Successful unchanged reloads are not
        // media progress and must not reset the overall deadline.
        for _ in 0..2 {
            assert_eq!(
                reload(&p, progress, p.wait, async { Ok(b"unchanged".to_vec()) })
                    .await
                    .unwrap(),
                b"unchanged"
            );
        }
        assert_eq!(progress.elapsed(), Duration::from_secs(60));
        assert_eq!(
            reload(&p, progress, p.wait, std::future::pending()).await,
            Err(Failure::Network)
        );
        assert_eq!(progress.elapsed(), Duration::from_secs(90));
    }

    #[tokio::test(start_paused = true)]
    async fn reload_wait_and_fetch_share_the_remaining_stall_budget() {
        let p = playlist(b"#EXTM3U\n#EXT-X-TARGETDURATION:2\na.ts\n").unwrap();
        let progress = tokio::time::Instant::now();
        tokio::time::advance(Duration::from_secs(31)).await;
        assert_eq!(
            reload(&p, progress, p.wait, std::future::pending()).await,
            Err(Failure::Network)
        );
        assert_eq!(progress.elapsed(), Duration::from_secs(32));
        // Only new segment bytes reset progress, giving the next fetch its own
        // bounded allowance instead of inheriting the expired deadline.
        let progress = tokio::time::Instant::now();
        assert_eq!(
            reload(&p, progress, p.wait, async { Ok(vec![1]) })
                .await
                .unwrap(),
            vec![1]
        );
        assert_eq!(
            reload(&p, progress, p.wait, std::future::pending()).await,
            Err(Failure::Network)
        );
        assert_eq!(progress.elapsed(), Duration::from_secs(32));
    }

    #[test]
    fn sequences_and_unsupported_formats_are_explicit() {
        let p = playlist(b"#EXTM3U\n#EXT-X-MEDIA-SEQUENCE:24\n#EXTINF:2,\nhttps://example.test/a.ts\n#EXTINF:2,\nhttps://example.test/b.ts\n").unwrap();
        assert_eq!(p.segments[1].0, 25);
        for tag in [
            "#EXT-X-KEY:METHOD=AES-128,URI=\"key\"",
            "#EXT-X-MAP:URI=\"init.mp4\"",
            "#EXT-X-BYTERANGE:188@0",
        ] {
            assert!(matches!(
                playlist(format!("#EXTM3U\n{tag}\na.ts\n").as_bytes()),
                Err(Failure::Unsupported)
            ));
        }
    }
}

#[cfg(test)]
mod private_spool_regressions {
    use super::*;

    #[test]
    fn resume_alignment_and_limits_use_the_opened_recording_length() {
        let mut random = [0_u8; 16];
        getrandom::fill(&mut random).unwrap();
        let path = std::env::temp_dir().join(format!("patina-spool-metadata-{random:x?}"));
        std::fs::write(&path, vec![0x47; 188 * 2 + 7]).unwrap();
        let resumed = writer(&path, 188 * 3, true).unwrap();
        assert_eq!(resumed.bytes, 188 * 2);
        assert_eq!(resumed.file.metadata().unwrap().len(), 188 * 2);
        drop(resumed);
        // Refusing a full recording must leave its bytes untouched.
        assert!(matches!(writer(&path, 188 * 2, true), Err(Failure::Limit)));
        assert_eq!(std::fs::metadata(&path).unwrap().len(), 188 * 2);
        std::fs::remove_file(path).unwrap();
    }
}
