//! Feature-local Sports Hub presenter model and typed actions.

#[cfg(feature = "mixed-screens")]
pub(crate) mod pilot;

use iptv_core::sports::EventKey;
use iptv_presentation::sports::GroupKey;

use crate::stores::sports::{Pane, SportsControl, SportsStore};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Back,
    ToggleScores,
    SelectGroup(GroupKey),
    ActivateEvent(EventKey),
    Control(SportsControl),
}

#[derive(Clone, Copy)]
pub(crate) struct Model {
    pub(super) store: SportsStore,
}

impl Model {
    pub(crate) fn mount(store: SportsStore) -> Self {
        Self { store }
    }

    pub(crate) fn visible(self) -> bool {
        self.store.is_open()
            && !matches!(
                self.store.pane(),
                Pane::StartOver(..) | Pane::FixtureConsent(_)
            )
    }

    /// Applies one typed action using the store's live policy.
    /// Returns `false` when a stale event or control is no longer valid in the active view.
    pub(crate) fn apply(self, action: Action) -> bool {
        match action {
            Action::Back => self.store.back(),
            Action::ToggleScores => {
                self.store.control(SportsControl::Scores);
                true
            }
            Action::SelectGroup(group) => {
                self.store.select_group(group);
                true
            }
            Action::ActivateEvent(key) => {
                let group = self.store.focus().group;
                let still_listed = self
                    .store
                    .group_events(&group)
                    .iter()
                    .any(|event| event.key == key);
                if !still_listed || !self.store.focus_event(None, &key) {
                    return false;
                }
                self.store.control(SportsControl::Next(key));
                true
            }
            Action::Control(control) => {
                if !self.store.controls().contains(&control) {
                    return false;
                }
                self.store.control(control);
                true
            }
        }
    }
}
