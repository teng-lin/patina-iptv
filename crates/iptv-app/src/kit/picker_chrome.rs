//! Shared display facts and native placement for the two picker views.
use nsh_core::prelude::*;

#[derive(Clone, Default, Debug, PartialEq, JsObject)]
pub struct PickerAction {
    pub action: u32,
    pub title: String,
    pub detail: String,
    pub current: bool,
    pub focused: bool,
    pub disabled: bool,
}

#[derive(Clone, Default, Debug, PartialEq, JsObject)]
pub struct PickerChromeFrame {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub open: bool,
    pub scale: f32,
    pub text_scale: f32,
    pub accent: String,
    pub title: String,
    pub info: String,
    pub hint: String,
    pub current_label: String,
    pub actions: Vec<PickerAction>,
}

impl PickerChromeFrame {
    pub(crate) fn paint_key_focus(&mut self, keys_shown: bool) {
        if !keys_shown {
            for action in &mut self.actions {
                action.focused = false;
            }
        }
    }
}

// Identity and query remain private to Rust, even when their display labels
// are identical. Neither arbitrary row indices nor channel ids cross JS.
#[derive(Clone, PartialEq)]
pub(crate) struct Projection {
    pub(crate) identity: u64,
    pub(crate) query: String,
    pub(crate) frame: PickerChromeFrame,
}

impl Projection {
    pub(crate) fn action(&self, action: u32) -> Option<u32> {
        self.frame
            .actions
            .iter()
            .find(|item| item.action == action && !item.disabled)
            .map(|item| item.action)
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Slots {
    pub title: Prop<Option<Slot>>,
    pub actions: Prop<Option<Slot>>,
}

impl Slots {
    pub(crate) fn present(self) -> bool {
        self.title.get().is_some() && self.actions.get().is_some()
    }
}
