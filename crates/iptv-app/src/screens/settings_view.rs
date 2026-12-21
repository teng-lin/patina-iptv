//! Pure view module for the settings screen (`SettingsStore`).

mod editors;
pub(crate) mod model;
mod view;

#[cfg(any(not(feature = "mixed-ui"), test, feature = "test-support"))]
pub(crate) use view::layer;
#[cfg(feature = "mixed-ui")]
pub(crate) use view::mixed_layer;

const WHITE: u32 = 0xFFFFFF;
/// Titles of rows the app does not act on.
const DIM_ALPHA: u8 = 0x80;
const PANEL_ALPHA: u8 = 0xE0;
