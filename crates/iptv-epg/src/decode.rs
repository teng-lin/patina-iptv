//! Input decoding in front of the XML reader: optional gzip or xz, then
//! charset to UTF-8. Sans-IO: bytes in, UTF-8 bytes appended to the caller's
//! buffer.

use std::fmt;
use std::io::Write;

use flate2::write::MultiGzDecoder;
use iptv_core::import_limits::{DecodeBuffer, ImportLimits, LimitExceeded, LimitKind};
use lzma_rust2::{Action, Status, XzStream};

/// Fatal problems with the byte stream itself (not with XMLTV content).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DecodeError {
    Limit(LimitExceeded),
    /// The gzip stream is corrupt or truncated.
    Gzip(String),
    /// The xz stream is corrupt or truncated.
    Xz(String),
    /// UTF-16/UTF-32 input (detected by its byte-order mark).
    UnsupportedEncoding(&'static str),
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DecodeError::Limit(error) => error.fmt(f),
            DecodeError::Gzip(e) => write!(f, "corrupt gzip stream: {e}"),
            DecodeError::Xz(e) => write!(f, "corrupt xz stream: {e}"),
            DecodeError::UnsupportedEncoding(e) => write!(f, "unsupported encoding: {e}"),
        }
    }
}

impl std::error::Error for DecodeError {}

/// Whether the input is compressed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Compression {
    /// Detect from the gzip (`1f 8b`) or xz (`fd 37 7a 58 5a 00`) magic bytes.
    #[default]
    Auto,
    Plain,
    Gzip,
    Xz,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Charset {
    Utf8,
    Latin1,
    Latin9,
    Windows1252,
}

const GZIP_MAGIC: [u8; 2] = [0x1f, 0x8b];
const XZ_MAGIC: [u8; 6] = [0xfd, 0x37, 0x7a, 0x58, 0x5a, 0x00];
/// Caps per-block LZMA2 dictionary/decoder memory for untrusted XZ streams
/// (128 MiB). Covers all standard `xz -0`..`-9e` presets (up to 64 MiB
/// dictionaries) while rejecting huge dictionary headers before allocation.
const XZ_MEM_LIMIT_KB: u32 = 128 * 1024;
/// Bounded output produced per XZ pump step so callers can parse records and
/// enforce record/item budgets between decompression steps.
const XZ_OUT_SLICE: usize = 64 * 1024;

struct XzDecoder {
    stream: XzStream,
    input: Vec<u8>,
    input_pos: usize,
    out_buf: Vec<u8>,
    decoded: u64,
    limit: u64,
    finishing: bool,
    finished: bool,
    may_have_more_output: bool,
}

impl XzDecoder {
    fn new(limit: u64) -> Self {
        Self {
            stream: XzStream::new_mem_limit(true, XZ_MEM_LIMIT_KB),
            input: Vec::new(),
            input_pos: 0,
            out_buf: vec![0u8; XZ_OUT_SLICE],
            decoded: 0,
            limit,
            finishing: false,
            finished: false,
            may_have_more_output: false,
        }
    }

    fn push_input(&mut self, bytes: &[u8]) {
        if self.input_pos == self.input.len() {
            self.input.clear();
            self.input_pos = 0;
        }
        self.input.extend_from_slice(bytes);
    }

    fn has_pending(&self) -> bool {
        !self.finished
            && (self.input_pos < self.input.len() || self.finishing || self.may_have_more_output)
    }

    fn pump(&mut self) -> Result<usize, DecodeError> {
        if self.finished {
            self.may_have_more_output = false;
            return Ok(0);
        }
        let remaining = self.limit.saturating_sub(self.decoded);
        let cap = remaining.saturating_add(1).min(XZ_OUT_SLICE as u64) as usize;
        let mut produced = 0;
        while produced < cap {
            let remaining_in = &self.input[self.input_pos..];
            if remaining_in.is_empty() && !self.finishing && !self.may_have_more_output {
                break;
            }
            let action = if self.finishing && remaining_in.is_empty() {
                Action::Finish
            } else {
                Action::Run
            };
            let res = self
                .stream
                .process(remaining_in, &mut self.out_buf[produced..cap], action)
                .map_err(|e| DecodeError::Xz(e.to_string()))?;
            self.input_pos += res.bytes_consumed;
            produced += res.bytes_produced;
            if res.status == Status::StreamEnd {
                self.finished = true;
                self.may_have_more_output = false;
                if self.input_pos < self.input.len() {
                    return Err(DecodeError::Xz("trailing data after XZ stream".into()));
                }
                break;
            }
            if res.bytes_consumed == 0 && res.bytes_produced == 0 {
                self.may_have_more_output = false;
                if action == Action::Finish {
                    return Err(DecodeError::Xz("unexpected end of XZ stream".into()));
                }
                break;
            }
        }
        self.may_have_more_output = produced == cap && !self.finished;
        if self.input_pos == self.input.len() {
            self.input.clear();
            self.input_pos = 0;
        } else if self.input_pos >= XZ_OUT_SLICE {
            self.input.drain(..self.input_pos);
            self.input_pos = 0;
        }
        self.decoded = self.decoded.saturating_add(produced as u64);
        LimitExceeded::check(LimitKind::DecodedBytes, self.decoded, self.limit)
            .map_err(DecodeError::Limit)?;
        Ok(produced)
    }
}

