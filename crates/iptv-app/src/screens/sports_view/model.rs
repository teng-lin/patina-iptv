//! Feature-local Sports Hub presenter model and typed actions.

#[cfg(feature = "mixed-screens")]
pub(crate) mod pilot;

use iptv_core::sports::EventKey;
use iptv_presentation::browse::RailItem;
use iptv_presentation::sports::{GroupKey, RowKey};
use nsh_core::TouchPhase;
use nsh_core::prelude::{Memo, Stored, computed, stored};
use std::rc::Rc;

use crate::kit::facts::Kit;
use crate::kit::layout::GuideHeader;
use crate::kit::play_signal::ReturnTarget;
use crate::kit::scale::Scale;
use crate::stores::sports::{Pane, SportsControl, SportsStore};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Back,
    Home,
    ReturnToPlayer(ReturnTarget),
    ChooseDestination(RailItem),
    SelectGroup(GroupKey),
    SelectTime(crate::stores::sports::SpotlightTime),
    OpenGroupOptions(GroupKey),
    FocusEvent { row: RowKey, key: EventKey },
    ActivateEvent { row: Option<RowKey>, key: EventKey },
    OpenEventDetails { row: Option<RowKey>, key: EventKey },
    Control(SportsControl),
    Dialog(super::dialog::Question, usize),
}

pub(crate) struct WideChrome {
    pub(crate) kit: Kit,
    pub(crate) size: Scale,
    pub(crate) layout: Rc<dyn Fn() -> GuideHeader>,
    pub(crate) playing: Rc<dyn Fn() -> bool>,
    pub(crate) target: Rc<dyn Fn() -> Option<ReturnTarget>>,
    pub(crate) label: Rc<dyn Fn() -> String>,
    pub(crate) has_fixture: bool,
    pub(crate) dialog_height: Memo<Option<f32>>,
}

/// How far sideways a touch may slip and still be a tap.
const PAN_SLOP: f32 = 8.0;

/// Whether the touch on a drawn hub became a sideways pan. Android ends one
/// that stays inside a card with a press or a long press, and a package's
/// card has no event to tell it from a tap.
#[derive(Clone, Copy, Default)]
struct Touch {
    from: f32,
    panned: bool,
    lifted: bool,
}

#[derive(Clone, Copy)]
pub(crate) struct Pan(Stored<Touch>);

impl Pan {
    pub(super) fn new() -> Self {
        Self(stored(Touch::default()))
    }

    /// Follows one finger, at `x` in the window.
    pub(crate) fn follow(self, phase: TouchPhase, x: f32) {
        self.0.with(|touch| match phase {
            TouchPhase::Start => {
                *touch = Touch {
                    from: x,
                    ..Touch::default()
                }
            }
            TouchPhase::Move => {
                touch.panned |= (x - touch.from).abs() > PAN_SLOP;
            }
            TouchPhase::End => touch.lifted = true,
            // The platform took the touch, so no press follows.
            _ => *touch = Touch::default(),
        });
    }

    /// Whether the pan made this action. The press after the lift is its
    /// last; a key or a screen reader may act next without a touch.
    fn took(self) -> bool {
        self.0.with(|touch| {
            let took = touch.panned;
            if touch.lifted {
                *touch = Touch::default();
            }
            took
        })
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Model {
    pub(super) store: SportsStore,
    covered: Memo<bool>,
    slot_present: Memo<bool>,
    agenda: Memo<bool>,
    pub(super) wide: Option<Stored<WideChrome>>,
    pub(crate) pan: Pan,
}

impl Model {
    #[cfg(test)]
    pub(crate) fn mount(store: SportsStore, covered: Memo<bool>, slot_present: Memo<bool>) -> Self {
        Self {
            store,
            covered,
            slot_present,
            // The bridge reads frames outside the window's reactive owner.
            agenda: computed(crate::kit::layout::sports_agenda),
            wide: None,
            pan: Pan::new(),
        }
    }

    pub(crate) fn mount_wide(
        store: SportsStore,
        covered: Memo<bool>,
        slot_present: Memo<bool>,
        wide: WideChrome,
    ) -> Self {
        Self {
            store,
            covered,
            slot_present,
            // The bridge reads frames outside the window's reactive owner.
            agenda: computed(crate::kit::layout::sports_agenda),
            wide: Some(stored(wide)),
            pan: Pan::new(),
        }
    }

    pub(super) fn preview_target(self) -> Option<ReturnTarget> {
        if self.agenda.get() {
            return None;
        }
        self.wide
            .and_then(|w| {
                w.try_with(|chrome| {
                    (!chrome.has_fixture && (chrome.playing)())
                        .then(|| (chrome.target)())
                        .flatten()
                })
            })
            .flatten()
    }

    /// Whether TSX Sports chrome is available and the hub is open
    /// outside its internal modal dialog.
    /// Used for slot/fallback selection so external overlays do not switch renderers.
    pub(crate) fn host_eligible(self) -> bool {
        self.slot_present.get()
            && self.store.is_open()
            && !matches!(self.store.pane(), Pane::FixtureConsent(..))
    }

    fn dialog_eligible(self) -> bool {
        self.store.is_open()
            && self
                .wide
                .is_some_and(|wide| wide.with(|chrome| chrome.dialog_height.get().is_some()))
            && matches!(self.store.pane(), Pane::FixtureConsent(..))
    }

    /// Whether the TSX chrome is uncovered and eligible to project or accept commands.
    pub(crate) fn visible(self) -> bool {
        !self.covered.get() && (self.host_eligible() || self.dialog_eligible())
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
        if self.covered.get() {
            return false;
        }
        match action {
            Action::Dialog(question, index) => {
                self.dialog_eligible() && question.answer(self.store, index)
            }
            _ if !self.host_eligible() || self.pan.took() => false,
            Action::Back => self.store.back(),
            Action::Home => {
                if !self.store.navigation().can_open_home {
                    return false;
                }
                self.store.choose_destination(RailItem::Tv);
                true
            }
            Action::ReturnToPlayer(expected) => {
                if self.preview_target() != Some(expected) {
                    return false;
                }
                self.store.key(iptv_nav::Action::ReturnToPlayer);
                true
            }
            Action::ChooseDestination(item) => {
                if self.agenda.get()
                    || self.store.exploring()
                    || !self.store.navigation().rail_items.contains(&item)
                {
                    return false;
                }
                self.store.choose_destination(item);
                true
            }
            Action::SelectTime(time) => {
                if !crate::kit::layout::sports_custom() {
                    return false;
                }
                self.store
                    .select_group(crate::stores::sports::GroupSelection {
                        group: GroupKey::Today,
                        time,
                    });
                true
            }
            Action::SelectGroup(group) => {
                if !self.store.navigation().groups.contains(&group) {
                    return false;
                }
                self.store.select_group(group);
                true
            }
            Action::OpenGroupOptions(group) => self.store.open_group_options(group),
            Action::FocusEvent { row, key } => {
                self.event_in_current_group(&key) && self.store.focus_event(Some(&row), &key)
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
