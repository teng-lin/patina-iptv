//! Feature-local Sports Hub presenter model and typed actions.

#[cfg(feature = "mixed-screens")]
pub(crate) mod pilot;

use iptv_core::sports::EventKey;
use iptv_presentation::sports::{GroupKey, RowKey};
use nsh_core::prelude::{Memo, computed};

use crate::stores::sports::{Pane, SportsControl, SportsStore};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Back,
    SelectGroup(GroupKey),
    OpenGroupOptions(GroupKey),
    ActivateEvent { row: Option<RowKey>, key: EventKey },
    OpenEventDetails { row: Option<RowKey>, key: EventKey },
    Control(SportsControl),
}

#[derive(Clone, Copy)]
pub(crate) struct Model {
    pub(super) store: SportsStore,
    covered: Memo<bool>,
    slot_present: Memo<bool>,
    agenda: Memo<bool>,
}

impl Model {
    pub(crate) fn mount(store: SportsStore, covered: Memo<bool>, slot_present: Memo<bool>) -> Self {
        Self {
            store,
            covered,
            slot_present,
            // The bridge reads frames outside the window's reactive owner.
            agenda: computed(crate::kit::layout::sports_agenda),
        }
    }

    /// Whether TSX Sports chrome is available and the hub is open
    /// outside its internal modal dialog.
    /// Used for slot/fallback selection so external overlays do not switch renderers.
    pub(crate) fn host_eligible(self) -> bool {
        self.slot_present.get()
            && self.store.is_open()
            && !matches!(
                self.store.pane(),
                Pane::StartOver(..) | Pane::FixtureConsent(_)
            )
    }

    /// Whether the TSX chrome is uncovered and eligible to project or accept commands.
    pub(crate) fn visible(self) -> bool {
        !self.covered.get() && self.host_eligible()
    }

    fn event_in_current_group(self, key: &EventKey) -> bool {
        let group = self.store.focus().group;
        self.store
            .group_events(&group)
            .iter()
            .any(|event| &event.key == key)
    }

    /// Applies one typed action using the store's live policy.
    /// Returns `false` when the panel is covered/modal or a stale event/group/control is no longer valid.
    pub(crate) fn apply(self, action: Action) -> bool {
        if !self.visible() {
            return false;
        }
        match action {
            Action::Back => self.store.back(),
            Action::SelectGroup(group) => {
                if !self.store.groups().contains(&group) {
                    return false;
                }
                self.store.select_group(group);
                true
            }
            Action::OpenGroupOptions(group) => {
                self.store.open_group_options(group);
                true
            }
            Action::ActivateEvent { row, key } => {
                if !self.event_in_current_group(&key) || !self.store.focus_event(row.as_ref(), &key)
                {
                    return false;
                }
                self.store.key(iptv_nav::Action::Select);
                true
            }
            Action::OpenEventDetails { row, key } => {
                if !self.event_in_current_group(&key) || !self.store.focus_event(row.as_ref(), &key)
                {
                    return false;
                }
                self.store.show_details(key, false);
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
