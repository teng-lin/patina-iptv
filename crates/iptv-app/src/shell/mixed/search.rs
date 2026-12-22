//! Search chrome transport. Each desktop surface has an independent session.

use super::session::{Panel, Sessions, Stamp};
use crate::screens::search_view::{
    self,
    model::{ActionState, Choice, Control, Header, HeaderModel},
};
use iptv_presentation::search::Tab;
use nsh_core::prelude::*;

pub(crate) use search_view::SearchSlots;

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

const CONTROLS: [Control; 6] = [
    Control::Clear,
    Control::Close,
    Control::Tab(Tab::Channels),
    Control::Tab(Tab::Programs),
    Control::Tab(Tab::Sports),
    Control::Filter,
];

impl From<Choice> for SearchChoice {
    fn from(choice: Choice) -> Self {
        Self {
            action: CONTROLS
                .iter()
                .position(|&control| control == choice.control)
                .expect("each Search control has an action ID") as u32,
            label: choice.label,
            selected: choice.selected,
            focused: choice.focused,
        }
    }
}

fn header_button(control: Control, label: &str) -> SearchChoice {
    Choice {
        control,
        label: label.to_owned(),
        selected: false,
        focused: false,
    }
    .into()
}

impl Panel for HeaderModel {
    type Projection = Option<Header>;
    type Frame = SearchHeaderFrame;

    fn visible(self) -> bool {
        HeaderModel::visible(self)
    }

    fn project(self) -> Self::Projection {
        self.header()
    }

    fn frame(p: &Self::Projection, _stamp: Stamp) -> Self::Frame {
        let Some(p) = p else {
            return Self::Frame::default();
        };
        SearchHeaderFrame {
            title: p.title.to_owned(),
            hint: p.hint.to_owned(),
            history: p.history.to_owned(),
            clear: p.clear.map(|label| header_button(Control::Clear, label)),
            close: p.close.map(|label| header_button(Control::Close, label)),
            tabs: p.tabs.iter().cloned().map(SearchChoice::from).collect(),
            filter: p.filter.clone().map(SearchChoice::from),
            status: p.status.clone(),
            scale: p.layout.scale,
            button_text_size: p.layout.button_text_size,
            caption_text_size: p.layout.caption_text_size,
            title_text_size: p.layout.title_text_size,
            section_text_size: p.layout.section_text_size,
            compact: p.layout.compact,
            accent: format!("#{:06X}", p.layout.accent),
            ..SearchHeaderFrame::default()
        }
    }
}

// Paint updates, including a pointer/keyboard mode change during a press,
// cannot invalidate an action unless the Search state it acts on changed.
#[derive(Clone, Copy)]
struct Actions(HeaderModel);

impl Panel for Actions {
    type Projection = Option<ActionState>;
    type Frame = Option<Stamp>;

    fn visible(self) -> bool {
        self.0.visible()
    }

    fn project(self) -> Self::Projection {
        self.0.actions()
    }

    fn frame(state: &Self::Projection, stamp: Stamp) -> Self::Frame {
        state.map(|_| stamp)
    }
}

pub(crate) fn bind(surface: usize, model: HeaderModel) {
    // The model notifies touch only after checking that the action is still live.
    Sessions::bind(surface, model, None);
    Sessions::bind(surface, Actions(model), None);
}

#[derive(JsObject)]
pub struct SearchCommand {
    pub surface: u32,
    pub mount: u32,
    pub revision: u32,
    pub action: u32,
}

fn send(command: SearchCommand) {
    let Some(&control) = CONTROLS.get(command.action as usize) else {
        return;
    };
    Sessions::<Actions>::send(
        Stamp {
            surface: command.surface,
            mount: command.mount,
            version: command.revision,
        },
        |state| {
            let state = state.filter(|state| state.offers(control))?;
            Some(move |actions: Actions| actions.0.dispatch(control, state))
        },
    );
}

#[module]
pub struct SearchPilot;
#[module]
impl SearchPilot {
    pub fn frame(surface: u32, _cx: &mut ModuleCx) -> Memo<SearchHeaderFrame> {
        let visual = Sessions::<HeaderModel>::frame(surface);
        let action_stamp = Sessions::<Actions>::frame(surface);
        computed(move || {
            let mut frame = visual.get();
            if let Some(stamp) = action_stamp.get() {
                frame.surface = stamp.surface;
                frame.mount = stamp.mount;
                frame.revision = stamp.version;
            }
            frame
        })
    }

    pub fn send(command: SearchCommand, _cx: &mut ModuleCx) {
        send(command);
    }
}

#[cfg(all(test, feature = "mixed-pilot"))]
mod tests {
    use super::*;
    use crate::kit::facts::TouchHook;
    use nsh_core::element::{computed, signal};
    #[test]
    fn search_close_captured_before_observed_cover_cannot_close_uncovered_search() {
        use crate::screens::search_view::model::{Affordances, HeaderLayout, HeaderModel};
        use crate::stores::{
            fakes::search::{FakeSearchPort, hooks},
            ports::{BoxFuture, KeyboardPort, NoticePort, StoreNotice, TaskPort},
            search::{SearchRegistry, SearchStore},
            surfaces::SurfacesStore,
        };

        struct Quiet;
        impl TaskPort for Quiet {
            fn spawn(&self, _task: BoxFuture<()>) {}
        }
        impl NoticePort for Quiet {
            fn notify(&self, _notice: StoreNotice) {}
        }
        impl KeyboardPort for Quiet {
            fn dismiss_keyboard(&self) {}
        }

        let rt = nsh_core::element::Runtime::default();
        let _guard = rt.enter();
        let (owner, (search, covered, touches, frame)) = nsh_core::element::create_root(|| {
            let search = SearchStore::new(
                0,
                SearchRegistry::new(),
                FakeSearchPort::default(),
                Quiet,
                Quiet,
                Quiet,
                SurfacesStore::new(),
                hooks(),
            );
            search.open();
            let covered = signal(false);
            let touches = signal(0);
            let model = HeaderModel::new(
                search,
                TouchHook::new(move || touches.update(|n| *n += 1)),
                computed(move || covered.get()),
                Affordances {
                    controls: computed(|| true),
                    results: computed(|| true),
                    back: computed(|| true),
                },
                computed(|| HeaderLayout {
                    scale: 1.0,
                    button_text_size: 16.0,
                    caption_text_size: 15.0,
                    title_text_size: 22.0,
                    section_text_size: 18.0,
                    compact: false,
                    keys_shown: true,
                    accent: 0,
                }),
            );
            bind(0, model);
            (search, covered, touches, Sessions::<Actions>::frame(0))
        });
        let stamp = || frame.get_untracked().unwrap();
        let close = |stamp: Stamp| {
            send(SearchCommand {
                surface: stamp.surface,
                mount: stamp.mount,
                revision: stamp.version,
                action: header_button(Control::Close, "Close").action,
            })
        };
        let first = stamp();
        nsh_core::element::batch(|| {
            covered.set(true);
            close(first);
            assert!(search.is_open());
            assert_eq!(touches.get_untracked(), 0);
            covered.set(false);
        });
        close(first);
        assert!(search.is_open(), "the pre-cover command must be retired");
        assert_eq!(touches.get_untracked(), 0);
        close(stamp());
        assert!(!search.is_open());
        assert_eq!(touches.get_untracked(), 1);
        owner.dispose();
    }
}
