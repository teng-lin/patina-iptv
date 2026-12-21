//! Synchronous observations of app-update gate evaluation and check admission.

use std::sync::atomic::{AtomicU64, Ordering};

static GATE_CHECKS: AtomicU64 = AtomicU64::new(0);
static CHECKS_ADMITTED: AtomicU64 = AtomicU64::new(0);

/// Number of times `UpdatesStore` evaluated its readiness/metadata gate after
/// schedule restore completed in this process.
pub fn app_update_gate_checks() -> u64 {
    GATE_CHECKS.load(Ordering::Acquire)
}

/// Number of app-update checks synchronously admitted by the owner in this
/// process.
pub fn app_update_checks_admitted() -> u64 {
    CHECKS_ADMITTED.load(Ordering::Acquire)
}

pub(crate) fn record_app_update_gate_check() {
    GATE_CHECKS.fetch_add(1, Ordering::Release);
}

#[cfg_attr(
    not(any(
        target_os = "android",
        target_os = "linux",
        target_os = "windows",
        target_os = "macos"
    )),
    allow(dead_code)
)]
pub(crate) fn record_app_update_check_admitted() {
    CHECKS_ADMITTED.fetch_add(1, Ordering::Release);
}