enum Stage {
    /// Waiting for enough bytes to check gzip or xz magic.
    Detect,
    Plain,
    Gzip(Box<MultiGzDecoder<DecodeBuffer>>),
    Xz(Box<XzDecoder>),
    Failed,
}

/// Size of the compressed slices handed to the inflater; bounds how much
/// decompressed data one step can produce.
pub(crate) const GZIP_SLICE: usize = 8 * 1024;
/// How many leading bytes may hold the XML declaration.
const DECL_PROBE: usize = 512;

pub(crate) struct InputDecoder {
    stage: Stage,
    nested: Option<Box<InputDecoder>>,
    allow_nested: bool,
    pending: std::collections::VecDeque<(Vec<u8>, usize)>,
    limits: ImportLimits,
    decoded: u64,
    mode: Compression,
    head: Vec<u8>,
    /// `None` until the XML declaration (or its absence) is seen.
    charset: Option<Charset>,
    probe: Vec<u8>,
    /// Incomplete UTF-8 sequence carried to the next chunk.
    utf8_tail: Vec<u8>,
    scratch: Vec<u8>,
    pub(crate) invalid_utf8: u64,
    pub(crate) unknown_charset: bool,
}

impl InputDecoder {
    #[cfg(test)]
    pub(crate) fn new(mode: Compression) -> Self {
        Self::with_limits(mode, ImportLimits::default())
    }

    pub(crate) fn with_limits(mode: Compression, limits: ImportLimits) -> Self {
        InputDecoder {
            stage: Stage::Detect,
            nested: None,
            allow_nested: true,
            pending: Default::default(),
            limits,
            decoded: 0,
            mode,
            head: Vec::new(),
            charset: None,
            probe: Vec::new(),
            utf8_tail: Vec::new(),
            scratch: Vec::new(),
            invalid_utf8: 0,
            unknown_charset: false,
        }
    }

    /// Whether the stream is known to be uncompressed.
    pub(crate) fn is_plain(&self) -> bool {
        matches!(self.stage, Stage::Plain)
    }

    #[cfg(test)]
    fn is_gzip(&self) -> bool {
        matches!(self.stage, Stage::Gzip(_))
    }

    #[cfg(test)]
    fn is_xz(&self) -> bool {
        matches!(self.stage, Stage::Xz(_))
    }

    fn has_xz_pending(&self) -> bool {
        matches!(&self.stage, Stage::Xz(xz) if xz.has_pending())
    }

    fn pump_xz(&mut self, out: &mut Vec<u8>) -> Result<usize, DecodeError> {
        let decoded = {
            let Stage::Xz(xz) = &mut self.stage else {
                return Ok(0);
            };
            match xz.pump() {
                Ok(0) => return Ok(0),
                Ok(n) => xz.out_buf[..n].to_vec(),
                Err(error) => {
                    self.stage = Stage::Failed;
                    return Err(error);
                }
            }
        };
        let n = decoded.len();
        self.inflated(&decoded, out)?;
        Ok(n)
    }

    /// Decodes `input` and appends UTF-8 to `out`. For compressed input the
    /// caller should pass slices of at most [`GZIP_SLICE`] bytes.
    pub(crate) fn push(&mut self, input: &[u8], out: &mut Vec<u8>) -> Result<(), DecodeError> {
        if let Stage::Detect = self.stage {
            self.head.extend_from_slice(input);
            if !detect_ready(self.mode, &self.head) {
                return Ok(());
            }
            self.start_stage();
            let head = std::mem::take(&mut self.head);
            return self.push(&head, out);
        }
        match &mut self.stage {
            Stage::Detect => unreachable!(),
            Stage::Failed => Ok(()),
            Stage::Plain => self.text(input, out),
            Stage::Gzip(gz) => {
                if let Err(e) = gz.write_all(input).and_then(|()| gz.flush()) {
                    let error = gz
                        .get_ref()
                        .limit_error()
                        .map_or_else(|| DecodeError::Gzip(e.to_string()), DecodeError::Limit);
                    self.stage = Stage::Failed;
                    return Err(error);
                }
                let decoded = gz.get_mut().take();
                self.inflated(&decoded, out)
            }
            Stage::Xz(xz) => {
                xz.push_input(input);
                self.pump_xz(out).map(|_| ())
            }
        }
    }

