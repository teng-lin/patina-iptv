//! Instance-scoped transport for the mounted Updates card.
use nsh_core::prelude::*;

use super::session::{InputSource, Panel, Sessions, Stamp};
use crate::screens::updates_view::model::{PanelModel, PanelProjection, UpdatesLayout};

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct UpdatesButton {
    pub action: u32,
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
    pub version: u32,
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
        Sessions::<PanelModel>::send(
            Stamp {
                surface: self.surface,
                mount: self.mount,
                version: self.version,
            },
            |p| {
                if p.prompt_open || p.covered {
                    return None;
                }
                let action = p
                    .controls
                    .iter()
                    .find(|c| c.action as u32 == self.action && c.enabled)?
                    .action;
                let expected = p.clone();
                Some(move |model: PanelModel| model.dispatch(&expected, action))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::updates::{ReleaseCheck, ReleaseStatus, Snapshot};
    use crate::kit::{
        facts::{InputFacts, Kit, ThemeFacts, TouchHook},
        scale::{FixtureSettings, Scale},
    };
    use crate::stores::{
        fakes::updates::{FakeUpdatesPort, hooks},
        ports::{BoxFuture, NoticePort, StoreNotice, TaskPort},
        updates::UpdatesStore,
    };
    use iptv_runtime::app_updates::github::{DownloadLink, ReleaseInfo};
    use std::sync::Arc;

    struct NoTasks;
    impl TaskPort for NoTasks {
        fn spawn(&self, _: BoxFuture<()>) {}
    }
    struct Quiet;
    impl NoticePort for Quiet {
        fn notify(&self, _: StoreNotice) {}
    }

    #[component]
    fn StaleUpdatesFixture() -> impl IntoElement {
        provide_context(FixtureSettings(signal(Arc::new(
            iptv_settings::Settings::default(),
        ))));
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
        let command = |frame: UpdatesFrame, action| UpdatesCommand {
            surface: frame.surface,
            mount: frame.mount,
            version: frame.version,
            action,
        };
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
        command(original.clone(), 2).dispatch();
        assert!(port.state.skipped_versions.borrow().is_empty());
        assert_eq!(touch_count.get(), 0);
        store.close();
        store.open();
        command(original, 3).dispatch();
        assert!(store.is_open(), "late Later must not close a new opening");
        command(frame.get(), 2).dispatch();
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
}
