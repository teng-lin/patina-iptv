//! Shared display and actions for the favorites editor chrome.

use crate::kit::{
    facts::TouchHook,
    i18n::{tr, trf},
};
use crate::stores::favorites_editor::{FavoritesEditorStore, Interaction};
use nsh_core::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Control {
    AddAll,
    AskRemove,
    Done,
    Cancel,
    ConfirmRemove,
}

pub(crate) const TOOLBAR: [Control; 3] = [Control::AddAll, Control::AskRemove, Control::Done];
pub(crate) const CONFIRMATION: [Control; 2] = [Control::Cancel, Control::ConfirmRemove];

impl Control {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::AddAll => tr("Add all"),
            Self::AskRemove | Self::ConfirmRemove => tr("Remove all"),
            Self::Done => tr("Done"),
            Self::Cancel => tr("Cancel"),
        }
    }

    pub(crate) fn is_confirmation(self) -> bool {
        matches!(self, Self::Cancel | Self::ConfirmRemove)
    }

    pub(crate) fn focused(self, store: FavoritesEditorStore) -> bool {
        if self.is_confirmation() {
            store.clear_confirmation() == Some(self == Self::ConfirmRemove)
        } else {
            store
                .focused_control()
                .and_then(|index| TOOLBAR.get(index))
                .is_some_and(|&control| control == self)
        }
    }

    pub(crate) fn dispatch(
        self,
        store: FavoritesEditorStore,
        state: Interaction,
        touch: TouchHook,
        available: impl Fn() -> bool,
    ) {
        let current = || {
            untracked(|| {
                store.interaction() == Some(state)
                    && state.confirming == self.is_confirmation()
                    && available()
            })
        };
        if !current() {
            return;
        }
        touch.notify();
        if current() {
            match self {
                Self::AddAll => store.set_group(),
                Self::AskRemove => store.request_clear(),
                Self::Done => store.close(),
                Self::Cancel => store.resolve_clear(false),
                Self::ConfirmRemove => store.resolve_clear(true),
            }
        }
    }
}

pub(crate) fn title(store: FavoritesEditorStore) -> String {
    store.header().map_or_else(String::new, |h| {
        let group = crate::kit::i18n::group_label(h.group);
        trf(
            "Favorites · {group} · {starred} of {total}",
            &[
                ("group", group.as_str().into()),
                ("starred", h.starred.into()),
                ("total", h.total.into()),
            ],
        )
    })
}

pub(crate) fn hint(keys_shown: bool) -> &'static str {
    if keys_shown {
        tr("OK add or remove   ▲ toolbar above first channel   ▶ add all in this list   Back done")
    } else {
        tr("Tap a channel to add or remove it")
    }
}

pub(crate) fn confirmation_title() -> &'static str {
    tr("Remove all favorites in this list?")
}

pub(crate) fn confirmation_message() -> &'static str {
    tr("Only channels in this list will be removed from favorites.")
}

#[cfg(feature = "mixed-screens")]
pub(crate) mod pilot {
    use super::*;

    #[derive(Clone, Copy)]
    pub(crate) struct Model {
        pub(crate) store: FavoritesEditorStore,
        pub(crate) touch: TouchHook,
        pub(crate) covered: Memo<bool>,
        pub(crate) header: Memo<bool>,
        pub(crate) menu: Memo<bool>,
        pub(crate) layout: Memo<Layout>,
    }

    #[derive(Clone, Copy, Debug, PartialEq)]
    pub(crate) struct Layout {
        pub(crate) scale: f32,
        pub(crate) keys_shown: bool,
        pub(crate) title: f32,
        pub(crate) body: f32,
        pub(crate) caption: f32,
        pub(crate) button: f32,
    }

    #[derive(Clone, Debug, PartialEq)]
    pub(crate) struct Paint {
        pub(crate) title: String,
        pub(crate) hint: &'static str,
        pub(crate) toolbar: Vec<Button>,
        pub(crate) confirmation: Option<Confirmation>,
        pub(crate) layout: Layout,
    }

    #[derive(Clone, Debug, PartialEq)]
    pub(crate) struct Confirmation {
        pub(crate) title: &'static str,
        pub(crate) message: &'static str,
        pub(crate) buttons: Vec<Button>,
    }

    #[derive(Clone, Copy, Debug, PartialEq)]
    pub(crate) struct Button {
        pub(crate) control: Control,
        pub(crate) label: &'static str,
        pub(crate) focused: bool,
    }

    #[derive(Clone, Copy, PartialEq)]
    pub(crate) struct Actions {
        interaction: Interaction,
        available: bool,
    }

    impl Actions {
        pub(crate) fn offers(self, control: Control) -> bool {
            self.available && self.interaction.confirming == control.is_confirmation()
        }
    }

    impl Model {
        pub(crate) fn visible(self) -> bool {
            self.store.is_open() && (self.header.get() || self.menu.get())
        }

        pub(crate) fn paint(self) -> Option<Paint> {
            let mode = self.store.interaction()?;
            let layout = self.layout.get();
            let button = |control: Control| Button {
                control,
                label: control.label(),
                focused: layout.keys_shown && control.focused(self.store),
            };
            Some(Paint {
                title: title(self.store),
                hint: hint(layout.keys_shown),
                toolbar: TOOLBAR.map(button).to_vec(),
                confirmation: mode.confirming.then(|| Confirmation {
                    title: confirmation_title(),
                    message: confirmation_message(),
                    buttons: CONFIRMATION.map(button).to_vec(),
                }),
                layout,
            })
        }

        pub(crate) fn actions(self) -> Option<Actions> {
            let interaction = self.store.interaction()?;
            Some(Actions {
                interaction,
                available: !self.covered.get() && self.slot(interaction.confirming),
            })
        }

        pub(crate) fn dispatch(self, control: Control, actions: Actions) {
            control.dispatch(self.store, actions.interaction, self.touch, || {
                actions.offers(control)
                    && !self.covered.get()
                    && self.slot(control.is_confirmation())
            });
        }

        fn slot(self, confirming: bool) -> bool {
            if confirming {
                self.menu.get()
            } else {
                self.header.get()
            }
        }
    }
}
