//! Bounded MPEG-TS recorder. All media requests pass through the playback relay,
//! including manifest children: the recorder cannot bypass its header/DNS policy.
use crate::playback::{PlaybackPolicy, PlaybackRelay};
use std::collections::VecDeque;
use std::io::{Seek, SeekFrom, Write};
use std::{future::Future, path::Path, time::Duration};

mod writer;
pub use writer::CaptureFile;

const RELAY_READ_TIMEOUT: Duration = Duration::from_secs(30);
const STALL_TOLERANCE: Duration = Duration::from_secs(30);
/// Minimum sustained throughput relative to real time before live ingest
/// treats the upstream connection as stalled and reopens it.
const MIN_RATE_RATIO: f64 = 0.5;
/// Progressive TS: no bytes received for this long triggers an in-place reopen
/// (aligned with Media3's 8 s socket read timeout / TVHeadend 5 s / Dispatcharr 10 s).
const TS_NO_BYTES_TIMEOUT: Duration = Duration::from_secs(8);
/// Sliding window for progressive TS throughput measurement.
const TS_RATE_WINDOW: Duration = Duration::from_secs(8);
/// How long progressive TS window throughput must stay below half of baseline
/// before reopening (~8.2 s total after a drop to 5% rate).
const TS_RATE_SUSTAINED: Duration = Duration::from_secs(4);
/// Initial connect window ignored before measuring progressive TS baseline,
/// so a server's fast-zap GOP pre-buffer dump does not inflate the baseline.
const TS_BURST_IGNORE: Duration = Duration::from_secs(1);
/// Warm-up period (after [`TS_BURST_IGNORE`]) for progressive TS to establish
/// its baseline byte rate.
const TS_BASELINE_WARMUP: Duration = Duration::from_secs(3);
/// Coalescing bucket granularity for progressive TS rate samples.
const TS_BUCKET_STEP: Duration = Duration::from_millis(250);
/// Minimum per-segment stall budget for media HLS (2x EXTINF, floored at 8 s
/// so short segments do not flap while routine 15-24 s playlist gaps stay untouched).
const HLS_MIN_SEG_STALL: Duration = Duration::from_secs(8);
/// Upper bound on parsed `#EXTINF` durations (matches reasonable live segments
/// and prevents float-to-Duration overflow).
const MAX_EXTINF_SECS: f64 = 3600.0;
/// Minimum interval between proactive in-place reconnects of one live input,
/// reset once healthy media resumes (prevents hammering a slow provider).
const PROACTIVE_RECONNECT_FLOOR: Duration = Duration::from_secs(30);
/// MPEG-TS 90 kHz PCR base clock rate and 33-bit wrap modulus.
const PCR_CLOCK_HZ: f64 = 90_000.0;
const PCR_BASE_MASK: u64 = (1u64 << 33) - 1;
/// Largest plausible forward PCR step between consecutive packets before
/// treating it as a splice/discontinuity and resetting the PCR window.
const PCR_MAX_STEP_TICKS: u64 = 10 * 90_000;
/// Upper bound for adaptive burst-cadence no-bytes timeout and PCR rate window.
const TS_MAX_CADENCE_CAP: Duration = Duration::from_secs(30);
/// Linear decay period for the observed healthy inter-arrival gap.
const TS_CADENCE_DECAY: Duration = Duration::from_secs(180);
/// Max wait to receive the initial 188-byte TS packet or playlist prefix on a
/// new connection (matches `PlaybackRelay`'s 15 s read timeout so slow-starting
/// channels still open while sub-packet trickles fail within 15 s).
const FIRST_HEAD_TIMEOUT: Duration = Duration::from_secs(15);
/// Max wait between rate checks while awaiting the next HTTP body chunk.
const RATE_CHECK_TICK: Duration = Duration::from_secs(1);