    /// Flushes everything held back. Call once at end of input.
    pub(crate) fn finish(&mut self, out: &mut Vec<u8>) -> Result<(), DecodeError> {
        self.finish_input(out)?;
        while self.drain(out)? {}
        self.finish_text(out)
    }

    pub(crate) fn finish_input(&mut self, out: &mut Vec<u8>) -> Result<(), DecodeError> {
        if let Stage::Detect = self.stage {
            self.start_stage();
            let head = std::mem::take(&mut self.head);
            if !head.is_empty() {
                self.push(&head, out)?;
            }
        }
        match &mut self.stage {
            Stage::Gzip(gz) => {
                if let Err(e) = gz.try_finish() {
                    let error = gz
                        .get_ref()
                        .limit_error()
                        .map_or_else(|| DecodeError::Gzip(e.to_string()), DecodeError::Limit);
                    self.stage = Stage::Failed;
                    return Err(error);
                }
                let decoded = gz.get_mut().take();
                self.inflated(&decoded, out)?;
            }
            Stage::Xz(xz) => {
                xz.finishing = true;
                self.pump_xz(out)?;
            }
            Stage::Detect | Stage::Plain | Stage::Failed => {}
        }
        Ok(())
    }

    pub(crate) fn finish_text(&mut self, out: &mut Vec<u8>) -> Result<(), DecodeError> {
        if let Some(nested) = &mut self.nested {
            let r = nested.finish(out);
            self.invalid_utf8 = nested.invalid_utf8;
            self.unknown_charset = nested.unknown_charset;
            return r;
        }
        if self.charset.is_none() {
            self.charset = Some(Charset::Utf8);
            let probe = std::mem::take(&mut self.probe);
            self.emit(&probe, out);
        }
        if !self.utf8_tail.is_empty() {
            self.utf8_tail.clear();
            self.invalid_utf8 += 1;
            out.extend_from_slice("\u{FFFD}".as_bytes());
        }
        Ok(())
    }

    fn start_stage(&mut self) {
        let kind = match self.mode {
            Compression::Auto => {
                if self.head.starts_with(&GZIP_MAGIC) {
                    Compression::Gzip
                } else if self.head.starts_with(&XZ_MAGIC) {
                    Compression::Xz
                } else {
                    Compression::Plain
                }
            }
            explicit => explicit,
        };
        if matches!(kind, Compression::Gzip | Compression::Xz) && self.allow_nested {
            // HTTP gzip can wrap a gzip or xz file. Bound decoding to these
            // two layers, with the decoded-byte budget enforced on each layer.
            let mut nested = Self::with_limits(Compression::Auto, self.limits);
            nested.allow_nested = false;
            self.nested = Some(Box::new(nested));
        }
        self.stage = match kind {
            Compression::Gzip => Stage::Gzip(Box::new(MultiGzDecoder::new(DecodeBuffer::new(
                self.limits.decoded_bytes,
            )))),
            Compression::Xz => Stage::Xz(Box::new(XzDecoder::new(self.limits.decoded_bytes))),
            Compression::Plain | Compression::Auto => Stage::Plain,
        };
    }

    fn inflated(&mut self, bytes: &[u8], out: &mut Vec<u8>) -> Result<(), DecodeError> {
        if self.nested.is_some() {
            if !bytes.is_empty() {
                self.pending.push_back((bytes.to_vec(), 0));
            }
            self.drain(out).map(|_| ())
        } else {
            self.text(bytes, out)
        }
    }

