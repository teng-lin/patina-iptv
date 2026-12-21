//! Pure view module for the settings screen (`SettingsStore`).

mod editors;
pub(crate) mod model;
mod view;

pub(crate) use view::layer;
#[cfg(feature = "mixed-pilot")]
pub(crate) use view::mixed_layer;

const WHITE: u32 = 0xFFFFFF;
/// Titles of rows the app does not act on.
const DIM_ALPHA: u8 = 0x80;
const PANEL_ALPHA: u8 = 0xE0;