/// Retain this state across in-process retries of the same recording spool.
/// Sequence state deliberately contains no provider URLs or segment-URI history.
#[derive(Debug, Default)]
pub struct CaptureState {
    next_hls_sequence: Option<u64>,
    continuing_hls: bool,
    /// The playlist said it is complete (`#EXT-X-ENDLIST`): nothing follows.
    hls_ended: bool,
    /// The last attempt was cut by the live rate monitor while the upstream
    /// connection was still open.
    rate_aborted: bool,
    /// When this input last proactively reconnected in place; cleared once
    /// healthy media resumes so a slow provider is not hammered.
    last_proactive_reconnect: Option<tokio::time::Instant>,
    /// Validated progressive TS baseline byte rate, retained across in-place
    /// reconnects so a persistently trickling replacement cannot re-learn the
    /// trickle as healthy immediately (adopted after one full window if no PCR
    /// is present and the reduced rate persists).
    ts_baseline_bps: Option<f64>,
    /// True after a proactive TS reconnect so a PCR-less stream whose bitrate
    /// legitimately dropped adopts the new steady rate after one window instead
    /// of reconnecting every 30 s forever.
    ts_adopt_after_reconnect: bool,
    /// Validated HLS bytes-per-media-second baseline, retained across in-place
    /// reconnects so the replacement's first segment is still monitored.
    hls_bytes_per_media_sec: Option<f64>,
}
impl CaptureState {
    /// A live HLS read that knows its next segment, so another read resumes
    /// exactly there instead of at a new live edge.
    pub(crate) fn resumes_hls(&self) -> bool {
        self.is_live_hls() && self.next_hls_sequence.is_some()
    }
    pub(crate) fn is_live_hls(&self) -> bool {
        self.continuing_hls && !self.hls_ended
    }
    /// Whether an HLS playlist declared itself complete (`#EXT-X-ENDLIST`).
    pub(crate) fn hls_ended(&self) -> bool {
        self.hls_ended
    }
    /// Whether the last receive was cut client-side by the live rate monitor.
    pub(crate) fn take_rate_aborted(&mut self) -> bool {
        std::mem::take(&mut self.rate_aborted)
    }
    /// Whether the 30 s floor between proactive in-place reconnects allows one now.
    pub(crate) fn may_proactively_reconnect(&self, now: tokio::time::Instant) -> bool {
        self.last_proactive_reconnect
            .is_none_or(|at| now.saturating_duration_since(at) >= PROACTIVE_RECONNECT_FLOOR)
    }
    /// Records a proactive in-place reconnect.
    fn record_proactive_reconnect(&mut self, now: tokio::time::Instant) {
        self.rate_aborted = true;
        self.last_proactive_reconnect = Some(now);
    }
    /// Resets the proactive-reconnect floor once healthy media resumes.
    fn clear_proactive_reconnect(&mut self) {
        self.last_proactive_reconnect = None;
    }
    #[cfg(test)]
    pub(crate) fn record_proactive_reconnect_for_test(&mut self, now: tokio::time::Instant) {
        self.record_proactive_reconnect(now);
    }
    #[cfg(test)]
    pub(crate) fn clear_proactive_reconnect_for_test(&mut self) {
        self.clear_proactive_reconnect();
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
    /// Whether this sink enforces live throughput checks (trickle detection)
    /// after its first segment has validated.
    fn checks_live_rate(&self) -> bool {
        false
    }
    /// A live playlist has an available segment and its fetch is starting.
    fn hls_segment_requested(&mut self) {}
    /// A whole HLS segment (or a TS stream's first packets) passed its checks.
    fn segment_complete(&mut self) {}
    /// Updates the stream's currently allowed inter-arrival gap so player GETs
    /// waiting for their first chunk do not 503 during a healthy burst/playlist gap.
    fn set_allowed_gap(&mut self, _gap: Duration) {}
    fn write(&mut self, bytes: &[u8]) -> impl Future<Output = Result<(), Failure>> + Send;
}

/// Extracts `(pid, discontinuity, pcr_base)` from a 188-byte MPEG-TS packet
/// when the adaptation field carries a 33-bit PCR base (ISO/IEC 13818-1 §2.4.3.4).
fn parse_ts_pcr(packet: &[u8; 188]) -> Option<(u16, bool, u64)> {
    if packet[0] != 0x47 || (packet[3] & 0x20) == 0 {
        return None;
    }
    let af_len = usize::from(packet[4]);
    if af_len < 7 || 5 + af_len > 188 {
        return None;
    }
    let flags = packet[5];
    if (flags & 0x10) == 0 {
        return None;
    }
    let pid = (u16::from(packet[1] & 0x1f) << 8) | u16::from(packet[2]);
    let discontinuity = (flags & 0x80) != 0;
    let pcr_base = (u64::from(packet[6]) << 25)
        | (u64::from(packet[7]) << 17)
        | (u64::from(packet[8]) << 9)
        | (u64::from(packet[9]) << 1)
        | (u64::from(packet[10]) >> 7);
    Some((pid, discontinuity, pcr_base))
}

/// Tracks progressive MPEG-TS progress:
/// 1. Fails if no bytes arrive for [`TS_NO_BYTES_TIMEOUT`] (8 s).
/// 2. Preferred: when MPEG-TS PCR packets are present, compares media-time PCR
///    advance against wall time over [`TS_RATE_WINDOW`] (8 s) — a legitimate
///    bitrate drop (e.g. 30% static slate) keeps PCR at 1.0x real time and
///    never triggers, while a 5% trickle drops PCR rate to 0.05x and triggers
///    in ~8.2 s. Discontinuities, splices, and 33-bit wraps reset cleanly.
/// 3. Fallback (when no PCR has been seen): compares bytes/s against the
///    stream's own running baseline, adopting a lasting reduced rate after one
///    proactive reconnect window so PCR-less streams do not loop every 30 s.
pub(crate) struct TsRateMonitor {
    started: tokio::time::Instant,
    last_byte_at: tokio::time::Instant,
    warmup_bytes: u64,
    baseline_bps: Option<f64>,
    adopt_on_reconnect: bool,
    last_ewma: tokio::time::Instant,
    buckets: VecDeque<(tokio::time::Instant, usize)>,
    window_bytes: usize,
    below_since: Option<tokio::time::Instant>,
    healthy_since: Option<tokio::time::Instant>,
    // Adaptive burst-cadence state: longest healthy gap (decayed over 3 min)
    // and PCR media-time credit so bursty TS restreams of HLS segments are not
    // misclassified as silence or trickle.
    healthy_gap: Duration,
    healthy_gap_at: tokio::time::Instant,
    pcr_credit_secs: f64,
    last_pcr_at: Option<tokio::time::Instant>,
    // PCR media-time state (used whenever any PCR packet has been observed).
    pcr_pending: Vec<u8>,
    pcr_pid: Option<u16>,
    last_pcr: Option<u64>,
    pcr_window_start: Option<tokio::time::Instant>,
    pcr_samples: VecDeque<(tokio::time::Instant, f64)>,
    pcr_window_secs: f64,
}

impl TsRateMonitor {
    #[cfg(test)]
    pub(crate) fn new(now: tokio::time::Instant) -> Self {
        Self::with_baseline(now, None, false)
    }

    fn with_baseline(
        now: tokio::time::Instant,
        baseline_bps: Option<f64>,
        adopt_on_reconnect: bool,
    ) -> Self {
        Self {
            started: now,
            last_byte_at: now,
            warmup_bytes: 0,
            baseline_bps,
            adopt_on_reconnect,
            last_ewma: now,
            buckets: VecDeque::new(),
            window_bytes: 0,
            below_since: None,
            healthy_since: None,
            healthy_gap: Duration::ZERO,
            healthy_gap_at: now,
            pcr_credit_secs: 0.0,
            last_pcr_at: None,
            pcr_pending: Vec::new(),
            pcr_pid: None,
            last_pcr: None,
            pcr_window_start: None,
            pcr_samples: VecDeque::new(),
            pcr_window_secs: 0.0,
        }
    }

    fn decayed_gap(&self, now: tokio::time::Instant) -> Duration {
        if self.healthy_gap.is_zero() {
            return Duration::ZERO;
        }
        let age = now.saturating_duration_since(self.healthy_gap_at);
        if age >= TS_CADENCE_DECAY {
            return Duration::ZERO;
        }
        let keep = 1.0 - (age.as_secs_f64() / TS_CADENCE_DECAY.as_secs_f64());
        Duration::from_secs_f64((self.healthy_gap.as_secs_f64() * keep).max(0.0))
    }

    fn effective_cadence(&self, now: tokio::time::Instant) -> Duration {
        TS_NO_BYTES_TIMEOUT
            .max(self.decayed_gap(now).saturating_mul(2))
            .min(TS_MAX_CADENCE_CAP)
    }

    fn remaining_pcr_credit(&self, now: tokio::time::Instant) -> Duration {
        let Some(at) = self.last_pcr_at else {
            return Duration::ZERO;
        };
        let elapsed = now.saturating_duration_since(at).as_secs_f64();
        Duration::from_secs_f64((self.pcr_credit_secs - elapsed).max(0.0))
    }

    pub(crate) fn allowed_gap(&self, now: tokio::time::Instant) -> Duration {
        // Anchored to `last_media_at`: `pcr_credit_secs` is the surplus media
        // time recorded at `last_pcr_at` and does not shrink across idle ticks,
        // so `last_media_at + allowed_gap` stays constant during a credited burst gap.
        self.effective_cadence(now)
            .max(Duration::from_secs_f64(self.pcr_credit_secs))
            .min(TS_MAX_CADENCE_CAP)
    }

