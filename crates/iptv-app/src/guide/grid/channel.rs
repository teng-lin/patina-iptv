//! A row's channel: its place in the list (right-aligned), its logo in a
//! box, and its name. A name too long is cut with two dots before its last
//! words, so feeds of one station stay apart ("Sports Netw.. East HD"). The
//! playing channel's number, name and ▶ marker take the accent.

use nsh_core::prelude::*;

use crate::kit::facts::{Kit, TouchHook};
use crate::kit::fonts::{self, CHANNEL, SANS};
use crate::kit::guide_appearance::{
    self as appearance, CELL_H, CELL_RADIUS, FAVORITE_TARGET, LOGO_PAD, LOGO_W,
};
use crate::kit::i18n::trf;
use crate::kit::presentation::{DisplayRow, finish, paint};
use crate::kit::scale::Scale;
use crate::kit::ui_kit::icons::{self, Icon};
use crate::stores::guide::{GuideCommand, GuideStore};
use crate::theme::BRIGHT_TEXT;

/// Before the number, between the parts, after the name.
const PAD: f32 = 8.0;
const GAP: f32 = 14.0;
const COMPACT_COLUMN: f32 = 220.0;
const NARROW_COLUMN: f32 = 320.0;
/// The ▶ marker after the playing channel's name.
const MARKER_W: f32 = 20.0;
/// The last words a cut name keeps: at most this many characters, and this
/// share of its room (the start still says which station it is).
const ENDING_CHARS: usize = 10;
const ENDING_SHARE: f32 = 0.5;

/// Shown where a channel has no logo (an image needs a source).
pub(crate) use crate::kit::content_image::no_logo;

/// The room left for a name once the number, logo and controls are placed.
fn name_width(column: f32, number: f32, logo: f32, gap: f32, playing: bool, scale: f32) -> f32 {
    let marker = if playing { gap + MARKER_W * scale } else { 0.0 };
    column - number - logo - 2.0 * gap - scale * 2.0 * PAD - marker
}

/// `name` in `width`: whole where it fits, else cut before its last words,
/// as many as [`ENDING_CHARS`] and [`ENDING_SHARE`] allow, or at its end
/// where they allow none. `fit` cuts the end of a text with two dots. Only
/// a name that is cut costs a `measure`.
fn fit_keeping_ending(
    name: &str,
    width: f32,
    fit: impl Fn(&str, f32) -> String,
    measure: impl Fn(&str) -> f32,
) -> String {
    let plain = fit(name, width);
    if plain == name {
        return plain;
    }
    // Each ending starts at a space. The last one found is the longest.
    let mut kept = None;
    for (space, _) in name.rmatch_indices(' ') {
        let ending = &name[space..];
        if ending.chars().count() > ENDING_CHARS + 1 {
            break;
        }
        let taken = measure(ending);
        if taken > width * ENDING_SHARE {
            break;
        }
        kept = Some((name[..space].trim_end(), ending, taken));
    }
    let Some((head, ending, taken)) = kept else {
        return plain;
    };
    match fit(head, width - taken).as_str() {
        // No room for any of the start.
        "" | ".." => plain,
        start => format!("{start}{ending}"),
    }
}

