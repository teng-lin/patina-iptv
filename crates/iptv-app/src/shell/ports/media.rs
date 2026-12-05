//! Live [`MediaPort`] backed by NSH monotonic time and timers.

use std::time::Duration;

use nsh_core::prelude::*;
use nsh_core::time::Instant;

use crate::stores::media::MediaPort;

pub(crate) struct LiveMediaPort {
    epoch: Instant,
}

impl LiveMediaPort {
    pub(crate) fn new(epoch: Instant) -> Self {
        Self { epoch }
    }
}

impl MediaPort for LiveMediaPort {
    fn now_ms(&self) -> u64 {
        nsh_core::time::now()
            .saturating_duration_since(self.epoch)
            .as_millis() as u64
    }

    fn schedule_timeout(&self, duration: Duration, on_fire: Box<dyn FnOnce()>) {
        let _task = set_timeout(duration, on_fire);
    }
}
