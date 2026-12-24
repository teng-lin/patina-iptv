//! The Guide rail's mounted projection. Rust keeps destination identity and
//! resolves the current list index before dispatching the existing tap.

use nsh_core::prelude::*;

use super::{GuideStore, Kit, RailItem, Scale, activate, expanded, focused, item_height, selected};
use crate::kit::navigation_rail::{ITEMS, RailFrame};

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
        let item = *ITEMS.get(action as usize)?;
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
        let frame = computed(move || RailFrame {
            can_navigate: actions.get().can_navigate,
            ..RailFrame::of(
                kit,
                size,
                &(store.hooks().rail_items)(),
                expanded(store),
                item_height(store),
                |item| focused(store, kit, item),
                selected,
            )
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
