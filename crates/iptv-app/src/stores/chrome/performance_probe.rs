//! The synthetic performance probe's state (`wiring::performance_probe`);
//! compiled only with test-support.

use std::path::PathBuf;

use nsh_core::time::Instant;
use serde_json::Value;

#[derive(Clone, PartialEq)]
pub(crate) struct Probe {
    pub(crate) started: Instant,
    pub(crate) reads: u64,
    pub(crate) opens: u64,
    pub(crate) expected: u64,
    pub(crate) events: Vec<Value>,
    pub(crate) path: PathBuf,
}
