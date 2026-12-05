//! Live [`PlayBarPort`] backed by NSH monotonic time and window-scoped timers.

use std::time::Duration;

use nsh_core::prelude::*;
use nsh_core::time::Instant;

use crate::stores::play_bar::PlayBarPort;

pub(crate) struct LivePlayBarPort {
    owner: Owner,
    epoch: Instant,
}

impl LivePlayBarPort {
    pub(crate) fn new(epoch: Instant) -> Self {
        Self {
            owner: Owner::current(),
            epoch,
        }
    }
}

impl PlayBarPort for LivePlayBarPort {
    fn now_ms(&self) -> u64 {
        nsh_core::time::now()
            .saturating_duration_since(self.epoch)
            .as_millis() as u64
    }

    fn schedule_timeout(&self, duration: Duration, on_fire: Box<dyn FnOnce()>) {
        self.owner.run(|| {
            let _task = set_timeout(duration, on_fire);
        });
    }
}
