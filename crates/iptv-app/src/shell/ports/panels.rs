//! Live [`PanelsPort`] backed by the device accessibility report and NSH timers.

use std::time::Duration;

use nsh_core::prelude::*;
use nsh_core::time::Instant;

use crate::stores::panels::PanelsPort;

pub(crate) struct LivePanelsPort {
    epoch: Instant,
}

impl LivePanelsPort {
    pub(crate) fn new(epoch: Instant) -> Self {
        Self { epoch }
    }
}

impl PanelsPort for LivePanelsPort {
    fn now_ms(&self) -> u64 {
        nsh_core::time::now()
            .saturating_duration_since(self.epoch)
            .as_millis() as u64
    }

    fn assistive(&self) -> bool {
        crate::wiring::device::assistive()
    }

    fn schedule_at(&self, at_ms: u64, on_fire: Box<dyn FnOnce()>) {
        let target = self.epoch + Duration::from_millis(at_ms);
        drop(spawn(async move {
            timer_until(target).await;
            on_fire();
        }));
    }
}
