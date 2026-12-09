//! Synthetic fixtures, shared guards, and observations for application tests.

#[cfg(test)]
pub(crate) mod headless;
#[cfg(feature = "test-support")]
pub(crate) mod pages;
pub mod panic_guard;
#[cfg(feature = "test-support")]
pub(crate) mod playback;
