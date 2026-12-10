//! The navigation rail left of the groups column, on the panel color: icons while the groups
//! have the focus, icons with labels while it has the focus itself. Items
//! open their screens (`iptv_presentation::browse`); the focused item uses
//! the guide's light focus pill. Left from the groups lands on Search. The icons
//! are our own simple line drawings.

use crate::kit::i18n::tr;

use iptv_presentation::browse::RailItem;
use iptv_presentation::guide::Pane;
use nsh_core::element::ImageSrc;
use nsh_core::prelude::*;

use crate::kit::facts::{Kit, TouchHook};
use crate::kit::fonts::LIST_ITEM;
use crate::kit::scale::Scale;
use crate::stores::guide::{GuideCommand, GuideStore};
use crate::theme::{FOCUSED_CELL, FOCUSED_TEXT, RADIUS, TEXT_SECONDARY_ALPHA};
use crate::tint;

const WHITE: u32 = 0xFFFFFF;
/// Width with icons only, and with labels.
pub const RAIL_W: f32 = 56.0;
const RAIL_OPEN_W: f32 = 248.0;
const ITEM_H: f32 = 44.0;
const ICON: f32 = 22.0;
const ITEM_MARGIN: f32 = 2.0;

fn item_height_for(available: f32, count: usize) -> f32 {
    let count = count.max(1) as f32;
    (available / count - ITEM_MARGIN * 2.0).clamp(0.0, ITEM_H)
}

fn item_height(store: GuideStore) -> f32 {
    // Background recorder startup can mount the main window while it has no
    // surface. Keep the rail's hit targets usable when that window is shown.
    if crate::kit::viewport::size().height.0 <= 0.0 {
        return ITEM_H;
    }
    let hooks = store.hooks();
    let inset = safe_area();
    let available = crate::kit::viewport::size().height.0
        - (hooks.guide_header)().height
        - inset.top.0
        - inset.bottom.0
        - 16.0;
    item_height_for(available.max(0.0), (hooks.rail_items)().len())
}

/// The rail's width now (0 while the guide has the focus).
pub(crate) fn width(store: GuideStore) -> f32 {
    match store.focus().layout_pane() {
        Pane::Guide | Pane::Preview => 0.0,
        Pane::Groups => RAIL_W,
        Pane::Rail => RAIL_W + (RAIL_OPEN_W - RAIL_W) * crate::kit::scale::now(),
    }
}

fn label(item: RailItem) -> &'static str {
    match item {
        RailItem::Search => tr("Search"),
        RailItem::Tv => tr("Live TV"),
        RailItem::Sports => tr("Sports"),
        RailItem::Continue => tr("Continue watching"),
        RailItem::Recent => tr("Recently added"),
        RailItem::Movies => tr("Movies"),
        RailItem::Shows => tr("Shows"),
        RailItem::Recordings => tr("Recordings"),
        RailItem::Settings => tr("Settings"),
    }
}

/// A 24-unit line drawing in the text color.
pub(crate) fn icon(item: RailItem) -> ImageSrc {
    crate::kit::ui_kit::icons::rail(item)
}

pub(super) fn sports_focused(store: GuideStore) -> bool {
    let focus = store.focus();
    focus.pane == Pane::Rail && focus.rail == RailItem::Sports
}

