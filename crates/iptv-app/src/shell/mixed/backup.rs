//! NSH transport for the Backup restore-review mixed-screens panel.
//!
//! Reuses [`super::session::Sessions`] for per-surface mount leases,
//! monotonic frame versions, and stale-command rejection.

use crate::kit::facts::TouchHook;
use crate::library_ui::backup::model::{BackupFrame, BackupProjection, Model};
use nsh_core::prelude::*;

use super::session::{Panel, Sessions, Stamp};

#[derive(JsObject)]
pub struct BackupCommand {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub action: u32,
}

impl Panel for Model {
    type Projection = BackupProjection;
    type Frame = BackupFrame;

    fn paint(self, frame: &mut Self::Frame) {
        self.paint_focus(frame);
    }

    fn visible(self) -> bool {
        Model::visible(self)
    }

    fn project(self) -> Self::Projection {
        Model::project(self)
    }

    fn frame(p: &Self::Projection, stamp: Stamp) -> Self::Frame {
        BackupFrame {
            surface: stamp.surface,
            mount: stamp.mount,
            version: stamp.version,
            ..p.frame.clone()
        }
    }
}

pub(crate) fn bind(surface: usize, model: Model, touch: TouchHook) -> Memo<BackupFrame> {
    Sessions::bind(surface, model, Some(touch));
    Sessions::<Model>::frame(surface as u32)
}

fn dispatch(command: BackupCommand) -> bool {
    let BackupCommand {
        surface,
        mount,
        version,
        action,
    } = command;
    Sessions::<Model>::send(
        Stamp {
            surface,
            mount,
            version,
        },
        |p| p.resolve(action),
    )
}

#[module]
pub struct BackupPilot;

#[module]
impl BackupPilot {
    pub fn send(command: BackupCommand, _cx: &mut ModuleCx) {
        dispatch(command);
    }
}

#[cfg(test)]
mod tests {
    use nsh_core::element::{Runtime, signal};

    use super::{BackupCommand, BackupFrame, Model, Sessions, bind, dispatch};
    use crate::library_ui::backup::model::test_support::BackupHarness;

    fn current_frame(surface: u32) -> BackupFrame {
        Sessions::<Model>::frame(surface).get_untracked()
    }

    #[test]
    fn backup_projection_sanitizes_raw_path_and_tracks_focus_and_schedule() {
        let rt = Runtime::default();
        let _entered = rt.enter();

        // Raw path input must never cross into JS; only the display basename is projected.
        let harness = BackupHarness::open_review(Some("/Users/private/secret-dir/library.patina"));
        let (touch, touches) = BackupHarness::touch_hook();
        harness.owner.run(|| bind(0, harness.model, touch));

        let initial = current_frame(0);
        assert!(initial.open);
        assert_eq!(initial.rows.len(), 1);
        assert_eq!(initial.rows[0].id, "restore-file");
        assert_eq!(initial.rows[0].title, "library.patina");
        assert!(
            !initial.rows[0].title.contains('/') && !initial.rows[0].title.contains("secret-dir"),
            "raw filesystem path must never leak to JS"
        );

        // Windows backslash-delimited paths must also be sanitized on Unix hosts, and `..` rejected.
        assert_eq!(
            crate::library_ui::backup::model::sanitize_backup_filename(
                r"C:\Users\private\secret-dir\library.patina"
            ),
            Some("library.patina".to_owned())
        );
        assert_eq!(
            crate::library_ui::backup::model::sanitize_backup_filename(r"C:\Users\private\.."),
            None
        );
        assert_eq!(
            crate::library_ui::backup::model::sanitize_backup_filename("."),
            None
        );
        assert_eq!(
            crate::library_ui::backup::model::sanitize_backup_filename(""),
            None
        );
        assert_eq!(initial.actions.len(), 2);
        // Safe default focus is Cancel before the user moves to Schedule restore.
        assert!(!initial.actions[0].focused);
        assert!(initial.actions[1].focused);

        // Moving keyboard focus updates projection version and focused action.
        harness.move_focus_left();
        let moved = current_frame(0);
        assert!(moved.version > initial.version);
        assert!(moved.actions[0].focused);
        assert!(!moved.actions[1].focused);

        // Stale command from previous version is rejected.
        let stale_ok = dispatch(BackupCommand {
            surface: initial.surface,
            mount: initial.mount,
            version: initial.version,
            action: initial.actions[0].action,
        });
        assert!(!stale_ok, "stale version command must be rejected");
        assert!(harness.is_open());
        assert_eq!(touches.get(), 0);

        // Current Schedule restore action resolves the review and stages the backup.
        let ok = dispatch(BackupCommand {
            surface: moved.surface,
            mount: moved.mount,
            version: moved.version,
            action: moved.actions[0].action,
        });
        assert!(ok);
        harness.poll();
        assert!(!harness.is_open());
        assert_eq!(touches.get(), 1);
        assert!(
            harness.calls().iter().any(|c| c == "stage_restore"),
            "Schedule restore must invoke native stage_restore"
        );

        harness.dispose();
    }