    fn baseline_bps(&self) -> Option<f64> {
        self.baseline_bps
    }

    #[cfg(test)]
    fn record(&mut self, bytes: usize, now: tokio::time::Instant) {
        self.record_byte_count(bytes, now);
    }

    pub(crate) fn record_chunk(&mut self, chunk: &[u8], now: tokio::time::Instant) {
        if chunk.is_empty() {
            return;
        }
        self.record_byte_count(chunk.len(), now);
        self.scan_pcr(chunk, now);
    }

    fn record_byte_count(&mut self, bytes: usize, now: tokio::time::Instant) {
        if bytes == 0 {
            return;
        }
        let gap = now.saturating_duration_since(self.last_byte_at);
        if gap >= Duration::from_secs(2) && gap <= TS_MAX_CADENCE_CAP && self.below_since.is_none()
        {
            self.healthy_gap = self.decayed_gap(now).max(gap);
            self.healthy_gap_at = now;
        }
        self.last_byte_at = now;
        if self.baseline_bps.is_none()
            && now.saturating_duration_since(self.started) >= TS_BURST_IGNORE
        {
            self.warmup_bytes = self.warmup_bytes.saturating_add(bytes as u64);
        }
        if let Some((last_at, last_bytes)) = self.buckets.back_mut()
            && now.saturating_duration_since(*last_at) < TS_BUCKET_STEP
        {
            *last_bytes = last_bytes.saturating_add(bytes);
        } else {
            self.buckets.push_back((now, bytes));
        }
        self.window_bytes = self.window_bytes.saturating_add(bytes);
    }

    fn scan_pcr(&mut self, chunk: &[u8], now: tokio::time::Instant) {
        self.pcr_pending.extend_from_slice(chunk);
        let whole = self.pcr_pending.len() / 188 * 188;
        if whole == 0 {
            return;
        }
        for packet in self.pcr_pending[..whole].as_chunks::<188>().0 {
            let Some((pid, discontinuity, pcr_base)) = parse_ts_pcr(packet) else {
                continue;
            };
            let tracked = *self.pcr_pid.get_or_insert(pid);
            if pid != tracked {
                continue;
            }
            let Some(prev) = self.last_pcr.replace(pcr_base) else {
                self.pcr_window_start = Some(now);
                self.pcr_credit_secs = 0.0;
                self.last_pcr_at = Some(now);
                self.pcr_samples.clear();
                self.pcr_window_secs = 0.0;
                self.below_since = None;
                continue;
            };
            let delta = pcr_base.wrapping_sub(prev) & PCR_BASE_MASK;
            if discontinuity || delta == 0 || delta > PCR_MAX_STEP_TICKS {
                // Discontinuity, duplicate PCR, or large splice/jump: reset
                // the PCR window cleanly so it never causes a false reconnect.
                self.pcr_window_start = Some(now);
                self.pcr_credit_secs = 0.0;
                self.last_pcr_at = Some(now);
                self.pcr_samples.clear();
                self.pcr_window_secs = 0.0;
                self.below_since = None;
                continue;
            }
            let media_secs = delta as f64 / PCR_CLOCK_HZ;
            self.pcr_samples.push_back((now, media_secs));
            self.pcr_window_secs += media_secs;
            let wall_secs = self.last_pcr_at.map_or(0.0, |prev_at| {
                now.saturating_duration_since(prev_at).as_secs_f64()
            });
            self.pcr_credit_secs = (self.pcr_credit_secs + media_secs - wall_secs)
                .clamp(0.0, TS_MAX_CADENCE_CAP.as_secs_f64());
            self.last_pcr_at = Some(now);
        }
        self.pcr_pending.drain(..whole);
    }

    pub(crate) fn check(&mut self, now: tokio::time::Instant) -> Result<bool, Failure> {
        let cadence = self.effective_cadence(now);
        while let Some(&(at, bytes)) = self.buckets.front() {
            if now.saturating_duration_since(at) > TS_RATE_WINDOW {
                self.buckets.pop_front();
                self.window_bytes = self.window_bytes.saturating_sub(bytes);
            } else {
                break;
            }
        }
        while let Some(&(at, secs)) = self.pcr_samples.front() {
            if now.saturating_duration_since(at) > cadence {
                self.pcr_samples.pop_front();
                self.pcr_window_secs = (self.pcr_window_secs - secs).max(0.0);
            } else {
                break;
            }
        }
        let silence_deadline = self.last_byte_at + cadence;
        let credit_deadline = self.last_pcr_at.map_or(self.last_byte_at, |at| {
            at + Duration::from_secs_f64(self.pcr_credit_secs) + TS_NO_BYTES_TIMEOUT
        });
        if now >= silence_deadline.max(credit_deadline) {
            log::info!(
                "iptv stream: progressive TS sent no bytes for {:.1} s; reopening",
                now.saturating_duration_since(self.last_byte_at)
                    .as_secs_f64(),
            );
            return Err(Failure::Network);
        }
        // Preferred path: media-time PCR advance against wall time.
        if let Some(pcr_start) = self.pcr_window_start {
            if !self.remaining_pcr_credit(now).is_zero() {
                self.below_since = None;
                let since = *self.healthy_since.get_or_insert(now);
                return Ok(now.saturating_duration_since(since) >= cadence);
            }
            let pcr_elapsed = now.saturating_duration_since(pcr_start);
            if pcr_elapsed < TS_BASELINE_WARMUP {
                return Ok(false);
            }
            let window_secs = pcr_elapsed.min(cadence).as_secs_f64().max(0.001);
            let ratio = self.pcr_window_secs / window_secs;
            if ratio < MIN_RATE_RATIO {
                self.healthy_since = None;
                let since = *self.below_since.get_or_insert(now);
                if now.saturating_duration_since(since) >= TS_RATE_SUSTAINED {
                    log::info!(
                        "iptv stream: progressive TS PCR advanced {:.2}x real time; reopening",
                        ratio,
                    );
                    return Err(Failure::Network);
                }
                return Ok(false);
            } else {
                self.below_since = None;
                let since = *self.healthy_since.get_or_insert(now);
                return Ok(now.saturating_duration_since(since) >= cadence);
            }
        }
        // Fallback path when no PCR has been observed: byte rate against baseline.
        let since_start = now.saturating_duration_since(self.started);
        let Some(baseline) = self.baseline_bps else {
            let warmup_elapsed = since_start.saturating_sub(TS_BURST_IGNORE);
            if warmup_elapsed >= TS_BASELINE_WARMUP && self.warmup_bytes > 0 {
                self.baseline_bps = Some(self.warmup_bytes as f64 / warmup_elapsed.as_secs_f64());
                self.last_ewma = now;
                self.healthy_since = Some(now);
            }
            return Ok(false);
        };
        let window_secs = since_start.min(TS_RATE_WINDOW).as_secs_f64().max(0.001);
        let rate = self.window_bytes as f64 / window_secs;
        if rate < baseline * MIN_RATE_RATIO {
            // After a proactive reconnect on a PCR-less stream, if the fresh
            // connection runs steadily at a reduced non-zero rate for a full
            // window, adopt that rate as the new baseline instead of looping
            // every 30 s on a legitimate bitrate drop.
            if self.adopt_on_reconnect {
                if since_start >= TS_RATE_WINDOW && rate > 0.0 {
                    self.baseline_bps = Some(rate);
                    self.adopt_on_reconnect = false;
                    self.below_since = None;
                    self.healthy_since = Some(now);
                    return Ok(true);
                }
                return Ok(false);
            }
            self.healthy_since = None;
            let since = *self.below_since.get_or_insert(now);
            if now.saturating_duration_since(since) >= TS_RATE_SUSTAINED {
                log::info!(
                    "iptv stream: progressive TS rate dropped ({:.1} KiB/s vs {:.1} KiB/s baseline); reopening",
                    rate / 1024.0,
                    baseline / 1024.0,
                );
                return Err(Failure::Network);
            }
            Ok(false)
        } else {
            if since_start >= TS_RATE_WINDOW {
                self.adopt_on_reconnect = false;
            }
            self.below_since = None;
            if now.saturating_duration_since(self.last_ewma) >= Duration::from_secs(1) {
                self.baseline_bps = Some(baseline * 0.9 + rate * 0.1);
                self.last_ewma = now;
            }
            let since = *self.healthy_since.get_or_insert(now);
            Ok(now.saturating_duration_since(since) >= TS_RATE_WINDOW)
        }
    }
}

/// Tracks media-HLS per-segment download progress against each segment's
/// `#EXTINF` duration. Idle waits in `reload()` (routine 15-24 s gaps between
/// segments) are untouched; only an active segment download that takes more
/// than twice its duration while still under half done is aborted and refetched.
struct HlsRateMonitor {
    bytes_per_media_sec: Option<f64>,
}

impl HlsRateMonitor {
    #[cfg(test)]
    fn new() -> Self {
        Self::with_baseline(None)
    }

