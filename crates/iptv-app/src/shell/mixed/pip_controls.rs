//! NSH transport for desktop PiP hover controls and the passive sound badge.

pub use crate::playback::pip_window::PipControlsFrame;
use crate::playback::pip_window::{PipControlAction, PipControlsModel, PipControlsProjection};
use nsh_core::prelude::*;

use super::session::{Panel, Sessions, Stamp};

#[derive(JsObject)]
pub struct PipControlCommand {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub action: u32,
}

impl Panel for PipControlsModel {
    type Projection = PipControlsProjection;
    type Frame = PipControlsFrame;

    fn paint(self, frame: &mut Self::Frame) {
        PipControlsModel::paint(self, frame);
    }

    fn visible(self) -> bool {
        PipControlsModel::visible(self)
    }

    fn project(self) -> PipControlsProjection {
        PipControlsModel::project(self)
    }

    fn frame(projection: &PipControlsProjection, stamp: Stamp) -> PipControlsFrame {
        projection.to_frame(stamp.surface, stamp.mount, stamp.version)
    }
}

pub(crate) fn bind(surface: usize, model: PipControlsModel) -> Memo<PipControlsFrame> {
    Sessions::bind(surface, model, None);
    Sessions::<PipControlsModel>::frame(surface as u32)
}

fn dispatch_command(command: PipControlCommand) {
    let Some(action) = PipControlAction::from_code(command.action) else {
        return;
    };
    Sessions::<PipControlsModel>::send(
        Stamp {
            surface: command.surface,
            mount: command.mount,
            version: command.version,
        },
        |projection| projection.resolve(action),
    );
}

#[module]
pub struct PipControlsPilot;

