//! Isolated WireGuard feasibility test for Patina.

#[cfg(feature = "peer")]
pub mod peer;

#[cfg(feature = "engine")]
mod engine;
#[cfg(feature = "engine")]
pub use engine::Engine;

/// Retain the startup and teardown path in the stripped Android size sample.
/// Returns 0 for a listener lifecycle, -1 for failure, or 1 for the baseline.
/// Only call in a disposable process. This does not measure tunnel readiness.
// SAFETY: This experiment owns this unique symbol in both cdylib variants.
#[unsafe(no_mangle)]
pub extern "C" fn patina_clash_probe() -> i32 {
    #[cfg(feature = "engine")]
    return if engine::lifecycle().is_ok() { 0 } else { -1 };
    #[cfg(not(feature = "engine"))]
    1
}
