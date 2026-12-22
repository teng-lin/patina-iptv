//! Feature-local model for the Guide Inspect mixed-pilot panel.
//!
//! Owns all [`GuideInspectStore`] access so the NSH transport only handles
//! versioned display frames and typed action indices.

use nsh_core::prelude::Memo;

use crate::stores::guide_inspect::GuideInspectStore;

pub(crate) mod pilot;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Close,
    Back,
}

#[derive(Clone, Copy)]
pub(crate) struct Model {
    pub(super) store: GuideInspectStore,
    pub(super) covered: Memo<bool>,
    pub(super) back_controls: Memo<bool>,
}

impl Model {
    pub(crate) fn mount(
        store: GuideInspectStore,
        covered: Memo<bool>,
        back_controls: Memo<bool>,
    ) -> Self {
        Self {
            store,
            covered,
            back_controls,
        }
    }

    pub(crate) fn visible(self) -> bool {
        self.store.is_open()
    }

    pub(crate) fn interactive(self) -> bool {
        self.store.is_open() && !self.covered.get()
    }

    pub(crate) fn apply(self, action: Action) {
        if !self.interactive() {
            return;
        }
        match action {
            Action::Close => self.store.close(),
            Action::Back => {
                self.store.back();
            }
        }
    }
}
