//! Shared guide chrome for the channel and Sports timelines.

use nsh_core::prelude::*;

use crate::kit::fonts::{CELL_TITLE, CONDENSED, RULER, SANS};
use crate::kit::scale::Scale;
use crate::theme::{
    BRIGHT_TEXT, FOCUSED_CELL, FOCUSED_TEXT, GuideColors, TEXT_SECONDARY_ALPHA, blend, with_alpha,
};
use crate::tint;

pub(crate) const CELL_H: f32 = 46.0;
pub(crate) const CELL_GAP: f32 = 3.0;
pub(crate) const CELL_RADIUS: f32 = 4.0;
pub(crate) const CELL_INSET: f32 = 14.0;
pub(crate) const LOGO_W: f32 = 60.0;
pub(crate) const LOGO_PAD: f32 = 4.0;
pub(crate) const NOW_W: f32 = 2.0;
pub(crate) const RULER_H: f32 = 36.0;
pub(crate) const SEPARATOR_H: f32 = 1.0;
pub(crate) const DOT: f32 = 8.0;
pub(crate) const TICK_INSET: f32 = 8.0;
const PAST_DIM: f32 = 0.4;
const WHITE: u32 = 0xFFFFFF;

/// The guide star has a full touch target even in a scaled-down window.
pub(crate) const FAVORITE_TARGET: f32 = crate::kit::ui_kit::TOUCH;

pub(crate) fn favorite_press_offered() -> bool {
    let _ = crate::kit::viewport::size();
    !crate::host::REMOTE_ONLY
        && crate::wiring::device::reported_android_form().map_or_else(
            || idiom() != nsh_core::platform::Idiom::Tv,
            |form| form != iptv_core::capabilities::FormFactor::Tv,
        )
}

pub(crate) fn channel_row_height(size: Scale) -> f32 {
    let row = size.whole(crate::kit::list_rows::ROW);
    if favorite_press_offered() {
        row.max(FAVORITE_TARGET)
    } else {
        row
    }
}

/// The well keeps the team or channel name aligned even if artwork is missing.
pub(crate) fn logo_well(size: Scale, shown: impl Fn() -> bool + Copy + 'static) -> View {
    view()
        .w(move || px(if shown() { size.whole(LOGO_W) } else { 0.0 }))
        .h(move || px(size.whole(CELL_H)))
        .p(move || size.px(if shown() { LOGO_PAD } else { 0.0 }))
        .rounded(move || size.px(CELL_RADIUS))
        .items_center()
        .justify_center()
}

/// A timeline cell's geometry and clipping, leaving content and actions to its caller.
pub(crate) fn program_cell(size: Scale) -> View {
    view()
        .h(move || px(size.whole(CELL_H)))
        .rounded(move || size.px(CELL_RADIUS))
        .px(move || size.px(CELL_INSET))
        .justify_center()
        .overflow_hidden()
}

pub(crate) fn program_title(size: Scale, title: impl Fn() -> String + 'static) -> Text {
    text(title)
        .number_of_lines(1)
        .text_overflow(nsh_core::EllipsizeMode::Tail)
        .font_family(CONDENSED)
        .text_size(move || size.text_px(CELL_TITLE))
}

pub(crate) fn ruler_tick(size: Scale, label: impl Fn() -> String + 'static) -> Text {
    text(label)
        .number_of_lines(1)
        .font_family(SANS)
        .text_size(move || size.text_px(RULER))
        .text_color(tint(WHITE, TEXT_SECONDARY_ALPHA))
}

pub(crate) fn now_marker(
    size: Scale,
    at: Memo<Option<f32>>,
    color: impl Fn() -> Rgba + Copy + 'static,
) -> View {
    view()
        .absolute()
        .inset_0()
        .opacity(move || if at.get().is_some() { 1.0_f32 } else { 0.0 })
        .child(
            view()
                .absolute()
                .top(px(0.0))
                .w(move || size.px(DOT))
                .h(move || size.px(DOT))
                .rounded(move || size.px(DOT / 2.0))
                .left(move || px(at.get().unwrap_or(0.0) - size.of(DOT) / 2.0))
                .bg(color),
        )
        .child(
            view()
                .absolute()
                .bottom(px(0.0))
                .h(move || px(SEPARATOR_H + size.of(DOT) / 2.0))
                .w(px(NOW_W))
                .left(move || px(at.get().unwrap_or(0.0) - NOW_W / 2.0))
                .bg(color),
        )
}

/// Placement of the guide's current-time indicator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NowLine {
    Hidden,
    TimeBar,
    Grid,
}

/// How a cell looks, from the focus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Look {
    /// The focused program: a light pill, dark title.
    Focused,
    /// Another program of the focused row: a lighter cell, white title.
    Lit,
    /// Any other row's: the cell color, gray title.
    Rest,
}

