//! The synthetic performance probe's state (`wiring::performance_probe`);
//! compiled only with test-support.

use std::path::PathBuf;

use nsh_core::time::Instant;
use serde_json::{Value, json};

#[derive(Clone, PartialEq)]
pub(crate) struct Probe {
    pub(crate) started: Instant,
    pub(crate) reads: u64,
    pub(crate) opens: u64,
    pub(crate) expected: u64,
    pub(crate) events: Vec<Value>,
    pub(crate) path: PathBuf,
}

impl Probe {
    pub(crate) fn record_first_render(&mut self, token: u64) -> bool {
        let first = self.events.len() == 1;
        self.events.push(json!({
            "kind": "first-render",
            "selection": 1,
            "token": token,
            "at_us": self.started.elapsed().as_micros() as u64,
        }));
        first
    }
}