    fn with_baseline(bytes_per_media_sec: Option<f64>) -> Self {
        Self {
            bytes_per_media_sec,
        }
    }

    fn bytes_per_media_sec(&self) -> Option<f64> {
        self.bytes_per_media_sec
    }

    fn is_armed(&self) -> bool {
        self.bytes_per_media_sec.is_some()
    }

    fn segment_stall_limit(&self, seg_dur: Duration) -> Duration {
        seg_dur.saturating_mul(2).max(HLS_MIN_SEG_STALL)
    }

    fn check_in_progress(
        &self,
        seg_elapsed: Duration,
        seg_bytes: usize,
        seg_dur: Duration,
    ) -> Result<(), Failure> {
        let Some(bps) = self.bytes_per_media_sec else {
            // Only enforce after the first segment has validated.
            return Ok(());
        };
        let seg_dur_secs = seg_dur.as_secs_f64();
        let limit = self.segment_stall_limit(seg_dur);
        if seg_elapsed < limit {
            return Ok(());
        }
        let expected_bytes = bps * seg_dur_secs;
        let under_half_done = expected_bytes > 0.0 && (seg_bytes as f64) < expected_bytes * 0.5;
        let hard_cap = limit.saturating_mul(2);
        if under_half_done || seg_bytes == 0 || seg_elapsed >= hard_cap {
            log::info!(
                "iptv stream: HLS segment took {:.1} s for {:.1} s media ({} KiB); reopening",
                seg_elapsed.as_secs_f64(),
                seg_dur_secs,
                seg_bytes / 1024,
            );
            return Err(Failure::Network);
        }
        Ok(())
    }