fn item_view(
    store: GuideStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    item: RailItem,
) -> impl IntoElement {
    // Its place in the rail now (discovery shelves follow imported VOD).
    let index = move || (store.hooks().rail_items)().iter().position(|&i| i == item);
    let open = move || store.focus().layout_pane() == Pane::Rail;
    let focused = move || {
        let focus = store.focus();
        open()
            && (kit.keys_shown() || item == RailItem::Sports)
            && index().is_some()
            && focus.pane == Pane::Rail
            && focus.rail == item
    };
    let color = move || {
        if focused() {
            rgb(FOCUSED_TEXT)
        } else if item == RailItem::Tv && !sports_focused(store) {
            rgb(kit.with_theme(|t| t.accent.light))
        } else {
            tint(WHITE, TEXT_SECONDARY_ALPHA)
        }
    };
    view()
        .role(AccessibilityRole::Tab)
        .accessibility_elements_hidden(move || index().is_none())
        .accessibility_state(move || AccessibilityState {
            selected: if sports_focused(store) {
                item == RailItem::Sports
            } else {
                item == RailItem::Tv
            },
            ..Default::default()
        })
        .h(move || {
            px(if index().is_some() {
                item_height(store)
            } else {
                0.0
            })
        })
        .mx(px(6.0))
        .my(move || px(if index().is_some() { ITEM_MARGIN } else { 0.0 }))
        .px(px(11.0))
        .flex_row()
        .items_center()
        .gap(move || size.px(10.0))
        .rounded(px(RADIUS))
        .overflow_hidden()
        .bg(move || {
            if focused() {
                rgb(FOCUSED_CELL)
            } else {
                tint(WHITE, 0)
            }
        })
        // Its name even while the rail shows the icons only (VoiceOver,
        // TalkBack, tests).
        .label(move || label(item))
        .on_press(move || {
            touch.notify();
            if let Some(i) = index() {
                (store.hooks().tap_rail)(i);
            }
        })
        .child(
            svg(icon(item))
                .size(move || px(item_height(store).min(ICON)))
                .flex_shrink_0()
                .text_color(color),
        )
        .child(
            text(move || label(item))
                .flex_1()
                .number_of_lines(1)
                .text_overflow(nsh_core::EllipsizeMode::Tail)
                .font_family(crate::kit::fonts::SANS)
                .accessibility_elements_hidden(move || !open())
                .opacity(move || if open() { 1.0_f32 } else { 0.0 })
                .text_size(move || {
                    let room = item_height(store) * 0.8 / font_scale().max(1.0);
                    px(size.text_px(LIST_ITEM).0.min(room))
                })
                .text_color(color),
        )
}

/// The rail: top items, then Playlists and Settings at the bottom.
pub(crate) fn column(store: GuideStore, kit: Kit, touch: TouchHook) -> impl IntoElement {
    let size = Scale::new();
    let hooks = store.hooks();
    let retain_items = hooks.rail_items.clone();
    effect(move || {
        let items = retain_items();
        if !items.contains(&store.focus_untracked().rail) {
            store.command(GuideCommand::RetainRail(items));
        }
    });
    let part = move |bottom: bool| {
        view().children(
            iptv_presentation::browse::rail_items_with_sports(
                iptv_presentation::browse::VodAvailability {
                    shown: true,
                    any: true,
                    live_only: false,
                },
                true,
            )
            .into_iter()
            .filter(move |i| i.at_bottom() == bottom)
            .map(move |item| item_view(store, kit, touch, size, item)),
        )
    };
    let pointer_events = hooks.guide_chrome_pointer_events.clone();
    let surface_bg = hooks.surface_bg.clone();
    view()
        .test_id("navigation-rail")
        .pointer_events(move || pointer_events())
        .w(move || px(width(store)))
        .overflow_hidden()
        .py(px(8.0))
        .pb_safe_area()
        .bg(move || surface_bg(kit.with_theme(|t| t.background.panel)))
        .child(part(false))
        .child(view().flex_1())
        .child(part(true))
}

#[cfg(test)]
mod tests {
    use super::{ITEM_MARGIN, item_height_for};

    #[test]
    fn rail_rows_shrink_to_keep_bottom_actions_in_a_tv_height() {
        assert_eq!(item_height_for(346.0, 8), 39.25);
        assert!((item_height_for(346.0, 10) - 30.6).abs() < 0.001);
        assert_eq!(item_height_for(500.0, 8), 44.0);
        let short = item_height_for(201.0, 10);
        assert!((short - 16.1).abs() < 0.001);
        assert!(short + ITEM_MARGIN * 2.0 <= 201.0 / 10.0);
    }

    #[test]
    fn a_short_windows_header_leaves_the_rail_its_items() {
        // The guide header's minimum grows it in short windows, but never
        // so far that the rail's items lose their height (as
        // `item_height` measures the room under the header).
        for (w, h, font) in [
            (480.0, 180.0, 1.3),
            (480.0, 240.0, 1.0),
            (480.0, 300.0, 1.3),
            (960.0, 200.0, 1.0),
        ] {
            let header = crate::kit::layout::GuideHeader::of(w, h, 0.8, font).height;
            let item = item_height_for((h - header - 16.0).max(0.0), 8);
            assert!(item > 0.0, "{w}x{h} at {font}: header {header}");
        }
    }
}
