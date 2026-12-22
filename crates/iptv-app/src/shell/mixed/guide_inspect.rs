//! NSH transport for the Guide Inspect mixed-pilot panel.
//!
//! One slot per supported surface, one mount lease per opening. Commands are
//! resolved strictly against the `(surface, mount, version)` projection that
//! emitted them.

use crate::kit::facts::TouchHook;
use crate::library_ui::guide_inspect_view::model::{
    Model,
    pilot::{GuideInspectFrame as Frame, Projection},
};
use nsh_core::prelude::*;

#[derive(JsObject)]
pub struct GuideInspectCommand {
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

fn dispatch(command: GuideInspectCommand) {
    let GuideInspectCommand {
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
pub struct GuideInspectPilot;

#[module]
impl GuideInspectPilot {
    pub fn frame(surface: u32, _cx: &mut ModuleCx) -> Memo<Frame> {
        Sessions::<Model>::frame(surface)
    }
    pub fn send(command: GuideInspectCommand, _cx: &mut ModuleCx) {
        dispatch(command);
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;
    use std::task::{Context, Poll, Waker};

    use iptv_library::{SourceId, inspection::ChannelRef};
    use iptv_presentation::library::guide_inspect::Row;
    use nsh_core::element::{Runtime, create_root};
    use nsh_core::prelude::*;

    use super::{GuideInspectCommand, Model, Sessions, bind, dispatch};
    use crate::kit::facts::TouchHook;
    use crate::stores::fakes::guide_inspect::{FakeGuideInspectPort, FakeGuideInspectState};
    use crate::stores::guide_inspect::{GuideInspectHooks, GuideInspectStore};
    use crate::stores::ports::{BoxFuture, KeyboardPort, TaskPort};

    struct ReadyTasks;
    impl TaskPort for ReadyTasks {
        fn spawn(&self, mut task: BoxFuture<()>) {
            assert!(matches!(
                task.as_mut().poll(&mut Context::from_waker(Waker::noop())),
                Poll::Ready(())
            ));
        }
    }

    struct NoopKeyboard;
    impl KeyboardPort for NoopKeyboard {
        fn dismiss_keyboard(&self) {}
    }

    struct Harness {
        owner: Owner,
        store: GuideInspectStore,
        state: Rc<FakeGuideInspectState>,
        covered: Signal<bool>,
        back_controls: Signal<bool>,
        touches: Rc<Cell<usize>>,
    }

    impl Harness {
        fn open(surface: usize) -> Self {
            let state = Rc::new(FakeGuideInspectState::default());
            let state_for_root = Rc::clone(&state);
            let touches = Rc::new(Cell::new(0usize));
            let touches_for_hook = Rc::clone(&touches);
            let (owner, (store, covered, back_controls)) = create_root(move || {
                let store = GuideInspectStore::new(
                    FakeGuideInspectPort {
                        state: state_for_root,
                    },
                    ReadyTasks,
                    NoopKeyboard,
                    GuideInspectHooks {
                        add_repair: Rc::new(|_, _, _| {}),
                        reopen_repair: Rc::new(|| {}),
                        open_repair_history: Rc::new(|_, _| {}),
                    },
                );
                let covered = signal(false);
                let back_controls = signal(true);
                let model = Model::mount(
                    store,
                    computed(move || covered.get()),
                    computed(move || back_controls.get()),
                );
                let touch = TouchHook::new(move || {
                    touches_for_hook.set(touches_for_hook.get() + 1);
                });
                bind(surface, model, touch);
                (store, covered, back_controls)
            });
            store.open(SourceId(7));
            Self {
                owner,
                store,
                state,
                covered,
                back_controls,
                touches,
            }
        }

        fn dispose(self) {
            self.owner.dispose();
        }
    }

    fn current_frame(surface: usize) -> super::Frame {
        Sessions::<Model>::frame(surface as u32).get()
    }

    #[test]
    fn projection_formats_copy_hides_raw_urls_and_respects_back_controls() {
        let rt = Runtime::default();
        let _entered = rt.enter();

        let h = Harness::open(0);
        let audit_frame = current_frame(0);
        assert!(audit_frame.open);
        assert_eq!(audit_frame.title, "Inspect guide coverage");
        assert!(!audit_frame.window_label.is_empty());
        assert_eq!(
            audit_frame.disclaimer,
            "Program coverage does not verify channel identity"
        );
        assert!(!audit_frame.busy);
        assert_eq!(audit_frame.busy_label, "");
        assert_eq!(audit_frame.error, "");
        assert_eq!(audit_frame.close_label, "Close");
        assert!(audit_frame.close > 0);
        assert_eq!(audit_frame.back, 0, "Audit mode has no parent page");

        // Enter Candidates mode -> Back affordance appears.
        h.store.activate(Row::Channel(ChannelRef {
            source: SourceId(7),
            content: iptv_providers::ContentId::from_stored("ch-amber"),
        }));
        let cand_frame = current_frame(0);
        assert!(cand_frame.version > audit_frame.version);
        assert_eq!(cand_frame.back_label, "Back");
        assert!(cand_frame.back > 0);

        // Enter Link mode and type a confidential URL -> must NEVER leak into TSX frame.
        h.store.activate(Row::NewLink);
        h.store
            .set_link("https://acct:s3cr3t@provider.example.test/epg.xml?token=private123");
        let link_frame = current_frame(0);
        let serialized = format!("{link_frame:?}");
        for forbidden in [
            "acct",
            "s3cr3t",
            "provider.example.test",
            "epg.xml",
            "private123",
        ] {
            assert!(
                !serialized.contains(forbidden),
                "GuideInspectFrame leaked confidential/raw URL fragment: {forbidden}"
            );
        }

        // Back command from Link dismisses typing, then returns to Candidates.
        dispatch(GuideInspectCommand {
            surface: link_frame.surface,
            mount: link_frame.mount,
            version: link_frame.version,
            action: link_frame.back,
        });
        assert!(h.store.is_open());
        assert_eq!(h.touches.get(), 1);

        // TV remote mode (back_controls = false) hides Close and Back actions.
        h.back_controls.set(false);
        let tv_frame = current_frame(0);
        assert!(tv_frame.open);
        assert_eq!(tv_frame.close, 0);
        assert_eq!(tv_frame.back, 0);
        assert_eq!(tv_frame.close_label, "");
        assert_eq!(tv_frame.back_label, "");

        // Error state formats via Rust inspection_error_text.
        h.state.fail_audit.set(true);
        h.store.open(SourceId(7));
        let err_frame = current_frame(0);
        assert_eq!(err_frame.error, "Guide inspection failed");

        h.dispose();
    }

    #[test]
    fn stale_back_rejected_after_mode_change_with_identical_visible_copy() {
        let rt = Runtime::default();
        let _entered = rt.enter();

        let h = Harness::open(0);
        // Enter Candidates mode with empty `current` so visible header copy matches Link.
        h.store.activate(Row::Channel(ChannelRef {
            source: SourceId(7),
            content: iptv_providers::ContentId::from_stored("ch-amber"),
        }));
        let cand_frame = current_frame(0);
        assert!(cand_frame.open);
        assert_eq!(cand_frame.current_summary, "");
        assert!(cand_frame.back > 0);
        assert_eq!(
            h.store.read_screen(|s| s.mode),
            Some(iptv_presentation::library::guide_inspect::Mode::Candidates)
        );

        // Transition Candidates -> Link: visible strings match, yet private StateKey.mode
        // must bump version and reject the stale Back captured in Candidates.
        h.store.activate(Row::NewLink);
        let link_frame = current_frame(0);
        assert!(link_frame.open);
        assert_eq!(link_frame.current_summary, "");
        assert_eq!(link_frame.empty_samples, "");
        assert!(
            link_frame.version > cand_frame.version,
            "Candidates -> Link transition must bump version even when visible text matches"
        );
        assert_eq!(
            h.store.read_screen(|s| s.mode),
            Some(iptv_presentation::library::guide_inspect::Mode::Link)
        );
        dispatch(GuideInspectCommand {
            surface: cand_frame.surface,
            mount: cand_frame.mount,
            version: cand_frame.version,
            action: cand_frame.back,
        });
        assert_eq!(
            h.store.read_screen(|s| s.mode),
            Some(iptv_presentation::library::guide_inspect::Mode::Link),
            "stale Back from Candidates must not fire in Link mode"
        );
        assert_eq!(h.touches.get(), 0);

        h.dispose();
    }

    #[test]
    fn covered_fences_commands_and_uncovered_mints_fresh_version() {
        let rt = Runtime::default();
        let _entered = rt.enter();

        let h = Harness::open(0);
        let before = current_frame(0);
        assert!(before.open);
        assert!(before.close > 0);

        // Covering overlay (e.g. GuideRepair) keeps TSX header mounted (open=true)
        // so native body does not shift, while fencing Close/Back and rejecting stale commands.
        h.covered.set(true);
        let while_covered = current_frame(0);
        assert!(
            while_covered.open,
            "covered GuideInspect header must stay mounted to prevent layout jump"
        );
        assert_eq!(while_covered.close, 0);
        assert_eq!(while_covered.back, 0);
        assert!(while_covered.version > before.version);
        dispatch(GuideInspectCommand {
            surface: before.surface,
            mount: before.mount,
            version: before.version,
            action: before.close,
        });
        assert!(
            h.store.is_open(),
            "command captured before covering must not fire while covered"
        );
        assert_eq!(h.touches.get(), 0);

        // Uncovering mints a fresh version; old version remains rejected.
        h.covered.set(false);
        let after = current_frame(0);
        assert!(after.open);
        assert!(after.close > 0);
        assert!(after.version > while_covered.version);
        dispatch(GuideInspectCommand {
            surface: before.surface,
            mount: before.mount,
            version: before.version,
            action: before.close,
        });
        assert!(
            h.store.is_open(),
            "stale pre-cover version must stay rejected after uncovering"
        );

        // Fresh post-uncover Close command succeeds.
        dispatch(GuideInspectCommand {
            surface: after.surface,
            mount: after.mount,
            version: after.version,
            action: after.close,
        });
        assert!(!h.store.is_open());
        assert_eq!(h.touches.get(), 1);

        h.dispose();
    }

    #[test]
    fn remount_and_four_surfaces_isolate_leases() {
        let rt = Runtime::default();
        let _entered = rt.enter();

        let surfaces = crate::playback::player::SURFACES;
        assert_eq!(surfaces, 4);

        let first = Harness::open(0);
        let old_frame = current_frame(0);

        // Mount replacement on surface 0 before disposing old owner (late cleanup).
        let replacement = Harness::open(0);
        first.dispose();
        let new_frame = current_frame(0);
        assert_ne!(new_frame.mount, old_frame.mount);

        dispatch(GuideInspectCommand {
            surface: old_frame.surface,
            mount: old_frame.mount,
            version: old_frame.version,
            action: old_frame.close,
        });
        assert!(replacement.store.is_open());
        assert_eq!(replacement.touches.get(), 0);

        // Open peers on surfaces 1..4 and verify cross-surface commands are rejected.
        let peers = [Harness::open(1), Harness::open(2), Harness::open(3)];
        let peer_frames: Vec<_> = (1..surfaces).map(current_frame).collect();
        for (idx, frame) in peer_frames.iter().enumerate() {
            assert!(frame.open);
            assert_eq!(frame.surface, (idx + 1) as u32);
            dispatch(GuideInspectCommand {
                surface: new_frame.surface,
                mount: frame.mount,
                version: new_frame.version,
                action: frame.close,
            });
        }
        assert!(replacement.store.is_open());

        for (peer, frame) in peers.into_iter().zip(peer_frames) {
            dispatch(GuideInspectCommand {
                surface: frame.surface,
                mount: frame.mount,
                version: frame.version,
                action: frame.close,
            });
            assert!(!peer.store.is_open());
            peer.dispose();
        }
        replacement.dispose();
    }
}