    /// Updates baseline bytes-per-media-second; returns `true` if this segment
    /// downloaded at a healthy rate (`>= MIN_RATE_RATIO`).
    fn complete_segment(
        &mut self,
        seg_elapsed: Duration,
        seg_bytes: usize,
        seg_dur: Duration,
    ) -> bool {
        let seg_dur_secs = seg_dur.as_secs_f64();
        if seg_dur_secs <= 0.0 || seg_bytes == 0 {
            return false;
        }
        let sample_bps = seg_bytes as f64 / seg_dur_secs;
        let elapsed_secs = seg_elapsed.as_secs_f64();
        let healthy = elapsed_secs <= 0.0 || (seg_dur_secs / elapsed_secs) >= MIN_RATE_RATIO;
        match self.bytes_per_media_sec {
            None => self.bytes_per_media_sec = Some(sample_bps),
            Some(old) if healthy => {
                self.bytes_per_media_sec = Some(old * 0.9 + sample_bps * 0.1);
            }
            Some(_) => {}
        }
        healthy
    }
}

pub(crate) async fn receive(
    client: &reqwest::Client,
    relay: &PlaybackRelay,
    writer: &mut impl Sink,
    state: &mut CaptureState,
) -> Result<(), Failure> {
    let mut response = get(client, relay, relay.url()).await?;
    let mut head = Vec::new();
    tokio::time::timeout(FIRST_HEAD_TIMEOUT, async {
        while head.len() < 188 {
            let Some(chunk) = response.chunk().await.map_err(|_| Failure::Network)? else {
                break;
            };
            head.extend_from_slice(&chunk);
            if head.len() > 2 * 1024 * 1024 {
                return Err(Failure::Unsupported);
            }
        }
        Ok(())
    })
    .await
    .map_err(|_| Failure::Network)??;
    if head.starts_with(b"#EXTM3U") {
        while let Some(chunk) = response.chunk().await.map_err(|_| Failure::Network)? {
            if head.len() + chunk.len() > 2 * 1024 * 1024 {
                return Err(Failure::Unsupported);
            }
            head.extend_from_slice(&chunk);
        }
        hls(client, relay, head, writer, state).await?;
    } else {
        let last_proactive = state.last_proactive_reconnect;
        let ts_baseline_bps = state.ts_baseline_bps;
        let ts_adopt_after_reconnect = state.ts_adopt_after_reconnect;
        *state = CaptureState {
            last_proactive_reconnect: last_proactive,
            ts_baseline_bps,
            ts_adopt_after_reconnect,
            ..CaptureState::default()
        };
        if head.first() != Some(&0x47) || head.len() < 188 {
            return Err(Failure::Unsupported);
        }
        let mut monitor = writer.checks_live_rate().then(|| {
            TsRateMonitor::with_baseline(
                tokio::time::Instant::now(),
                ts_baseline_bps,
                ts_adopt_after_reconnect,
            )
        });
        if let Some(m) = monitor.as_mut() {
            let now = tokio::time::Instant::now();
            m.record_chunk(&head, now);
            writer.set_allowed_gap(m.allowed_gap(now));
        }
        writer.write(&head).await?;
        writer.segment_complete();
        loop {
            let next = if monitor.is_some() {
                match tokio::time::timeout(RATE_CHECK_TICK, response.chunk()).await {
                    Ok(res) => res.map_err(|_| Failure::Network)?,
                    Err(_) => {
                        let now = tokio::time::Instant::now();
                        if let Some(m) = monitor.as_mut() {
                            let check = m.check(now);
                            writer.set_allowed_gap(m.allowed_gap(now));
                            state.ts_baseline_bps = m.baseline_bps();
                            if check.is_err() && state.may_proactively_reconnect(now) {
                                state.ts_adopt_after_reconnect = true;
                                state.record_proactive_reconnect(now);
                                return Err(Failure::Network);
                            }
                        }
                        continue;
                    }
                }
            } else {
                response.chunk().await.map_err(|_| Failure::Network)?
            };
            let Some(chunk) = next else {
                break;
            };
            if let Some(m) = monitor.as_mut() {
                let now = tokio::time::Instant::now();
                m.record_chunk(&chunk, now);
                let check = m.check(now);
                writer.set_allowed_gap(m.allowed_gap(now));
                state.ts_baseline_bps = m.baseline_bps();
                match check {
                    Ok(true) => {
                        state.ts_adopt_after_reconnect = false;
                        state.clear_proactive_reconnect();
                    }
                    Ok(false) => {}
                    Err(failure) if state.may_proactively_reconnect(now) => {
                        state.ts_adopt_after_reconnect = true;
                        state.record_proactive_reconnect(now);
                        return Err(failure);
                    }
                    Err(_) => {}
                }
            }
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
        .read_timeout(RELAY_READ_TIMEOUT)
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
    #[cfg(test)]
    let response = match crate::test_transport::get(
        &reqwest::Url::parse(url).map_err(|_| Failure::Unsupported)?,
        RELAY_READ_TIMEOUT,
    )
    .await
    {
        Some(response) => response.map_err(|_| Failure::Network)?,
        None => request(client, url).await?,
    };
    #[cfg(not(test))]
    let response = request(client, url).await?;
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
async fn request(client: &reqwest::Client, url: &str) -> Result<reqwest::Response, Failure> {
    client.get(url).send().await.map_err(|error| {
        let why = if error.is_timeout() {
            "timed out"
        } else if error.is_connect() {
            "could not connect"
        } else {
            "failed"
        };
        log::info!("iptv stream: a provider request {why}");
        Failure::Network
    })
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
    segments: Vec<(u64, String, Option<Duration>)>,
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
    let mut next_duration: Option<Duration> = None;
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
        } else if let Some(value) = line.strip_prefix("#EXTINF:") {
            let secs = value
                .split(',')
                .next()
                .and_then(|s| s.trim().parse::<f64>().ok())
                .filter(|s| s.is_finite() && *s > 0.0 && *s <= MAX_EXTINF_SECS);
            next_duration = secs.and_then(|s| Duration::try_from_secs_f64(s).ok());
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
                p.segments
                    .push((sequence, line.into(), next_duration.take()));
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
enum SegmentError {
    Failure(Failure),
    RateStalled,
}

async fn stream_segment(
    mut response: reqwest::Response,
    writer: &mut impl Sink,
    seg_start: tokio::time::Instant,
    seg_dur: Duration,
    monitor: Option<&HlsRateMonitor>,
    cooldown_until: Option<tokio::time::Instant>,
) -> Result<usize, SegmentError> {
    let queue = std::sync::Mutex::new((std::collections::VecDeque::new(), false));
    let arrived = tokio::sync::Notify::new();
    let lock = || {
        queue
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    };
    let may_abort = || cooldown_until.is_none_or(|until| tokio::time::Instant::now() >= until);
    let receive = async {
        let mut size = 0usize;
        loop {
            let next = if monitor.is_some() {
                match tokio::time::timeout(RATE_CHECK_TICK, response.chunk()).await {
                    Ok(res) => res.map_err(|_| SegmentError::Failure(Failure::Network))?,
                    Err(_) => {
                        if let Some(m) = monitor
                            && may_abort()
                        {
                            m.check_in_progress(seg_start.elapsed(), size, seg_dur)
                                .map_err(|_| SegmentError::RateStalled)?;
                        }
                        continue;
                    }
                }
            } else {
                response
                    .chunk()
                    .await
                    .map_err(|_| SegmentError::Failure(Failure::Network))?
            };
            let Some(chunk) = next else {
                break;
            };
            if chunk.len() > SEGMENT_LIMIT - size {
                return Err(SegmentError::Failure(Failure::Limit));
            }
            size += chunk.len();
            if let Some(m) = monitor
                && may_abort()
            {
                m.check_in_progress(seg_start.elapsed(), size, seg_dur)
                    .map_err(|_| SegmentError::RateStalled)?;
            }
            lock().0.push_back(chunk);
            arrived.notify_one();
        }
        if size < 188 || !size.is_multiple_of(188) {
            return Err(SegmentError::Failure(Failure::Unsupported));
        }
        lock().1 = true;
        arrived.notify_one();
        Ok(size)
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
                Some(chunk) => writer.write(&chunk).await.map_err(SegmentError::Failure)?,
                None => arrived.notified().await,
            }
        }
    };
    tokio::try_join!(receive, deliver).map(|(size, ())| size)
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
    let mut monitor = writer
        .checks_live_rate()
        .then(|| HlsRateMonitor::with_baseline(state.hls_bytes_per_media_sec));
    loop {
        let p = playlist(&bytes)?;
        writer.set_allowed_gap(p.stall_allowance());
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
        for (sequence, segment, duration) in &p.segments {
            let sequence = *sequence;
            if sequence < state.next_hls_sequence.unwrap() {
                continue;
            }
            if sequence != state.next_hls_sequence.unwrap() {
                state.next_hls_sequence = None;
                return Err(Failure::Gap);
            }
            writer.hls_segment_requested();
            let seg_dur = duration.unwrap_or(p.target_duration);
            let seg_start = tokio::time::Instant::now();
            let armed_monitor = monitor.as_ref().filter(|m| m.is_armed());
            let cooldown_until = state
                .last_proactive_reconnect
                .map(|at| at + PROACTIVE_RECONNECT_FLOOR);
            let mut response = if let Some(m) = armed_monitor
                && state.may_proactively_reconnect(seg_start)
            {
                let limit = m.segment_stall_limit(seg_dur);
                match tokio::time::timeout(limit, get(client, relay, segment)).await {
                    Ok(res) => res?,
                    Err(_) => {
                        log::info!(
                            "iptv stream: HLS segment sent no bytes for {:.1} s; reopening",
                            limit.as_secs_f64(),
                        );
                        state.record_proactive_reconnect(tokio::time::Instant::now());
                        return Err(Failure::Network);
                    }
                }
            } else {
                get(client, relay, segment).await?
            };
            let seg_bytes = if writer.buffers_segments() {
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
                data.len()
            } else {
                match stream_segment(
                    response,
                    writer,
                    seg_start,
                    seg_dur,
                    armed_monitor,
                    cooldown_until,
                )
                .await
                {
                    Ok(size) => size,
                    Err(SegmentError::RateStalled) => {
                        state.record_proactive_reconnect(tokio::time::Instant::now());
                        return Err(Failure::Network);
                    }
                    Err(SegmentError::Failure(failure)) => return Err(failure),
                }
            };
            writer.segment_complete();
            if let Some(m) = monitor.as_mut() {
                if m.complete_segment(seg_start.elapsed(), seg_bytes, seg_dur) {
                    state.clear_proactive_reconnect();
                }
                state.hls_bytes_per_media_sec = m.bytes_per_media_sec();
            }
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

    #[tokio::test(start_paused = true)]
    async fn proactive_reconnect_floor_limits_repeats_and_resets_on_healthy_media() {
        let mut state = CaptureState::default();
        let t0 = tokio::time::Instant::now();
        assert!(state.may_proactively_reconnect(t0));
        state.record_proactive_reconnect(t0);
        assert!(state.take_rate_aborted());
        assert!(!state.may_proactively_reconnect(t0 + Duration::from_secs(29)));
        assert!(state.may_proactively_reconnect(t0 + PROACTIVE_RECONNECT_FLOOR));
        // Healthy media resets the floor immediately.
        state.record_proactive_reconnect(t0 + Duration::from_secs(35));
        assert!(!state.may_proactively_reconnect(t0 + Duration::from_secs(40)));
        state.clear_proactive_reconnect();
        assert!(state.may_proactively_reconnect(t0 + Duration::from_secs(40)));
    }

    #[test]
    fn hls_per_segment_monitor_judges_against_extinf_duration() {
        let mut m = HlsRateMonitor::new();
        let seg_dur = Duration::from_secs(6);
        // Before first segment validates, never aborts.
        assert_eq!(
            m.check_in_progress(Duration::from_secs(20), 0, seg_dur),
            Ok(())
        );
        // First 6 s segment completes at 382 KiB/s (~2292 KiB in 0.5 s).
        assert!(m.complete_segment(Duration::from_millis(500), 2_347_008, seg_dur));
        // Under 2x EXTINF (12 s): allowed even with few bytes.
        assert_eq!(
            m.check_in_progress(Duration::from_secs(11), 200_000, seg_dur),
            Ok(())
        );
        // At 2x EXTINF (12 s) and < 50% done (~10%): fails.
        assert_eq!(
            m.check_in_progress(Duration::from_secs(12), 230_000, seg_dur),
            Err(Failure::Network)
        );
        // At 2x EXTINF (12 s) and >= 50% done (75%): allowed to finish.
        assert_eq!(
            m.check_in_progress(Duration::from_secs(12), 1_760_000, seg_dur),
            Ok(())
        );
        // Hard cap at 4x EXTINF (24 s) catches a segment stalled past 50%.
        assert_eq!(
            m.check_in_progress(Duration::from_secs(24), 1_760_000, seg_dur),
            Err(Failure::Network)
        );
        // A 1.5x EXTINF segment (9 s for 6 s media) finishes without abort.
        assert_eq!(
            m.check_in_progress(Duration::from_secs(9), 1_000_000, seg_dur),
            Ok(())
        );
    }

    #[tokio::test(start_paused = true)]
    async fn ts_monitor_tolerates_jitter_and_vbr_dips_without_false_reconnects() {
        let mut m = TsRateMonitor::new(tokio::time::Instant::now());
        // 5 s warmup (1 s burst-ignore + 3 s warmup + 1 s margin) at ~382 KiB/s.
        for _ in 0..50 {
            let now = tokio::time::Instant::now();
            m.record(39_104, now);
            assert!(m.check(now).is_ok());
            tokio::time::advance(Duration::from_millis(100)).await;
        }
        // Periodic 3.5 s micro-pauses followed by catch-up bursts: must not trigger.
        for _ in 0..3 {
            for _ in 0..35 {
                tokio::time::advance(Duration::from_millis(100)).await;
                assert!(
                    m.check(tokio::time::Instant::now()).is_ok(),
                    "3.5 s micro-pause must not trigger reconnect"
                );
            }
            // Catch-up burst (3.5 s worth of media arrives in 0.5 s).
            for _ in 0..5 {
                let now = tokio::time::Instant::now();
                m.record(273_728, now);
                assert!(m.check(now).is_ok());
                tokio::time::advance(Duration::from_millis(100)).await;
            }
        }
        // Transient 4 s VBR dip to 40% rate followed by full rate: must not trigger.
        for _ in 0..40 {
            let now = tokio::time::Instant::now();
            m.record(15_642, now);
            assert!(
                m.check(now).is_ok(),
                "transient 4 s 40% VBR dip must not trigger reconnect"
            );
            tokio::time::advance(Duration::from_millis(100)).await;
        }
        for _ in 0..20 {
            let now = tokio::time::Instant::now();
            m.record(39_104, now);
            assert!(m.check(now).is_ok());
            tokio::time::advance(Duration::from_millis(100)).await;
        }
    }

    #[tokio::test(start_paused = true)]
    async fn ts_monitor_catches_eight_second_silence_and_five_percent_trickle() {
        // 1. Silent socket: 0 bytes for 8 s triggers at 8 s.
        let mut silent = TsRateMonitor::new(tokio::time::Instant::now());
        silent.record(39_104, tokio::time::Instant::now());
        tokio::time::advance(Duration::from_secs(7)).await;
        assert!(silent.check(tokio::time::Instant::now()).is_ok());
        tokio::time::advance(Duration::from_secs(1)).await;
        assert_eq!(
            silent.check(tokio::time::Instant::now()),
            Err(Failure::Network)
        );

        // 2. 5% trickle after warmup triggers within 8-10 s.
        let mut trickle = TsRateMonitor::new(tokio::time::Instant::now());
        for _ in 0..50 {
            let now = tokio::time::Instant::now();
            trickle.record(39_104, now);
            assert!(trickle.check(now).is_ok());
            tokio::time::advance(Duration::from_millis(100)).await;
        }
        let started = tokio::time::Instant::now();
        let mut failed_at = None;
        for _ in 0..120 {
            tokio::time::advance(Duration::from_millis(100)).await;
            let now = tokio::time::Instant::now();
            trickle.record(1_955, now); // 5% of 39_104
            if trickle.check(now).is_err() {
                failed_at = Some(now.saturating_duration_since(started));
                break;
            }
        }
        let elapsed = failed_at.expect("5% trickle must trigger");
        assert!(
            elapsed >= Duration::from_secs(8) && elapsed <= Duration::from_secs(10),
            "expected 5% trickle to trigger in 8-10 s, took {elapsed:?}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn ts_monitor_adapts_to_gradual_bitrate_shift_and_still_catches_trickle() {
        let mut m = TsRateMonitor::new(tokio::time::Instant::now());
        // Warm up at 500 KiB/s (51_200 B / 100 ms) for 5 s.
        for _ in 0..50 {
            let now = tokio::time::Instant::now();
            m.record(51_200, now);
            assert!(m.check(now).is_ok());
            tokio::time::advance(Duration::from_millis(100)).await;
        }
        // Shift to steady 280 KiB/s (56% of original) for 15 s: EWMA adapts, no false trigger.
        for _ in 0..150 {
            let now = tokio::time::Instant::now();
            m.record(28_672, now);
            assert!(
                m.check(now).is_ok(),
                "steady 56% studio bitrate must not trigger reconnect"
            );
            tokio::time::advance(Duration::from_millis(100)).await;
        }
        // Drop to 5% of the adapted bitrate (1_433 B / 100 ms): must trigger within 8-10 s.
        let started = tokio::time::Instant::now();
        let mut failed_at = None;
        for _ in 0..120 {
            tokio::time::advance(Duration::from_millis(100)).await;
            let now = tokio::time::Instant::now();
            m.record(1_433, now);
            if m.check(now).is_err() {
                failed_at = Some(now.saturating_duration_since(started));
                break;
            }
        }
        let elapsed = failed_at.expect("5% trickle after bitrate shift must trigger");
        assert!(
            elapsed >= Duration::from_secs(7) && elapsed <= Duration::from_secs(10),
            "expected trickle trigger in 7-10 s, took {elapsed:?}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn ts_monitor_ignores_initial_gop_burst_without_false_reconnect() {
        let mut m = TsRateMonitor::new(tokio::time::Instant::now());
        // Simulate a 4 s GOP pre-buffer dump in the first 100 ms (4 * 391 KiB),
        // followed by steady 1x real-time streaming (39_104 B / 100 ms) for 20 s.
        m.record(4 * 391_040, tokio::time::Instant::now());
        for _ in 0..200 {
            tokio::time::advance(Duration::from_millis(100)).await;
            let now = tokio::time::Instant::now();
            m.record(39_104, now);
            assert!(
                m.check(now).is_ok(),
                "steady 1x stream after initial GOP burst must not trigger reconnect"
            );
        }
    }

    #[test]
    fn out_of_range_extinf_does_not_panic() {
        let p =
            playlist(b"#EXTM3U\n#EXT-X-TARGETDURATION:6\n#EXTINF:100000000000000000000,\na.ts\n")
                .unwrap();
        assert_eq!(p.segments.len(), 1);
        assert_eq!(p.segments[0].2, None);
        let m = HlsRateMonitor::new();
        assert_eq!(m.segment_stall_limit(Duration::MAX), Duration::MAX);
    }

    fn pcr_packet(pid: u16, pcr_base: u64, discontinuity: bool) -> [u8; 188] {
        let mut pkt = [0xff; 188];
        pkt[0] = 0x47;
        pkt[1] = ((pid >> 8) as u8) & 0x1f;
        pkt[2] = (pid & 0xff) as u8;
        pkt[3] = 0x20; // adaptation field only
        pkt[4] = 7; // adaptation field length
        pkt[5] = 0x10 | if discontinuity { 0x80 } else { 0x00 };
        let base = pcr_base & PCR_BASE_MASK;
        pkt[6] = ((base >> 25) & 0xff) as u8;
        pkt[7] = ((base >> 17) & 0xff) as u8;
        pkt[8] = ((base >> 9) & 0xff) as u8;
        pkt[9] = ((base >> 1) & 0xff) as u8;
        pkt[10] = (((base & 1) as u8) << 7) | 0x7e;
        pkt[11] = 0;
        pkt
    }

    #[tokio::test(start_paused = true)]
    async fn ts_pcr_bitrate_drop_to_thirty_percent_never_reconnects() {
        let mut m = TsRateMonitor::new(tokio::time::Instant::now());
        let mut pcr: u64 = 90_000;
        let mut filler = [0u8; 188];
        filler[0] = 0x47;
        for _ in 0..50 {
            let now = tokio::time::Instant::now();
            m.record_chunk(&pcr_packet(0x100, pcr, false), now);
            for _ in 0..19 {
                m.record_chunk(&filler, now);
            }
            assert!(m.check(now).is_ok());
            pcr += 9_000; // 100 ms at 90 kHz
            tokio::time::advance(Duration::from_millis(100)).await;
        }
        // Drop byte rate to 30% for 60 s while PCR still advances at 1.0x real time.
        for _ in 0..600 {
            let now = tokio::time::Instant::now();
            m.record_chunk(&pcr_packet(0x100, pcr, false), now);
            for _ in 0..5 {
                m.record_chunk(&filler, now);
            }
            assert!(
                m.check(now).is_ok(),
                "30% bitrate drop with real-time PCR must never reconnect"
            );
            pcr += 9_000;
            tokio::time::advance(Duration::from_millis(100)).await;
        }
    }

    #[tokio::test(start_paused = true)]
    async fn ts_pcr_five_percent_trickle_triggers_within_bound() {
        let mut m = TsRateMonitor::new(tokio::time::Instant::now());
        let mut pcr: u64 = 90_000;
        for _ in 0..50 {
            let now = tokio::time::Instant::now();
            m.record_chunk(&pcr_packet(0x100, pcr, false), now);
            assert!(m.check(now).is_ok());
            pcr += 9_000;
            tokio::time::advance(Duration::from_millis(100)).await;
        }
        let started = tokio::time::Instant::now();
        let mut failed_at = None;
        for _ in 0..120 {
            tokio::time::advance(Duration::from_millis(100)).await;
            let now = tokio::time::Instant::now();
            pcr += 450; // 5% of 9_000 ticks per 100 ms
            m.record_chunk(&pcr_packet(0x100, pcr, false), now);
            if m.check(now).is_err() {
                failed_at = Some(now.saturating_duration_since(started));
                break;
            }
        }
        let elapsed = failed_at.expect("5% PCR trickle must trigger");
        assert!(
            elapsed >= Duration::from_secs(8) && elapsed <= Duration::from_secs(10),
            "expected 5% PCR trickle to trigger in 8-10 s, took {elapsed:?}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn ts_pcr_discontinuity_and_wrap_cause_no_reconnect() {
        let mut m = TsRateMonitor::new(tokio::time::Instant::now());
        let mut pcr: u64 = PCR_BASE_MASK - 180_000;
        for step in 0..150 {
            let now = tokio::time::Instant::now();
            let disc = step == 75;
            if disc {
                pcr = 42_000_000;
            }
            m.record_chunk(&pcr_packet(0x100, pcr, disc), now);
            assert!(
                m.check(now).is_ok(),
                "PCR wrap/discontinuity at step {step} must not reconnect"
            );
            pcr = pcr.wrapping_add(9_000) & PCR_BASE_MASK;
            tokio::time::advance(Duration::from_millis(100)).await;
        }
    }

    #[tokio::test(start_paused = true)]
    async fn ts_fallback_adopts_lasting_reduced_bitrate_after_proactive_reconnect() {
        let mut m =
            TsRateMonitor::with_baseline(tokio::time::Instant::now(), Some(400_000.0), true);
        let mut adopted = false;
        for _ in 0..100 {
            let now = tokio::time::Instant::now();
            m.record(12_000, now);
            if m.check(now).expect("must not reconnect while adopting") {
                adopted = true;
            }
            tokio::time::advance(Duration::from_millis(100)).await;
        }
        assert!(
            adopted,
            "must adopt reduced steady bitrate after one window"
        );
        assert!(m.baseline_bps().unwrap() < 150_000.0);
    }

    #[tokio::test(start_paused = true)]
    async fn hls_never_first_byte_aborts_once_then_floor_holds() {
        let mut m = HlsRateMonitor::new();
        let seg_dur = Duration::from_secs(4);
        assert!(m.complete_segment(Duration::from_millis(500), 1_500_000, seg_dur));
        let mut state = CaptureState::default();
        let t0 = tokio::time::Instant::now();
        // First byte never arrives: armed monitor aborts once at 2x EXTINF (8 s).
        assert!(m.is_armed() && state.may_proactively_reconnect(t0));
        let limit = m.segment_stall_limit(seg_dur);
        assert_eq!(limit, Duration::from_secs(8));
        assert_eq!(
            m.check_in_progress(limit, 0, seg_dur),
            Err(Failure::Network)
        );
        tokio::time::advance(limit).await;
        let t1 = tokio::time::Instant::now();
        state.record_proactive_reconnect(t1);
        // On immediate retry, the 30 s floor holds so no second proactive abort fires.
        assert!(!state.may_proactively_reconnect(t1));
        assert!(!state.may_proactively_reconnect(t1 + Duration::from_secs(29)));
        // Once the 30 s floor expires, proactive abort is allowed again.
        assert!(state.may_proactively_reconnect(t1 + Duration::from_secs(30)));
        // Meanwhile, the playlist stall allowance still ends the input as before.
        let p = playlist(b"#EXTM3U\n#EXT-X-TARGETDURATION:4\n#EXTINF:4.0,\na.ts\n").unwrap();
        let stall_start = tokio::time::Instant::now();
        tokio::time::advance(p.stall_allowance() + Duration::from_secs(1)).await;
        let res = reload(&p, stall_start, p.wait, std::future::pending()).await;
        assert_eq!(res, Err(Failure::Network));
    }

    async fn run_burst_cadence(burst_secs: u64, total_secs: u64) -> (TsRateMonitor, u64) {
        let mut m = TsRateMonitor::new(tokio::time::Instant::now());
        let mut pcr: u64 = 90_000;
        let bursts = total_secs / burst_secs;
        let ticks_per_burst = burst_secs * 10; // 100 ms PCR steps inside each burst
        for burst_idx in 0..bursts {
            // Deliver `burst_secs` of media at full speed (in one instant).
            let now = tokio::time::Instant::now();
            for _ in 0..ticks_per_burst {
                m.record_chunk(&pcr_packet(0x100, pcr, false), now);
                pcr = pcr.wrapping_add(9_000) & PCR_BASE_MASK;
            }
            assert!(
                m.check(now).is_ok(),
                "{burst_secs}s burst #{burst_idx} must not reconnect on arrival"
            );
            // Idle for `burst_secs`, ticking rate checks every 500 ms.
            for _ in 0..(burst_secs * 2) {
                tokio::time::advance(Duration::from_millis(500)).await;
                let now = tokio::time::Instant::now();
                assert!(
                    m.check(now).is_ok(),
                    "{burst_secs}s burst cadence must not false-reconnect during idle gap"
                );
            }
        }
        (m, pcr)
    }

    #[tokio::test(start_paused = true)]
    async fn ts_pcr_twelve_second_bursts_for_five_minutes_zero_reconnects() {
        let _ = run_burst_cadence(12, 300).await;
    }

    #[tokio::test(start_paused = true)]
    async fn ts_pcr_twenty_second_bursts_for_five_minutes_zero_reconnects() {
        let _ = run_burst_cadence(20, 300).await;
    }

    #[tokio::test(start_paused = true)]
    async fn ts_pcr_twelve_second_burst_then_real_silence_reopens_within_bound() {
        let (mut m, _pcr) = run_burst_cadence(12, 60).await;
        // Stop sending bytes after the last 12 s burst; silence must trigger
        // within max(8 s, 2 * 12 s) = 24 s (we already idled 12 s in run_burst_cadence,
        // so at most 12 s more from here, i.e. 24 s since last byte).
        let extra_start = tokio::time::Instant::now();
        let mut triggered_at = None;
        for _ in 0..40 {
            tokio::time::advance(Duration::from_millis(500)).await;
            let now = tokio::time::Instant::now();
            if m.check(now).is_err() {
                triggered_at = Some(now.saturating_duration_since(extra_start));
                break;
            }
        }
        let extra = triggered_at.expect("real silence on 12 s burst cadence must trigger reopen");
        assert!(
            extra <= Duration::from_secs(13),
            "expected reopen within 24 s of last byte (<=13 s past missed burst), took {extra:?}"
        );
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
