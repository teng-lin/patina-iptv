//! The navigation rail left of the groups column, on the panel color: icons while the groups
//! have the focus, icons with labels while it has the focus itself. Items
//! open their screens (`iptv_presentation::browse`); the focused item uses
//! the guide's light focus pill. Left from the groups lands on Search. The icons
//! are our own simple line drawings.

use iptv_presentation::browse::RailItem;
use iptv_presentation::guide::Pane;
use nsh_core::prelude::*;

use crate::kit::facts::{Kit, TouchHook};
pub(crate) use crate::kit::navigation_rail::RAIL_W;
use crate::kit::navigation_rail::{self, ITEM_H, ItemState, RAIL_OPEN_W, item_button};
use crate::kit::scale::Scale;
use crate::kit::ui_kit::FocusScroll;
use crate::stores::guide::{GuideCommand, GuideStore};

#[cfg(feature = "mixed-screens")]
mod model;
#[cfg(feature = "mixed-screens")]
pub(crate) use model::{ActionState, Model, RailFrame};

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
    navigation_rail::item_height(available.max(0.0), &(hooks.rail_items)(), expanded(store))
}

/// The rail's width now (0 while the guide has the focus).
pub(crate) fn width(store: GuideStore) -> f32 {
    match store.focus().layout_pane() {
        Pane::Guide | Pane::Preview => 0.0,
        #[cfg(feature = "mixed-screens")]
        Pane::Groups if crate::wiring::navigation::guide_backdrop() => 0.0,
        Pane::Groups => RAIL_W,
        Pane::Rail => RAIL_W + (RAIL_OPEN_W - RAIL_W) * crate::kit::scale::now(),
    }
}

pub(super) fn sports_focused(store: GuideStore) -> bool {
    let focus = store.focus();
    focus.pane == Pane::Rail && focus.rail == RailItem::Sports
}

fn expanded(store: GuideStore) -> bool {
    store.focus().layout_pane() == Pane::Rail
}

fn focused(store: GuideStore, kit: Kit, item: RailItem) -> bool {
    let focus = store.focus();
    focus.pane == Pane::Rail
        && focus.rail == item
        && expanded(store)
        && (kit.keys_shown() || item == RailItem::Sports)
}

// This rail is beside the Live TV guide. The cursor can rest on another
// destination without selecting it.
fn selected(item: RailItem) -> bool {
    item == RailItem::Tv
}

fn index(store: GuideStore, item: RailItem) -> Option<usize> {
    (store.hooks().rail_items)().iter().position(|&i| i == item)
}

fn activate(store: GuideStore, item: RailItem) {
    if let Some(i) = index(store, item) {
        (store.hooks().tap_rail)(i);
    }
}

fn item_view(
    store: GuideStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    item: RailItem,
    list: Option<FocusScroll>,
) -> View {
    let row = item_button(
        kit,
        touch,
        size,
        item,
        ItemState {
            visible: move || index(store, item).is_some(),
            expanded: move || expanded(store),
            focused: move || focused(store, kit, item) && index(store, item).is_some(),
            selected: move || selected(item),
            height: move || item_height(store),
        },
        move || activate(store, item),
    );
    match list {
        Some(list) => list.control(row, move || {
            focused(store, kit, item) && index(store, item).is_some()
        }),
        None => row,
    }
}

/// The rail: top items, then Playlists and Settings at the bottom.
pub(crate) fn column(store: GuideStore, kit: Kit, touch: TouchHook) -> impl IntoElement {
    let size = Scale::new();
    column_frame(store, kit)
        .child(when(
            || !navigation_rail::scrolls(),
            move || native_part(store, kit, touch, size, false, None),
        ))
        .child(
            when(navigation_rail::scrolls, move || {
                let list = FocusScroll::new();
                list.view()
                    .flex_1()
                    .child(native_part(store, kit, touch, size, false, Some(list)))
            })
            .otherwise(|| view().flex_1()),
        )
        .child(native_part(store, kit, touch, size, true, None))
}

#[cfg(feature = "mixed-screens")]
pub(crate) fn mixed_column(
    store: GuideStore,
    kit: Kit,
    touch: TouchHook,
    slot: Prop<Option<Slot>>,
    can_press: impl Fn() -> bool + Copy + 'static,
    full: impl Fn() -> bool + Copy + 'static,
    bind: impl Fn(Model) + Copy + 'static,
) -> impl IntoElement {
    when(
        move || slot.get().is_some(),
        move || {
            bind(Model::mount(store, kit, can_press, full));
            column_frame(store, kit).child(slot.place(|s| s))
        },
    )
    .otherwise(move || column(store, kit, touch))
}

fn column_frame(store: GuideStore, kit: Kit) -> View {
    let hooks = store.hooks();
    let retain_items = hooks.rail_items.clone();
    effect(move || {
        let items = retain_items();
        if !items.contains(&store.focus_untracked().rail) {
            store.command(GuideCommand::RetainRail(items));
        }
    });
    let pointer_events = hooks.guide_chrome_pointer_events.clone();
    let surface_bg = hooks.surface_bg.clone();
    view()
        .test_id("navigation-rail")
        .pointer_events(move || pointer_events())
        .accessibility_elements_hidden(move || width(store) == 0.0)
        .w(move || px(width(store)))
        .overflow_hidden()
        .py(px(8.0))
        .pb_safe_area()
        .bg(move || {
            surface_bg({
                #[cfg(feature = "mixed-screens")]
                if crate::wiring::navigation::guide_backdrop() {
                    return rgb(0x101117);
                }
                kit.with_theme(|t| t.background.panel)
            })
        })
}

fn native_part(
    store: GuideStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    bottom: bool,
    list: Option<FocusScroll>,
) -> View {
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
        .map(move |item| item_view(store, kit, touch, size, item, list)),
    )
}

#[cfg(test)]
mod tests {
    use crate::kit::navigation_rail::{ITEM_MARGIN, item_height_for};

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
