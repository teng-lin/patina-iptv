//! Projects Search chrome and checks that each action is still offered.

use iptv_presentation::search::{Focus, Phase, SearchAction, Tab};
use nsh_core::prelude::*;

use crate::{
    kit::{facts::TouchHook, i18n::tr},
    stores::search::SearchStore,
};

#[derive(Clone, Copy)]
pub(crate) struct HeaderModel {
    search: SearchStore,
    touch: TouchHook,
    covered: Memo<bool>,
    affordances: Affordances,
    layout: Memo<HeaderLayout>,
}

#[derive(Clone, Copy)]
pub(crate) struct Affordances {
    pub(crate) controls: Memo<bool>,
    pub(crate) results: Memo<bool>,
    pub(crate) back: Memo<bool>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Header {
    pub(crate) title: &'static str,
    pub(crate) hint: &'static str,
    pub(crate) history: &'static str,
    pub(crate) clear: Option<&'static str>,
    pub(crate) close: Option<&'static str>,
    pub(crate) tabs: Vec<Choice>,
    pub(crate) filter: Option<Choice>,
    pub(crate) status: String,
    pub(crate) layout: HeaderLayout,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ActionState {
    query_revision: u32,
    covered: bool,
    clear: bool,
    close: bool,
    tabs: [bool; 3],
    counts: [usize; 3],
    filter: Option<bool>,
    active_tab: Tab,
}

impl ActionState {
    pub(crate) fn offers(self, control: Control) -> bool {
        !self.covered
            && match control {
                Control::Clear => self.clear,
                Control::Close => self.close,
                Control::Tab(Tab::Channels) => self.tabs[0],
                Control::Tab(Tab::Programs) => self.tabs[1],
                Control::Tab(Tab::Sports) => self.tabs[2],
                Control::Filter => self.filter.is_some(),
            }
    }
}

const TABS: [Tab; 3] = [Tab::Channels, Tab::Programs, Tab::Sports];

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Choice {
    pub(crate) control: Control,
    pub(crate) label: String,
    pub(crate) selected: bool,
    pub(crate) focused: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct HeaderLayout {
    pub(crate) scale: f32,
    pub(crate) button_text_size: f32,
    pub(crate) caption_text_size: f32,
    pub(crate) title_text_size: f32,
    pub(crate) section_text_size: f32,
    pub(crate) compact: bool,
    pub(crate) keys_shown: bool,
    pub(crate) accent: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Control {
    Clear,
    Close,
    Tab(Tab),
    Filter,
}

impl HeaderModel {
    pub(crate) fn new(
        search: SearchStore,
        touch: TouchHook,
        covered: Memo<bool>,
        affordances: Affordances,
        layout: Memo<HeaderLayout>,
    ) -> Self {
        Self {
            search,
            touch,
            covered,
            affordances,
            layout,
        }
    }

    pub(crate) fn visible(self) -> bool {
        self.search.is_open()
    }

    fn results_shown(self) -> bool {
        self.affordances.results.get()
            && self.search.read_screen(|s| s.state.phase() != Phase::Idle) == Some(true)
    }

    pub(crate) fn header(self) -> Option<Header> {
        if !self.visible() {
            return None;
        }
        let layout = self.layout.get();
        let controls = self.affordances.controls.get();
        let results = self.results_shown();
        let choice = |control, state: super::ChoiceState| Choice {
            control,
            label: state.label,
            selected: state.selected,
            focused: layout.keys_shown && state.focused,
        };
        let tabs = if results {
            TABS.into_iter()
                .filter(|&tab| super::tab_shown(self.search, tab))
                .map(|tab| choice(Control::Tab(tab), super::tab_state(self.search, tab)))
                .collect()
        } else {
            Vec::new()
        };
        let filter = (results && super::filter_shown(self.search))
            .then(|| choice(Control::Filter, super::filter_state(self.search)));
        Some(Header {
            title: super::title(self.search),
            hint: super::hint(self.search, layout.keys_shown),
            history: super::history_heading(self.search),
            clear: controls.then(|| tr("Clear")),
            close: (controls && self.affordances.back.get()).then(|| tr("Close")),
            tabs,
            filter,
            status: if results {
                super::status(self.search)
            } else {
                String::new()
            },
            layout,
        })
    }

    pub(crate) fn actions(self) -> Option<ActionState> {
        if !self.visible() {
            return None;
        }
        let results = self.results_shown();
        let tabs = TABS.map(|tab| results && super::tab_shown(self.search, tab));
        let controls = self.affordances.controls.get();
        self.search.read_screen(|s| ActionState {
            query_revision: s.clear_revision,
            covered: self.covered.get(),
            clear: controls,
            close: controls && self.affordances.back.get(),
            tabs,
            counts: TABS.map(|tab| s.state.count(tab)),
            filter: (results && s.state.filter_shown()).then(|| s.state.past_without_replay()),
            active_tab: s.state.tab(),
        })
    }

    pub(crate) fn dispatch(self, control: Control, state: ActionState) {
        // Recheck before the touch hook can affect a window.
        if !untracked(|| state.offers(control) && self.actions() == Some(state)) {
            return;
        }
        self.touch.notify();
        match control {
            Control::Clear => self.search.apply(SearchAction::Clear),
            Control::Close => self.search.close(),
            Control::Tab(tab) => self.search.apply(SearchAction::ShowTab(tab)),
            Control::Filter => self.search.apply(SearchAction::Pick(Focus::Filter)),
        }
    }
}

#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct SearchChoice {
    pub action: u32,
    pub label: String,
    pub selected: bool,
    pub focused: bool,
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct SearchHeaderFrame {
    pub surface: u32,
    pub mount: u32,
    pub revision: u32,
    pub title: String,
    pub hint: String,
    pub history: String,
    pub clear: Option<SearchChoice>,
    pub close: Option<SearchChoice>,
    pub tabs: Vec<SearchChoice>,
    pub filter: Option<SearchChoice>,
    pub status: String,
    pub scale: f32,
    pub button_text_size: f32,
    pub caption_text_size: f32,
    pub title_text_size: f32,
    pub section_text_size: f32,
    pub compact: bool,
    pub accent: String,
}
