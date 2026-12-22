//! Stamped actions for ordinary startup library-recovery controls on the primary window.
//!
//! Security & boot boundary:
//! - Only active after `MixedRoot` mounts with a `render_startup_recovery` renderer.
//! - Never crosses JS for `RecoveryAction::UseFileKey` (unencrypted device file-key decision)
//!   or `failure.path` (raw filesystem details stay native in `startup_recovery_view.rs`).
//! - Confirmations (`confirm_fresh_card`) remain separate via `DialogPilot`.

use super::session::{Panel, Sessions, Stamp};
use crate::kit::facts::{Kit, TouchHook};
use crate::kit::i18n::tr;
use crate::kit::{fonts, list_rows::Mark, scale::Scale, ui_kit};
use crate::shell::startup_recovery_view::{MountedRecovery, notice_description};
use crate::shell::startup_view::FailureId;
use iptv_presentation::library_recovery::{Action as RecoveryAction, Retry};
use nsh_core::prelude::*;

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct RecoveryButton {
    pub id: String,
    pub label: String,
    pub background: String,
    pub color: String,
    pub focused: bool,
    pub disabled: bool,
    pub busy: bool,
    pub expanded: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct RecoveryFrame {
    pub open: bool,
    pub mount: u32,
    pub version: u32,
    pub font_family: String,
    pub body_size: f32,
    pub error_color: String,
    pub button_size: f32,
    pub button_height: f32,
    pub button_padding: f32,
    pub button_radius: f32,
    pub gap: f32,
    pub action_gap: f32,
    pub buttons: Vec<RecoveryButton>,
    pub retry_failed: Option<String>,
    pub notice: Option<String>,
}

#[derive(Clone, Default, PartialEq)]
struct Projection {
    target: Option<FailureId>,
    actions: Vec<RecoveryAction>,
    frame: RecoveryFrame,
}

#[derive(Clone, Copy)]
struct RecoveryPanel {
    kit: Kit,
    view: Memo<Projection>,
    mounted: MountedRecovery,
}

impl Panel for RecoveryPanel {
    type Projection = Projection;
    type Frame = RecoveryFrame;

    fn paint(self, frame: &mut Self::Frame) {
        let keys_shown = self.mounted.keys_shown() && self.kit.keys_shown();
        self.view.with(|current| {
            for (button, action) in frame.buttons.iter_mut().zip(&current.actions) {
                button.focused &= keys_shown;
                let mark = Mark::of(button.focused, false);
                let primary = matches!(
                    action,
                    RecoveryAction::RestoreBackup | RecoveryAction::Retry
                );
                button.background = css(ui_kit::button_fill(self.kit, mark, primary));
                button.color = css(mark.text());
            }
        });
    }

    fn visible(self) -> bool {
        self.view.with(|current| current.target.is_some())
    }

    fn project(self) -> Self::Projection {
        self.view.get()
    }

    fn frame(projection: &Self::Projection, stamp: Stamp) -> Self::Frame {
        RecoveryFrame {
            open: projection.target.is_some(),
            mount: stamp.mount,
            version: stamp.version,
            ..projection.frame.clone()
        }
    }
}

fn css(color: Rgba) -> String {
    format!("#{:08X}", u32::from(color))
}

fn project(mounted: MountedRecovery, size: Scale) -> Projection {
    let Some(failure) = mounted.failure() else {
        return Projection::default();
    };
    let controls = failure.controls;
    let confirming = controls.confirming_start_fresh().is_some();
    let available = controls.actions();
    // Never cross JS when the unencrypted device file-key security decision is offered,
    // or while the separate start-fresh confirmation is active.
    if confirming || available.contains(&RecoveryAction::UseFileKey) {
        return Projection::default();
    }

    let covered = mounted.covered();
    let working = controls.working();
    let disabled = working || covered;
    let retry = controls.retry();
    let expanded = controls.details();
    let restoring = controls.restoring_backup();
    let starting_fresh = controls.starting_fresh();

    let mut actions = Vec::with_capacity(available.len());
    let mut buttons = Vec::with_capacity(available.len());
    let mut push_button =
        |action: RecoveryAction, id: &str, label: &str, busy: bool, expanded: Option<bool>| {
            actions.push(action);
            buttons.push(RecoveryButton {
                id: id.to_owned(),
                label: label.to_owned(),
                focused: controls.focus() == action,
                disabled,
                busy,
                expanded,
                ..RecoveryButton::default()
            });
        };

    if available.contains(&RecoveryAction::RestoreBackup) {
        push_button(
            RecoveryAction::RestoreBackup,
            "store-recovery-restore",
            tr(if restoring {
                "Restoring backup…"
            } else {
                "Restore backup"
            }),
            restoring,
            None,
        );
    }
    if available.contains(&RecoveryAction::StartFresh) {
        push_button(
            RecoveryAction::StartFresh,
            "store-recovery-start-fresh",
            tr(if starting_fresh {
                "Starting fresh…"
            } else {
                "Start fresh"
            }),
            starting_fresh,
            None,
        );
    }
    if retry != Retry::Unavailable {
        push_button(
            RecoveryAction::Retry,
            "store-recovery-retry",
            tr(if retry == Retry::Checking {
                "Checking library…"
            } else {
                "Try again"
            }),
            retry == Retry::Checking,
            None,
        );
    }
    push_button(
        RecoveryAction::Details,
        "store-recovery-details-button",
        tr(if expanded {
            "Hide details"
        } else {
            "Show details"
        }),
        false,
        Some(expanded),
    );

    let retry_failed =
        (retry == Retry::Failed).then(|| tr("Patina still can’t open your library.").to_owned());
    let notice = failure.notice.map(notice_description);

    Projection {
        target: Some(failure.id),
        actions,
        frame: RecoveryFrame {
            open: true,
            font_family: fonts::SANS.to_owned(),
            body_size: size.text_px(fonts::LIST_SECONDARY).0,
            error_color: css(rgb(ui_kit::ERROR)),
            button_size: size.text_px(ui_kit::BUTTON).0,
            button_height: size.whole(ui_kit::TOUCH),
            button_padding: size.of(20.0),
            button_radius: crate::theme::RADIUS,
            gap: size.of(14.0),
            action_gap: size.of(8.0),
            buttons,
            retry_failed,
            notice,
            ..RecoveryFrame::default()
        },
    }
}

pub(crate) fn bind(
    mounted: MountedRecovery,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
) -> Memo<RecoveryFrame> {
    let view = computed(move || project(mounted, size));
    Sessions::bind(0, RecoveryPanel { kit, view, mounted }, Some(touch));
    Sessions::<RecoveryPanel>::frame(0)
}

#[derive(JsObject)]
pub struct RecoveryCommand {
    pub mount: u32,
    pub version: u32,
    pub action: u32,
}

impl RecoveryCommand {
    fn send(self) {
        Sessions::<RecoveryPanel>::send(
            Stamp {
                surface: 0,
                mount: self.mount,
                version: self.version,
            },
            |current| {
                let index = self.action as usize;
                let button = current.frame.buttons.get(index)?;
                let action = *current.actions.get(index)?;
                (!button.disabled && action != RecoveryAction::UseFileKey)
                    .then_some(move |panel: RecoveryPanel| panel.mounted.activate(action))
            },
        );
    }
}

#[module]
pub struct RecoveryPilot;
#[module]
impl RecoveryPilot {
    pub fn send(command: RecoveryCommand, _cx: &mut ModuleCx) {
        command.send();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kit::facts::{SettingsFacts, ThemeFacts};
    use crate::shell::startup_view::{Cause, Notice, StoreFailure};
    use crate::stores::chrome::{ChromeCommand, ChromeHooks, ChromeStore};
    use iptv_presentation::library_recovery::{Cause as RecoveryCause, Recovery};
    use std::cell::RefCell;
    use std::path::PathBuf;
    use std::rc::Rc;

    fn run_probe<C: nsh_core::element::Component<Props = ()> + 'static>() {
        let mut app = crate::test_support::headless::Headless::start_controlled(
            nsh_engine::EngineConfig::new(nsh_core::element::Root::of::<C>()),
        )
        .unwrap();
        app.wait_for("text:verified").unwrap();
        drop(app);
    }

    struct Fixture {
        chrome: ChromeStore,
        covered: Signal<bool>,
        log: Rc<RefCell<Vec<RecoveryAction>>>,
        frame: Memo<RecoveryFrame>,
        kit: Kit,
        touch: TouchHook,
    }

    fn fixture(failure: StoreFailure) -> Fixture {
        let covered = signal(false);
        let log = Rc::new(RefCell::new(Vec::new()));
        let log_ref = Rc::clone(&log);
        let hooks = ChromeHooks {
            recovery_covered: Rc::new(move || covered.get()),
            recovery_activate: Rc::new(move |action| log_ref.borrow_mut().push(action)),
            ..ChromeHooks::default()
        };
        let chrome = ChromeStore::new(SettingsFacts::new(signal(0)), hooks);
        chrome.apply(ChromeCommand::SetStoreStartupFailure(Some(failure)));
        let theme = ThemeFacts::new(signal(crate::theme::Theme::default()));
        let kit = Kit::new(theme, chrome.input_facts());
        let touch = TouchHook::new(|| {});
        let frame = bind(MountedRecovery(chrome), kit, touch, Scale::new());
        Fixture {
            chrome,
            covered,
            log,
            frame,
            kit,
            touch,
        }
    }

    #[test]
    fn use_file_key_stays_native_and_never_crosses_js() {
        #[component]
        fn Probe() -> impl IntoElement {
            let mut controls = Recovery::for_cause(RecoveryCause::KeyUnavailable, Retry::Ready);
            controls.set_file_key_available(true);
            let failure = StoreFailure {
                id: FailureId::default(),
                cause: Cause::LinuxLibraryKey {
                    message: "Keyring unavailable",
                    offer_file_key: true,
                },
                path: Some(PathBuf::from("/secret/home/iptv.sqlite")),
                suppress_path_in_details: false,
                controls,
                notice: None,
            };
            let mut ordinary = failure.clone();
            ordinary.cause = Cause::KeyUnavailable("Keyring unavailable");
            ordinary.controls.set_file_key_available(false);
            let Fixture {
                chrome,
                log,
                frame,
                kit,
                touch,
                ..
            } = fixture(ordinary);
            let render = Renderer::new(move |rendered: &RecoveryFrame| {
                let (mount, version) = (rendered.mount, rendered.version);
                let failure = failure.clone();
                let log = Rc::clone(&log);
                text(rendered.buttons[0].label.clone())
                    .test_id("typed-recovery-probe")
                    .on_press(move || {
                        chrome.apply(ChromeCommand::SetStoreStartupFailure(Some(failure.clone())));
                        RecoveryCommand {
                            mount,
                            version,
                            action: 0,
                        }
                        .send();
                        assert_eq!(frame.get_untracked(), RecoveryFrame::default());
                        assert!(log.borrow().is_empty());
                    })
            });
            global::<Option<super::super::MixedRootProps>>().set(Some(
                super::super::MixedRootProps {
                    render_startup_recovery: Prop::new(Some(render)),
                    ..Default::default()
                },
            ));
            crate::shell::startup_recovery_view::store_failure_layer(chrome, kit, touch)
        }
        let mut app = crate::test_support::headless::Headless::start_controlled(
            nsh_engine::EngineConfig::new(nsh_core::element::Root::of::<Probe>()),
        )
        .unwrap();
        app.wait_for("id:store-startup-failure >> id:typed-recovery-probe")
            .unwrap();
        app.press("id:typed-recovery-probe").unwrap();
        app.wait_for_gone("id:typed-recovery-probe", std::time::Duration::from_secs(5))
            .unwrap();
        app.wait_for("id:store-startup-failure >> id:store-recovery-use-file-key")
            .unwrap();
        app.wait_for(concat!(
            "text:A file key is stored unencrypted in a 0600 file in Patina’s data folder. ",
            "Anyone with access to your user account can read this library.",
        ))
        .unwrap();
    }

    #[test]
    fn visually_identical_replacements_reject_the_previous_command() {
        #[component]
        fn Probe() -> impl IntoElement {
            let mut failure = StoreFailure {
                id: FailureId::default(),
                cause: Cause::Other("Synthetic storage failure"),
                path: Some(PathBuf::from("synthetic-library.sqlite")),
                suppress_path_in_details: true,
                controls: Recovery::for_cause(RecoveryCause::Other, Retry::Ready),
                notice: None,
            };
            let Fixture {
                chrome, log, frame, ..
            } = fixture(failure.clone());
            let send = |stamp: &RecoveryFrame| {
                RecoveryCommand {
                    mount: stamp.mount,
                    version: stamp.version,
                    action: 0,
                }
                .send()
            };
            let mut current = frame.get_untracked();
            for _ in 0..2 {
                // Replace Other with KeyUnavailable, then replace the failure
                // again without changing its cause, actions or location.
                failure.id = FailureId::default();
                failure.cause = Cause::KeyUnavailable("Synthetic credential failure");
                failure.controls = Recovery::for_cause(RecoveryCause::KeyUnavailable, Retry::Ready);
                chrome.apply(ChromeCommand::SetStoreStartupFailure(Some(failure.clone())));
                send(&current);
                assert!(log.borrow().is_empty());
                let replacement = frame.get_untracked();
                assert_eq!(current.buttons, replacement.buttons);
                assert_eq!(current.mount, replacement.mount);
                assert!(replacement.version > current.version);
                current = replacement;
            }
            send(&current);
            assert_eq!(*log.borrow(), [RecoveryAction::Retry]);
            view().child(text("verified"))
        }
        run_probe::<Probe>();
    }

    #[test]
    fn pointer_repaint_keeps_the_keyboard_frame_command_live() {
        #[component]
        fn Probe() -> impl IntoElement {
            let Fixture {
                chrome, frame, log, ..
            } = fixture(StoreFailure {
                id: FailureId::default(),
                cause: Cause::KeyUnavailable("Synthetic startup failure"),
                path: None,
                suppress_path_in_details: true,
                controls: Recovery::for_cause(RecoveryCause::KeyUnavailable, Retry::Ready),
                notice: None,
            });
            chrome.apply(ChromeCommand::SetInput(crate::Input::Keys));
            let keyboard = frame.get_untracked();
            assert!(keyboard.buttons[0].focused);

            chrome.apply(ChromeCommand::PointerInput);
            let pointer = frame.get_untracked();
            assert!(!pointer.buttons[0].focused);
            assert_ne!(
                pointer.buttons[0].background,
                keyboard.buttons[0].background
            );
            assert_eq!(
                (pointer.mount, pointer.version),
                (keyboard.mount, keyboard.version)
            );
            RecoveryCommand {
                mount: keyboard.mount,
                version: keyboard.version,
                action: 0,
            }
            .send();
            assert_eq!(*log.borrow(), [RecoveryAction::Retry]);
            view().child(text("verified"))
        }
        run_probe::<Probe>();
    }

    #[test]
    fn working_recovery_projects_busy_controls_and_rejects_commands() {
        #[component]
        fn Probe() -> impl IntoElement {
            use iptv_presentation::library_recovery::Effect;

            let failure = StoreFailure {
                id: FailureId::default(),
                cause: Cause::Corrupt,
                path: None,
                suppress_path_in_details: true,
                controls: Recovery::for_cause(RecoveryCause::Corrupt, Retry::Unavailable),
                notice: None,
            };
            let Fixture {
                chrome, frame, log, ..
            } = fixture(failure.clone());
            for (action, button_id, label) in [
                (
                    RecoveryAction::Retry,
                    "store-recovery-retry",
                    "Checking library…",
                ),
                (
                    RecoveryAction::RestoreBackup,
                    "store-recovery-restore",
                    "Restoring backup…",
                ),
                (
                    RecoveryAction::StartFresh,
                    "store-recovery-start-fresh",
                    "Starting fresh…",
                ),
            ] {
                let mut working = failure.clone();
                let effect = if action == RecoveryAction::Retry {
                    working.cause = Cause::KeyUnavailable("Synthetic startup failure");
                    working.controls =
                        Recovery::for_cause(RecoveryCause::KeyUnavailable, Retry::Ready);
                    working.controls.activate(action)
                } else {
                    working.controls.set_restore_available(true);
                    let effect = working.controls.activate(action);
                    if action == RecoveryAction::StartFresh {
                        working.controls.confirm_start_fresh()
                    } else {
                        effect
                    }
                };
                assert_ne!(effect, Effect::None);
                chrome.apply(ChromeCommand::SetStoreStartupFailure(Some(working)));
                let working = frame.get_untracked();
                let busy = working
                    .buttons
                    .iter()
                    .find(|button| button.id == button_id)
                    .unwrap();
                assert_eq!(busy.label, label);
                assert!(busy.busy);
                assert!(working.buttons.iter().all(|button| button.disabled));
                RecoveryCommand {
                    mount: working.mount,
                    version: working.version,
                    action: 0,
                }
                .send();
                assert!(log.borrow().is_empty());
            }
            view().child(text("verified"))
        }
        run_probe::<Probe>();
    }

    #[test]
    fn ordinary_recovery_omits_paths_dispatches_fresh_and_fences_stale_or_covered() {
        #[component]
        fn Probe() -> impl IntoElement {
            let secret_path = "/private/user/data/iptv.sqlite";
            let failure = StoreFailure {
                id: FailureId::default(),
                cause: Cause::Corrupt,
                path: Some(PathBuf::from(secret_path)),
                suppress_path_in_details: false,
                controls: Recovery::for_cause(RecoveryCause::Corrupt, Retry::Unavailable),
                notice: Some(Notice::Message("Backup could not be read.")),
            };
            let Fixture {
                chrome,
                covered,
                log,
                frame,
                ..
            } = fixture(failure.clone());

            let first = frame.get_untracked();
            assert!(first.open);
            assert_eq!(
                first
                    .buttons
                    .iter()
                    .map(|b| b.id.as_str())
                    .collect::<Vec<_>>(),
                vec![
                    "store-recovery-restore",
                    "store-recovery-start-fresh",
                    "store-recovery-details-button",
                ]
            );
            // Raw filesystem path must never appear in the JS frame.
            let serialized = format!("{first:?}");
            assert!(!serialized.contains(secret_path));
            assert!(!serialized.contains("iptv.sqlite"));

            // Fresh command dispatches RestoreBackup (index 0).
            RecoveryCommand {
                mount: first.mount,
                version: first.version,
                action: 0,
            }
            .send();
            assert_eq!(*log.borrow(), vec![RecoveryAction::RestoreBackup]);

            // Covered screen disables buttons, bumps version, and rejects both stale and covered commands.
            covered.set(true);
            let covered_frame = frame.get_untracked();
            assert!(covered_frame.version > first.version);
            assert!(covered_frame.buttons.iter().all(|b| b.disabled));
            RecoveryCommand {
                mount: first.mount,
                version: first.version,
                action: 1,
            }
            .send();
            RecoveryCommand {
                mount: covered_frame.mount,
                version: covered_frame.version,
                action: 1,
            }
            .send();
            assert_eq!(*log.borrow(), vec![RecoveryAction::RestoreBackup]);

            // Uncover: fresh version dispatches Details (index 2); stale version still rejected.
            covered.set(false);
            let uncovered = frame.get_untracked();
            assert!(uncovered.version > covered_frame.version);
            RecoveryCommand {
                mount: first.mount,
                version: first.version,
                action: 2,
            }
            .send();
            RecoveryCommand {
                mount: uncovered.mount,
                version: uncovered.version,
                action: 2,
            }
            .send();
            assert_eq!(
                *log.borrow(),
                vec![RecoveryAction::RestoreBackup, RecoveryAction::Details]
            );

            // Entering start-fresh confirmation closes RecoveryFrame and fences old version.
            let mut confirming_failure = failure;
            confirming_failure
                .controls
                .activate(RecoveryAction::StartFresh);
            chrome.apply(ChromeCommand::SetStoreStartupFailure(Some(
                confirming_failure,
            )));
            let confirming = frame.get_untracked();
            assert!(!confirming.open);
            RecoveryCommand {
                mount: uncovered.mount,
                version: uncovered.version,
                action: 1,
            }
            .send();
            assert_eq!(
                *log.borrow(),
                vec![RecoveryAction::RestoreBackup, RecoveryAction::Details]
            );
            view().child(text("verified"))
        }
        run_probe::<Probe>();
    }
}
