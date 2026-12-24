//! Shared layout geometry at the current window width and text scale. The
//! window size class itself is portable (`iptv_presentation::layout`);
//! `crate::wiring::device::window_class` reads the current window's.

pub use iptv_presentation::layout::Class;

pub(crate) mod choice;
mod guide_header;
mod list_panel;
mod sports;
#[cfg(debug_assertions)]
pub(crate) mod sports_choices;
pub use guide_header::*;
pub use list_panel::*;
pub(crate) use sports::*;

/// Tall Sports windows need room for one event across the window.
pub(crate) fn sports_agenda() -> bool {
    use iptv_core::capabilities::FormFactor;

    let size = crate::kit::viewport::size();
    !sports_custom()
        && size.width < size.height
        && crate::wiring::device::reported_android_form() != Some(FormFactor::Tv)
}