    /// Decode one inner compressed slice or pump one XZ output slice, allowing
    /// the XML parser to consume records and enforce its record budget between
    /// decompression steps.
    pub(crate) fn drain(&mut self, out: &mut Vec<u8>) -> Result<bool, DecodeError> {
        if let Some(nested) = &mut self.nested {
            let r = nested.drain(out);
            self.invalid_utf8 = nested.invalid_utf8;
            self.unknown_charset = nested.unknown_charset;
            match r {
                Ok(true) => return Ok(true),
                Ok(false) => {}
                Err(error) => {
                    self.stage = Stage::Failed;
                    self.pending.clear();
                    return Err(error);
                }
            }
        }
        if let Some((bytes, offset)) = self.pending.front_mut() {
            let end = (*offset + GZIP_SLICE).min(bytes.len());
            let nested = self
                .nested
                .as_mut()
                .expect("pending bytes have an inner decoder");
            let r = nested.push(&bytes[*offset..end], out);
            self.invalid_utf8 = nested.invalid_utf8;
            self.unknown_charset = nested.unknown_charset;
            if let Err(error) = r {
                self.stage = Stage::Failed;
                self.pending.clear();
                return Err(error);
            }
            *offset = end;
            if end == bytes.len() {
                self.pending.pop_front();
            }
            return Ok(true);
        }
        if self.has_xz_pending() {
            let produced = self.pump_xz(out)?;
            return Ok(produced > 0 || self.has_xz_pending() || !self.pending.is_empty());
        }
        Ok(false)
    }

    /// Decompressed bytes: settle the charset, then convert.
    fn text(&mut self, bytes: &[u8], out: &mut Vec<u8>) -> Result<(), DecodeError> {
        self.decoded = self.decoded.saturating_add(bytes.len() as u64);
        LimitExceeded::check(
            LimitKind::DecodedBytes,
            self.decoded,
            self.limits.decoded_bytes,
        )
        .map_err(DecodeError::Limit)?;
        if self.charset.is_some() {
            self.emit(bytes, out);
            return Ok(());
        }
        self.probe.extend_from_slice(bytes);
        if incomplete_bom(&self.probe) {
            return Ok(());
        }
        if let Some(name) = utf16_bom(&self.probe) {
            self.stage = Stage::Failed;
            self.probe.clear();
            return Err(DecodeError::UnsupportedEncoding(name));
        }
        let body = self
            .probe
            .strip_prefix(b"\xEF\xBB\xBF")
            .unwrap_or(&self.probe);
        let lead = body
            .iter()
            .position(|c| !c.is_ascii_whitespace())
            .unwrap_or(body.len());
        let body = &body[lead..];
        let n = body.len().min(5);
        let may_be_decl = body[..n] == b"<?xml"[..n];
        let decl_end = memchr::memmem::find(body, b"?>");
        if may_be_decl && decl_end.is_none() && self.probe.len() < DECL_PROBE {
            return Ok(());
        }
        let mut probe = std::mem::take(&mut self.probe);
        if probe.starts_with(b"\xEF\xBB\xBF") {
            probe.drain(..3);
        }
        self.charset = Some(match declared_encoding(&probe) {
            None => Charset::Utf8,
            Some(name) => match name.to_ascii_lowercase().as_str() {
                "utf-8" | "utf8" | "us-ascii" | "ascii" => Charset::Utf8,
                "iso-8859-1" | "iso8859-1" | "latin1" | "latin-1" | "l1" => Charset::Latin1,
                "iso-8859-15" | "iso8859-15" | "latin9" | "latin-9" => Charset::Latin9,
                "windows-1252" | "cp1252" | "x-cp1252" => Charset::Windows1252,
                _ => {
                    self.unknown_charset = true;
                    Charset::Utf8
                }
            },
        });
        self.emit(&probe, out);
        Ok(())
    }

    fn emit(&mut self, bytes: &[u8], out: &mut Vec<u8>) {
        match self.charset.unwrap_or(Charset::Utf8) {
            Charset::Utf8 => self.utf8(bytes, out),
            single => {
                for &b in bytes {
                    if b < 0x80 {
                        out.push(b);
                    } else {
                        let c = single_byte_char(single, b);
                        let mut tmp = [0; 4];
                        out.extend_from_slice(c.encode_utf8(&mut tmp).as_bytes());
                    }
                }
            }
        }
    }

    /// Validates UTF-8, replacing invalid sequences with U+FFFD and carrying
    /// an incomplete trailing sequence to the next chunk.
    fn utf8(&mut self, bytes: &[u8], out: &mut Vec<u8>) {
        let input: &[u8] = if self.utf8_tail.is_empty() {
            bytes
        } else {
            self.scratch.clear();
            self.scratch.append(&mut self.utf8_tail);
            self.scratch.extend_from_slice(bytes);
            &self.scratch
        };
        let mut rest = input;
        loop {
            match std::str::from_utf8(rest) {
                Ok(_) => {
                    out.extend_from_slice(rest);
                    break;
                }
                Err(e) => {
                    let valid = e.valid_up_to();
                    out.extend_from_slice(&rest[..valid]);
                    match e.error_len() {
                        Some(n) => {
                            self.invalid_utf8 += 1;
                            out.extend_from_slice("\u{FFFD}".as_bytes());
                            rest = &rest[valid + n..];
                        }
                        None => {
                            self.utf8_tail.extend_from_slice(&rest[valid..]);
                            break;
                        }
                    }
                }
            }
        }
    }
}

