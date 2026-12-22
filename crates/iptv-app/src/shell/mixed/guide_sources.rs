//! NSH transport for the Guide Sources mixed-screens panel.
//!
//! One slot per supported surface, one mount lease per opening. Commands are
//! resolved strictly against the `(surface, mount, version)` projection that
//! emitted them.

use crate::kit::facts::TouchHook;
use crate::library_ui::epg_sources_view::model::{
    Model,
    pilot::{GuideSourcesFrame as Frame, Projection},
};
use nsh_core::prelude::*;

#[derive(JsObject)]
pub struct GuideSourcesCommand {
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
    fn paint(self, frame: &mut Frame) {
        self.paint_focus(frame);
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

fn dispatch(command: GuideSourcesCommand) {
    let GuideSourcesCommand {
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
pub struct GuideSourcesPilot;

#[module]
impl GuideSourcesPilot {
    pub fn frame(surface: u32, _cx: &mut ModuleCx) -> Memo<Frame> {
        Sessions::<Model>::frame(surface)
    }
    pub fn send(command: GuideSourcesCommand, _cx: &mut ModuleCx) {
        dispatch(command);
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;
    use std::task::{Context, Poll, Waker};

    use iptv_epg::FeedId;
    use iptv_library::{GuideSource, SourceId, SourceLine};
    use iptv_presentation::library::epg_sources::{Item, Layer};
    use iptv_providers::SecretUrl;
    use nsh_core::element::{Runtime, create_root};
    use nsh_core::prelude::*;

    use super::{GuideSourcesCommand, Model, Sessions, bind, dispatch};
    use crate::kit::facts::TouchHook;
    use crate::stores::epg_sources::{EpgSourcesHooks, EpgSourcesStore};
    use crate::stores::fakes::epg_sources::{FakeEpgSourcesPort, FakeEpgSourcesState};
    use crate::stores::ports::{BoxFuture, KeyboardPort, NoticePort, StoreNotice, TaskPort};

    struct ReadyTasks;
    impl TaskPort for ReadyTasks {
        fn spawn(&self, mut task: BoxFuture<()>) {
            assert!(matches!(
                task.as_mut().poll(&mut Context::from_waker(Waker::noop())),
                Poll::Ready(())
            ));
        }
    }

    struct Quiet;
    impl NoticePort for Quiet {
        fn notify(&self, _notice: StoreNotice) {}
    }
    impl KeyboardPort for Quiet {
        fn dismiss_keyboard(&self) {}
    }

    fn secret_line(feed: u32, name: Option<&str>) -> SourceLine {
        SourceLine {
            source: GuideSource {
                feed: FeedId(feed),
                provider_index: None,
                url: SecretUrl::new(
                    "https://acct:s3cr3t@provider.example.test/api/pathTok77/epg.xml?token=private999#frag",
                ),
                name: name.map(str::to_owned),
                enabled: true,
                shift_minutes: 0,
            },
            result: None,
        }
    }

    struct Harness {
        owner: Owner,
        store: EpgSourcesStore,
        state: Rc<FakeEpgSourcesState>,
        covered: Signal<bool>,
        back_controls: Signal<bool>,
        touches: Rc<Cell<usize>>,
    }

    impl Harness {
        fn open(surface: usize, lines: Vec<SourceLine>) -> Self {
            let state = Rc::new(FakeEpgSourcesState::default());
            *state.lines.borrow_mut() = lines;
            let state_for_root = Rc::clone(&state);
            let touches = Rc::new(Cell::new(0usize));
            let touches_for_hook = Rc::clone(&touches);
            let (owner, (store, covered, back_controls)) = create_root(move || {
                let store = EpgSourcesStore::new(
                    FakeEpgSourcesPort {
                        state: state_for_root,
                    },
                    ReadyTasks,
                    Quiet,
                    Quiet,
                    EpgSourcesHooks::default(),
                );
                let covered = signal(false);
                let back_controls = signal(true);
                let keys_shown = signal(false);
                let model = Model::mount(
                    store,
                    computed(move || covered.get()),
                    computed(move || back_controls.get()),
                    computed(move || keys_shown.get()),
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
    fn actions_modal_masks_credentials_and_fences_stale_header_and_modal_actions() {
        let rt = Runtime::default();
        let _entered = rt.enter();

        let h = Harness::open(0, vec![secret_line(10, Some("Masked Guide"))]);
        let list_frame = current_frame(0);
        assert!(list_frame.open);
        assert!(!list_frame.header_hidden);
        assert_eq!(list_frame.title, "Guide data · Main Playlist");
        assert_eq!(list_frame.close_label, "Close");
        assert!(list_frame.close > 0);
        assert_eq!(list_frame.modal_kind, "");

        // Open source actions modal -> header Close is fenced and credentials stay masked.
        h.store.tap_item(Item::Source(FeedId(10)));
        let modal_frame = current_frame(0);
        assert!(modal_frame.open);
        assert!(modal_frame.header_hidden);
        assert_eq!(modal_frame.close, 0, "modal must fence header Close");
        assert_eq!(modal_frame.modal_kind, "actions");
        assert_eq!(modal_frame.modal_title, "Masked Guide");
        assert!(
            modal_frame
                .modal_subtitle
                .contains("https://provider.example.test/…")
        );
        let serialized = format!("{modal_frame:?}");
        for forbidden in [
            "acct",
            "s3cr3t",
            "pathTok77",
            "epg.xml",
            "token",
            "private999",
            "frag",
        ] {
            assert!(
                !serialized.contains(forbidden),
                "GuideSourcesFrame leaked URL path/credential fragment {forbidden:?}: {serialized}"
            );
        }

        // Stale Close command captured before modal opened must be rejected.
        dispatch(GuideSourcesCommand {
            surface: list_frame.surface,
            mount: list_frame.mount,
            version: list_frame.version,
            action: list_frame.close,
        });
        assert!(h.store.is_open());
        assert_eq!(h.touches.get(), 0);

        // Shift +1 via typed stepper succeeds and updates shift text.
        let shift_item = modal_frame
            .actions
            .iter()
            .find(|a| a.step_up > 0)
            .expect("Shift row has stepper actions");
        dispatch(GuideSourcesCommand {
            surface: modal_frame.surface,
            mount: modal_frame.mount,
            version: modal_frame.version,
            action: shift_item.step_up,
        });
        assert_eq!(h.touches.get(), 1);
        assert!(!h.state.edits.borrow().is_empty());

        // Dismiss modal via backdrop action returns to Layer::List.
        let after_shift = current_frame(0);
        dispatch(GuideSourcesCommand {
            surface: after_shift.surface,
            mount: after_shift.mount,
            version: after_shift.version,
            action: after_shift.dismiss,
        });
        assert_eq!(h.store.view().unwrap().layer, Layer::List);
        let back_to_list = current_frame(0);
        assert_eq!(back_to_list.modal_kind, "");
        assert!(back_to_list.close > 0);

        // Stale modal action captured while sheet was open must not fire after dismiss.
        let remove_act = modal_frame
            .actions
            .iter()
            .find(|a| a.destructive)
            .expect("Remove action exists")
            .action;
        dispatch(GuideSourcesCommand {
            surface: modal_frame.surface,
            mount: modal_frame.mount,
            version: modal_frame.version,
            action: remove_act,
        });
        assert_eq!(h.store.view().unwrap().layer, Layer::List);

        // Native edit sheet (AddLink) keeps TSX header mounted (open=true) while
        // fencing Close/modal and rejecting stale commands before touch.
        h.store.tap_item(Item::Add);
        let while_editing = current_frame(0);
        assert!(
            while_editing.open,
            "GuideSources header must stay mounted during native edit sheet"
        );
        assert!(while_editing.header_hidden);
        assert_eq!(while_editing.close, 0);
        assert_eq!(while_editing.modal_kind, "");
        assert!(while_editing.version > back_to_list.version);
        let touches_before_edit = h.touches.get();
        dispatch(GuideSourcesCommand {
            surface: back_to_list.surface,
            mount: back_to_list.mount,
            version: back_to_list.version,
            action: back_to_list.close,
        });
        assert!(h.store.is_open());
        assert_eq!(h.touches.get(), touches_before_edit);

        h.store.cancel_edit();
        let after_edit = current_frame(0);
        assert!(after_edit.open);
        assert!(after_edit.close > 0);
        assert!(after_edit.version > while_editing.version);

        // Overlay cover (e.g. GuideInspection) keeps TSX header mounted while
        // fencing commands and minting a fresh version on uncover.
        h.covered.set(true);
        let while_covered = current_frame(0);
        assert!(
            while_covered.open,
            "covered GuideSources header must stay mounted to prevent layout jump"
        );
        assert!(while_covered.header_hidden);
        assert_eq!(while_covered.close, 0);
        assert_eq!(while_covered.modal_kind, "");
        assert!(while_covered.version > after_edit.version);
        dispatch(GuideSourcesCommand {
            surface: after_edit.surface,
            mount: after_edit.mount,
            version: after_edit.version,
            action: after_edit.close,
        });
        assert!(h.store.is_open());
        assert_eq!(h.touches.get(), touches_before_edit);

        h.covered.set(false);
        let uncovered = current_frame(0);
        assert!(uncovered.open);
        assert!(uncovered.close > 0);
        assert!(uncovered.version > while_covered.version);
        dispatch(GuideSourcesCommand {
            surface: after_edit.surface,
            mount: after_edit.mount,
            version: after_edit.version,
            action: after_edit.close,
        });
        assert!(h.store.is_open());
        assert_eq!(h.touches.get(), touches_before_edit);

        // TV mode hides Close button.
        h.back_controls.set(false);
        assert_eq!(current_frame(0).close, 0);
        h.back_controls.set(true);

        let final_frame = current_frame(0);
        dispatch(GuideSourcesCommand {
            surface: final_frame.surface,
            mount: final_frame.mount,
            version: final_frame.version,
            action: final_frame.close,
        });
        assert!(!h.store.is_open());

        h.dispose();

        // Unnamed source in Actions and Confirm modals must never leak path tokens into modal_title/body.
        let unnamed = Harness::open(0, vec![secret_line(11, None)]);
        unnamed.store.tap_item(Item::Source(FeedId(11)));
        let unnamed_actions = current_frame(0);
        assert_eq!(
            unnamed_actions.modal_title,
            "https://provider.example.test/…"
        );
        let remove_act = unnamed_actions
            .actions
            .iter()
            .find(|a| a.destructive)
            .expect("Remove action")
            .action;
        dispatch(GuideSourcesCommand {
            surface: unnamed_actions.surface,
            mount: unnamed_actions.mount,
            version: unnamed_actions.version,
            action: remove_act,
        });
        let confirm = current_frame(0);
        assert_eq!(confirm.modal_kind, "confirm");
        let serialized_confirm = format!("{confirm:?}");
        for forbidden in [
            "acct",
            "s3cr3t",
            "pathTok77",
            "epg.xml",
            "token",
            "private999",
            "frag",
        ] {
            assert!(
                !serialized_confirm.contains(forbidden),
                "GuideSourcesFrame confirm leaked {forbidden:?}: {serialized_confirm}"
            );
        }
        unnamed.dispose();

        // Malformed or incomplete URLs fail closed in Actions and Confirm modals.
        for (idx, raw) in [
            "secret:tok://provider.example.test/a",
            "https://secret://provider.example.test/a",
            r"https://acct:s3cr3t\@provider.example.test/a",
            "acct:s3cr3t@provider.example.test/epg.xml",
            "https://acct:s3cr3t",
        ]
        .into_iter()
        .enumerate()
        {
            let feed = FeedId(20 + idx as u32);
            let mut line = secret_line(feed.0, None);
            line.source.url = SecretUrl::new(raw);
            let malformed = Harness::open(0, vec![line]);
            malformed.store.tap_item(Item::Source(feed));
            let frame = current_frame(0);
            assert_eq!(frame.modal_title, "•••", "raw={raw:?}");
            assert_eq!(frame.modal_subtitle, "Added by you · •••", "raw={raw:?}");
            let serialized = format!("{frame:?}");
            for forbidden in ["acct", "s3cr3t", "secret", "tok", "provider.example.test"] {
                assert!(
                    !serialized.contains(forbidden),
                    "malformed GuideSourcesFrame leaked {forbidden:?} for {raw:?}: {serialized}"
                );
            }
            malformed.dispose();
        }
    }

    #[test]
    fn clear_and_confirm_modals_and_four_surface_leases_isolate_commands() {
        let rt = Runtime::default();
        let _entered = rt.enter();

        let surfaces = crate::playback::player::SURFACES;
        assert_eq!(surfaces, 4);

        let first = Harness::open(0, vec![secret_line(1, Some("One"))]);
        let old_frame = current_frame(0);

        // Open Clear modal and verify Cancel keeps data & returns to List.
        first.store.tap_item(Item::Clear);
        let clear_frame = current_frame(0);
        assert_eq!(clear_frame.modal_kind, "clear");
        assert_eq!(clear_frame.actions.len(), 2);
        dispatch(GuideSourcesCommand {
            surface: clear_frame.surface,
            mount: clear_frame.mount,
            version: clear_frame.version,
            action: clear_frame.actions[0].action, // Cancel
        });
        assert_eq!(first.store.view().unwrap().layer, Layer::List);

        // Remount replacement on surface 0 before disposing old owner.
        let replacement = Harness::open(0, vec![secret_line(2, Some("Two"))]);
        first.dispose();
        let new_frame = current_frame(0);
        assert_ne!(new_frame.mount, old_frame.mount);
        dispatch(GuideSourcesCommand {
            surface: old_frame.surface,
            mount: old_frame.mount,
            version: old_frame.version,
            action: old_frame.close,
        });
        assert!(replacement.store.is_open());

        // Cross-surface isolation across surfaces 1..4.
        let peers = [
            Harness::open(1, vec![secret_line(11, Some("P1"))]),
            Harness::open(2, vec![secret_line(12, Some("P2"))]),
            Harness::open(3, vec![secret_line(13, Some("P3"))]),
        ];
        let peer_frames: Vec<_> = (1..surfaces).map(current_frame).collect();
        for frame in &peer_frames {
            dispatch(GuideSourcesCommand {
                surface: new_frame.surface,
                mount: frame.mount,
                version: new_frame.version,
                action: frame.close,
            });
        }
        assert!(replacement.store.is_open());

        for (peer, frame) in peers.into_iter().zip(peer_frames) {
            dispatch(GuideSourcesCommand {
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
