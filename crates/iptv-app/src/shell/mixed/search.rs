//! Search chrome transport. Each desktop surface has an independent session.

use super::session::{Panel, Sessions, Stamp};
use crate::screens::search_view::{
    self,
    model::{ActionState, Choice, Control, Header, HeaderModel, InputModel, InputState},
};
use iptv_presentation::search::Tab;
use nsh_core::prelude::*;

pub(crate) use search_view::SearchRenderers;
pub use search_view::model::{
    SearchChoice, SearchHeaderFrame, SearchInputFrame, SearchInputKey, SearchRowFrame,
};

const CONTROLS: [Control; 7] = [
    Control::Clear,
    Control::Close,
    Control::Tab(Tab::Channels),
    Control::Tab(Tab::Programs),
    Control::VodTab,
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

pub(crate) fn bind(surface: usize, model: HeaderModel) -> Memo<SearchHeaderFrame> {
    // The model notifies touch only after checking that the action is still live.
    Sessions::bind(surface, model, None);
    Sessions::bind(surface, Actions(model), None);
    let visual = Sessions::<HeaderModel>::frame(surface as u32);
    let action_stamp = Sessions::<Actions>::frame(surface as u32);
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

impl Panel for InputModel {
    type Projection = Option<InputState>;
    type Frame = SearchInputFrame;

    fn visible(self) -> bool {
        self.open()
    }

    fn project(self) -> Self::Projection {
        self.state()
    }

    fn frame(state: &Self::Projection, stamp: Stamp) -> Self::Frame {
        SearchInputFrame {
            mount: stamp.mount,
            revision: if state.is_some() { stamp.version } else { 0 },
            ..Default::default()
        }
    }

    fn paint(self, frame: &mut Self::Frame) {
        InputModel::paint(self, frame);
    }
}

pub(crate) fn bind_input(surface: u32, model: InputModel) -> SearchInputKey {
    Sessions::bind(surface as usize, model, None);
    let mount = Sessions::<InputModel>::frame(surface).with_untracked(|f| f.mount);
    SearchInputKey { surface, mount }
}

#[derive(JsObject)]
pub struct SearchEdit {
    pub surface: u32,
    pub mount: u32,
    pub revision: u32,
    pub event: String,
    pub value: String,
}

fn edit(command: SearchEdit) -> u32 {
    let stamp = Stamp {
        surface: command.surface,
        mount: command.mount,
        version: command.revision,
    };
    let accepted = Sessions::<InputModel>::send(stamp, |state| {
        let expected = (*state)?;
        Some(move |model: InputModel| model.edit(expected, &command.event, command.value))
    });
    if !accepted {
        return 0;
    }
    Sessions::<InputModel>::frame(stamp.surface).with_untracked(|frame| {
        if frame.mount == stamp.mount {
            frame.revision
        } else {
            0
        }
    })
}

#[module]
pub struct SearchPilot;
#[module]
impl SearchPilot {
    pub fn input_frame(surface: u32, _cx: &mut ModuleCx) -> Memo<SearchInputFrame> {
        Sessions::<InputModel>::frame(surface)
    }

    pub fn edit(command: SearchEdit, _cx: &mut ModuleCx) -> u32 {
        edit(command)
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

    /// Two surfaces with their own theme and finish, showing the same live
    /// result. The app has one theme today, so only a fixture can tell a frame
    /// resolved for its own surface from one that read another surface's.
    #[component]
    fn TwoThemes() -> impl IntoElement {
        use crate::{
            Input,
            kit::{
                facts::{InputFacts, Kit, ThemeFacts},
                presentation::{Finish, SurfaceColors},
            },
            stores::{
                fakes::search::{FakeSearchPort, hooks},
                ports::{BoxFuture, KeyboardPort, NoticePort, StoreNotice, TaskPort},
                search::{SearchRegistry, SearchStore},
                surfaces::SurfacesStore,
            },
            theme::{ACCENTS, Theme},
        };
        use iptv_presentation::search::SearchAction;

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

        crate::kit::viewport::provide(nsh_core::geometry::Size::new(px(1280.0), px(800.0)));
        let row = Prop::bind(|| {
            Some(Renderer::new(|row: &SearchRowFrame| {
                text(format!(
                    "{} badge {} fill {} radius {}",
                    row.title, row.badge_color, row.background, row.radius
                ))
            }))
        });
        let renderers = SearchRenderers {
            input: Prop::bind(|| None),
            bind_input,
            title: Prop::bind(|| None),
            controls: Prop::bind(|| None),
            hint: Prop::bind(|| None),
            history: Prop::bind(|| None),
            results: Prop::bind(|| None),
            row,
        };
        let pane = move |surface: usize, accent: usize, colors: Option<SurfaceColors>| {
            let program = iptv_search::ProgramHit {
                identity: iptv_search::ChannelId::new(None, "generated"),
                channel: 3,
                start: 0,
                end: 1800,
                title: "Generated".into(),
                airing: iptv_core::guide::Airing::Live,
                catchup: false,
                score: iptv_search::MatchQuality::Exact,
            };
            let search = SearchStore::new(
                surface,
                SearchRegistry::new(),
                FakeSearchPort::with_program(program),
                Quiet,
                Quiet,
                Quiet,
                SurfacesStore::new(),
                hooks(),
            );
            search.open();
            search.apply(SearchAction::Type("Generated".into()));
            search.search_again();
            search.apply(SearchAction::ShowTab(Tab::Programs));
            let kit = Kit::new(
                ThemeFacts::new(signal(Theme {
                    accent: ACCENTS[accent],
                    ..Theme::default()
                })),
                InputFacts::new(signal(Input::Pointer)),
            );
            let id = format!("pane-{surface}");
            // A branch owns its context, as each window's root does.
            when(
                || true,
                move || {
                    provide_context(Finish::from(colors));
                    view()
                        .test_id(&id)
                        .relative()
                        .flex_1()
                        .child(search_view::mixed_layer(
                            Some(renderers),
                            move |model| bind(surface, model),
                            search,
                            kit,
                            TouchHook::new(|| {}),
                            || false,
                        ))
                },
            )
        };
        view()
            .flex_1()
            .flex_row()
            .child(pane(0, 2, None))
            .child(pane(
                1,
                0,
                Some(SurfaceColors {
                    panel: 0x101820,
                    focus: 0xFFFFFF,
                    accent: 0x64EBC9,
                    radius: 14.0,
                }),
            ))
    }

    #[test]
    fn each_surface_resolves_its_own_badge_color_and_finish() {
        let mut config =
            nsh_engine::EngineConfig::new(nsh_core::element::Root::new::<TwoThemes>(|| ()));
        config.viewport = nsh_core::geometry::Size::new(px(1280.0), px(800.0));
        let mut app = crate::test_support::headless::Headless::start_controlled(config).unwrap();
        // Blue with the native finish, beside Amber with a rounder one.
        for (pane, look) in [
            (0, "Generated badge #9CCBEBFF fill #FFFFFF00 radius 6"),
            (1, "Generated badge #F2CE8CFF fill #FFFFFF00 radius 14"),
        ] {
            app.wait_for(&format!(
                "id:pane-{pane} >> id:search-result >> text:{look}"
            ))
            .unwrap();
        }
    }
}
