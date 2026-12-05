//! A row's channel: its place in the list (right-aligned), its logo in a
//! box, and its name, cut with two dots where it is too long. The playing
//! channel's number, name and ▶ marker take the accent.

use nsh_core::prelude::*;

use super::{CELL_H, CELL_RADIUS};
use crate::kit::facts::{Kit, TouchHook};
use crate::kit::fonts::{CHANNEL, SANS};
use crate::kit::scale::Scale;
use crate::stores::guide::{GuideCommand, GuideStore};
use crate::theme::BRIGHT_TEXT;

/// The logo box, as tall as a program: missing or broken logos leave
/// it empty (sizes at full size, scaled with the grid).
const LOGO_W: f32 = 60.0;
/// Inside the logo box around the logo.
const LOGO_PAD: f32 = 4.0;
/// Before the number, between the parts, after the name.
const PAD: f32 = 8.0;
const GAP: f32 = 14.0;
/// The ▶ marker after the playing channel's name (its text is empty on
/// the other rows, but still takes a gap).
const MARKER_W: f32 = 20.0;

/// Shown where a channel has no logo (an image needs a source).
pub(crate) use crate::kit::content_image::no_logo;

/// The width the name has in a column `column` wide after a number
/// `number` wide (`numbers.rs`), at size scale `scale`.
fn name_width(column: f32, number: f32, playing: bool, scale: f32) -> f32 {
    let marker = if playing { MARKER_W } else { 0.0 };
    let logo = (LOGO_W * scale).round();
    column - number - logo - scale * (2.0 * PAD + 3.0 * GAP + marker)
}

