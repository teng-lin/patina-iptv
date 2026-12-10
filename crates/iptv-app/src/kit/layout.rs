//! Shared layout geometry at the current window width and text scale. The
//! window size class itself is portable (`iptv_presentation::layout`);
//! `crate::wiring::device::window_class` reads the current window's.

pub use iptv_presentation::layout::Class;

mod guide_header;
mod list_panel;
pub use guide_header::*;
pub use list_panel::*;

/// Handheld and portrait Sports views need room for one event across the window.
pub(crate) fn sports_agenda() -> bool {
    use iptv_core::capabilities::FormFactor;
    use nsh_core::platform::Idiom;
    use nsh_core::prelude::{idiom, os};

    let reported = crate::wiring::device::reported_android_form();
    if reported == Some(FormFactor::Tv) {
        return false;
    }
    let size = crate::kit::viewport::size();
    let idiom = idiom();
    size.width < size.height
        || reported.is_some_and(crate::wiring::device::handheld)
        || matches!(idiom, Idiom::Phone | Idiom::Pad) && !idiom.desktop_on(os())
}
