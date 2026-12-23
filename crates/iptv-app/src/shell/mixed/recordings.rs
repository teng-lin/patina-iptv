//! NSH transport for the Recordings mixed-pilot control bar.
//!
//! One mount lease per opening. Commands are
//! resolved strictly against the `(surface, mount, version)` projection that
//! emitted them.

use crate::kit::facts::TouchHook;
pub(crate) use crate::screens::recordings_view::model::pilot::RecordingsFrame as Frame;
use crate::screens::recordings_view::model::{Model, pilot::Projection};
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
    fn paint(self, frame: &mut Self::Frame) {
        self.paint_frame(frame);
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
pub(crate) fn bind(surface: usize, model: Model, touch: TouchHook) -> Memo<Frame> {
    Sessions::bind(surface, model, Some(touch));
    Sessions::<Model>::frame(surface as u32)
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
    pub fn send(command: RecordingsCommand, _cx: &mut ModuleCx) {
        dispatch(command);
    }
}
#[cfg(test)]
mod tests {
    use iptv_core::recording::{JobId, Status};
    use iptv_presentation::recording::RecordingAction;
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

        // While the TSX delete confirmation owns input, header/row actions are retired
        // and only Cancel/Confirm actions for the active DeleteChoice are offered.
        let confirm_frame = current_frame(0);
        assert!(confirm_frame.open);
        assert_eq!(confirm_frame.close, 0);
        assert!(confirm_frame.actions.is_empty());
        assert!(confirm_frame.version > replaced.version);
        let confirm = confirm_frame
            .confirm
            .clone()
            .expect("TSX delete confirmation projected");
        assert!(!confirm.confirm_selected);

        // Stale pre-confirm Close and Delete commands must be rejected.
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

        // TSX Cancel restores the library without deleting the job.
        dispatch(RecordingsCommand {
            surface: confirm_frame.surface,
            mount: confirm_frame.mount,
            version: confirm_frame.version,
            action: confirm.cancel_action,
        });
        assert!(!harness.has_delete_confirmation());
        assert_eq!(harness.visible_count(), 1);
        assert!(current_frame(0).confirm.is_none());

        // Requesting delete again: stale confirm from the first confirmation must be rejected,
        // while the fresh TSX Confirm deletes the recording.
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
        let confirm_frame_2 = current_frame(0);
        let confirm_2 = confirm_frame_2
            .confirm
            .clone()
            .expect("second TSX delete confirmation projected");
        assert!(confirm_frame_2.version > confirm_frame.version);
        dispatch(RecordingsCommand {
            surface: confirm_frame.surface,
            mount: confirm_frame.mount,
            version: confirm_frame.version,
            action: confirm.confirm_action,
        });
        assert!(
            harness.has_delete_confirmation(),
            "stale ConfirmDelete from earlier DeleteChoice must be rejected"
        );
        dispatch(RecordingsCommand {
            surface: confirm_frame_2.surface,
            mount: confirm_frame_2.mount,
            version: confirm_frame_2.version,
            action: confirm_2.confirm_action,
        });
        assert!(!harness.has_delete_confirmation());
        assert_eq!(harness.visible_count(), 0);
        assert!(harness.calls().iter().any(|c| c == "delete_recording(2)"));

        harness.dispose();
    }

    #[test]
    fn delete_confirmation_rejects_hidden_superseded_and_disposed_commands() {
        let rt = Runtime::default();
        let _entered = rt.enter();

        let first = RecordingsHarness::open(vec![sample_job(10, "First", Status::Completed)]);
        let (touch_first, touches_first) = RecordingsHarness::touch_hook();
        first.owner.run(|| bind(0, first.model, touch_first));
        first.store().row_action(JobId(10), RecordingAction::Delete);
        let original = current_frame(0);
        let confirm = |frame: &super::Frame| {
            dispatch(RecordingsCommand {
                surface: frame.surface,
                mount: frame.mount,
                version: frame.version,
                action: frame.confirm.as_ref().unwrap().confirm_action,
            });
        };

        // Dispatch must observe the cover even before a renderer reads its next frame.
        let first_calls = first.calls();
        first.set_covered(true);
        confirm(&original);
        first.set_covered(false);
        confirm(&original);
        let uncovered = current_frame(0);
        assert!(uncovered.version > original.version);
        assert_eq!(uncovered.confirm, original.confirm);
        assert_eq!(first.calls(), first_calls);
        assert_eq!(touches_first.get(), 0);

        first.replace_jobs(vec![sample_job(20, "Superseding", Status::Completed)]);
        first.store().row_action(JobId(20), RecordingAction::Delete);
        let superseding = current_frame(0);
        assert_eq!(
            superseding.confirm.as_ref().unwrap().recording_title,
            "Superseding"
        );
        let first_calls = first.calls();
        confirm(&uncovered);
        assert_eq!(current_frame(0), superseding);
        assert_eq!(first.calls(), first_calls);
        assert_eq!(touches_first.get(), 0);

        first.dispose();
        confirm(&superseding);
        let replacement =
            RecordingsHarness::open(vec![sample_job(20, "Replacement", Status::Completed)]);
        let (touch_replacement, touches_replacement) = RecordingsHarness::touch_hook();
        replacement
            .owner
            .run(|| bind(0, replacement.model, touch_replacement));
        replacement
            .store()
            .row_action(JobId(20), RecordingAction::Delete);
        let fresh = current_frame(0);
        assert_ne!(fresh.mount, superseding.mount);
        let replacement_calls = replacement.calls();
        confirm(&superseding);
        assert_eq!(current_frame(0), fresh);
        assert_eq!(replacement.calls(), replacement_calls);
        assert_eq!(touches_replacement.get(), 0);

        confirm(&fresh);
        let calls = replacement.calls();
        assert_eq!(
            calls
                .iter()
                .filter(|call| *call == "delete_recording(20)")
                .count(),
            1
        );
        assert_eq!(touches_replacement.get(), 1);
        replacement.dispose();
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
            bind(
                0,
                super::Model::mount(store, computed(covered), computed(Default::default)),
                touch,
            );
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
        assert_eq!(f1.version, f0.version);
        assert!(!f1.actions[0].selected);
        assert!(f1.actions[1].selected);
        assert!(!f1.actions[2].selected);

        harness.store().key(iptv_nav::Action::MoveDown);
        let f2 = current_frame(0);
        assert_eq!(f2.version, f1.version);
        assert!(!f2.actions[0].selected);
        assert!(!f2.actions[1].selected);
        assert!(f2.actions[2].selected);
        assert!(f2.actions[2].destructive);

        // Keyboard Up moves back; pointer click on non-selected Delete still opens confirmation.
        harness.store().key(iptv_nav::Action::MoveUp);
        let f3 = current_frame(0);
        assert!(f3.actions[1].selected);
        assert!(!f3.actions[2].selected);
        assert_eq!(f3.version, f0.version);

        dispatch(RecordingsCommand {
            surface: f0.surface,
            mount: f0.mount,
            version: f0.version,
            action: f0.actions[2].action,
        });
        assert!(harness.has_delete_confirmation());
        assert_eq!(touches.get(), 1);
        let confirm_frame = current_frame(0);
        assert!(
            confirm_frame.confirm.is_some() && confirm_frame.actions.is_empty(),
            "TSX delete confirmation replaces action strip and retires row actions"
        );

        let confirm = confirm_frame.confirm.as_ref().unwrap();
        assert!(!confirm.confirm_selected);
        harness.store().key(iptv_nav::Action::MoveRight);
        let painted = current_frame(0);
        assert!(painted.confirm.as_ref().unwrap().confirm_selected);
        assert_eq!(painted.version, confirm_frame.version);
        dispatch(RecordingsCommand {
            surface: confirm_frame.surface,
            mount: confirm_frame.mount,
            version: confirm_frame.version,
            action: confirm.cancel_action,
        });
        assert_eq!(touches.get(), 2);
        assert_eq!(current_frame(0).confirm, None);
        assert_eq!(harness.visible_count(), 1);

        harness.dispose();
    }

    #[test]
    fn frame_projects_bounded_visible_items_around_focus_and_retires_when_covered_or_confirming() {
        let rt = Runtime::default();
        let _entered = rt.enter();

        let jobs: Vec<_> = (0..30)
            .map(|i| {
                let status = match i {
                    0 => Status::Recording,
                    1 => Status::Scheduled,
                    2 => Status::Failed,
                    _ => Status::Completed,
                };
                let mut job = sample_job(i + 1, &format!("Recording {i}"), status);
                if i == 1 {
                    job.bytes = 0;
                }
                if i == 2 {
                    job.message = "raw/internal/path/secret.ts".to_owned();
                }
                job
            })
            .collect();

        let harness = RecordingsHarness::open(jobs);
        let (touch, _) = RecordingsHarness::touch_hook();
        harness.owner.run(|| bind(0, harness.model, touch));

        let initial = current_frame(0);
        assert!(initial.open);
        assert_eq!(initial.total, 30);
        assert_eq!(initial.items_offset, 0);
        assert_eq!(initial.items.len(), 24);
        assert_eq!(initial.items[0].title, "Recording 0");
        assert_eq!(initial.items[0].channel_name, "Alpha");
        assert_eq!(initial.items[0].status_kind, "recording");
        assert_eq!(initial.items[0].duration_secs, 3600);
        assert_eq!(initial.items[0].captured_mib, Some(1.0));
        assert!(initial.items[0].focused);
        assert_eq!(initial.items.iter().filter(|item| item.focused).count(), 1);
        assert_eq!(initial.items[1].status_kind, "scheduled");
        assert_eq!(initial.items[1].captured_mib, None);
        assert_eq!(initial.items[2].status_kind, "failed");
        assert!(
            !initial.items[2].reason.contains("secret.ts"),
            "uncataloged raw paths/messages must never leak into projected items"
        );

        // Move focus deep into the list; bounded window shifts to keep focus inside.
        for _ in 0..25 {
            harness.store().key(iptv_nav::Action::MoveDown);
        }
        let shifted = current_frame(0);
        assert_eq!(shifted.total, 30);
        assert_eq!(shifted.items.len(), 24);
        assert_eq!(shifted.items_offset, 6);
        assert_eq!(shifted.items.iter().filter(|item| item.focused).count(), 1);
        assert!(shifted.items[25 - shifted.items_offset as usize].focused);
        assert_eq!(
            shifted.items[25 - shifted.items_offset as usize].title,
            "Recording 25"
        );

        // Covered screen hides all projected recordings.
        harness.set_covered(true);
        let covered = current_frame(0);
        assert!(!covered.open);
        assert!(covered.items.is_empty());
        assert_eq!(covered.items_offset, 0);

        // Uncover and enter delete confirmation: confirmation owns the frame and retires items.
        harness.set_covered(false);
        harness
            .store()
            .row_action(JobId(26), RecordingAction::Delete);
        let confirming = current_frame(0);
        assert!(confirming.open);
        assert!(confirming.confirm.is_some());
        assert!(confirming.items.is_empty());
        assert_eq!(confirming.items_offset, 0);
        assert_eq!(confirming.prev_page, 0);
        assert_eq!(confirming.next_page, 0);

        harness.dispose();
    }

    #[test]
    fn item_actions_activate_select_and_reject_stale_or_covered_commands() {
        let rt = Runtime::default();
        let _entered = rt.enter();

        let harness = RecordingsHarness::open(vec![
            sample_job(1, "First Show", Status::Completed),
            sample_job(2, "Second Show", Status::Completed),
            sample_job(3, "Future Show", Status::Scheduled),
        ]);
        let (touch, touches) = RecordingsHarness::touch_hook();
        harness.owner.run(|| bind(0, harness.model, touch));

        let initial = current_frame(0);
        assert_eq!(initial.items.len(), 3);
        for item in &initial.items {
            assert!(item.action > 0);
            assert!(item.options_action > 0);
            assert_ne!(item.action, item.options_action);
        }

        // Activating a scheduled recording opens non-destructive actions, never deletes or plays.
        dispatch(RecordingsCommand {
            surface: initial.surface,
            mount: initial.mount,
            version: initial.version,
            action: initial.items[2].action,
        });
        let after_sched = current_frame(0);
        assert_eq!(after_sched.focused_title, "Future Show");
        assert!(!after_sched.actions.is_empty());
        assert_eq!(harness.played_count(), 0);
        assert!(!harness.has_delete_confirmation());

        // Stale per-item options_action from before opening actions must be refused.
        let touches_before_stale = touches.get();
        dispatch(RecordingsCommand {
            surface: initial.surface,
            mount: initial.mount,
            version: initial.version,
            action: initial.items[1].options_action,
        });
        assert_eq!(current_frame(0).focused_title, "Future Show");
        assert_eq!(touches.get(), touches_before_stale);

        // Close actions and activate completed "Second Show": plays it via native activate_job.
        harness.store().key(iptv_nav::Action::Back);
        let fresh = current_frame(0);
        assert!(fresh.actions.is_empty());
        dispatch(RecordingsCommand {
            surface: fresh.surface,
            mount: fresh.mount,
            version: fresh.version,
            action: fresh.items[1].action,
        });
        assert_eq!(harness.played_count(), 1);
        assert!(!harness.is_open());
        assert!(!harness.has_delete_confirmation());

        // Reopen recordings library; a covered screen (e.g. parental prompt) rejects per-item commands.
        harness.store().open();
        let before_cover = current_frame(0);
        assert!(before_cover.open);
        assert_eq!(before_cover.items.len(), 3);
        harness.set_covered(true);
        dispatch(RecordingsCommand {
            surface: before_cover.surface,
            mount: before_cover.mount,
            version: before_cover.version,
            action: before_cover.items[0].action,
        });
        dispatch(RecordingsCommand {
            surface: before_cover.surface,
            mount: before_cover.mount,
            version: before_cover.version,
            action: before_cover.items[0].options_action,
        });
        assert_eq!(harness.played_count(), 1);
        assert!(!current_frame(0).open);

        harness.dispose();
    }

    #[test]
    fn paging_actions_shift_bounded_window_and_retire_when_stale_or_actions_open() {
        let rt = Runtime::default();
        let _entered = rt.enter();

        let jobs: Vec<_> = (0..30)
            .map(|i| sample_job(i + 1, &format!("Episode {i}"), Status::Completed))
            .collect();
        let harness = RecordingsHarness::open(jobs);
        let (touch, touches) = RecordingsHarness::touch_hook();
        harness.owner.run(|| bind(0, harness.model, touch));

        let initial = current_frame(0);
        assert_eq!(initial.items_offset, 0);
        assert_eq!(initial.prev_page, 0);
        assert!(initial.next_page > 0);

        // Next page shifts host focus and advances the bounded window to the end.
        dispatch(RecordingsCommand {
            surface: initial.surface,
            mount: initial.mount,
            version: initial.version,
            action: initial.next_page,
        });
        let paged = current_frame(0);
        assert_eq!(paged.items_offset, 6);
        assert!(paged.prev_page > 0);
        assert_eq!(paged.next_page, 0);
        assert_eq!(paged.items.iter().filter(|item| item.focused).count(), 1);

        // Stale next_page command from initial version is refused.
        let touches_before_stale = touches.get();
        dispatch(RecordingsCommand {
            surface: initial.surface,
            mount: initial.mount,
            version: initial.version,
            action: initial.next_page,
        });
        assert_eq!(touches.get(), touches_before_stale);

        // Opening actions retires paging controls while the drawer owns input.
        harness.open_actions();
        let with_actions = current_frame(0);
        assert_eq!(with_actions.prev_page, 0);
        assert_eq!(with_actions.next_page, 0);

        // Closing actions restores prev_page and steps back to offset 0.
        harness.store().key(iptv_nav::Action::Back);
        let back_to_list = current_frame(0);
        assert!(back_to_list.prev_page > 0);
        dispatch(RecordingsCommand {
            surface: back_to_list.surface,
            mount: back_to_list.mount,
            version: back_to_list.version,
            action: back_to_list.prev_page,
        });
        let top = current_frame(0);
        assert_eq!(top.items_offset, 0);
        assert_eq!(top.prev_page, 0);
        assert!(top.next_page > 0);

        harness.dispose();
    }

    #[test]
    fn full_screen_mode_projects_chrome_empty_covered_confirm_and_restores_on_toggle() {
        let rt = Runtime::default();
        let _entered = rt.enter();

        let harness = RecordingsHarness::open(vec![sample_job(1, "Match Live", Status::Completed)]);
        let (touch, touches) = RecordingsHarness::touch_hook();
        harness.owner.run(|| bind(0, harness.model, touch));

        let api4 = current_frame(0);
        assert!(api4.open);
        assert!(!api4.full_screen);
        assert_eq!(api4.title, "Recordings");
        assert!(api4.empty_message.is_empty());
        assert!(!api4.requirements_text.is_empty());

        // Enable API 5 full-screen mode: frame projects fullScreen=true and advances version.
        harness.set_full_screen(true);
        let full = current_frame(0);
        assert!(full.open);
        assert!(full.full_screen);
        assert!(full.version > api4.version);
        assert_eq!(full.items.len(), 1);
        assert_eq!(full.title, "Recordings");
        assert!(full.empty_message.is_empty());
        assert!(!full.requirements_text.is_empty());

        // Stale pre-full-screen close command must be refused.
        dispatch(RecordingsCommand {
            surface: api4.surface,
            mount: api4.mount,
            version: api4.version,
            action: api4.close,
        });
        assert!(harness.is_open());
        assert_eq!(touches.get(), 0);

        // Empty library in API 5 full-screen mode keeps fullScreen=true and supplies empty_message.
        harness.replace_jobs(vec![]);
        let empty = current_frame(0);
        assert!(empty.open);
        assert!(empty.full_screen);
        assert_eq!(empty.total, 0);
        assert!(empty.items.is_empty());
        assert!(!empty.empty_message.is_empty());
        assert!(!empty.requirements_text.is_empty());
        assert!(empty.close > 0);

        // Covered screen hides full-screen frame and refuses stale commands.
        harness.set_covered(true);
        let covered = current_frame(0);
        assert!(!covered.open);
        assert!(!covered.full_screen);
        dispatch(RecordingsCommand {
            surface: empty.surface,
            mount: empty.mount,
            version: empty.version,
            action: empty.close,
        });
        assert!(harness.is_open());
        assert_eq!(touches.get(), 0);

        // Uncover, restore a job, and verify delete confirmation preserves protective overlay.
        harness.set_covered(false);
        harness.replace_jobs(vec![sample_job(2, "Evening Doc", Status::Completed)]);
        harness
            .store()
            .row_action(JobId(2), RecordingAction::Delete);
        let confirming = current_frame(0);
        assert!(confirming.open);
        assert!(confirming.full_screen);
        assert!(confirming.confirm.is_some());
        assert!(confirming.items.is_empty());
        assert!(confirming.actions.is_empty());
        assert_eq!(confirming.close, 0);

        // Cancel delete, then withdraw full_screen -> reactively restores non-full-screen frame.
        let cancel_action = confirming.confirm.as_ref().unwrap().cancel_action;
        dispatch(RecordingsCommand {
            surface: confirming.surface,
            mount: confirming.mount,
            version: confirming.version,
            action: cancel_action,
        });
        let restored_full = current_frame(0);
        assert!(restored_full.full_screen);
        harness.set_full_screen(false);
        let withdrawn = current_frame(0);
        assert!(withdrawn.open);
        assert!(!withdrawn.full_screen);
        assert!(withdrawn.version > restored_full.version);

        // Stale full-screen command after withdrawal is refused.
        let touches_before = touches.get();
        dispatch(RecordingsCommand {
            surface: restored_full.surface,
            mount: restored_full.mount,
            version: restored_full.version,
            action: restored_full.close,
        });
        assert!(harness.is_open());
        assert_eq!(touches.get(), touches_before);

        harness.dispose();
    }
}