    #[test]
    fn covered_restore_drops_old_commands_and_only_schedules_once_after_uncover() {
        let rt = Runtime::default();
        let _entered = rt.enter();
        let harness = BackupHarness::open_review(Some("library.patinabackup"));
        let (touch, touches) = BackupHarness::touch_hook();
        let covered = harness.owner.run(|| {
            let hidden = signal(false);
            bind(0, harness.model.with_cover(move || hidden.get()), touch);
            hidden
        });
        let schedule = |frame: &BackupFrame| {
            dispatch(BackupCommand {
                surface: frame.surface,
                mount: frame.mount,
                version: frame.version,
                action: frame.actions[0].action,
            })
        };
        let before = current_frame(0);
        covered.set(true);
        assert!(!schedule(&before));
        let under = current_frame(0);
        assert!(under.actions.iter().all(|button| button.disabled));
        assert!(!schedule(&under));
        covered.set(false);
        assert!(!schedule(&before));
        assert_eq!(touches.get(), 0);
        let fresh = current_frame(0);
        assert!(schedule(&fresh));
        assert!(!schedule(&fresh));
        harness.poll();
        assert_eq!(
            harness
                .calls()
                .iter()
                .filter(|c| *c == "stage_restore")
                .count(),
            1
        );
        assert_eq!(touches.get(), 1);
        harness.dispose();
    }

    #[test]
    fn stale_mount_and_cross_surface_commands_cannot_affect_replacement_review() {
        let rt = Runtime::default();
        let _entered = rt.enter();

        let first = BackupHarness::open_review(Some("first.patina"));
        let (touch_first, touches_first) = BackupHarness::touch_hook();
        first.owner.run(|| bind(0, first.model, touch_first));
        let old_frame = current_frame(0);

        // Mount a replacement review on the same surface and dispose the old owner.
        let replacement = BackupHarness::open_review(Some("replacement.patina"));
        let (touch_second, touches_second) = BackupHarness::touch_hook();
        replacement
            .owner
            .run(|| bind(0, replacement.model, touch_second));
        first.dispose();

        let new_frame = current_frame(0);
        assert_ne!(new_frame.mount, old_frame.mount);
        assert_eq!(new_frame.rows[0].title, "replacement.patina");

        // Old mount lease and wrong surface commands are ignored.
        assert!(!dispatch(BackupCommand {
            surface: 0,
            mount: old_frame.mount,
            version: old_frame.version,
            action: old_frame.actions[0].action,
        }));
        assert!(!dispatch(BackupCommand {
            surface: 0,
            mount: old_frame.mount,
            version: new_frame.version,
            action: old_frame.actions[0].action,
        }));
        assert!(!dispatch(BackupCommand {
            surface: 1,
            mount: new_frame.mount,
            version: new_frame.version,
            action: new_frame.actions[0].action,
        }));
        assert!(replacement.is_open());
        assert_eq!(touches_first.get(), 0);
        assert_eq!(touches_second.get(), 0);

        // Replacement's own Cancel action closes without staging.
        assert!(dispatch(BackupCommand {
            surface: 0,
            mount: new_frame.mount,
            version: new_frame.version,
            action: new_frame.actions[1].action,
        }));
        replacement.poll();
        assert!(!replacement.is_open());
        assert_eq!(touches_second.get(), 1);
        assert!(
            !replacement.calls().iter().any(|c| c == "stage_restore"),
            "Cancel must not stage the backup"
        );

        replacement.dispose();
    }

