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
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    use iptv_core::recording::{JobId, Status};
    use iptv_presentation::recording::RecordingAction;
    use nsh_core::element::{Runtime, create_root};
    use nsh_core::prelude::*;

    use super::{RecordingsCommand, bind, dispatch};
    use crate::kit::facts::{InputFacts, Kit, ThemeFacts, TouchHook};
    use crate::screens::recordings_view::model::{RecordingsHarness, sample_job};

    fn current_frame(surface: usize) -> super::Frame {
        super::Sessions::<super::Model>::frame(surface as u32).get()
    }
    #[test]
    fn an_empty_library_puts_the_remote_on_back_and_ok_closes_it() {
        let rt = Runtime::default();
        let _entered = rt.enter();
        let harness = RecordingsHarness::open(vec![sample_job(1, "Match", Status::Completed)]);
        let (touch, _) = RecordingsHarness::touch_hook();
        harness.owner.run(|| bind(0, harness.model, touch));
        assert!(!current_frame(0).close_focused);

        harness.replace_jobs(vec![]);
        assert!(current_frame(0).close_focused);
        harness.store().key(iptv_nav::Action::Select);
        assert!(!harness.is_open());
        harness.dispose();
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

    // Teardown and rebind. In production `recordings_view::mixed_layer` binds
    // inside a `when` branch: the binding goes with the branch while the store,
    // its jobs and any pending confirmation outlive it. These tests give the
    // binding its own owner for that reason. A shared store also means that a
    // wrongly accepted old command would still find its target.

    /// One opening of the library, bound as the mixed view binds it.
    fn open_on(
        library: &RecordingsHarness,
        surface: usize,
        touch: TouchHook,
    ) -> (Owner, Memo<super::Frame>) {
        let store = library.store();
        create_root(move || {
            let model = super::Model::mount(store, computed(|| false), computed(Default::default))
                .with_custom_list(computed(|| true));
            bind(surface, model, touch)
        })
    }

    fn command(frame: &super::Frame, action: u32) -> RecordingsCommand {
        RecordingsCommand {
            surface: frame.surface,
            mount: frame.mount,
            version: frame.version,
            action,
        }
    }

    fn confirm_delete(frame: &super::Frame) {
        let confirm = frame.confirm.as_ref().expect("frame asks to delete");
        dispatch(command(frame, confirm.confirm_action));
    }

    fn deletes(library: &RecordingsHarness, id: i64) -> usize {
        let delete = format!("delete_recording({id})");
        library.calls().iter().filter(|c| **c == delete).count()
    }

    #[test]
    fn rebinding_the_same_library_refuses_the_disposed_openings_delete() {
        let rt = Runtime::default();
        let _entered = rt.enter();
        let library = RecordingsHarness::open(vec![sample_job(1, "Match", Status::Completed)]);
        let (touch, touches) = RecordingsHarness::touch_hook();
        library
            .store()
            .row_action(JobId(1), RecordingAction::Delete);

        let (first_owner, held) = open_on(&library, 0, touch);
        let first = held.get();
        assert!(first.confirm.is_some());

        // Nothing replaces the binding yet: a frame handle held across the
        // disposal reads closed, and the prompt stays with the store.
        first_owner.dispose();
        assert_eq!(held.get(), super::Frame::default());
        confirm_delete(&first);
        assert_eq!(deletes(&library, 1), 0);
        assert!(library.has_delete_confirmation());

        // The same prompt is shown again under a new lease, through either handle.
        let (second_owner, rebound) = open_on(&library, 0, touch);
        let second = rebound.get();
        assert_eq!(second.confirm, first.confirm);
        assert_ne!(second.mount, first.mount);
        assert_eq!(held.get(), second);

        // The old command, and each half of its stamp paired with a current half.
        confirm_delete(&first);
        confirm_delete(&super::Frame {
            version: second.version,
            ..first.clone()
        });
        confirm_delete(&super::Frame {
            mount: second.mount,
            ..first.clone()
        });
        assert_eq!(deletes(&library, 1), 0);
        assert_eq!(touches.get(), 0);
        assert_eq!(current_frame(0), second);

        // Control: the current command deletes, once.
        confirm_delete(&second);
        confirm_delete(&second);
        assert_eq!(deletes(&library, 1), 1);
        assert_eq!(touches.get(), 1);

        second_owner.dispose();
        library.dispose();
    }

    #[test]
    fn command_sent_while_its_owner_is_being_disposed_is_refused() {
        let rt = Runtime::default();
        let _entered = rt.enter();
        let library = RecordingsHarness::open(vec![sample_job(1, "Match", Status::Completed)]);
        let (touch, touches) = RecordingsHarness::touch_hook();
        library
            .store()
            .row_action(JobId(1), RecordingAction::Delete);

        let sent = Rc::new(Cell::new(0usize));
        let store = library.store();
        let (owner, frame) = create_root(|| {
            let model = super::Model::mount(store, computed(|| false), computed(Default::default));
            let frame = bind(0, model, touch);
            // Cleanups run last added first, so this one runs with the owner
            // already disposed but its binding still installed.
            let sent = Rc::clone(&sent);
            let shown = frame.get_untracked();
            cleanup(move || {
                sent.set(sent.get() + 1);
                confirm_delete(&shown);
            });
            frame
        });
        assert!(frame.get().confirm.is_some());

        owner.dispose();
        assert_eq!(sent.get(), 1, "the teardown command was sent");
        assert_eq!(deletes(&library, 1), 0);
        assert_eq!(touches.get(), 0);
        assert!(library.has_delete_confirmation());
        assert_eq!(frame.get(), super::Frame::default());

        library.dispose();
    }

    #[test]
    fn close_disposes_its_own_binding_and_reopening_takes_a_new_lease() {
        let rt = Runtime::default();
        let _entered = rt.enter();
        let library = Rc::new(RecordingsHarness::open(vec![sample_job(
            1,
            "Match",
            Status::Completed,
        )]));
        let (touch, touches) = RecordingsHarness::touch_hook();

        // The view's branch: bound while the store is open, disposed when it
        // closes. The close command below disposes the owner it runs under.
        let binds = Rc::new(Cell::new(0usize));
        let (screen, ()) = create_root(|| {
            let library = Rc::clone(&library);
            let binds = Rc::clone(&binds);
            effect(move || {
                if library.store().is_open() {
                    binds.set(binds.get() + 1);
                    let (opening, _) = open_on(&library, 0, touch);
                    cleanup(move || opening.dispose());
                }
            });
        });
        let first = current_frame(0);
        assert!(first.open);
        assert_eq!(binds.get(), 1);

        // Two presses in one round: the second finds the library closed before
        // the view has disposed the binding.
        batch(|| {
            dispatch(command(&first, first.close));
            dispatch(command(&first, first.close));
        });
        assert!(!library.is_open());
        assert_eq!(touches.get(), 1);
        assert_eq!(current_frame(0), super::Frame::default());

        library.store().open();
        let second = current_frame(0);
        assert_eq!(binds.get(), 2);
        assert!(second.open);
        assert_ne!(second.mount, first.mount);
        dispatch(command(&first, first.close));
        dispatch(command(&first, first.items[0].action));
        assert!(library.is_open());
        assert_eq!(library.played_count(), 0);
        assert_eq!(touches.get(), 1);

        // Control: the reopened library still closes from its own command.
        dispatch(command(&second, second.close));
        assert!(!library.is_open());
        assert_eq!(touches.get(), 2);

        screen.dispose();
        library.owner.dispose();
    }

    #[test]
    fn disposing_the_newest_binding_first_does_not_revive_the_older_one() {
        let rt = Runtime::default();
        let _entered = rt.enter();
        let library = RecordingsHarness::open(vec![sample_job(1, "Match", Status::Completed)]);
        let (touch, touches) = RecordingsHarness::touch_hook();
        library
            .store()
            .row_action(JobId(1), RecordingAction::Delete);

        let (older_owner, frame) = open_on(&library, 0, touch);
        let older = frame.get();
        let (newer_owner, _) = open_on(&library, 0, touch);
        let newer = frame.get();
        assert_ne!(newer.mount, older.mount);

        // The older owner is still live, but it lost the surface for good.
        newer_owner.dispose();
        assert!(older_owner.is_live());
        assert_eq!(frame.get(), super::Frame::default());
        confirm_delete(&older);
        confirm_delete(&newer);
        older_owner.dispose();
        assert_eq!(deletes(&library, 1), 0);
        assert_eq!(touches.get(), 0);

        // Control: the surface can be bound again.
        let (last_owner, _) = open_on(&library, 0, touch);
        confirm_delete(&frame.get());
        assert_eq!(deletes(&library, 1), 1);
        assert_eq!(touches.get(), 1);

        last_owner.dispose();
        library.dispose();
    }

    #[test]
    fn repeated_rebinds_refuse_every_earlier_lease_and_leave_the_neighbor_alone() {
        const CYCLES: usize = 32;
        let rt = Runtime::default();
        let _entered = rt.enter();
        let library = RecordingsHarness::open(vec![sample_job(1, "Match", Status::Completed)]);
        let (touch, touches) = RecordingsHarness::touch_hook();
        library
            .store()
            .row_action(JobId(1), RecordingAction::Delete);

        let neighbor = RecordingsHarness::open(vec![sample_job(2, "Film", Status::Completed)]);
        let (neighbor_touch, neighbor_touches) = RecordingsHarness::touch_hook();
        neighbor
            .store()
            .row_action(JobId(2), RecordingAction::Delete);
        let (neighbor_owner, neighbor_held) = open_on(&neighbor, 1, neighbor_touch);
        let neighbor_frame = neighbor_held.get();

        let mut earlier: Vec<super::Frame> = Vec::new();
        let mut live: Option<Owner> = None;
        for cycle in 0..CYCLES {
            // Alternate a clean handover with the old owner going late.
            if cycle % 2 == 0
                && let Some(owner) = live.take()
            {
                owner.dispose();
            }
            let (owner, held) = open_on(&library, 0, touch);
            if let Some(late) = live.replace(owner) {
                late.dispose();
            }

            let current = held.get();
            assert!(current.confirm.is_some(), "cycle {cycle} is bound");
            for old in &earlier {
                assert_ne!(old.mount, current.mount, "cycle {cycle}");
                confirm_delete(old);
            }
            assert_eq!(deletes(&library, 1), 0, "cycle {cycle}");
            assert_eq!(touches.get(), 0, "cycle {cycle}");
            assert_eq!(held.get(), current, "cycle {cycle}");
            assert_eq!(neighbor_held.get(), neighbor_frame, "cycle {cycle}");
            earlier.push(current);
        }
        assert_eq!(earlier.len(), CYCLES);

        // Controls: the last lease and the neighbor's first one both still work.
        confirm_delete(earlier.last().unwrap());
        assert_eq!(deletes(&library, 1), 1);
        assert_eq!(touches.get(), 1);
        confirm_delete(&neighbor_frame);
        assert_eq!(deletes(&neighbor, 2), 1);
        assert_eq!(neighbor_touches.get(), 1);

        if let Some(owner) = live {
            owner.dispose();
        }
        neighbor_owner.dispose();
        neighbor.dispose();
        library.dispose();
    }

    fn fixture_window() -> Size<Points> {
        Size::new(px(1280.0), px(800.0))
    }

    fn fixture_kit() -> Kit {
        crate::kit::viewport::provide(fixture_window());
        Kit::new(
            ThemeFacts::new(signal(crate::theme::Theme::default())),
            InputFacts::new(signal(crate::Input::Pointer)),
        )
    }

    fn button(id: &'static str, press: impl Fn() + 'static) -> View {
        view()
            .test_id(id)
            .role(AccessibilityRole::Button)
            .label(id)
            .w(px(100.0))
            .h(px(40.0))
            .on_press(press)
    }

    /// Runs a fixture in the window its layout is written for. The engine's
    /// default is a phone's width, which clips the row of buttons.
    fn start_fixture(root: nsh_core::element::Root) -> crate::test_support::headless::Headless {
        let mut config = nsh_engine::EngineConfig::new(root);
        config.viewport = fixture_window();
        crate::test_support::headless::Headless::start_controlled(config).unwrap()
    }

    /// The real mixed view over one library with a delete prompt open. Its
    /// buttons withdraw and restore the renderer, as a failed bundle would, and
    /// send commands through the module's own dispatch.
    #[component]
    fn FallbackFixture() -> impl IntoElement {
        use crate::screens::recordings_view::{Layouts, mixed_layer};

        let kit = fixture_kit();
        let library = Rc::new(RecordingsHarness::open(vec![sample_job(
            1,
            "Match",
            Status::Completed,
        )]));
        let store = library.store();
        store.row_action(JobId(1), RecordingAction::Delete);
        let (touch, touches) = RecordingsHarness::touch_hook();

        let attached = signal(true);
        let renderer = Renderer::new(|frame: &super::Frame| {
            view()
                .test_id("test-tsx-recordings")
                .child(text(if frame.confirm.is_some() {
                    "TSX confirmation"
                } else {
                    "TSX library"
                }))
        });
        let render = Prop::bind(move || attached.get().then(|| renderer.clone()));

        let status = signal(String::from("ready"));
        let saved = Rc::new(RefCell::new(None::<super::Frame>));
        let report = {
            let library = Rc::clone(&library);
            let saved = Rc::clone(&saved);
            move |step: &str| {
                let now = current_frame(0);
                let rotated = saved
                    .borrow()
                    .as_ref()
                    .is_some_and(|old| now.open && now.mount != old.mount);
                status.set(format!(
                    "{step} deletes {} touches {} asking {} bound {} rotated {rotated}",
                    deletes(&library, 1),
                    touches.get(),
                    library.has_delete_confirmation(),
                    now.open,
                ));
            }
        };
        let save = {
            let (saved, report) = (Rc::clone(&saved), report.clone());
            move || {
                saved.replace(Some(current_frame(0)));
                report("saved");
            }
        };
        let replay = {
            let (saved, report) = (Rc::clone(&saved), report.clone());
            let replays = Cell::new(0usize);
            move || {
                let old = saved.borrow().clone().expect("a command was saved");
                confirm_delete(&old);
                replays.set(replays.get() + 1);
                report(&format!("replay {}", replays.get()));
            }
        };
        let confirm_current = move || {
            confirm_delete(&current_frame(0));
            report("current");
        };

        view()
            .flex_1()
            .child(mixed_layer(
                Layouts {
                    custom_list: || false,
                    full_screen: || false,
                },
                Some(render),
                move |model| bind(0, model, touch),
                || false,
                store,
                kit,
                touch,
            ))
            .child(
                view()
                    .absolute()
                    .bottom(px(0.0))
                    .right(px(0.0))
                    .flex_row()
                    .child(button("test-save", save))
                    .child(button("test-withdraw", move || attached.set(false)))
                    .child(button("test-restore", move || attached.set(true)))
                    .child(button("test-replay", replay))
                    .child(button("test-confirm-current", confirm_current)),
            )
            .child(text(move || status.get()))
    }

    #[test]
    fn withdrawn_renderer_falls_back_to_native_and_retires_the_tsx_confirmation() {
        const TSX: &str = "id:test-tsx-recordings";
        const NATIVE: &str = "id:recording-delete-confirmation";
        let mut app = start_fixture(nsh_core::element::Root::new::<FallbackFixture>(|| ()));
        app.wait_for("text:TSX confirmation").unwrap();
        assert!(!app.screen().matches(NATIVE).unwrap());
        app.press("id:test-save").unwrap();
        app.wait_for("text:saved deletes 0 touches 0 asking true bound true rotated false")
            .unwrap();

        // The native view takes over the same prompt; the saved command does not.
        app.press("id:test-withdraw").unwrap();
        app.wait_for(NATIVE).unwrap();
        assert!(!app.screen().matches(TSX).unwrap());
        app.press("id:test-replay").unwrap();
        app.wait_for("text:replay 1 deletes 0 touches 0 asking true bound false rotated false")
            .unwrap();
        assert!(app.screen().matches(NATIVE).unwrap());

        // Restoring the renderer binds again, under another lease.
        app.press("id:test-restore").unwrap();
        app.wait_for("text:TSX confirmation").unwrap();
        assert!(!app.screen().matches(NATIVE).unwrap());
        app.press("id:test-replay").unwrap();
        app.wait_for("text:replay 2 deletes 0 touches 0 asking true bound true rotated true")
            .unwrap();

        // Control: the current confirmation still deletes, once.
        app.press("id:test-confirm-current").unwrap();
        app.wait_for("text:current deletes 1 touches 1 asking false bound true rotated true")
            .unwrap();
        app.wait_for("text:TSX library").unwrap();
    }

    #[test]
    fn a_custom_list_change_retires_row_commands_but_not_a_delete_prompt() {
        let rt = Runtime::default();
        let _entered = rt.enter();
        let library = RecordingsHarness::open(vec![sample_job(1, "Match", Status::Completed)]);
        let (touch, touches) = RecordingsHarness::touch_hook();
        let store = library.store();
        let (owner, (listed, frame)) = create_root(move || {
            let listed = signal(true);
            let model = super::Model::mount(store, computed(|| false), computed(Default::default))
                .with_custom_list(computed(move || listed.get()));
            (listed, bind(0, model, touch))
        });
        let custom = frame.get();

        // Only the version moves: same lease, same content, nothing new for JS.
        listed.set(false);
        let native = frame.get();
        assert!(native.version > custom.version);
        assert_eq!(
            super::Frame {
                version: custom.version,
                ..native.clone()
            },
            custom
        );
        dispatch(command(&custom, custom.items[0].action));
        dispatch(command(&custom, custom.items[0].options_action));
        assert_eq!(library.played_count(), 0);
        assert!(!store.read_screen(|s| s.actions));
        assert_eq!(touches.get(), 0);

        // The prompt is drawn the same way over either list, so a press on it
        // survives the change.
        store.row_action(JobId(1), RecordingAction::Delete);
        let asking = frame.get();
        listed.set(true);
        assert_eq!(frame.get(), asking);
        confirm_delete(&asking);
        assert_eq!(deletes(&library, 1), 1);
        assert_eq!(touches.get(), 1);

        owner.dispose();
        library.dispose();
    }

    #[test]
    fn native_list_refuses_current_row_and_paging_commands_until_the_bundle_draws_rows() {
        let rt = Runtime::default();
        let _entered = rt.enter();
        let jobs = (1..=30)
            .map(|id| sample_job(id, &format!("Episode {id}"), Status::Completed))
            .collect();
        let library = RecordingsHarness::open(jobs);
        let (touch, touches) = RecordingsHarness::touch_hook();
        let store = library.store();
        let (owner, (listed, full, frame)) = create_root(move || {
            let (listed, full) = (signal(false), signal(false));
            let model = super::Model::mount(store, computed(|| false), computed(Default::default))
                .with_full_screen(computed(move || full.get()))
                .with_custom_list(computed(move || listed.get()));
            (listed, full, bind(0, model, touch))
        });

        // API 3 draws a summary beside the native list, so it needs the items.
        let native = frame.get();
        assert_eq!(native.items.len(), 24);
        let row = &native.items[1];
        assert!(row.action > 0 && row.options_action > 0 && native.next_page > 0);

        // Fresh stamps: only the list's owner can refuse these.
        for action in [native.next_page, row.options_action, row.action] {
            dispatch(command(&native, action));
            assert_eq!(frame.get(), native);
        }
        assert_eq!(library.played_count(), 0);
        assert_eq!(touches.get(), 0);

        // Control: the bundle draws this menu over either list.
        store.select_job(JobId(2));
        let menu = frame.get();
        let delete = menu.actions.iter().find(|a| a.destructive).unwrap();
        dispatch(command(&menu, delete.action));
        assert!(library.has_delete_confirmation());
        let asking = frame.get();
        let cancel = asking.confirm.as_ref().unwrap().cancel_action;
        dispatch(command(&asking, cancel));
        assert!(!library.has_delete_confirmation());
        assert_eq!(touches.get(), 2);

        // Controls: a full-screen page and a custom list may both send them.
        full.set(true);
        let page = frame.get();
        dispatch(command(&page, page.next_page));
        assert!(frame.get().items_offset > page.items_offset);
        full.set(false);
        listed.set(true);
        let custom = frame.get();
        dispatch(command(&custom, custom.items[0].action));
        assert_eq!(library.played_count(), 1);
        assert_eq!(touches.get(), 4);

        owner.dispose();
        library.dispose();
    }

    /// Whether the fixture's bundle draws the rows.
    struct CustomList(Signal<bool>);
    impl Default for CustomList {
        fn default() -> Self {
            Self(signal(true))
        }
    }

    fn custom_list() -> bool {
        global::<CustomList>().with_untracked(|state| state.0).get()
    }

    /// The real mixed view with its renderer attached throughout. Only the
    /// row list moves between the bundle and the native view.
    #[component]
    fn CustomListFixture() -> impl IntoElement {
        use crate::screens::recordings_view::{Layouts, mixed_layer};

        let kit = fixture_kit();
        let library = Rc::new(RecordingsHarness::open(vec![sample_job(
            1,
            "Match",
            Status::Completed,
        )]));
        let store = library.store();
        let (touch, touches) = RecordingsHarness::touch_hook();
        let renderer = Renderer::new(|_: &super::Frame| text("TSX chrome"));
        let render = Prop::bind(move || Some(renderer.clone()));
        let requested = global::<CustomList>().with_untracked(|state| state.0);

        let status = signal(String::from("ready"));
        let saved = Rc::new(RefCell::new(None::<super::Frame>));
        let report = {
            let saved = Rc::clone(&saved);
            move |step: &str| {
                let mount = current_frame(0).mount;
                let same = saved
                    .borrow()
                    .as_ref()
                    .is_some_and(|old| old.mount == mount);
                status.set(format!(
                    "{step} played {} menu {} touches {} same mount {same}",
                    library.played_count(),
                    store.read_screen(|s| s.actions),
                    touches.get(),
                ));
            }
        };
        let save = {
            let (saved, report) = (Rc::clone(&saved), report.clone());
            move || {
                saved.replace(Some(current_frame(0)));
                report("saved");
            }
        };
        let replay = {
            let (saved, report) = (Rc::clone(&saved), report.clone());
            let replays = Cell::new(0usize);
            move || {
                let old = saved.borrow().clone().expect("a command was saved");
                dispatch(command(&old, old.items[0].action));
                dispatch(command(&old, old.items[0].options_action));
                replays.set(replays.get() + 1);
                report(&format!("replay {}", replays.get()));
            }
        };
        let current = move || {
            let now = current_frame(0);
            dispatch(command(&now, now.items[0].options_action));
            report("current");
        };

        view()
            .flex_1()
            .child(mixed_layer(
                Layouts {
                    custom_list,
                    full_screen: || false,
                },
                Some(render),
                move |model| bind(0, model, touch),
                || false,
                store,
                kit,
                touch,
            ))
            .child(
                view()
                    .absolute()
                    .bottom(px(0.0))
                    .right(px(0.0))
                    .flex_row()
                    .child(button("test-save", save))
                    .child(button("test-toggle-list", move || {
                        requested.set(!requested.get_untracked());
                    }))
                    .child(button("test-replay", replay))
                    .child(button("test-current", current)),
            )
            .child(text(move || status.get()))
    }

    #[test]
    fn native_list_fallback_refuses_row_commands_from_the_custom_list() {
        const NATIVE: &str = "id:recordings-list";
        let mut app = start_fixture(nsh_core::element::Root::new::<CustomListFixture>(|| ()));
        app.wait_for("text:TSX chrome").unwrap();
        assert!(!app.screen().matches(NATIVE).unwrap());
        app.press("id:test-save").unwrap();
        app.wait_for("text:saved played 0 menu false touches 0 same mount true")
            .unwrap();

        // The native list takes over inside the same binding.
        app.press("id:test-toggle-list").unwrap();
        app.wait_for(NATIVE).unwrap();
        app.press("id:test-replay").unwrap();
        app.wait_for("text:replay 1 played 0 menu false touches 0 same mount true")
            .unwrap();
        // Nor does a row command stamped by the current frame.
        app.press("id:test-current").unwrap();
        app.wait_for("text:current played 0 menu false touches 0 same mount true")
            .unwrap();

        // Giving the list back does not revive the old commands.
        app.press("id:test-toggle-list").unwrap();
        app.wait_for_gone(NATIVE, std::time::Duration::from_secs(5))
            .unwrap();
        app.press("id:test-replay").unwrap();
        app.wait_for("text:replay 2 played 0 menu false touches 0 same mount true")
            .unwrap();

        // Control: a current row command still opens its menu.
        app.press("id:test-current").unwrap();
        app.wait_for("text:current played 0 menu true touches 1 same mount true")
            .unwrap();
    }
}
