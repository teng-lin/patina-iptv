//! Pure view module for the settings screen (`SettingsStore`).

mod device;
#[cfg(any(test, not(patina_embedded_ui)))]
mod editors;
#[cfg(feature = "mixed-screens")]
mod mixed;
pub(crate) mod model;
#[cfg(any(test, not(patina_embedded_ui)))]
mod rows;
#[cfg(any(test, not(patina_embedded_ui)))]
mod view;

#[cfg(feature = "mixed-screens")]
pub(crate) use mixed::{SettingsRoute, SettingsSurface, is_native_device_dialog, mixed_layer};
#[cfg(test)]
pub(crate) use rows::probe_rows;
#[cfg(any(test, not(patina_embedded_ui)))]
pub(crate) use view::layer;

const WHITE: u32 = 0xFFFFFF;
const DIALOG_W: f32 = 480.0;
#[cfg(any(test, not(patina_embedded_ui)))]
/// Titles of rows the app does not act on.
const DIM_ALPHA: u8 = 0x80;
#[cfg(any(test, not(patina_embedded_ui)))]
const PANEL_ALPHA: u8 = 0xE0;