    #[test]
    fn keyboard_to_pointer_input_switch_retains_panel_paint_without_retiring_press() {
        use crate::kit::facts::{InputFacts, Kit, ThemeFacts};

        let rt = Runtime::default();
        let _entered = rt.enter();

        let harness = BackupHarness::open_review(Some("library.patina"));
        let (touch, touches) = BackupHarness::touch_hook();
        let (input, covered) = harness.owner.run(|| {
            let input = signal(crate::Input::Keys);
            let covered = signal(false);
            let kit = Kit::new(
                ThemeFacts::new(signal(crate::theme::Theme::default())),
                InputFacts::new(input),
            );
            bind(
                0,
                harness
                    .model
                    .with_kit(kit)
                    .with_cover(move || covered.get()),
                touch,
            );
            (input, covered)
        });

        let keys_frame = current_frame(0);
        assert!(keys_frame.open);
        assert!(keys_frame.actions[1].focused);

        // Switching keyboard -> pointer input repaints focus and reveal via Panel::paint
        // without bumping frame.version or retiring a valid press.
        input.set(crate::Input::Pointer);
        let pointer_frame = current_frame(0);
        assert!(!pointer_frame.reveal);
        assert!(pointer_frame.actions.iter().all(|a| !a.focused));
        assert_eq!(
            pointer_frame.version, keys_frame.version,
            "keyboard-to-pointer focus paint change must not bump BackupFrame.version"
        );

        // Cover still retires commands even when input mode changed.
        covered.set(true);
        assert!(
            !dispatch(BackupCommand {
                surface: keys_frame.surface,
                mount: keys_frame.mount,
                version: keys_frame.version,
                action: keys_frame.actions[0].action,
            }),
            "covered Backup must still reject pre-cover stamp"
        );
        covered.set(false);
        assert!(
            !dispatch(BackupCommand {
                surface: keys_frame.surface,
                mount: keys_frame.mount,
                version: keys_frame.version,
                action: keys_frame.actions[0].action,
            }),
            "pre-cover stamp must stay retired after uncover"
        );
        assert_eq!(touches.get(), 0);

        // Fresh post-uncover keyboard -> pointer transition keeps stamp valid and dispatches.
        input.set(crate::Input::Keys);
        let fresh_keys = current_frame(0);
        assert!(fresh_keys.actions[1].focused);
        input.set(crate::Input::Pointer);
        let fresh_pointer = current_frame(0);
        assert!(fresh_pointer.actions.iter().all(|a| !a.focused));
        assert_eq!(fresh_pointer.version, fresh_keys.version);

        assert!(
            dispatch(BackupCommand {
                surface: fresh_keys.surface,
                mount: fresh_keys.mount,
                version: fresh_keys.version,
                action: fresh_keys.actions[0].action,
            }),
            "valid press across keyboard-to-pointer switch must not be dropped"
        );
        harness.poll();
        assert!(!harness.is_open());
        assert_eq!(touches.get(), 1);
        assert!(harness.calls().iter().any(|c| c == "stage_restore"));

        harness.dispose();
    }
}
