//! Shared layout geometry at the current window width and text scale. The
//! window size class itself is portable (`iptv_presentation::layout`);
//! `crate::wiring::device::window_class` reads the current window's.

pub use iptv_presentation::layout::Class;

mod guide_header;
mod list_panel;
pub use guide_header::*;
pub use list_panel::*;

/// Tall Sports windows need room for one event across the window.
pub(crate) fn sports_agenda() -> bool {
    use iptv_core::capabilities::FormFactor;

    let size = crate::kit::viewport::size();
    !sports_spotlight()
        && size.width < size.height
        && crate::wiring::device::reported_android_form() != Some(FormFactor::Tv)
}

/// Opt-in branch preview. A single geometry decision controls both the video and the hub.
pub(crate) fn sports_spotlight() -> bool {
    cfg!(feature = "mixed-screens")
        && std::env::var("PATINA_SPORTS_SPOTLIGHT").as_deref() == Ok("1")
}

pub(crate) fn sports_matchday() -> bool {
    sports_spotlight() && std::env::var("PATINA_SPORTS_MATCHDAY").as_deref() == Ok("1")
}

/// Keep the renderer's card rows and remote Up/Down stride in lockstep.
pub(crate) fn sports_columns() -> usize {
    let bounds = crate::kit::viewport::size();
    let (w, h) = (bounds.width.0, bounds.height.0);
    if sports_matchday() {
        if w < 580. {
            1
        } else if w < h || w < 850. {
            2
        } else if w < 1200. {
            3
        } else {
            4
        }
    } else if w >= 480. && h >= w * 1.42 {
        2
    } else {
        0
    }
}
