//! Shared layout geometry at the current window width and text scale. The
//! window size class itself is portable (`iptv_presentation::layout`);
//! [`window_class`] reads the current window's.

pub use iptv_presentation::layout::Class;

mod guide_header;
mod list_panel;
pub use guide_header::*;
pub use list_panel::*;

/// The current surface's size class (reactive: its size, the guide's
/// scale and the viewer's text size). Before the root mounts, and
/// off the UI thread, there is no window: expanded, the class that
/// leaves nothing out.
pub fn window_class() -> Class {
    if crate::host::device::state().is_none() {
        return Class::Expanded;
    }
    Class::of(
        crate::kit::viewport::size().width.0,
        crate::kit::scale::now() * crate::kit::scale::text_factor(),
    )
}

/// Tall Sports windows need room for one event across the window.
pub(crate) fn sports_agenda() -> bool {
    use iptv_core::capabilities::FormFactor;

    let size = crate::kit::viewport::size();
    size.width < size.height && crate::host::device::reported_android_form() != Some(FormFactor::Tv)
}
