//! Instance-scoped transport for the mounted Updates card.
use nsh_core::prelude::*;

use super::session::{InputSource, Panel, Sessions, Stamp};
use crate::screens::updates_view::model::{PanelModel, PanelProjection, UpdatesLayout};

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct UpdatesButton {
    pub action: u32,
    pub action_version: u32,
    pub label: String,
    pub enabled: bool,
    pub focused: bool,
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct UpdatesFrame {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub title: String,
    pub status: String,
    pub details: String,
    pub notes_title: String,
    pub notes: String,
    pub buttons: Vec<UpdatesButton>,
    pub layout: UpdatesLayout,
    pub prompt_open: bool,
    pub covered: bool,
    pub panel_bg: String,
    pub font_family: String,
    pub text_color: String,
    pub secondary_color: String,
    pub button_bg: String,
    pub focused_bg: String,
    pub focused_text: String,
    pub button_radius: f32,
}

impl Panel for PanelModel {
    type Projection = PanelProjection;
    type Frame = UpdatesFrame;

    fn visible(self) -> bool {
        self.visible()
    }
    fn project(self) -> Self::Projection {
        self.projection().get()
    }

    fn frame(p: &Self::Projection, stamp: Stamp) -> Self::Frame {
        use crate::theme::{
            FOCUSED_CELL, FOCUSED_TEXT, LIST_TEXT, RADIUS, RESTING_ALPHA, TEXT_SECONDARY_ALPHA,
        };
        UpdatesFrame {
            surface: stamp.surface,
            mount: stamp.mount,
            version: stamp.version,
            title: p.title.to_owned(),
            status: p.fact.status.clone(),
            details: p.fact.details.clone(),
            notes_title: p.notes_title.to_owned(),
            notes: p.fact.notes.clone(),
            buttons: p
                .controls
                .iter()
                .map(|c| UpdatesButton {
                    action: c.action as u32,
                    action_version: c.action_version,
                    label: c.label.to_owned(),
                    enabled: c.enabled && !p.prompt_open && !p.covered,
                    focused: c.focused && p.keys_shown,
                })
                .collect(),
            layout: p.layout.clone(),
            prompt_open: p.prompt_open,
            covered: p.covered,
            panel_bg: format!("#{:06X}", p.panel_bg),
            font_family: crate::kit::fonts::SANS.to_owned(),
            text_color: format!("#{LIST_TEXT:06X}"),
            secondary_color: format!("#FFFFFF{TEXT_SECONDARY_ALPHA:02X}"),
            button_bg: format!("#FFFFFF{:02X}", RESTING_ALPHA * 2),
            focused_bg: format!("#{FOCUSED_CELL:06X}"),
            focused_text: format!("#{FOCUSED_TEXT:06X}"),
            button_radius: RADIUS,
        }
    }
}

pub(crate) fn bind(surface: usize, model: PanelModel) {
    // The presenter revalidates the current target before notifying touch.
    Sessions::bind(surface, model, None);
}

#[derive(JsObject)]
pub struct UpdatesCommand {
    pub surface: u32,
    pub mount: u32,
    pub action_version: u32,
    pub action: u32,
}

#[module]
pub struct UpdatesPilot;
#[module]
impl UpdatesPilot {
    pub fn frame(surface: u32, _cx: &mut ModuleCx) -> Memo<UpdatesFrame> {
        Sessions::<PanelModel>::frame(surface)
    }

    pub fn send(command: UpdatesCommand, _cx: &mut ModuleCx) {
        command.dispatch();
    }
}

impl UpdatesCommand {
    fn dispatch(self) {
        // The current render stamp is used only to enter the mounted session.
        // Authorization is the action's own version, which survives a paint
        // revision but changes when the actual target or eligibility changes.
        let (mount, version) = Sessions::<PanelModel>::frame(self.surface)
            .with_untracked(|frame| (frame.mount, frame.version));
        if mount == 0 || mount != self.mount || self.action_version == 0 {
            return;
        }
        Sessions::<PanelModel>::send(
            Stamp {
                surface: self.surface,
                mount,
                version,
            },
            |p| {
                if p.prompt_open || p.covered {
                    return None;
                }
                let action = p
                    .controls
                    .iter()
                    .find(|c| {
                        c.action as u32 == self.action
                            && c.enabled
                            && c.action_version == self.action_version
                    })?
                    .action;
                let expected = action.identity(&p.fact);
                Some(move |model: PanelModel| model.dispatch(expected, action))
            },
        );
    }
}

/// The native scroll handle belongs to the window's Rust input router. The
/// mounted TSX card supplies its content and geometry, retaining D-pad scroll
/// and the measured offset across frame updates and native installer prompts.
#[derive(Clone, PartialEq, Props)]
pub struct NativeUpdatesScrollProps {
    pub surface: u32,
    pub mount: u32,
    pub notes: Prop<Option<Slot>>,
}

#[component]
pub fn NativeUpdatesScroll(props: NativeUpdatesScrollProps) -> impl IntoElement {
    let frame = Sessions::<PanelModel>::frame(props.surface).get_untracked();
    if frame.mount != props.mount || frame.mount == 0 {
        return view().into_element();
    }
    let scroll = Sessions::<PanelModel>::dispatch(
        Stamp {
            surface: props.surface,
            mount: props.mount,
            version: frame.version,
        },
        InputSource::Submit,
        |_| Some(|model: PanelModel| Some(model.scroll())),
    );
    let Some(scroll) = scroll else {
        return view().into_element();
    };
    scroll
        .view()
        .w_full()
        .flex_1()
        .min_h(px(0.0))
        .test_id("app-update-notes")
        .child(props.notes.place(|slot| slot.w_full()))
        .into_element()
}

#[cfg(all(test, feature = "mixed-pilot"))]
mod tests {
    use super::*;
    use crate::host::updates::{ReleaseCheck, ReleaseStatus, Snapshot};
    use crate::kit::{
        facts::{InputFacts, Kit, ThemeFacts, TouchHook},
        scale::{FixtureSettings, Scale},
    };
    use crate::stores::{
        fakes::updates::{FakeTasks, FakeUpdatesPort, hooks},
        ports::{BoxFuture, NoticePort, StoreNotice, TaskPort},
        updates::UpdatesStore,
    };
    use iptv_runtime::app_updates::github::{DownloadLink, ReleaseInfo};
    use std::{sync::Arc, time::Duration};

    struct NoTasks;
    impl TaskPort for NoTasks {
        fn spawn(&self, _: BoxFuture<()>) {}
    }
    struct Quiet;
    impl NoticePort for Quiet {
        fn notify(&self, _: StoreNotice) {}
    }

    fn release_port() -> FakeUpdatesPort {
        let port = FakeUpdatesPort::default();
        let release = ReleaseCheck {
            installed_version: "1.0.0".into(),
            release: ReleaseInfo {
                version: "2.0.0".into(),
                notes: "Generated notes".into(),
                published_at: None,
                url: "https://example.invalid/release".into(),
                download: Some(DownloadLink {
                    name: "synthetic".into(),
                    url: "https://example.invalid/first".into(),
                    size: 9,
                }),
            },
            status: ReleaseStatus::UpdateAvailable,
        };
        port.state.snapshot.replace(Snapshot {
            cached: Some(release),
            ..Snapshot::default()
        });
        port
    }

    fn held_install(port: &FakeUpdatesPort) -> futures_channel::oneshot::Sender<()> {
        let (release, wait) = futures_channel::oneshot::channel();
        port.state.install_wait.replace(Some(wait));
        release
    }

    fn command(frame: &UpdatesFrame, action: u32) -> UpdatesCommand {
        UpdatesCommand {
            surface: frame.surface,
            mount: frame.mount,
            action_version: frame
                .buttons
                .iter()
                .find(|button| button.action == action)
                .expect("captured action exists")
                .action_version,
            action,
        }
    }

    #[component]
    fn StaleUpdatesFixture() -> impl IntoElement {
        provide_context(FixtureSettings(signal(Arc::new(
            iptv_settings::Settings::default(),
        ))));
        let port = release_port();
        let store = UpdatesStore::new(port.clone(), NoTasks, Quiet, hooks());
        store.open();
        let touch_count = signal(0);
        let kit = Kit::new(
            ThemeFacts::new(signal(crate::theme::Theme::default())),
            InputFacts::new(signal(crate::Input::Keys)),
        );
        let (opening, ()) = nsh_core::element::create_root(|| {
            let model = PanelModel::mount(
                store,
                kit,
                TouchHook::new(move || touch_count.update(|n| *n += 1)),
                Scale::new(),
                computed(|| false),
            );
            bind(2, model);
        });
        let frame = Sessions::<PanelModel>::frame(2);
        let original = frame.get();
        assert!(
            original
                .buttons
                .iter()
                .any(|button| button.action == 2 && button.enabled),
            "skip must be actionable"
        );
        // Even without a reactive frame update, a replacement asset with
        // identical version and visible text invalidates a queued command.
        port.state
            .snapshot
            .borrow_mut()
            .cached
            .as_mut()
            .unwrap()
            .release
            .download
            .as_mut()
            .unwrap()
            .url = "https://example.invalid/replacement".into();
        command(&original, 2).dispatch();
        assert!(port.state.skipped_versions.borrow().is_empty());
        assert_eq!(touch_count.get(), 0);
        store.close();
        store.open();
        command(&original, 3).dispatch();
        assert!(store.is_open(), "late Later must not close a new opening");
        command(&frame.get(), 2).dispatch();
        assert_eq!(&*port.state.skipped_versions.borrow(), &["2.0.0"]);
        assert_eq!(touch_count.get(), 1);
        opening.dispose();
        view().child(text("Updates stale commands checked"))
    }

    #[test]
    fn stale_asset_and_opening_commands_cannot_apply_to_a_replacement() {
        let mut app = crate::test_support::headless::Headless::start_controlled(
            nsh_engine::EngineConfig::new(nsh_core::element::Root::of::<StaleUpdatesFixture>()),
        )
        .unwrap();
        app.wait_for("text:Updates stale commands checked").unwrap();
    }

    #[derive(Clone, PartialEq, Props)]
    struct ProgressFixtureProps {
        action: u32,
    }

    #[component]
    fn ProgressFixture(props: ProgressFixtureProps) -> impl IntoElement {
        provide_context(FixtureSettings(signal(Arc::new(
            iptv_settings::Settings::default(),
        ))));
        let port = release_port();
        let tasks = FakeTasks::default();
        let store = UpdatesStore::new(port.clone(), tasks, Quiet, hooks());
        store.bind();
        store.open();
        let release = held_install(&port);
        let _release = stored(release);
        store.activate_panel(1);
        assert_eq!(&*port.state.installs_started.borrow(), &["2.0.0"]);
        assert!(store.panel_fact().show_cancel_download);
        store.sync_panel_focus();
        let input = signal(crate::Input::Keys);
        let kit = Kit::new(
            ThemeFacts::new(signal(crate::theme::Theme::default())),
            InputFacts::new(input),
        );
        let model = PanelModel::mount(
            store,
            kit,
            TouchHook::new(|| {}),
            Scale::new(),
            computed(|| false),
        );
        bind(0, model);
        let frame = Sessions::<PanelModel>::frame(0);
        let before = frame.get();
        let action = props.action;
        assert!(
            before
                .buttons
                .iter()
                .any(|button| button.action == action && button.enabled)
        );
        let before_version = before.version;
        let outcome = signal("Waiting for queued action");
        let progress = port.clone();
        view()
            .child(text(move || frame.with(|p| p.status.clone())))
            .child(text(move || {
                if frame.get().version != before_version {
                    "Paint revision changed"
                } else {
                    "Original paint revision"
                }
            }))
            .child(
                view()
                    .test_id("change-progress")
                    .on_press(move || progress.state.progress.set(Some((5, 10))))
                    .child(text("Change progress")),
            )
            .child(
                view()
                    .test_id("change-paint")
                    .on_press(move || {
                        store.key(iptv_nav::Action::MoveLeft);
                        input.set(crate::Input::Pointer);
                    })
                    .child(text("Change paint")),
            )
            .child(
                view()
                    .test_id("deliver-queued-action")
                    .on_press(move || {
                        command(&before, action).dispatch();
                        let accepted = if action == 4 {
                            port.state.canceled_downloads.get() == 1
                        } else {
                            !store.is_open()
                        };
                        outcome.set(if accepted {
                            "Queued action accepted"
                        } else {
                            "Queued action rejected"
                        });
                    })
                    .child(text("Deliver queued action")),
            )
            .child(text(move || outcome.get()))
    }

    #[derive(Clone, Copy)]
    enum Change {
        Progress,
        Focus,
    }

    fn replay_after_change(action: u32, change: Change) {
        let root = nsh_core::element::Root::new::<ProgressFixture>(move || ProgressFixtureProps {
            action,
        });
        let mut app = crate::test_support::headless::Headless::start_controlled(
            nsh_engine::EngineConfig::new(root),
        )
        .unwrap();
        app.wait_for("text:Original paint revision").unwrap();
        match change {
            Change::Progress => {
                app.press("id:change-progress").unwrap();
                // The actual store's 200 ms progress timer publishes the new
                // percentage on app time while the synthetic worker is held.
                app.run_for(Duration::from_millis(201)).unwrap();
                app.wait_for("text:Downloading update: 50%").unwrap();
            }
            Change::Focus => {
                app.press("id:change-paint").unwrap();
                assert!(app.screen().matches("text:Checking…").unwrap());
            }
        }
        app.wait_for("text:Paint revision changed").unwrap();
        app.press("id:deliver-queued-action").unwrap();
        app.wait_for("text:/Queued action (accepted|rejected)/")
            .unwrap();
        assert!(
            app.screen().matches("text:Queued action accepted").unwrap(),
            "queued action {action} was lost across a paint-only revision"
        );
    }

    #[test]
    fn queued_cancel_survives_progress_tick() {
        replay_after_change(4, Change::Progress);
    }

    #[test]
    fn queued_later_survives_progress_tick() {
        replay_after_change(3, Change::Progress);
    }

    #[test]
    fn queued_close_survives_progress_tick() {
        replay_after_change(6, Change::Progress);
    }

    #[test]
    fn queued_cancel_survives_focus_and_input_changes() {
        replay_after_change(4, Change::Focus);
    }

    #[test]
    fn queued_later_survives_focus_and_input_changes() {
        replay_after_change(3, Change::Focus);
    }

    #[test]
    fn queued_close_survives_focus_and_input_changes() {
        replay_after_change(6, Change::Focus);
    }

    #[component]
    fn ReplacedInstallFixture() -> impl IntoElement {
        provide_context(FixtureSettings(signal(Arc::new(
            iptv_settings::Settings::default(),
        ))));
        let port = release_port();
        let tasks = FakeTasks::default();
        let store = UpdatesStore::new(port.clone(), tasks.clone(), Quiet, hooks());
        store.bind();
        store.open();
        let first = held_install(&port);
        store.activate_panel(1);
        let kit = Kit::new(
            ThemeFacts::new(signal(crate::theme::Theme::default())),
            InputFacts::new(signal(crate::Input::Keys)),
        );
        let model = PanelModel::mount(
            store,
            kit,
            TouchHook::new(|| {}),
            Scale::new(),
            computed(|| false),
        );
        bind(0, model);
        let frame = Sessions::<PanelModel>::frame(0);
        let original = frame.get();
        assert!(original.buttons.iter().any(|b| b.action == 4 && b.enabled));
        first.send(()).unwrap();
        tasks.poll_all();
        assert!(!store.panel_fact().show_cancel_download);
        let second = held_install(&port);
        store.activate_panel(1);
        assert_eq!(&*port.state.installs_started.borrow(), &["2.0.0", "2.0.0"]);
        command(&original, 4).dispatch();
        assert_eq!(
            port.state.canceled_downloads.get(),
            0,
            "old Cancel must not cancel the replacement download"
        );
        command(&frame.get(), 4).dispatch();
        assert_eq!(port.state.canceled_downloads.get(), 1);
        second.send(()).unwrap();
        tasks.poll_all();
        view().child(text("Replacement download checked"))
    }

    #[test]
    fn stale_cancel_cannot_cancel_a_new_install_of_the_same_release() {
        let mut app = crate::test_support::headless::Headless::start_controlled(
            nsh_engine::EngineConfig::new(nsh_core::element::Root::of::<ReplacedInstallFixture>()),
        )
        .unwrap();
        app.wait_for("text:Replacement download checked").unwrap();
    }

    #[component]
    fn ChangedPrimaryFixture() -> impl IntoElement {
        provide_context(FixtureSettings(signal(Arc::new(
            iptv_settings::Settings::default(),
        ))));
        let port = release_port();
        let store = UpdatesStore::new(port.clone(), FakeTasks::default(), Quiet, hooks());
        store.bind();
        store.open();
        let kit = Kit::new(
            ThemeFacts::new(signal(crate::theme::Theme::default())),
            InputFacts::new(signal(crate::Input::Keys)),
        );
        let model = PanelModel::mount(
            store,
            kit,
            TouchHook::new(|| {}),
            Scale::new(),
            computed(|| false),
        );
        bind(0, model);
        let frame = Sessions::<PanelModel>::frame(0);
        let original = frame.get();
        assert!(original.buttons.iter().any(|b| b.action == 1 && b.enabled));
        assert!(original.buttons.iter().any(|b| b.action == 5 && b.enabled));
        let prior = port.state.snapshot.borrow().cached.clone().unwrap();
        port.state
            .snapshot
            .borrow_mut()
            .cached
            .as_mut()
            .unwrap()
            .release
            .download
            .as_mut()
            .unwrap()
            .url = "https://example.invalid/replacement".into();
        command(&original, 1).dispatch();
        command(&original, 5).dispatch();
        assert!(port.state.installs_started.borrow().is_empty());
        assert!(port.state.opened_urls.borrow().is_empty());
        // The same release can offer a different installation route. The
        // action identity includes that decision even without a paint update.
        port.state.snapshot.borrow_mut().cached = Some(prior);
        port.state.automatic_install.set(false);
        command(&original, 1).dispatch();
        assert!(port.state.installs_started.borrow().is_empty());
        // A fresh frame after a focus transition sees the new route.
        store.key(iptv_nav::Action::MoveRight);
        command(&frame.get(), 1).dispatch();
        assert_eq!(&*port.state.installs_started.borrow(), &["2.0.0"]);
        view().child(text("Changed primary checked"))
    }

    #[test]
    fn stale_primary_and_manual_commands_reject_replaced_asset_and_changed_route() {
        let mut app = crate::test_support::headless::Headless::start_controlled(
            nsh_engine::EngineConfig::new(nsh_core::element::Root::of::<ChangedPrimaryFixture>()),
        )
        .unwrap();
        app.wait_for("text:Changed primary checked").unwrap();
    }

    #[component]
    fn PromptRoundTripFixture() -> impl IntoElement {
        use crate::host::updates::Prompt;
        provide_context(FixtureSettings(signal(Arc::new(
            iptv_settings::Settings::default(),
        ))));
        let port = release_port();
        let tasks = FakeTasks::default();
        let store = UpdatesStore::new(port.clone(), tasks.clone(), Quiet, hooks());
        store.bind();
        store.open();
        let release = held_install(&port);
        port.state.install_prompt.replace(Some(Prompt {
            title: "Install update",
            description: "Synthetic permission".into(),
            actions: vec![],
            dismiss: "Cancel",
        }));
        store.activate_panel(1);
        let kit = Kit::new(
            ThemeFacts::new(signal(crate::theme::Theme::default())),
            InputFacts::new(signal(crate::Input::Keys)),
        );
        let model = PanelModel::mount(
            store,
            kit,
            TouchHook::new(|| {}),
            Scale::new(),
            computed(|| false),
        );
        bind(0, model);
        let frame = Sessions::<PanelModel>::frame(0);
        let original = frame.get();
        release.send(()).unwrap();
        tasks.poll_all();
        assert!(store.prompt_open());
        command(&original, 3).dispatch();
        command(&original, 4).dispatch();
        assert!(store.is_open());
        assert_eq!(port.state.canceled_downloads.get(), 0);
        store.back();
        tasks.poll_all();
        assert!(!store.prompt_open());
        // The panel stayed mounted, but pre-prompt events cannot act on it.
        command(&original, 3).dispatch();
        assert!(store.is_open());
        command(&frame.get(), 3).dispatch();
        assert!(!store.is_open());
        view().child(text("Prompt round trip checked"))
    }

    #[test]
    fn a_prompt_round_trip_retires_earlier_panel_actions() {
        let mut app = crate::test_support::headless::Headless::start_controlled(
            nsh_engine::EngineConfig::new(nsh_core::element::Root::of::<PromptRoundTripFixture>()),
        )
        .unwrap();
        app.wait_for("text:Prompt round trip checked").unwrap();
    }
}