pub(super) fn cell(
    store: GuideStore,
    (kit, touch): (Kit, TouchHook),
    at: Position,
    (channel, key): (Memo<Option<usize>>, Memo<Option<String>>),
    (column, pan, size): super::Geometry,
    number_w: Memo<f32>,
    (editing, order_ready): (Memo<Option<bool>>, Memo<bool>),
) -> impl IntoElement {
    // Only the edit cursor uses the package focus fill. Playback and the
    // regular grid still use the viewer's guide colors.
    let style = finish();
    let edit_fill = rgb(style.focus(crate::theme::FOCUSED_CELL));
    let edit_radius = style.radius(CELL_RADIUS);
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
    let is_favorite = computed(move || {
        (store.hooks().guide_data)();
        channel
            .get()
            .is_some_and(|ch| (store.hooks().favorites_contains)(ch))
    });
    let star_button = computed(move || {
        is_favorite.get()
            && appearance::favorite_press_offered()
            && !(store.hooks().guide_order_open)()
    });
    // Give text more room in narrow columns once the full-size star has
    // its own space. Use the same spacing on starred and unstarred rows.
    let spacing = move || {
        let width = column();
        if !appearance::favorite_press_offered() || width >= NARROW_COLUMN {
            (GAP, LOGO_W)
        } else if width >= COMPACT_COLUMN {
            (8.0, 48.0)
        } else {
            (4.0, 30.0)
        }
    };
    let gap = move || size.of(spacing().0);
    let logo_width = move || {
        if show_logo() {
            size.whole(spacing().1)
        } else {
            0.0
        }
    };
    let body_width = move || {
        column()
            - if star_button.get() {
                FAVORITE_TARGET
            } else {
                0.0
            }
    };
    let logo = move || {
        if !show_logo() {
            return no_logo();
        }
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
    // Only the resolved draft has rows that can be picked up and moved.
    let grips = move || order_ready.get() && crate::drag_editing();
    let open_menu = move || {
        if !(store.hooks().guide_order_open)()
            && let Some(ch) = channel.get()
        {
            (store.hooks().forgo_preview)();
            touch.notify();
            (store.hooks().open_menu_at)(ch);
        }
    };
    let channel_label = move |ch| {
        let hooks = store.hooks();
        (hooks.channel_label)((hooks.catalog)().channel_name(ch))
    };
    // Position belongs to a recycled list slot. Read it when drawing, never
    // capture the channel, draft key or playlist in the package frame.
    let ordinal = move || {
        if (store.hooks().show_channel_numbers)() {
            (at.index() + 1).to_string()
        } else {
            String::new()
        }
    };
    let native_number = move || {
        text(ordinal)
            .w(move || px(number_w.get()))
            .number_of_lines(1)
            .text_right()
            .font_family(SANS)
            .text_size(move || size.text_px(CHANNEL))
            .text_color(color)
    };
    let body = view()
        .test_id("guide-channel")
        .accessible(true)
        .label(move || {
            (store.hooks().guide_data)();
            let Some(ch) = channel.get() else {
                return String::new();
            };
            let name = channel_label(ch);
            match (store.hooks().draft_playlist)(ch) {
                Some(playlist) => format!("{name}, {playlist}"),
                None => name,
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
        .w(move || px(body_width()))
        .h_full()
        .px(move || size.px(PAD))
        .flex_row()
        .items_center()
        .gap(move || px(gap()))
        .on_long_press(move |press: &PressEvent| {
            if !pan.took(press) {
                open_menu();
            }
        })
        .on_context_menu(move |_: &nsh_core::ContextMenuEvent| open_menu())
        .on_press(move |press: &PressEvent| {
            if pan.took(press) {
                return;
            }
            touch.notify();
            if crate::IOS {
                (store.hooks().settle_list)();
            }
            if (store.hooks().guide_order_open)() || super::closed_columns(store) {
                return;
            }
            (store.hooks().forgo_preview)();
            let view = (store.hooks().list_view)();
            let Some(row) = super::tapped_row(&view, key.get_untracked().as_deref()) else {
                return;
            };
            let now = store.focus_untracked().now;
            store.command(GuideCommand::Tap {
                row,
                minute: now,
                view,
            });
            (store.hooks().watch_focused)();
        })
        .child(
            when(
                move || order_ready.get() && number_w.get() > 0.0,
                move || {
                    view()
                        .test_id("guide-channel-number")
                        .w(move || px(number_w.get()))
                        .items_end()
                        .pointer_events(PointerEvents::None)
                        .child(paint(
                            move || DisplayRow {
                                role: "guide-reorder-number".into(),
                                title: ordinal(),
                                focused: editing.get() == Some(false),
                                selected: editing.get() == Some(true) || playing(),
                                font_size: size.text_px(CHANNEL).0,
                                ..Default::default()
                            },
                            native_number,
                        ))
                },
            )
            .otherwise(move || native_number().test_id("guide-channel-number")),
        )
        .child(
            appearance::logo_well(size, show_logo)
                .test_id("guide-channel-logo")
                .w(move || px(logo_width()))
                .bg(move || {
                    crate::guide::panels::grid_fill(store, kit.with_theme(|t| t.guide().cell))
                })
                .child(
                    image(crate::kit::content_image::source(logo))
                        .w(move || px((logo_width() - 2.0 * size.of(LOGO_PAD)).max(0.0)))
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
                let star = is_favorite.get() && !star_button.get();
                let name = channel_label(ch);
                let playlist = (store.hooks().draft_playlist)(ch);
                let name = match &playlist {
                    Some(list) => format!("{}{name} · {list}", if star { "★ " } else { "" }),
                    None if star => format!("★ {name}"),
                    None => name,
                };
                let scale = size.get();
                let width = name_width(
                    body_width(),
                    number_w.get(),
                    logo_width(),
                    gap(),
                    playing(),
                    scale,
                ) - if grips() {
                    size.whole(crate::kit::reorder_drag::GRIP_COLUMN)
                } else {
                    0.0
                };
                let font_size = CHANNEL * scale * (store.hooks().font_factor)();
                let fit = |text: &str, width| fonts::fit(text, width, font_size);
                // A draft's name ends in its playlist, not in its own words.
                if playlist.is_some() {
                    return fit(&name, width);
                }
                // Share one font string across suffixes, only if we measure one.
                let font = std::cell::LazyCell::new(|| fonts::roboto_font(font_size));
                fit_keeping_ending(&name, width, fit, |ending| measure_text(&font, ending).0)
            })
            .test_id("guide-channel-name")
            .flex_shrink(1.0)
            .number_of_lines(1)
            .font_family(SANS)
            .text_size(move || size.text_px(CHANNEL))
            .text_color(color),
        )
        .child(when(playing, move || {
            crate::kit::list_rows::triangle(size, || "▶")
                .test_id("guide-playing-marker")
                .text_color(move || rgb(kit.with_theme(|t| t.guide().playing)))
        }))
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
                // Only the three-bar mark changes. DragList still claims the
                // entire native grip column and owns the moving overlay.
                .accessibility_elements_hidden(true)
                .child(paint(
                    move || DisplayRow {
                        role: "guide-reorder-grip".into(),
                        title: "≡".into(),
                        focused: editing.get() == Some(false),
                        selected: editing.get() == Some(true),
                        font_size: size.of(24.0),
                        ..Default::default()
                    },
                    move || crate::kit::reorder_drag::grip(size),
                ))
        }));
    view()
        .w(move || px(column()))
        .flex_row()
        .items_center()
        .rounded(move || {
            px(if editing.get() == Some(false) {
                edit_radius
            } else {
                CELL_RADIUS
            })
        })
        .bg(move || {
            if editing.get() == Some(false) {
                edit_fill
            } else {
                crate::tint(0, 0)
            }
        })
        .child(body)
        .child(when(
            move || star_button.get(),
            move || {
                view()
                    .test_id("guide-favorite-star")
                    .accessible(true)
                    .role(AccessibilityRole::Button)
                    .focusable(false)
                    .label(move || {
                        let name = channel.get().map_or_else(String::new, channel_label);
                        trf(
                            "Remove {channel} from favorites",
                            &[("channel", name.as_str().into())],
                        )
                    })
                    .size(px(FAVORITE_TARGET))
                    .flex_shrink_0()
                    .items_center()
                    .justify_center()
                    .rounded(px(CELL_RADIUS))
                    .cursor(Cursor::Pointer)
                    .hover(|s| s.bg(crate::tint(0xFFFFFF, crate::theme::RESTING_ALPHA)))
                    .on_long_press(move |press: &PressEvent| {
                        if !pan.took(press) {
                            open_menu();
                        }
                    })
                    .on_context_menu(move |_: &nsh_core::ContextMenuEvent| open_menu())
                    .on_press(move |press: &PressEvent| {
                        if pan.took(press) {
                            return;
                        }
                        if (store.hooks().guide_order_open)() {
                            return;
                        }
                        touch.notify();
                        if crate::IOS {
                            (store.hooks().settle_list)();
                        }
                        if super::closed_columns(store) {
                            return;
                        }
                        (store.hooks().forgo_preview)();
                        let view = (store.hooks().list_view)();
                        if let Some(key) = key
                            .get_untracked()
                            .filter(|k| super::tapped_row(&view, Some(k)).is_some())
                        {
                            (store.hooks().remove_favorite)(&key);
                        }
                    })
                    .child(
                        svg(icons::src(Icon::StarFilled))
                            .size(move || size.px(CHANNEL))
                            .text_color(color),
                    )
            },
        ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_have_the_room_the_column_leaves() {
        assert_eq!(
            name_width(461.0, 42.0, 60.0, 14.0, false, 1.0),
            461.0 - 16.0 - 42.0 - 60.0 - 2.0 * 14.0
        );
        assert_eq!(
            name_width(461.0, 42.0, 60.0, 14.0, true, 1.0),
            name_width(461.0, 42.0, 60.0, 14.0, false, 1.0) - MARKER_W - 14.0
        );
        // Scaled: the logo in whole px, the gaps with it.
        assert_eq!(
            name_width(461.0, 42.0, 53.0, 14.0 * 0.875, false, 0.875),
            461.0 - 42.0 - 53.0 - 0.875 * (16.0 + 2.0 * 14.0)
        );
    }

    /// Ten units a character, cut by the guide's own `two_dots`.
    fn cut(name: &str, width: f32) -> String {
        let measure = |s: &str| s.chars().count() as f32 * 10.0;
        let fitted = fit_keeping_ending(
            name,
            width,
            |text, width| fonts::two_dots(text, width, measure),
            measure,
        );
        assert!(fitted == name || measure(&fitted) <= width, "{fitted:?}");
        fitted
    }

    #[test]
    fn cut_names_of_one_station_keep_the_words_that_differ() {
        assert_eq!(
            cut("Test Sports Network East HD", 240.0),
            "Test Sports Ne.. East HD"
        );
        assert_eq!(
            cut("Test Sports Network West HD", 240.0),
            "Test Sports Ne.. West HD"
        );
        assert_eq!(
            cut("★ Test Sports Network +1", 200.0),
            "★ Test Sports N.. +1"
        );
        assert_eq!(cut("Δοκιμαστικό κανάλι δύο", 180.0), "Δοκιμαστικό.. δύο");
    }

    #[test]
    fn names_that_fit_or_have_no_short_ending_are_cut_as_before() {
        assert_eq!(cut("Test News HD", 120.0), "Test News HD");
        assert_eq!(cut("Unbrokenstationname", 100.0), "Unbroken..");
        assert_eq!(cut("Test Internationally", 150.0), "Test Internat..");
        assert_eq!(cut("Test Sports HD", 0.0), "Test Sports HD");
        assert_eq!(cut("Test Sports HD", 20.0), "..");
    }

    #[test]
    fn an_ending_too_wide_for_its_share_gives_way_to_a_shorter_one() {
        // "Network +1" is short enough in characters but not in width.
        assert_eq!(cut("Test Sports Network +1", 140.0), "Test Spor.. +1");
        assert_eq!(cut("Test Sports Network 2 East", 140.0), "Test.. 2 East");
        // Not even the last word: the start keeps the room.
        assert_eq!(cut("Test Sports Eastern", 100.0), "Test Spo..");
    }

    #[test]
    fn only_a_cut_name_costs_a_measure() {
        let measures = std::cell::Cell::new(0);
        for (width, expected) in [(500.0, 0), (200.0, 2)] {
            measures.set(0);
            fit_keeping_ending(
                "Test Sports Network East HD",
                width,
                |text, width| fonts::two_dots(text, width, |s| s.chars().count() as f32 * 10.0),
                |s| {
                    measures.set(measures.get() + 1);
                    s.chars().count() as f32 * 10.0
                },
            );
            assert_eq!(measures.get(), expected, "{width}");
        }
    }
}
