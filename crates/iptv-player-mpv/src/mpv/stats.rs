//! Opt-in playback measurements collected on the mpv control thread.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::handle::Mpv;
use super::worker::Note;

const INTERVAL: Duration = Duration::from_secs(1);
const LOG_TARGET: &str = "iptv_player_mpv::playback_stats";

pub(super) struct PlaybackStats {
    from_env: bool,
    worker: u64,
    player: u64,
    active: Option<(i64, Instant)>,
}

impl PlaybackStats {
    pub(super) fn new(player: u64) -> Self {
        static NEXT_WORKER: AtomicU64 = AtomicU64::new(1);
        Self {
            from_env: std::env::var("IPTV_RS_PLAYBACK_STATS").as_deref() == Ok("1"),
            worker: NEXT_WORKER.fetch_add(1, Ordering::Relaxed),
            player,
            active: None,
        }
    }

    pub(super) fn enabled(&self, setting: bool) -> bool {
        (setting || self.from_env) && log::log_enabled!(target: LOG_TARGET, log::Level::Info)
    }

    pub(super) fn note(&mut self, note: &Note) {
        match *note {
            Note::Started(entry) => self.active = Some((entry, Instant::now() + INTERVAL)),
            Note::Ended { entry, .. } if self.active.is_some_and(|(id, _)| id == entry) => {
                self.active = None;
            }
            // The spare entry gets its own START_FILE before it plays.
            Note::Bridged(_) => self.active = None,
            _ => {}
        }
    }

    pub(super) fn timeout(&self) -> f64 {
        self.active.map_or(-1.0, |(_, next)| {
            next.saturating_duration_since(Instant::now()).as_secs_f64()
        })
    }

    pub(super) fn sample(&mut self, mpv: &Mpv) {
        if let Some(entry) = self.due(Instant::now()) {
            log::info!(target: LOG_TARGET, "{}", snapshot(mpv, self.worker, self.player, entry));
        }
    }

    fn due(&mut self, now: Instant) -> Option<i64> {
        let (entry, next) = self.active.as_mut()?;
        if now < *next {
            return None;
        }
        *next = now + INTERVAL;
        Some(*entry)
    }
}

fn snapshot(mpv: &Mpv, worker: u64, player: u64, entry: i64) -> Value {
    // Numeric properties and mpv's decoder identifier are sufficient. Stream
    // paths, titles, metadata and raw mpv log text can carry credentials.
    let hwdec = mpv.get(c"hwdec-current").filter(|value| {
        !value.is_empty()
            && value.len() <= 32
            && value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    });
    json!({
        "worker": worker,
        "player": player,
        "entry": entry,
        "width": mpv.get_i64(c"video-params/w"),
        "height": mpv.get_i64(c"video-params/h"),
        "container_fps": mpv.get_f64(c"container-fps"),
        "estimated_video_fps": mpv.get_f64(c"estimated-vf-fps"),
        "hwdec": hwdec,
        "vo_drops": mpv.get_i64(c"frame-drop-count"),
        "decoder_drops": mpv.get_i64(c"decoder-frame-drop-count"),
        "cache_seconds": mpv.get_f64(c"demuxer-cache-duration"),
        "input_bytes_per_second": mpv.get_i64(c"cache-speed"),
        "buffering": mpv.get_flag(c"paused-for-cache"),
        "paused": mpv.get_flag(c"pause"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sampler_follows_the_active_playlist_entry() {
        let mut stats = PlaybackStats {
            from_env: false,
            worker: 1,
            player: 1,
            active: None,
        };
        let start = Instant::now();
        assert_eq!(stats.timeout(), -1.0);
        stats.note(&Note::Started(10));
        let tick = stats.active.unwrap().1;
        assert_eq!(stats.due(start), None);
        assert_eq!(stats.due(tick), Some(10));
        assert_eq!(stats.due(tick), None);

        stats.note(&Note::Bridged(11));
        assert_eq!(stats.timeout(), -1.0);
        stats.note(&Note::Started(11));
        let second_tick = stats.active.unwrap().1;
        let ended = |entry| Note::Ended {
            entry,
            reason: 0,
            error: 0,
        };
        stats.note(&ended(10));
        assert_eq!(stats.due(second_tick), Some(11));
        stats.note(&ended(11));
        assert_eq!(stats.due(second_tick), None);
    }
}
