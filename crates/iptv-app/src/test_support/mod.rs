//! Synthetic fixtures, shared guards, and observations for application tests.

#[cfg(test)]
pub(crate) mod headless {
    pub(crate) use iptv_test_headless::Headless;
}
#[cfg(feature = "test-support")]
pub(crate) mod pages;
#[cfg(feature = "test-support")]
pub(crate) mod playback;
