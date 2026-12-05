//! One program cell of a guide row: a rounded box at its minutes in the
//! row's band with its title, colored by the focus.
//!
//! Kept cheap for the keys, which move the focus many times a second on a
//! TV box (`tests/app/guide_scroll_cost.rs`):
//!
//! - a cell reads its row's focus only ([`RowFocus`]): a move re-runs the
//!   cells of the two rows it leaves and enters;
//! - a slot without a program is invisible, so the platform does not
//!   draw it (a row has [`super::MAX_CELLS`] slots, most rows use a few);
//! - a past program the row cannot replay is dimmed by colors mixed
//!   with the window's, as the dimmed group would show on it, rather than
//!   by the view's opacity, which Android draws through an offscreen layer
//!   per cell (over full-screen video, where the guide is translucent,
//!   the opacity stays).

use nsh_core::prelude::*;

use super::{CELL_GAP, CELL_H, CELL_INSET, CELL_RADIUS, PAST_DIM, WHITE, pan::Pan};
use crate::ViewMode;
use crate::guide::{Program, floor_of};
use crate::kit::fonts::{CELL_TITLE, CONDENSED};
use crate::kit::scale::Scale;
use crate::theme::{
    BRIGHT_TEXT, FOCUSED_CELL, FOCUSED_TEXT, GuideColors, TEXT_SECONDARY_ALPHA, blend, with_alpha,
};

/// What a row's cells read of the focus: the focused program's start
/// when the row has it (`None` otherwise), and whether the row has it.
#[derive(Clone, Copy)]
pub(super) struct RowFocus {
    pub start: Memo<Option<i32>>,
    pub lit: Memo<bool>,
    pub selected: Memo<Option<i32>>,
}

/// How a cell looks, from the focus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Look {
    /// The focused program: a light pill, dark title.
    Focused,
    /// Another program of the focused row: a lighter cell, white title.
    Lit,
    /// Any other row's: the cell color, gray title.
    Rest,
}