/// A cell's background and title colors (`0xRRGGBBAA`) and opacity, for
/// `look`, dimmed or not (the focused cell never is: the highlight must stay
/// easy to find), on the guide's colors `g` (the window color
/// `window` under them), opaque or over video (`overlay`, the cells' alpha
/// then).
pub(crate) fn colors(
    look: Look,
    dim: bool,
    g: &GuideColors,
    window: u32,
    overlay: Option<u8>,
) -> (u32, u32, f32) {
    let dim = dim && !matches!(look, Look::Focused);
    let (cell, title) = match look {
        Look::Focused => (FOCUSED_CELL, with_alpha(FOCUSED_TEXT, 0xFF)),
        Look::Lit => (g.row_cell, with_alpha(BRIGHT_TEXT, 0xFF)),
        Look::Rest => (g.cell, with_alpha(WHITE, TEXT_SECONDARY_ALPHA)),
    };
    if overlay.is_some() && matches!(look, Look::Focused) {
        return (
            with_alpha(FOCUSED_CELL, 255),
            with_alpha(FOCUSED_TEXT, 255),
            1.0,
        );
    }
    match overlay {
        Some(alpha) => (
            with_alpha(cell, alpha),
            title,
            if dim { PAST_DIM } else { 1.0 },
        ),
        None if dim => {
            // The cell, and its title drawn on it, at PAST_DIM over the
            // window: what the dimmed group shows there.
            let a = (PAST_DIM * 255.0).round() as u8;
            let text = blend(cell, title >> 8, title as u8);
            (
                with_alpha(blend(window, cell, a), 0xFF),
                with_alpha(blend(window, text, a), 0xFF),
                1.0,
            )
        }
        None => (with_alpha(cell, 0xFF), title, 1.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Theme;

    /// `over` (`0xRRGGBBAA`) drawn on opaque `under` (`0xRRGGBB`).
    fn over(under: u32, over: u32) -> u32 {
        blend(under, over >> 8, over as u8)
    }

    #[test]
    fn focused_cell_stays_opaque_over_video() {
        let g = Theme::default().guide();
        for alpha in [51, 128, 204, 255] {
            assert_eq!(
                colors(Look::Focused, false, &g, g.window, Some(alpha)),
                (
                    with_alpha(FOCUSED_CELL, 255),
                    with_alpha(FOCUSED_TEXT, 255),
                    1.0
                )
            );
        }
    }

    #[test]
    fn a_dimmed_cell_shows_what_the_dimmed_group_showed_on_the_window() {
        let t = Theme::default();
        let (g, window) = (t.guide(), t.background.window);
        let a = (PAST_DIM * 255.0).round() as u8;
        for look in [Look::Lit, Look::Rest] {
            let (cell, title, opacity) = colors(look, false, &g, window, None);
            let (dim_cell, dim_title, dim_opacity) = colors(look, true, &g, window, None);
            assert_eq!((opacity, dim_opacity), (1.0, 1.0), "{look:?}: no layer");
            // The group at PAST_DIM over the window: the cell, and the
            // title drawn on the cell.
            let group_cell = blend(window, cell >> 8, a);
            let group_title = blend(window, over(cell >> 8, title), a);
            assert_eq!(dim_cell, with_alpha(group_cell, 0xFF), "{look:?}");
            assert_eq!(dim_title, with_alpha(group_title, 0xFF), "{look:?}");
        }
        // Undimmed: the colors as they were.
        let rest = colors(Look::Rest, false, &g, window, None);
        assert_eq!(rest.0, with_alpha(g.cell, 0xFF));
        assert_eq!(rest.1, with_alpha(WHITE, TEXT_SECONDARY_ALPHA));
        let focused = colors(Look::Focused, false, &g, window, None);
        assert_eq!(focused.1, with_alpha(FOCUSED_TEXT, 0xFF));
    }

    #[test]
    fn the_focused_cell_is_as_bright_on_an_ended_program() {
        let t = Theme::default();
        let (g, window) = (t.guide(), t.background.window);
        for overlay in [None, Some(0xC0)] {
            assert_eq!(
                colors(Look::Focused, true, &g, window, overlay),
                colors(Look::Focused, false, &g, window, overlay),
            );
        }
    }

    #[test]
    fn over_video_a_dimmed_cell_keeps_its_opacity() {
        let t = Theme::default();
        let (g, window) = (t.guide(), t.background.window);
        let (cell, title, opacity) = colors(Look::Rest, true, &g, window, Some(0xC0));
        assert_eq!(cell, with_alpha(g.cell, 0xC0));
        assert_eq!(title, with_alpha(WHITE, TEXT_SECONDARY_ALPHA));
        assert_eq!(opacity, PAST_DIM);
    }
}
