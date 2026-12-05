//! Live [`RateMatchPort`] backed by the host display-mode request API,
//! data directory persistence, and NSH timers.

use std::path::PathBuf;
use std::time::Duration;

use iptv_player_mpv::DisplayModeProps;
use iptv_presentation::rate_match::Memory;
use nsh_core::prelude::*;
use nsh_core::time::Instant;

use crate::kit::i18n::tr;
use crate::stores::rate_match::RateMatchPort;

const FILE: &str = "display_modes";

pub(crate) struct LiveRateMatchPort {
    owner: Owner,
    data_dir: Box<dyn Fn() -> PathBuf>,
    epoch: Instant,
}

impl LiveRateMatchPort {
    pub(crate) fn new(data_dir: impl Fn() -> PathBuf + 'static, epoch: Instant) -> Self {
        Self {
            owner: Owner::current(),
            data_dir: Box::new(data_dir),
            epoch,
        }
    }
}

impl RateMatchPort for LiveRateMatchPort {
    fn now_ms(&self) -> u64 {
        nsh_core::time::now()
            .saturating_duration_since(self.epoch)
            .as_millis() as u64
    }

    fn schedule_timeout(&self, duration: Duration, on_fire: Box<dyn FnOnce()>) {
        self.owner.run(|| {
            drop(set_timeout(duration, on_fire));
        });
    }

    fn request_display_mode(&self, mode_id: Option<u32>, request_serial: u64) {
        crate::wiring::device::request_display_mode(DisplayModeProps {
            mode_id,
            request: request_serial,
        });
    }

    fn load_memory(&self) -> Option<Memory> {
        let path = (self.data_dir)().join(FILE);
        Memory::decode(&std::fs::read_to_string(path).ok()?)
    }

    fn save_memory(&self, memory: &Memory, lasting: bool) {
        let path = (self.data_dir)().join(FILE);
        let result = if memory.is_empty() {
            match std::fs::remove_file(&path) {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
                other => other,
            }
        } else if let Some(text) = memory.encode().filter(|_| lasting) {
            std::fs::write(&path, text)
        } else {
            Ok(())
        };
        if let Err(error) = result {
            log::warn!("iptv rate match: modes not stored ({:?})", error.kind());
        }
    }

    fn announce_prompt(&self) {
        announce_for_accessibility(tr("Keep this picture mode? Back reverts."));
    }
}