/// A cell's background and title colors (`0xRRGGBBAA`) and opacity, for
/// `look`, dimmed or not, on the guide's colors `g` (the window color
/// `window` under them), opaque or over video (`overlay`, the cells' alpha
/// then).
pub(super) fn colors(
    look: Look,
    dim: bool,
    g: &GuideColors,
    window: u32,
    overlay: Option<u8>,
) -> (u32, u32, f32) {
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

pub(super) fn cell(
    ui: nsh_core::prelude::Owner,
    (at, i): (Position, usize),
    (programs, channel): (Memo<Vec<Program>>, Memo<Option<usize>>),
    focus: RowFocus,
    now: Memo<i32>,
    (pan, size): (Pan, Scale),
) -> impl IntoElement {
    let program = move || programs.with(|ps| ps.get(i).copied());
    let empty = move || program().is_none() || channel.get().is_none();
    let geometry = move || {
        program().map_or((0.0, 0.0), |p: Program| {
            // At rest a cell starts at the window's edge, so its title
            // shows; its place is in the band, which slides.
            let base = pan.band().base;
            let (start, end) = (p.start.max(pan.clip()), p.end.min(base + pan.minutes()));
            let scale = pan.scale();
            (
                (start - base) as f32 * scale,
                (end - start).max(0) as f32 * scale,
            )
        })
    };
    // A memo each: the colors below re-run when one changes, not on every
    // change of what they are made from.
    let look = computed(move || match program() {
        // An unused slot never follows focus. Restyling invisible cells on
        // every row move wastes the same native work as a visible program.
        None => Look::Rest,
        Some(p) if focus.start.get() == Some(p.start) && crate::root::chrome::keys_shown(ui) => {
            Look::Focused
        }
        _ if focus.lit.get() => Look::Lit,
        _ => Look::Rest,
    });
    let dim = computed(move || match (program(), channel.get()) {
        (Some(p), Some(ch)) => {
            let now = now.get();
            p.end <= now && !crate::in_archive(ch, p, now)
        }
        _ => false,
    });
    let colors = computed(move || {
        let overlay = match crate::root::chrome::mode(ui) {
            ViewMode::Overlay => Some(crate::theme::overlay_alpha(
                &crate::wiring::settings_wiring::read(ui),
            )),
            ViewMode::Guide | ViewMode::Fullscreen => None,
        };
        let theme = crate::root::shared::theme(ui);
        let (g, window) = (theme.guide(), theme.background.window);
        colors(look.get(), dim.get(), &g, window, overlay)
    });
    let title_text = move || {
        // Equal program minutes on new data still re-read the title.
        crate::root::shared::guide_data(ui);
        match (channel.get(), program()) {
            (Some(ch), Some(p)) => format!(
                "{}{}",
                crate::root::recordings::badge(ui, ch, p),
                crate::guide::listing_labels::listing(
                    crate::wiring::runtime_owner::schedule().listing(ch, p)
                )
            ),
            _ => String::new(),
        }
    };
    let is_selected = move || match program() {
        Some(p) => focus.selected.get() == Some(p.start),
        None => false,
    };
    let focus_program = move |p: Program| {
        let view = crate::guide::lists::view(ui);
        let row = at.index();
        if p.end <= floor_of(&view, row, now.get_untracked()) {
            return false;
        }
        crate::guide::lists::forgo_preview(ui);
        crate::root::guide::command(
            ui,
            crate::root::guide::GuideCommand::Tap {
                row,
                minute: p.start,
                view,
            },
        );
        true
    };
    let open_actions = move || {
        let Some(p) = program() else {
            return;
        };
        crate::root::chrome::touched(ui);
        if focus_program(p) {
            crate::wiring::navigation::open_timeline_context(ui);
        }
    };
    view()
        .test_id("guide-program")
        .accessible(true)
        .role(AccessibilityRole::Cell)
        .accessibility_state(move || AccessibilityState {
            selected: is_selected(),
            ..Default::default()
        })
        .label(title_text)
        .on_long_press(open_actions)
        .on_context_menu(move |_: &nsh_core::ContextMenuEvent| open_actions())
        .absolute()
        .top(move || {
            px(((size.whole(crate::kit::list_rows::ROW) - size.whole(CELL_H)) / 2.0).floor())
        })
        .h(move || px(size.whole(CELL_H)))
        .left(move || px(geometry().0 + size.of(CELL_GAP) / 2.0))
        .w(move || px((geometry().1 - size.of(CELL_GAP)).max(0.0)))
        .opacity(move || if empty() { 0.0 } else { colors.get().2 })
        .style_when(empty, |s| s.invisible())
        .rounded(move || size.px(CELL_RADIUS))
        .px(move || size.px(CELL_INSET))
        .justify_center()
        .overflow_hidden()
        .bg(move || rgba(colors.get().0))
        .on_press(move || {
            let Some(p) = program() else { return };
            crate::root::chrome::touched(ui);
            if crate::IOS {
                crate::guide::lists::settle(ui);
            }
            if super::closed_columns(ui) {
                return;
            }
            if focus_program(p) {
                crate::root::live_tune::watch_focused(ui);
            }
        })
        .child(
            text(title_text)
                .number_of_lines(1)
                .text_overflow(nsh_core::EllipsizeMode::Tail)
                .font_family(CONDENSED)
                .text_size(move || size.text_px(CELL_TITLE))
                .text_color(move || rgba(colors.get().1)),
        )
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
        for look in [Look::Focused, Look::Lit, Look::Rest] {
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
    fn over_video_a_dimmed_cell_keeps_its_opacity() {
        let t = Theme::default();
        let (g, window) = (t.guide(), t.background.window);
        let (cell, title, opacity) = colors(Look::Rest, true, &g, window, Some(0xC0));
        assert_eq!(cell, with_alpha(g.cell, 0xC0));
        assert_eq!(title, with_alpha(WHITE, TEXT_SECONDARY_ALPHA));
        assert_eq!(opacity, PAST_DIM);
    }
}