#[module]
impl PipControlsPilot {
    pub fn send(command: PipControlCommand, _cx: &mut ModuleCx) {
        dispatch_command(command);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kit::facts::TouchHook;
    use crate::stores::pip::{PipHooks, PipStore};
    use std::cell::Cell;
    use std::rc::Rc;

    #[derive(Default)]
    struct Counts {
        back: Cell<u32>,
        close: Cell<u32>,
        listen: Cell<u32>,
        zap: Cell<i32>,
        toggle: Cell<u32>,
    }

    fn make_store(
        counts: &Rc<Counts>,
        paused: Signal<bool>,
        zappable: Signal<bool>,
        listen_choice: Signal<bool>,
        listen_heard: Signal<bool>,
        listen_sounding: Signal<bool>,
        playback: Signal<(u64, u64)>,
    ) -> PipStore {
        let c1 = Rc::clone(counts);
        let c2 = Rc::clone(counts);
        let c3 = Rc::clone(counts);
        let c4 = Rc::clone(counts);
        let c5 = Rc::clone(counts);
        let store = PipStore::new(
            true,
            PipHooks {
                now_ms: Rc::new(|| 0),
                paused: Rc::new(move || paused.get()),
                video_size: Rc::new(|| Some((1920, 1080))),
                playback_identity: Rc::new(move || Some(playback.get())),
                listen_choice: Rc::new(move || listen_choice.get()),
                listen_heard: Rc::new(move || listen_heard.get()),
                listen_sounding: Rc::new(move || listen_sounding.get()),
                listen_select: Rc::new(move || c3.listen.set(c3.listen.get() + 1)),
                toggle_paused: Rc::new(move || c5.toggle.set(c5.toggle.get() + 1)),
                zappable: Rc::new(move || zappable.get()),
                zap: Rc::new(move |delta| c4.zap.set(c4.zap.get() + delta as i32)),
                exit_back_to_app: Rc::new(move || c1.back.set(c1.back.get() + 1)),
                exit_close: Rc::new(move || c2.close.set(c2.close.get() + 1)),
            },
        );
        store.configure_desktop();
        store.apply_report(true, false, true);
        store
    }

    #[test]
    fn a_retune_retires_pip_commands_even_when_the_controls_look_the_same() {
        let rt = nsh_core::element::Runtime::default();
        let _entered = rt.enter();
        let (root, ()) = nsh_core::element::create_root(|| {
            let counts = Rc::new(Counts::default());
            let playback = signal((1, 10));
            let store = make_store(
                &counts,
                signal(false),
                signal(true),
                signal(false),
                signal(false),
                signal(false),
                playback,
            );
            let frame = bind(
                0,
                PipControlsModel {
                    store,
                    shown: signal(true),
                    touch: TouchHook::new(|| {}),
                },
            );
            let original = frame.get_untracked();
            assert!(original.open && original.zappable);
            let send = |frame: &PipControlsFrame, action: PipControlAction| {
                dispatch_command(PipControlCommand {
                    surface: frame.surface,
                    mount: frame.mount,
                    version: frame.version,
                    action: action as u32,
                });
            };

            // A channel replacement can leave every visible control unchanged.
            playback.set((2, 11));
            let current = frame.get_untracked();
            for action in [
                PipControlAction::Next,
                PipControlAction::PlayPause,
                PipControlAction::Close,
            ] {
                send(&original, action);
            }
            assert_eq!(
                (counts.zap.get(), counts.toggle.get(), counts.close.get()),
                (0, 0, 0)
            );
            assert_eq!(original.mount, current.mount);
            assert!(current.version > original.version);
            assert_eq!(
                (original.zappable, original.play_label),
                (current.zappable, current.play_label.clone())
            );
            send(&current, PipControlAction::PlayPause);
            assert_eq!(counts.toggle.get(), 1);

            // Retrying can replace the source token within the same session.
            playback.set((2, 12));
            let retry = frame.get_untracked();
            send(&current, PipControlAction::Next);
            assert_eq!(counts.zap.get(), 0);
            assert!(retry.version > current.version);
            send(&retry, PipControlAction::Next);
            assert_eq!(counts.zap.get(), 1);
        });
        root.dispose();
    }

    #[test]
    fn hover_hide_window_replacement_and_peer_isolation_fence_commands() {
        let rt = nsh_core::element::Runtime::default();
        let _entered = rt.enter();
        let (root_owner, ()) = nsh_core::element::create_root(|| {
            let counts0 = Rc::new(Counts::default());
            let paused0 = signal(false);
            let zappable0 = signal(true);
            let listen_choice0 = signal(true);
            let listen_heard0 = signal(false);
            let sounding0 = signal(false);
            let store0 = make_store(
                &counts0,
                paused0,
                zappable0,
                listen_choice0,
                listen_heard0,
                sounding0,
                signal((1, 1)),
            );
            let shown0 = signal(true);

            let (owner_a, frame_a) = nsh_core::element::create_root(|| {
                bind(
                    0,
                    PipControlsModel {
                        store: store0,
                        shown: shown0,
                        touch: TouchHook::new(|| {}),
                    },
                )
            });

            let snap_a = frame_a.get_untracked();
            assert!(snap_a.open);
            assert_eq!(snap_a.surface, 0);
            assert_ne!(snap_a.mount, 0);
            assert!(snap_a.listen_visible);
            assert!(snap_a.zappable);

            assert_eq!(snap_a.sound_badge_id, "pip-muted");
            sounding0.set(true);
            let sounding = frame_a.get_untracked();
            assert_eq!(sounding.sound_badge_id, "pip-heard");
            assert_eq!(
                sounding.version, snap_a.version,
                "badge paint keeps a queued press live"
            );

            // Valid action dispatches from before the paint on the same live mount.
            dispatch_command(PipControlCommand {
                surface: snap_a.surface,
                mount: snap_a.mount,
                version: snap_a.version,
                action: PipControlAction::PlayPause as u32,
            });
            assert_eq!(counts0.toggle.get(), 1);

            // Hover hides the command surface while the compact window keeps painting.
            shown0.set(false);
            let hidden = frame_a.get_untracked();
            assert!(hidden.open);
            assert!(!hidden.controls_visible);
            assert_eq!(hidden.mount, snap_a.mount);
            assert_ne!(hidden.version, snap_a.version);
            assert_eq!(hidden.sound_badge_id, "pip-heard");
            dispatch_command(PipControlCommand {
                surface: hidden.surface,
                mount: hidden.mount,
                version: hidden.version,
                action: PipControlAction::Back as u32,
            });
            assert_eq!(
                counts0.back.get(),
                0,
                "a current hidden frame has no actions"
            );
            dispatch_command(PipControlCommand {
                surface: snap_a.surface,
                mount: snap_a.mount,
                version: snap_a.version,
                action: PipControlAction::Back as u32,
            });
            assert_eq!(counts0.back.get(), 0, "hidden hover must reject stale Back");

            shown0.set(true);
            let snap_reshown = frame_a.get_untracked();
            assert!(snap_reshown.open);
            assert!(snap_reshown.controls_visible);
            assert_eq!(snap_reshown.mount, snap_a.mount);
            assert_ne!(snap_reshown.version, snap_a.version);
            dispatch_command(PipControlCommand {
                surface: snap_a.surface,
                mount: snap_a.mount,
                version: snap_a.version,
                action: PipControlAction::Close as u32,
            });
            assert_eq!(
                counts0.close.get(),
                0,
                "stale stamp from prior hover must be rejected after re-show"
            );

            // Window replacement on the same surface isolates the successor and resists late cleanup.
            let counts_b = Rc::new(Counts::default());
            let store_b = make_store(
                &counts_b,
                signal(true),
                signal(false),
                signal(false),
                signal(true),
                signal(false),
                signal((1, 1)),
            );
            let shown_b = signal(true);
            let (owner_b, frame_b) = nsh_core::element::create_root(|| {
                bind(
                    0,
                    PipControlsModel {
                        store: store_b,
                        shown: shown_b,
                        touch: TouchHook::new(|| {}),
                    },
                )
            });
            let snap_b = frame_b.get_untracked();
            assert!(snap_b.open);
            assert_ne!(snap_b.mount, snap_reshown.mount);
            assert!(!snap_b.zappable);
            assert!(!snap_b.listen_visible);

            // Late cleanup of owner_a must not clear surface 0's replacement.
            owner_a.dispose();
            dispatch_command(PipControlCommand {
                surface: snap_reshown.surface,
                mount: snap_reshown.mount,
                version: snap_reshown.version,
                action: PipControlAction::Back as u32,
            });
            assert_eq!(counts0.back.get(), 0);
            assert_eq!(counts_b.back.get(), 0);

            // Disabled actions (Listen / Previous when hidden) are rejected even with live stamp.
            dispatch_command(PipControlCommand {
                surface: snap_b.surface,
                mount: snap_b.mount,
                version: snap_b.version,
                action: PipControlAction::Listen as u32,
            });
            dispatch_command(PipControlCommand {
                surface: snap_b.surface,
                mount: snap_b.mount,
                version: snap_b.version,
                action: PipControlAction::Previous as u32,
            });
            assert_eq!(counts_b.listen.get(), 0);
            assert_eq!(counts_b.zap.get(), 0);

            // Live action on replacement succeeds.
            dispatch_command(PipControlCommand {
                surface: snap_b.surface,
                mount: snap_b.mount,
                version: snap_b.version,
                action: PipControlAction::Back as u32,
            });
            assert_eq!(counts_b.back.get(), 1);

            // Peer surface 1 is isolated from surface 0.
            let counts1 = Rc::new(Counts::default());
            let store1 = make_store(
                &counts1,
                signal(false),
                signal(true),
                signal(true),
                signal(false),
                signal(false),
                signal((1, 1)),
            );
            let (owner1, frame1) = nsh_core::element::create_root(|| {
                bind(
                    1,
                    PipControlsModel {
                        store: store1,
                        shown: signal(true),
                        touch: TouchHook::new(|| {}),
                    },
                )
            });
            let snap1 = frame1.get_untracked();
            assert_eq!(snap1.surface, 1);
            // Cross-surface stamp rejected.
            dispatch_command(PipControlCommand {
                surface: 1,
                mount: snap_b.mount,
                version: snap_b.version,
                action: PipControlAction::Close as u32,
            });
            assert_eq!(counts1.close.get(), 0);
            dispatch_command(PipControlCommand {
                surface: snap1.surface,
                mount: snap1.mount,
                version: snap1.version,
                action: PipControlAction::Next as u32,
            });
            assert_eq!(counts1.zap.get(), 1);
            assert_eq!(counts_b.zap.get(), 0);

            owner1.dispose();
            owner_b.dispose();
        });
        root_owner.dispose();
    }
}