fn detect_ready(mode: Compression, head: &[u8]) -> bool {
    match mode {
        Compression::Plain | Compression::Gzip | Compression::Xz => true,
        Compression::Auto => {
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
    }
}

fn incomplete_bom(b: &[u8]) -> bool {
    matches!(b, [0xFF] | [0xFE] | [0xEF] | [0xEF, 0xBB])
}

fn utf16_bom(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(&[0xFF, 0xFE]) || b.starts_with(&[0xFE, 0xFF]) {
        Some("UTF-16")
    } else {
        None
    }
}

/// The `encoding="..."` of a leading `<?xml ...?>` declaration.
fn declared_encoding(b: &[u8]) -> Option<String> {
    let start = b.iter().position(|c| !c.is_ascii_whitespace())?;
    let b = &b[start..];
    if !b.starts_with(b"<?xml") {
        return None;
    }
    let end = memchr::memmem::find(b, b"?>")?;
    let decl = std::str::from_utf8(&b[..end]).ok()?;
    let at = decl.find("encoding")?;
    let rest = decl[at + "encoding".len()..]
        .trim_start()
        .strip_prefix('=')?;
    let rest = rest.trim_start();
    let quote = rest.chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let rest = &rest[1..];
    Some(rest[..rest.find(quote)?].to_string())
}

fn single_byte_char(charset: Charset, b: u8) -> char {
    match charset {
        Charset::Windows1252 if (0x80..0xA0).contains(&b) => {
            const CP1252: [char; 32] = [
                '\u{20AC}', '\u{81}', '\u{201A}', '\u{0192}', '\u{201E}', '\u{2026}', '\u{2020}',
                '\u{2021}', '\u{02C6}', '\u{2030}', '\u{0160}', '\u{2039}', '\u{0152}', '\u{8D}',
                '\u{017D}', '\u{8F}', '\u{90}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}',
                '\u{2022}', '\u{2013}', '\u{2014}', '\u{02DC}', '\u{2122}', '\u{0161}', '\u{203A}',
                '\u{0153}', '\u{9D}', '\u{017E}', '\u{0178}',
            ];
            CP1252[usize::from(b - 0x80)]
        }
        Charset::Latin9 => match b {
            0xA4 => '\u{20AC}',
            0xA6 => '\u{0160}',
            0xA8 => '\u{0161}',
            0xB4 => '\u{017D}',
            0xB8 => '\u{017E}',
            0xBC => '\u{0152}',
            0xBD => '\u{0153}',
            0xBE => '\u{0178}',
            _ => char::from(b),
        },
        _ => char::from(b),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(chunks: &[&[u8]], mode: Compression) -> (String, InputDecoder) {
        let mut d = InputDecoder::new(mode);
        let mut out = Vec::new();
        for c in chunks {
            d.push(c, &mut out).unwrap();
        }
        d.finish(&mut out).unwrap();
        (String::from_utf8(out).unwrap(), d)
    }

    #[test]
    fn utf8_split_across_chunks() {
        let s = "<tv>caf\u{e9} \u{1F4FA}</tv>".as_bytes();
        let chunks: Vec<&[u8]> = s.chunks(1).collect();
        let (out, d) = run(&chunks, Compression::Auto);
        assert_eq!(out.as_bytes(), s);
        assert_eq!(d.invalid_utf8, 0);
    }

    #[test]
    fn invalid_utf8_is_replaced() {
        let (out, d) = run(&[b"<tv>a\xFFb\xE2\x82</tv>"], Compression::Plain);
        assert_eq!(out, "<tv>a\u{FFFD}b\u{FFFD}</tv>");
        assert_eq!(d.invalid_utf8, 2);
    }

    #[test]
    fn declared_latin1_and_cp1252() {
        let (out, _) = run(
            &[b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><t>Caf\xE9</t>"],
            Compression::Auto,
        );
        assert!(out.ends_with("<t>Caf\u{e9}</t>"));
        let (out, _) = run(
            &[b"<?xml version='1.0' encoding='windows-1252'?><t>\x80 \x93x\x94</t>"],
            Compression::Auto,
        );
        assert!(out.ends_with("<t>\u{20AC} \u{201C}x\u{201D}</t>"));
    }

    #[test]
    fn gzip_auto_detected_and_multi_member() {
        use flate2::write::GzEncoder;
        let gz = |s: &[u8]| {
            let mut e = GzEncoder::new(Vec::new(), flate2::Compression::default());
            e.write_all(s).unwrap();
            e.finish().unwrap()
        };
        let mut data = gz(b"<tv>one");
        data.extend(gz(b" two</tv>"));
        let chunks: Vec<&[u8]> = data.chunks(3).collect();
        let (out, d) = run(&chunks, Compression::Auto);
        assert_eq!(out, "<tv>one two</tv>");
        assert!(d.is_gzip());
    }

    #[test]
    fn http_gzip_wrapping_gzip_file_is_bounded_and_chunk_safe() {
        let gzip = |bytes: &[u8]| {
            let mut encoder =
                flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
            encoder.write_all(bytes).unwrap();
            encoder.finish().unwrap()
        };
        let xml = b"<?xml encoding='iso-8859-1'?><tv>Caf\xe9</tv>";
        let bytes = gzip(&gzip(xml));
        let chunks: Vec<_> = bytes.chunks(1).collect();
        let (out, _) = run(&chunks, Compression::Auto);
        assert!(out.ends_with("<tv>Café</tv>"));
        let bomb = gzip(&gzip(&vec![b'x'; 100_000]));
        let mut decoder = InputDecoder::with_limits(
            Compression::Auto,
            ImportLimits {
                decoded_bytes: 1024,
                ..Default::default()
            },
        );
        let mut out = Vec::new();
        assert!(matches!(
            decoder.push(&bomb, &mut out),
            Err(DecodeError::Limit(_))
        ));
        assert!(out.len() <= 1024);
    }

    #[test]
    fn nested_gzip_yields_between_inner_slices_before_total_budget() {
        let gzip = |bytes: &[u8]| {
            let mut encoder =
                flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
            encoder.write_all(bytes).unwrap();
            encoder.finish().unwrap()
        };
        let bytes = gzip(&gzip(&vec![b'x'; 20 * 1024 * 1024]));
        assert!(bytes.len() < GZIP_SLICE);
        let mut decoder = InputDecoder::new(Compression::Auto);
        let mut output = Vec::new();
        decoder.push(&bytes, &mut output).unwrap();
        assert!(output.len() < 10 * 1024 * 1024);
        assert!(
            !decoder.pending.is_empty(),
            "parser must regain control before the next inner slice"
        );
    }

    fn xz(bytes: &[u8]) -> Vec<u8> {
        let mut encoder =
            lzma_rust2::XzWriter::new(Vec::new(), lzma_rust2::XzOptions::with_preset(0)).unwrap();
        encoder.write_all(bytes).unwrap();
        encoder.finish().unwrap()
    }

    #[test]
    fn corrupt_gzip_is_an_error() {
        let mut d = InputDecoder::new(Compression::Auto);
        let mut out = Vec::new();
        let r = d
            .push(
                &[0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3, 0xff, 0xff, 0xff, 0xff],
                &mut out,
            )
            .and_then(|()| d.finish(&mut out));
        assert!(matches!(r, Err(DecodeError::Gzip(_))));
    }

    #[test]
    fn xz_auto_detected_and_multi_stream() {
        // Both unpadded and 4-byte zero-padded concatenated XZ streams.
        let mut unpadded = xz(b"<tv>one");
        unpadded.extend(xz(b" two</tv>"));
        let mut padded = xz(b"<tv>one");
        padded.extend_from_slice(&[0, 0, 0, 0]);
        padded.extend(xz(b" two</tv>"));
        for data in [unpadded, padded] {
            for chunk_size in [1, 3, 17] {
                let chunks: Vec<&[u8]> = data.chunks(chunk_size).collect();
                let (out, d) = run(&chunks, Compression::Auto);
                assert_eq!(out, "<tv>one two</tv>");
                assert!(d.is_xz());
            }
        }
    }

    #[test]
    fn xz_with_declared_charset_and_http_gzip_wrapper() {
        let gzip = |bytes: &[u8]| {
            let mut encoder =
                flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
            encoder.write_all(bytes).unwrap();
            encoder.finish().unwrap()
        };
        let xml = b"<?xml encoding='iso-8859-1'?><tv>Caf\xe9</tv>";
        let xz_bytes = xz(xml);
        let chunks: Vec<_> = xz_bytes.chunks(1).collect();
        let (out, d) = run(&chunks, Compression::Auto);
        assert!(out.ends_with("<tv>Café</tv>"));
        assert!(d.is_xz());

        // HTTP Content-Encoding: gzip wrapping an .xml.xz file.
        let wrapped = gzip(&xz_bytes);
        let chunks: Vec<_> = wrapped.chunks(1).collect();
        let (out, d) = run(&chunks, Compression::Auto);
        assert!(out.ends_with("<tv>Café</tv>"));
        assert!(d.is_gzip());

        // Bounded even under double compression.
        let bomb = gzip(&xz(&vec![b'x'; 200_000]));
        let mut decoder = InputDecoder::with_limits(
            Compression::Auto,
            ImportLimits {
                decoded_bytes: 1024,
                ..Default::default()
            },
        );
        let mut out = Vec::new();
        let r = decoder
            .push(&bomb, &mut out)
            .and_then(|()| decoder.finish(&mut out));
        assert!(matches!(
            r,
            Err(DecodeError::Limit(LimitExceeded {
                kind: LimitKind::DecodedBytes,
                ..
            }))
        ));
        assert!(out.len() <= 1024);
    }

    #[test]
    fn xz_yields_between_output_slices_before_total_budget() {
        let bytes = xz(&vec![b'x'; 256 * 1024]);
        assert!(bytes.len() < GZIP_SLICE);
        let mut decoder = InputDecoder::new(Compression::Auto);
        let mut output = Vec::new();
        decoder.push(&bytes, &mut output).unwrap();
        assert!(output.len() <= XZ_OUT_SLICE);
        assert!(
            decoder.has_xz_pending() || !decoder.pending.is_empty(),
            "parser must regain control before the next XZ output slice"
        );
        decoder.finish(&mut output).unwrap();
        assert_eq!(output.len(), 256 * 1024);
    }

    #[test]
    fn corrupt_and_truncated_xz_are_errors() {
        // Valid XZ magic followed by garbage.
        let mut d = InputDecoder::new(Compression::Auto);
        let mut out = Vec::new();
        let r = d
            .push(
                &[0xfd, 0x37, 0x7a, 0x58, 0x5a, 0x00, 0xff, 0xff, 0xff, 0xff],
                &mut out,
            )
            .and_then(|()| d.finish(&mut out));
        assert!(matches!(r, Err(DecodeError::Xz(_))), "{r:?}");

        // Truncated right after the 6-byte magic.
        let mut d = InputDecoder::new(Compression::Auto);
        let mut out = Vec::new();
        let r = d
            .push(&XZ_MAGIC, &mut out)
            .and_then(|()| d.finish(&mut out));
        assert!(matches!(r, Err(DecodeError::Xz(_))), "{r:?}");

        // Truncated valid stream at mid-point and 1 byte before EOF.
        let valid = xz(b"<tv><channel id=\"a\"><display-name>A</display-name></channel></tv>");
        for cut in [valid.len() / 2, valid.len() - 1] {
            let mut d = InputDecoder::new(Compression::Auto);
            let mut out = Vec::new();
            let r = d
                .push(&valid[..cut], &mut out)
                .and_then(|()| d.finish(&mut out));
            assert!(matches!(r, Err(DecodeError::Xz(_))), "cut={cut}: {r:?}");
        }

        // Trailing non-zero garbage and non-4-byte zero padding after a valid XZ stream.
        for extra in [&[0xde, 0xad, 0xbe, 0xef][..], &[0, 0][..]] {
            let mut trailing = valid.clone();
            trailing.extend_from_slice(extra);
            let mut d = InputDecoder::new(Compression::Auto);
            let mut out = Vec::new();
            let r = d
                .push(&trailing, &mut out)
                .and_then(|()| d.finish(&mut out));
            assert!(matches!(r, Err(DecodeError::Xz(_))), "{extra:?}: {r:?}");
        }

        // Explicit Compression::Xz on empty input fails cleanly.
        let mut d = InputDecoder::new(Compression::Xz);
        let mut out = Vec::new();
        assert!(matches!(d.finish(&mut out), Err(DecodeError::Xz(_))));

        // HTTP gzip wrapping a truncated XZ stream fails with DecodeError::Xz.
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        gz.write_all(&valid[..valid.len() - 4]).unwrap();
        let wrapped = gz.finish().unwrap();
        let mut d = InputDecoder::new(Compression::Auto);
        let mut out = Vec::new();
        let r = d.push(&wrapped, &mut out).and_then(|()| d.finish(&mut out));
        assert!(matches!(r, Err(DecodeError::Xz(_))), "{r:?}");
    }

    #[test]
    fn bom_split_across_chunks_and_partial_xz_magic_fall_back_cleanly() {
        // UTF-16 BOM split across 1-byte chunks must still be rejected.
        for bom in [&[0xFFu8, 0xFE][..], &[0xFEu8, 0xFF][..]] {
            let mut d = InputDecoder::new(Compression::Auto);
            let mut out = Vec::new();
            let r = d
                .push(&bom[..1], &mut out)
                .and_then(|()| d.push(&bom[1..], &mut out))
                .and_then(|()| d.finish(&mut out));
            assert_eq!(r, Err(DecodeError::UnsupportedEncoding("UTF-16")));
        }

        // UTF-8 BOM split across 1-byte chunks is stripped cleanly.
        let with_bom = b"\xEF\xBB\xBF<tv/>";
        let chunks: Vec<&[u8]> = with_bom.chunks(1).collect();
        let (out, d) = run(&chunks, Compression::Auto);
        assert_eq!(out, "<tv/>");
        assert!(d.is_plain());

        // Empty input under Compression::Auto stays plain and empty.
        let (out, d) = run(&[], Compression::Auto);
        assert!(out.is_empty());
        assert!(d.is_plain());

        // Partial XZ magic (1..5 bytes) followed by EOF or a non-matching byte
        // falls back to Plain instead of failing as corrupt XZ.
        for len in 1..XZ_MAGIC.len() {
            let prefix = &XZ_MAGIC[..len];
            let chunks: Vec<&[u8]> = prefix.chunks(1).collect();
            let (_, d) = run(&chunks, Compression::Auto);
            assert!(d.is_plain(), "prefix len {len}");

            let mut diverged = prefix.to_vec();
            diverged.extend_from_slice(b"<tv/>");
            let chunks: Vec<&[u8]> = diverged.chunks(1).collect();
            let (out, d) = run(&chunks, Compression::Auto);
            assert!(out.ends_with("<tv/>"), "diverged len {len}");
            assert!(d.is_plain(), "diverged len {len}");
        }
    }
}

#[cfg(test)]
mod limits_tests {
    use super::*;
    #[test]
    fn gzip_budget_fails_before_expansion_is_retained() {
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        encoder.write_all(&vec![b'x'; 100_000]).unwrap();
        let bytes = encoder.finish().unwrap();
        let mut decoder = InputDecoder::with_limits(
            Compression::Auto,
            ImportLimits {
                decoded_bytes: 1024,
                ..Default::default()
            },
        );
        let mut out = Vec::new();
        assert!(matches!(
            decoder.push(&bytes, &mut out),
            Err(DecodeError::Limit(LimitExceeded {
                kind: LimitKind::DecodedBytes,
                ..
            }))
        ));
        assert!(out.len() <= 1024);
    }

    #[test]
    fn xz_budget_fails_before_expansion_is_retained() {
        let mut encoder =
            lzma_rust2::XzWriter::new(Vec::new(), lzma_rust2::XzOptions::with_preset(0)).unwrap();
        encoder.write_all(&vec![b'x'; 200_000]).unwrap();
        let bytes = encoder.finish().unwrap();
        let mut decoder = InputDecoder::with_limits(
            Compression::Auto,
            ImportLimits {
                decoded_bytes: 1024,
                ..Default::default()
            },
        );
        let mut out = Vec::new();
        let r = decoder
            .push(&bytes, &mut out)
            .and_then(|()| decoder.finish(&mut out));
        assert!(matches!(
            r,
            Err(DecodeError::Limit(LimitExceeded {
                kind: LimitKind::DecodedBytes,
                ..
            }))
        ));
        assert!(out.len() <= 1024);

        // Exact decoded_bytes boundary: exact length succeeds, len - 1 fails.
        let payload = b"<tv><channel id=\"ok\"><display-name>OK</display-name></channel></tv>";
        let mut encoder =
            lzma_rust2::XzWriter::new(Vec::new(), lzma_rust2::XzOptions::with_preset(0)).unwrap();
        encoder.write_all(payload).unwrap();
        let exact = encoder.finish().unwrap();

        let mut ok_decoder = InputDecoder::with_limits(
            Compression::Auto,
            ImportLimits {
                decoded_bytes: payload.len() as u64,
                ..Default::default()
            },
        );
        let mut out = Vec::new();
        ok_decoder.push(&exact, &mut out).unwrap();
        ok_decoder.finish(&mut out).unwrap();
        assert_eq!(out, payload);

        let mut fail_decoder = InputDecoder::with_limits(
            Compression::Auto,
            ImportLimits {
                decoded_bytes: (payload.len() - 1) as u64,
                ..Default::default()
            },
        );
        let mut out = Vec::new();
        let r = fail_decoder
            .push(&exact, &mut out)
            .and_then(|()| fail_decoder.finish(&mut out));
        assert!(matches!(
            r,
            Err(DecodeError::Limit(LimitExceeded {
                kind: LimitKind::DecodedBytes,
                ..
            }))
        ));
    }
}
