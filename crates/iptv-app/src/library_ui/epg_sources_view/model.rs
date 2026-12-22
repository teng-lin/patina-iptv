//! Feature-local model for the Guide Sources mixed-screens panel.
//!
//! Owns all [`EpgSourcesStore`] access so the NSH transport only handles
//! versioned display frames and typed action indices.

use iptv_epg::FeedId;
use iptv_presentation::library::epg_sources::{Act, Layer};
use nsh_core::prelude::Memo;

use crate::stores::epg_sources::EpgSourcesStore;

pub(crate) mod pilot;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Close,
    DismissSheet,
    Act(FeedId, Act),
    Shift(FeedId, i32),
    ConfirmRemove(FeedId, bool),
    ConfirmClear(bool),
}

#[derive(Clone, Copy)]
pub(crate) struct Model {
    pub(super) store: EpgSourcesStore,
    pub(super) covered: Memo<bool>,
    pub(super) back_controls: Memo<bool>,
    pub(super) keys_shown: Memo<bool>,
}

impl Model {
    pub(crate) fn mount(
        store: EpgSourcesStore,
        covered: Memo<bool>,
        back_controls: Memo<bool>,
        keys_shown: Memo<bool>,
    ) -> Self {
        Self {
            store,
            covered,
            back_controls,
            keys_shown,
        }
    }

    pub(crate) fn visible(self) -> bool {
        self.store.is_open()
    }

    pub(crate) fn interactive(self) -> bool {
        self.store.is_open()
            && !self.covered.get()
            && !self.store.view().is_some_and(|v| v.editing_kind.is_some())
    }

    pub(crate) fn apply(self, action: Action) {
        if !self.interactive() {
            return;
        }
        let Some(view) = self.store.view() else {
            return;
        };
        match action {
            Action::Close => {
                if view.layer == Layer::List {
                    self.store.close();
                }
            }
            Action::DismissSheet => {
                if matches!(
                    view.layer,
                    Layer::Actions { .. } | Layer::Confirm { .. } | Layer::Clear { .. }
                ) {
                    self.store.dismiss_sheet();
                }
            }
            Action::Act(feed, act) => {
                if matches!(view.layer, Layer::Actions { feed: active, .. } if active == feed) {
                    self.store.act(feed, act);
                }
            }
            Action::Shift(feed, dir) => {
                if matches!(view.layer, Layer::Actions { feed: active, .. } if active == feed) {
                    self.store.shift(feed, dir);
                }
            }
            Action::ConfirmRemove(feed, remove) => {
                if matches!(view.layer, Layer::Confirm { feed: active, .. } if active == feed) {
                    self.store.confirm_remove(feed, remove);
                }
            }
            Action::ConfirmClear(confirm) => {
                if matches!(view.layer, Layer::Clear { .. }) {
                    self.store.confirm_clear(confirm);
                }
            }
        }
    }
}