pub(super) fn cell(
    store: GuideStore,
    (kit, touch): (Kit, TouchHook),
    at: Position,
    channel: Memo<Option<usize>>,
    (column, size): (fn() -> f32, Scale),
    number_w: Memo<f32>,
    editing: Memo<Option<bool>>,
) -> impl IntoElement {
    let playing =
        move || channel.get().is_some() && (store.hooks().playing_channel)() == channel.get();
    let color = move || {
        if editing.get() == Some(false) {
            rgb(crate::theme::FOCUSED_TEXT)
        } else if playing() {
            rgb(kit.with_theme(|t| t.guide().playing))
        } else {
            rgb(BRIGHT_TEXT)
        }
    };
    let show_logo = move || (store.hooks().show_channel_logos)();
    let logo = move || {
        (store.hooks().guide_data)();
        channel
            .get()
            .and_then(|ch| (store.hooks().catalog)().channel_logo(ch))
            .unwrap_or_else(no_logo)
    };
    let is_selected = move || {
        if (store.hooks().guide_order_open)() {
            editing.get() == Some(true)
        } else {
            store.focus_channel() == at.index()
        }
    };
    let grips = move || (store.hooks().guide_order_open)() && crate::drag_editing();
    view()
        .accessible(true)
        .label(move || {
            (store.hooks().guide_data)();
            let Some(ch) = channel.get() else {
                return String::new();
            };
            let name = (store.hooks().catalog)().channel_name(ch);
            match (store.hooks().draft_playlist)(ch) {
                Some(playlist) => format!("{name}, {playlist}"),
                None => name,
            }
        })
        .on_long_press(move || {
            if (store.hooks().guide_order_open)() {
                return;
            }
            if let Some(ch) = channel.get() {
                (store.hooks().forgo_preview)();
                touch.notify();
                (store.hooks().open_menu_at)(ch);
            }
        })
        .on_context_menu(move |_: &nsh_core::ContextMenuEvent| {
            // Every desktop: the menu itself leaves out what a platform
            // lacks.
            if !(store.hooks().guide_order_open)()
                && let Some(ch) = channel.get()
            {
                (store.hooks().forgo_preview)();
                touch.notify();
                (store.hooks().open_menu_at)(ch);
            }
        })
        .role(move || {
            if (store.hooks().guide_order_open)() {
                AccessibilityRole::Row
            } else {
                AccessibilityRole::Button
            }
        })
        .accessibility_state(move || AccessibilityState {
            selected: is_selected(),
            ..Default::default()
        })
        .rounded(px(CELL_RADIUS))
        .bg(move || {
            if editing.get() == Some(false) {
                rgb(crate::theme::FOCUSED_CELL)
            } else {
                crate::tint(0, 0)
            }
        })
        .w(move || px(column()))
        .px(move || size.px(PAD))
        .flex_row()
        .items_center()
        .gap(move || size.px(GAP))
        .on_press(move || {
            touch.notify();
            if crate::IOS {
                (store.hooks().settle_list)();
            }
            if (store.hooks().guide_order_open)() || super::closed_columns(store) {
                return;
            }
            (store.hooks().forgo_preview)();
            let view = (store.hooks().list_view)();
            let now = store.focus_now_untracked();
            store.command(GuideCommand::Tap {
                row: at.index(),
                minute: now,
                view,
            });
            (store.hooks().watch_focused)();
        })
        .child(
            // The place in the list on screen.
            text(move || {
                if (store.hooks().show_channel_numbers)() {
                    (at.index() + 1).to_string()
                } else {
                    String::new()
                }
            })
            .test_id("guide-channel-number")
            .w(move || px(number_w.get()))
            .number_of_lines(1)
            .text_right()
            .font_family(SANS)
            .text_size(move || size.text_px(CHANNEL))
            .text_color(color),
        )
        .child(
            view()
                .test_id("guide-channel-logo")
                .w(move || px(if show_logo() { size.whole(LOGO_W) } else { 0.0 }))
                .h(move || px(size.whole(CELL_H)))
                .p(move || size.px(if show_logo() { LOGO_PAD } else { 0.0 }))
                .rounded(move || size.px(CELL_RADIUS))
                .bg(move || {
                    crate::guide::panels::grid_fill(store, kit.with_theme(|t| t.guide().cell))
                })
                .items_center()
                .justify_center()
                .child(
                    image(crate::kit::content_image::source(logo))
                        .w(move || px(size.whole(LOGO_W) - 2.0 * size.of(LOGO_PAD)))
                        .h(move || px(size.whole(CELL_H) - 2.0 * size.of(LOGO_PAD)))
                        .object_fit(ResizeMode::Contain)
                        .opacity(move || if show_logo() { 1.0_f32 } else { 0.0_f32 }),
                ),
        )
        .child(
            text(move || {
                // Cells are made once per recycled slot: the index
                // alone does not change when the data does.
                (store.hooks().guide_data)();
                let Some(ch) = channel.get() else {
                    return String::new();
                };
                let star = (store.hooks().favorites_contains)(ch);
                let mut name = format!(
                    "{}{}",
                    if star { "★ " } else { "" },
                    (store.hooks().catalog)().channel_name(ch)
                );
                if let Some(playlist) = (store.hooks().draft_playlist)(ch) {
                    name = format!("{name} · {playlist}");
                }
                let scale = size.get();
                crate::kit::fonts::fit(
                    &name,
                    name_width(column(), number_w.get(), playing(), scale)
                        + if show_logo() { 0.0 } else { size.whole(LOGO_W) }
                        - if grips() {
                            size.whole(crate::kit::reorder_drag::GRIP_COLUMN)
                        } else {
                            0.0
                        },
                    CHANNEL * scale * (store.hooks().font_factor)(),
                )
            })
            .test_id("guide-channel-name")
            .flex_shrink(1.0)
            .number_of_lines(1)
            .font_family(SANS)
            .text_size(move || size.text_px(CHANNEL))
            .text_color(color),
        )
        .child(
            // The playing marker, after the name.
            crate::kit::list_rows::triangle(size, move || if playing() { "▶" } else { "" })
                .test_id("guide-playing-marker")
                .text_color(move || rgb(kit.with_theme(|t| t.guide().playing))),
        )
        .child(when(grips, move || {
            view()
                .test_id("guide-reorder-handle")
                .absolute()
                .right(px(0.0))
                .top(px(0.0))
                .bottom(px(0.0))
                .w(move || size.px(crate::kit::reorder_drag::GRIP_COLUMN))
                .items_center()
                .justify_center()
                .cursor(Cursor::Grab)
                .child(crate::kit::reorder_drag::grip(size))
        }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_have_the_room_the_column_leaves() {
        // A 1280 dp window: 36 % is 461 dp; three digits take about 42.
        assert_eq!(
            name_width(461.0, 42.0, false, 1.0),
            461.0 - 16.0 - 42.0 - 60.0 - 3.0 * 14.0
        );
        assert_eq!(
            name_width(461.0, 42.0, true, 1.0),
            name_width(461.0, 42.0, false, 1.0) - MARKER_W
        );
        // Scaled: the logo in whole px, the gaps with it.
        assert_eq!(
            name_width(461.0, 42.0, false, 0.875),
            461.0 - 42.0 - 53.0 - 0.875 * (16.0 + 3.0 * 14.0)
        );
    }
}
