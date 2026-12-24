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
    vod_tab: bool,
    vod_count: usize,
    vod_active: bool,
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
                Control::VodTab => self.vod_tab,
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
    VodTab,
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
            let mut list = Vec::with_capacity(4);
            for tab in [Tab::Channels, Tab::Programs] {
                if super::tab_shown(self.search, tab) {
                    list.push(choice(
                        Control::Tab(tab),
                        super::tab_state(self.search, tab),
                    ));
                }
            }
            if super::vod_tab_shown(self.search) {
                list.push(choice(Control::VodTab, super::vod_tab_state(self.search)));
            }
            if super::tab_shown(self.search, Tab::Sports) {
                list.push(choice(
                    Control::Tab(Tab::Sports),
                    super::tab_state(self.search, Tab::Sports),
                ));
            }
            list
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
        let vod_tab = results && super::vod_tab_shown(self.search);
        let controls = self.affordances.controls.get();
        self.search.read_screen(|s| ActionState {
            query_revision: s.clear_revision,
            covered: self.covered.get(),
            clear: controls,
            close: controls && self.affordances.back.get(),
            tabs,
            counts: TABS.map(|tab| s.state.count(tab)),
            vod_tab,
            vod_count: s.vod.hits.len(),
            vod_active: s.vod.active,
            filter: (results && !s.vod.active && s.state.filter_shown())
                .then(|| s.state.past_without_replay()),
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
            Control::VodTab => self.search.show_vod_tab(),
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

/// Display-only content of one mounted list cell. The list owns its position,
/// accessibility and activation. No query, channel key or command crosses here.
/// The host resolves the colors and corner radius against the window that owns
/// the cell. Colors are `#RRGGBBAA`, sizes are logical points.
#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct SearchRowFrame {
    pub kind: String,
    pub title: String,
    pub detail: String,
    pub badge: String,
    pub live: bool,
    pub focused: bool,
    pub scale: f32,
    pub min_height: f32,
    pub inset: f32,
    pub title_size: f32,
    pub detail_size: f32,
    pub badge_size: f32,
    pub background: String,
    pub radius: f32,
    pub title_color: String,
    pub detail_color: String,
    /// Already accounts for `live` and `focused`.
    pub badge_color: String,
}

use crate::kit::{
    fonts::{CAPTION, LIST_ITEM, LIST_SECONDARY},
    list_rows::{self, Mark, ROW, ROW_TWO},
    presentation::Finish,
    scale::Scale,
};

fn hex(color: Rgba) -> String {
    format!("#{:08X}", u32::from(color))
}

pub(super) fn row_height(size: Scale, pitch: f32) -> f32 {
    list_rows::pitch(size, pitch)().0 - 2.0 * size.whole(list_rows::GAP)
}

impl SearchRowFrame {
    pub(super) fn new(size: Scale, surface: Finish, kind: &str, title: String, mark: Mark) -> Self {
        Self {
            kind: kind.to_owned(),
            title,
            detail: String::new(),
            badge: String::new(),
            live: false,
            focused: mark == Mark::Focused,
            scale: size.get(),
            min_height: row_height(size, if kind == "history" { ROW } else { ROW_TWO }),
            inset: size.of(list_rows::INSET),
            title_size: size.text_px(LIST_ITEM).0,
            detail_size: size.text_px(LIST_SECONDARY).0,
            badge_size: size.text_px(CAPTION).0,
            background: hex(list_rows::row_background(mark, surface)),
            radius: surface.radius(crate::theme::RADIUS),
            title_color: hex(mark.text()),
            detail_color: hex(mark.secondary()),
            badge_color: hex(super::badge_color(mark, false, 0)),
        }
    }

    pub(super) fn with_badge(mut self, text: String, live: bool, mark: Mark, accent: u32) -> Self {
        self.badge = text;
        self.live = live;
        self.badge_color = hex(super::badge_color(mark, live, accent));
        self
    }
}

// The renderer key is constant for one placement. Editing the query updates
// the accessor, never the renderer props or the native text field's identity.
#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct SearchInputKey {
    pub surface: u32,
    pub mount: u32,
}

#[derive(Clone, Default, PartialEq, JsObject)]
pub struct SearchInputFrame {
    pub mount: u32,
    pub revision: u32,
    pub value: String,
    pub label: String,
    pub editing: bool,
    pub highlighted: bool,
    pub font_size: f32,
    pub scale: f32,
    pub pad_y: f32,
    pub radius: f32,
}

#[derive(Clone, Copy)]
pub(crate) struct InputModel {
    pub(super) search: SearchStore,
    pub(super) covered: Memo<bool>,
    pub(super) size: crate::kit::scale::Scale,
    pub(super) kit: crate::kit::facts::Kit,
}

// A change of query (even back to the same string), focus or cover retires
// commands. Layout, theme and arriving results do not interrupt typing.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct InputState {
    revision: u32,
    focused: bool,
    keyboard: bool,
}

impl InputModel {
    pub(crate) fn open(self) -> bool {
        self.search.is_open()
    }
    pub(crate) fn state(self) -> Option<InputState> {
        if !self.search.is_open() || self.covered.get() {
            return None;
        }
        self.search.read_screen(|s| InputState {
            revision: s.clear_revision,
            focused: *s.state.focus() == Focus::Input
                && !s.vod.tabs_focused
                && s.vod.focused.is_none(),
            keyboard: s.state.keyboard_visible(),
        })
    }

    pub(crate) fn paint(self, frame: &mut SearchInputFrame) {
        let Some(state) = self.state() else { return };
        frame.label = super::query_label(self.search).to_owned();
        frame.value = self
            .search
            .read_screen(|s| s.state.query().to_owned())
            .unwrap_or_default();
        frame.editing = state.focused && state.keyboard;
        frame.highlighted = state.focused && self.kit.keys_shown();
        frame.font_size = self.size.text_px(super::LIST_ITEM).0;
        frame.scale = self.size.get();
        frame.pad_y = self.size.of(super::ui_kit::FIELD_PAD_Y - 2.0);
        frame.radius = crate::theme::RADIUS;
    }

    pub(crate) fn edit(self, expected: InputState, event: &str, value: String) -> bool {
        if untracked(|| self.state()) != Some(expected) {
            return false;
        }
        let action = match event {
            "focus" if !expected.keyboard || !expected.focused => SearchAction::ShowKeyboard,
            "blur" if expected.keyboard => SearchAction::KeyboardHidden,
            "focus" | "blur" => return true,
            "change" if expected.focused => {
                if self.search.read_screen(|s| s.state.query() == value) == Some(true) {
                    return true;
                }
                SearchAction::Type(value)
            }
            "submit" if expected.focused => SearchAction::Ok,
            _ => return false,
        };
        self.search.apply(action);
        true
    }
}
