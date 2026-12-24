//! The Guide rail's mounted projection. Rust keeps destination identity and
//! resolves the current list index before dispatching the existing tap.

use nsh_core::{element::ImageSrc, prelude::*};

use super::{GuideStore, Kit, RailItem, Scale, activate, expanded, focused, item_height, selected};
use crate::kit::navigation_rail::{self, ICON, ITEM_GAP, ITEM_MARGIN, ITEM_PADDING};

#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct RailRow {
    pub action: u32,
    pub label: String,
    pub icon: ImageSrc,
    pub bottom: bool,
    pub selected: bool,
    pub color: String,
    pub background: String,
    pub height: f32,
    pub side_margin: f32,
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct RailFrame {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub destination: u32,
    pub can_navigate: bool,
    pub expanded: bool,
    pub gap: f32,
    pub margin: f32,
    pub padding: f32,
    pub radius: f32,
    pub icon_size: f32,
    pub text_size: f32,
    pub font_family: String,
    pub rows: Vec<RailRow>,
}

// Command IDs stay attached to destinations when the available list changes.
const DESTINATIONS: [RailItem; 9] = [
    RailItem::Search,
    RailItem::Tv,
    RailItem::Sports,
    RailItem::Continue,
    RailItem::Recent,
    RailItem::Movies,
    RailItem::Shows,
    RailItem::Recordings,
    RailItem::Settings,
];

#[derive(Clone, PartialEq)]
pub(crate) struct ActionState {
    items: Vec<RailItem>,
    can_press: bool,
    can_navigate: bool,
}

impl ActionState {
    pub(crate) fn can_press(&self) -> bool {
        self.can_press
    }

    #[cfg(feature = "mixed-screens")]
    pub(crate) fn can_navigate(&self) -> bool {
        self.can_navigate
    }

    pub(crate) fn destination(&self, action: u32, shortcut: bool) -> Option<RailItem> {
        let allowed = if shortcut {
            self.can_navigate
        } else {
            self.can_press
        };
        let item = *DESTINATIONS.get(action as usize)?;
        (allowed && self.items.contains(&item)).then_some(item)
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Model {
    store: GuideStore,
    frame: Memo<RailFrame>,
    actions: Memo<ActionState>,
}

impl Model {
    pub(crate) fn mount(
        store: GuideStore,
        kit: Kit,
        can_press: impl Fn() -> bool + Copy + 'static,
        full: impl Fn() -> bool + Copy + 'static,
    ) -> Self {
        let size = Scale::new();
        // Layout, locale and theme must be read inside the mounted window.
        let actions = computed(move || ActionState {
            items: (store.hooks().rail_items)(),
            can_press: can_press() && super::width(store) > 0.0,
            can_navigate: can_press() && full(),
        });
        let frame = computed(move || {
            let expanded = expanded(store);
            let height = item_height(store);
            let items = (store.hooks().rail_items)();
            let rows = items
                .iter()
                .copied()
                .map(|item| {
                    let action = DESTINATIONS
                        .iter()
                        .position(|&destination| destination == item)
                        .expect("rail destination has a command ID");
                    let selected = selected(item);
                    let focused = focused(store, kit, item);
                    let color = navigation_rail::item_color(kit, focused, selected);
                    let touch = navigation_rail::touch_sports(item, expanded);
                    RailRow {
                        action: action as u32,
                        label: navigation_rail::label(item).to_owned(),
                        icon: navigation_rail::icon(item),
                        bottom: item.at_bottom(),
                        selected,
                        color: format!("#{:08x}", u32::from(color)),
                        background: if focused {
                            format!("#{:06x}", crate::theme::FOCUSED_CELL)
                        } else {
                            "transparent".to_owned()
                        },
                        height: navigation_rail::button_height(height, touch),
                        side_margin: navigation_rail::side_margin(touch),
                    }
                })
                .collect();
            RailFrame {
                can_navigate: actions.get().can_navigate,
                expanded,
                gap: size.px(ITEM_GAP).0,
                margin: ITEM_MARGIN,
                padding: ITEM_PADDING,
                radius: crate::theme::RADIUS,
                icon_size: height.min(ICON),
                text_size: navigation_rail::text_size(size, height).0,
                font_family: crate::kit::fonts::SANS.to_owned(),
                rows,
                ..RailFrame::default()
            }
        });
        Self {
            store,
            frame,
            actions,
        }
    }

    pub(crate) fn frame(self) -> RailFrame {
        self.frame.get()
    }

    pub(crate) fn actions(self) -> ActionState {
        self.actions.get()
    }

    pub(crate) fn activate(self, item: RailItem) {
        activate(self.store, item);
    }
}
