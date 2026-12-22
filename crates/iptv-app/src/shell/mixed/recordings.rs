//! NSH transport for the Recordings mixed-pilot control bar.
//!
//! One slot per supported surface, one mount lease per opening. Commands are
//! resolved strictly against the `(surface, mount, version)` projection that
//! emitted them.

use crate::kit::facts::TouchHook;
use crate::screens::recordings_view::model::{
    Model,
    pilot::{Projection, RecordingsFrame as Frame},
};
use nsh_core::prelude::*;

#[derive(JsObject)]
pub struct RecordingsCommand {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub action: u32,
}

use super::session::{Panel, Sessions, Stamp};
impl Panel for Model {
    type Projection = Projection;
    type Frame = Frame;
    fn visible(self) -> bool {
        Model::visible(self)
    }
    fn project(self) -> Self::Projection {
        Model::project(self)
    }
    fn frame(p: &Self::Projection, stamp: Stamp) -> Self::Frame {
        Frame {
            surface: stamp.surface,
            mount: stamp.mount,
            version: stamp.version,
            ..p.frame.clone()
        }
    }
}
pub(crate) fn bind(surface: usize, model: Model, touch: TouchHook) {
    Sessions::bind(surface, model, Some(touch));
}
fn dispatch(command: RecordingsCommand) {
    let RecordingsCommand {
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
pub struct RecordingsPilot;
#[module]
impl RecordingsPilot {
    pub fn frame(surface: u32, _cx: &mut ModuleCx) -> Memo<Frame> {
        Sessions::<Model>::frame(surface)
    }
    pub fn send(command: RecordingsCommand, _cx: &mut ModuleCx) {
        dispatch(command);
    }
}
#[cfg(test)]
mod tests {
    use iptv_core::recording::{JobId, Status};
    use nsh_core::element::Runtime;

    use super::{RecordingsCommand, bind, dispatch};
    use crate::screens::recordings_view::model::{RecordingsHarness, sample_job};

    fn current_frame(surface: usize) -> super::Frame {
        super::Sessions::<super::Model>::frame(surface as u32).get()
    }
    #[test]
    fn background_status_update_invalidates_stale_row_actions_and_preserves_delete_confirmation() {
        let rt = Runtime::default();
        let _entered = rt.enter();
        let harness = RecordingsHarness::open(vec![sample_job(1, "Match Live", Status::Recording)]);
        let (touch, touches) = RecordingsHarness::touch_hook();
        harness.owner.run(|| bind(0, harness.model, touch));

        assert!(current_frame(0).actions.is_empty());
        harness.open_actions();
        let initial = current_frame(0);
        assert!(initial.open);
        assert_eq!(initial.total, 1);
        assert_eq!(initial.active, 1);
        assert_eq!(initial.focused_title, "Match Live");
        let stop_action = initial
            .actions
            .iter()
            .find(|a| a.title.contains("Stop"))
            .expect("recording job exposes Stop action")
            .action;

        // Background status transition: Recording -> Completed.
        harness.set_status(JobId(1), Status::Completed);
        harness.clear_calls();
        harness.open_actions();
        let updated = current_frame(0);
        assert_eq!(updated.active, 0);
        assert_eq!(updated.total, 1);
        assert!(updated.version > initial.version);
        assert!(
            updated.actions.iter().all(|a| !a.title.contains("Stop")),
            "completed job no longer offers Stop"
        );

        // Stale row action from before the background status update must be ignored.
        dispatch(RecordingsCommand {
            surface: initial.surface,
            mount: initial.mount,
            version: initial.version,
            action: stop_action,
        });
        assert!(
            harness.calls().is_empty(),
            "stale Stop command must not reach the store"
        );
        assert_eq!(touches.get(), 0);

        // Replacing the row with a different job also invalidates any action captured
        // against the previous row's version.
        let old_delete = updated
            .actions
            .iter()
            .find(|a| a.title.contains("Delete"))
            .expect("completed job exposes Delete action")
            .action;
        harness.replace_jobs(vec![sample_job(2, "Late Night", Status::Completed)]);
        harness.clear_calls();
        harness.open_actions();
        let replaced = current_frame(0);
        assert_eq!(replaced.focused_title, "Late Night");
        assert!(replaced.version > updated.version);
        dispatch(RecordingsCommand {
            surface: updated.surface,
            mount: updated.mount,
            version: updated.version,
            action: old_delete,
        });
        assert!(!harness.has_delete_confirmation());
        assert!(harness.calls().is_empty());

        // Current Delete action must open confirmation (preserving confirmation policy),
        // not delete immediately.
        let delete_action = replaced
            .actions
            .iter()
            .find(|a| a.title.contains("Delete"))
            .expect("replaced job exposes Delete action")
            .action;
        dispatch(RecordingsCommand {
            surface: replaced.surface,
            mount: replaced.mount,
            version: replaced.version,
            action: delete_action,
        });
        assert!(harness.has_delete_confirmation());
        assert_eq!(harness.visible_count(), 1);
        assert!(
            !harness
                .calls()
                .iter()
                .any(|c| c.starts_with("delete_recording(")),
            "Delete must wait for confirmation"
        );

        // While the native confirmation owns input, no TSX controls are live.
        assert!(!current_frame(0).open);
        let before_stale = touches.get();
        dispatch(RecordingsCommand {
            surface: replaced.surface,
            mount: replaced.mount,
            version: replaced.version,
            action: replaced.close,
        });
        dispatch(RecordingsCommand {
            surface: replaced.surface,
            mount: replaced.mount,
            version: replaced.version,
            action: delete_action,
        });
        assert!(harness.has_delete_confirmation());
        assert!(harness.is_open());
        assert_eq!(touches.get(), before_stale);

        // Native Cancel restores the library without deleting the job.
        harness.cancel_confirmation();
        assert!(!harness.has_delete_confirmation());
        assert_eq!(harness.visible_count(), 1);

        // Requesting delete again and confirming deletes the recording.
        harness.open_actions();
        let after_cancel = current_frame(0);
        let delete_again = after_cancel
            .actions
            .iter()
            .find(|a| a.title.contains("Delete"))
            .expect("Delete still offered after cancel")
            .action;
        dispatch(RecordingsCommand {
            surface: after_cancel.surface,
            mount: after_cancel.mount,
            version: after_cancel.version,
            action: delete_again,
        });
        assert!(harness.has_delete_confirmation());
        assert!(!current_frame(0).open);
        harness.confirm_delete();
        assert!(!harness.has_delete_confirmation());
        assert_eq!(harness.visible_count(), 0);
        assert!(harness.calls().iter().any(|c| c == "delete_recording(2)"));

        harness.dispose();
    }

    #[test]
    fn old_mount_callbacks_cannot_affect_replacement_model() {
        let rt = Runtime::default();
        let _entered = rt.enter();

        let first = RecordingsHarness::open(vec![sample_job(10, "First", Status::Completed)]);
        let (touch_first, touches_first) = RecordingsHarness::touch_hook();
        first.owner.run(|| bind(0, first.model, touch_first));
        first.open_actions();
        let old_frame = current_frame(0);
        let old_delete = old_frame
            .actions
            .iter()
            .find(|a| a.title.contains("Delete"))
            .expect("first model exposes Delete")
            .action;

        // Mount replacement on the same surface, then dispose the first owner.
        let replacement =
            RecordingsHarness::open(vec![sample_job(20, "Replacement", Status::Completed)]);
        let (touch_second, touches_second) = RecordingsHarness::touch_hook();
        replacement
            .owner
            .run(|| bind(0, replacement.model, touch_second));
        first.dispose();

        let new_frame = current_frame(0);
        assert_ne!(new_frame.mount, old_frame.mount);
        assert_eq!(new_frame.focused_title, "Replacement");

        // Old callback carrying the previous mount lease cannot close or mutate replacement.
        dispatch(RecordingsCommand {
            surface: old_frame.surface,
            mount: old_frame.mount,
            version: old_frame.version,
            action: old_frame.close,
        });
        dispatch(RecordingsCommand {
            surface: old_frame.surface,
            mount: old_frame.mount,
            version: new_frame.version,
            action: old_delete,
        });
        assert!(replacement.is_open());
        assert!(!replacement.has_delete_confirmation());
        assert_eq!(replacement.visible_count(), 1);
        assert_eq!(touches_first.get(), 0);
        assert_eq!(touches_second.get(), 0);

        // Replacement's own current command works normally.
        dispatch(RecordingsCommand {
            surface: new_frame.surface,
            mount: new_frame.mount,
            version: new_frame.version,
            action: new_frame.close,
        });
        assert!(!replacement.is_open());
        assert_eq!(touches_second.get(), 1);

        replacement.dispose();
    }

    #[test]
    fn parental_overlay_retires_the_covered_recordings_commands() {
        use crate::kit::overlay::Overlay;
        use crate::stores::{
            fakes::{
                NoTasks,
                parental::{FakeParentalPort, FakeParentalState},
            },
            parental::{ParentalHooks, ParentalStore},
            ports::{KeyboardPort, NoticePort, StoreNotice},
            window::FixtureStores,
        };
        use iptv_core::parental::Target;
        use iptv_presentation::parental::Phase;
        use nsh_core::prelude::computed;
        use std::rc::Rc;

        struct NoUi;
        impl NoticePort for NoUi {
            fn notify(&self, notice: StoreNotice) {
                panic!("unexpected parental notice: {notice:?}");
            }
        }
        impl KeyboardPort for NoUi {
            fn dismiss_keyboard(&self) {}
        }

        let rt = Runtime::default();
        let _entered = rt.enter();
        let harness = RecordingsHarness::open(vec![sample_job(
            10,
            "Generated recording",
            Status::Completed,
        )]);
        let owner = harness.owner;
        let store = harness.store();
        let (touch, touches) = RecordingsHarness::touch_hook();
        let covered = move || Overlay::Recordings.accessibility_covered(owner);
        let parental = owner.run(|| {
            let parental = ParentalStore::new(
                FakeParentalPort {
                    state: Rc::new(FakeParentalState::default()),
                },
                NoTasks,
                NoUi,
                NoUi,
                ParentalHooks::default(),
            );
            FixtureStores::default()
                .with(store)
                .with(parental)
                .provide();
            bind(0, super::Model::mount(store, computed(covered)), touch);
            parental
        });
        harness.open_actions();
        let before = current_frame(0);
        let delete = before
            .actions
            .iter()
            .find(|a| a.title.contains("Delete"))
            .unwrap()
            .action;
        let send = |frame: &super::Frame, action| {
            dispatch(RecordingsCommand {
                surface: frame.surface,
                mount: frame.mount,
                version: frame.version,
                action,
            })
        };
        assert!(before.open);
        assert!(!covered());
        harness.clear_calls();

        parental.show(Target::live(1, "generated"), Phase::Unlock, || {
            panic!("not granted")
        });
        assert!(parental.is_open());
        assert!(covered());
        send(&before, before.close);
        send(&before, delete);
        assert!(harness.is_open());
        assert!(!harness.has_delete_confirmation());
        assert!(harness.calls().is_empty());
        assert_eq!(touches.get(), 0);
        assert!(!current_frame(0).open);

        parental.abort();
        assert!(!parental.is_open());
        assert!(!covered());
        let fresh = current_frame(0);
        assert!(fresh.open);
        assert_eq!(fresh.mount, before.mount);
        assert!(fresh.version > before.version);
        send(&before, before.close);
        send(&before, delete);
        assert!(harness.is_open());
        assert!(!harness.has_delete_confirmation());
        assert_eq!(touches.get(), 0);
        let fresh_delete = fresh
            .actions
            .iter()
            .find(|a| a.title.contains("Delete"))
            .unwrap()
            .action;
        send(&fresh, fresh_delete);
        assert!(harness.has_delete_confirmation());
        assert_eq!(touches.get(), 1);
        harness.dispose();
    }

    #[test]
    fn four_surfaces_dispatch_independent_actions_and_reject_cross_window_stale_commands() {
        let rt = Runtime::default();
        let _entered = rt.enter();

        let surfaces = crate::playback::player::SURFACES;
        assert_eq!(surfaces, 4);

        let harnesses = [
            RecordingsHarness::open(vec![sample_job(100, "Main Rec", Status::Completed)]),
            RecordingsHarness::open(vec![sample_job(200, "Peer 1 Rec", Status::Completed)]),
            RecordingsHarness::open(vec![sample_job(300, "Peer 2 Rec", Status::Completed)]),
            RecordingsHarness::open(vec![sample_job(400, "Peer 3 Rec", Status::Completed)]),
        ];
        let mut touches = Vec::with_capacity(surfaces);
        for (surface, h) in harnesses.iter().enumerate() {
            let (hook, count) = RecordingsHarness::touch_hook();
            h.owner.run(|| bind(surface, h.model, hook));
            h.open_actions();
            touches.push(count);
        }

        let frames: Vec<_> = (0..surfaces).map(current_frame).collect();
        for (surface, frame) in frames.iter().enumerate() {
            assert!(frame.open, "surface {surface} open");
            assert_eq!(frame.surface, surface as u32);
            harnesses[surface].clear_calls();
        }
        // A valid Close action must still be rejected on every other surface,
        // even if the destination version happens to match.
        for (from, frame) in frames.iter().enumerate() {
            for (to, target) in frames.iter().enumerate() {
                if from != to {
                    dispatch(RecordingsCommand {
                        surface: target.surface,
                        mount: frame.mount,
                        version: target.version,
                        action: frame.close,
                    });
                }
            }
        }
        for (surface, h) in harnesses.iter().enumerate() {
            assert!(h.is_open(), "misrouted command closed surface {surface}");
            assert!(h.calls().is_empty(), "misrouted command reached the store");
            assert_eq!(touches[surface].get(), 0);
        }

        // A covered panel rejects its controls without affecting another surface.
        for (surface, h) in harnesses.iter().enumerate() {
            let frame = &frames[surface];
            h.set_covered(true);
            dispatch(RecordingsCommand {
                surface: frame.surface,
                mount: frame.mount,
                version: frame.version,
                action: frame.close,
            });
            assert!(h.is_open());
            assert_eq!(touches[surface].get(), 0);
            assert!(!current_frame(surface).open);
            for peer in 0..surfaces {
                if peer != surface {
                    assert!(current_frame(peer).open);
                }
            }
            h.set_covered(false);
            let fresh = current_frame(surface);
            assert!(fresh.version > frame.version);
            dispatch(RecordingsCommand {
                surface: frame.surface,
                mount: frame.mount,
                version: frame.version,
                action: frame.close,
            });
            assert!(h.is_open());
            assert_eq!(touches[surface].get(), 0);
        }

        // Each fresh command is live on its own surface, including after peers close.
        for (surface, h) in harnesses.into_iter().enumerate() {
            let frame = current_frame(surface);
            dispatch(RecordingsCommand {
                surface: frame.surface,
                mount: frame.mount,
                version: frame.version,
                action: frame.close,
            });
            assert!(!h.is_open());
            assert_eq!(touches[surface].get(), 1);
            h.dispose();
        }
    }

    #[test]
    fn keyboard_action_cursor_updates_selected_projection_while_pointer_actions_stay_stable() {
        let rt = Runtime::default();
        let _entered = rt.enter();

        let mut job = sample_job(42, "Evening Match", Status::Completed);
        job.bytes = 4 * 1024 * 1024;
        let harness = RecordingsHarness::open(vec![job]);
        let (touch, touches) = RecordingsHarness::touch_hook();
        harness.owner.run(|| bind(0, harness.model, touch));

        harness.open_actions();
        let f0 = current_frame(0);
        assert_eq!(
            f0.actions.len(),
            3,
            "completed job offers Play, Play from beginning, Delete"
        );
        assert!(f0.actions[0].selected);
        assert!(!f0.actions[1].selected);
        assert!(!f0.actions[2].selected);

        // Keyboard Down moves the Rust action cursor and updates the projected highlight.
        harness.store().key(iptv_nav::Action::MoveDown);
        let f1 = current_frame(0);
        assert!(f1.version > f0.version);
        assert!(!f1.actions[0].selected);
        assert!(f1.actions[1].selected);
        assert!(!f1.actions[2].selected);

        harness.store().key(iptv_nav::Action::MoveDown);
        let f2 = current_frame(0);
        assert!(f2.version > f1.version);
        assert!(!f2.actions[0].selected);
        assert!(!f2.actions[1].selected);
        assert!(f2.actions[2].selected);
        assert!(f2.actions[2].destructive);

        // Keyboard Up moves back; pointer click on non-selected Delete still opens confirmation.
        harness.store().key(iptv_nav::Action::MoveUp);
        let f3 = current_frame(0);
        assert!(f3.actions[1].selected);
        assert!(!f3.actions[2].selected);

        dispatch(RecordingsCommand {
            surface: f3.surface,
            mount: f3.mount,
            version: f3.version,
            action: f3.actions[2].action,
        });
        assert!(harness.has_delete_confirmation());
        assert_eq!(touches.get(), 1);
        assert!(
            !current_frame(0).open,
            "native delete confirmation retires TSX mount"
        );

        harness.dispose();
    }
}
