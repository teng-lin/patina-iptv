//! NSH transport for the non-sensitive Device Sync status/progress/outcome
//! `mixed-screens` panel.
//!
//! Sensitive states (QR codes, pairing codes, camera/viewfinder, approval
//! numbers, nearby network device lists) return `visible() == false` so all JS
//! commands are fenced while Rust renders them natively.

use crate::kit::facts::TouchHook;
use crate::library_ui::device_sync::model::{
    DeviceSyncFrame as Frame, DeviceSyncProjection as Projection, Model,
};
use nsh_core::prelude::*;

use super::session::{Panel, Sessions, Stamp};

#[derive(JsObject)]
pub struct DeviceSyncCommand {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub action: u32,
}

impl Panel for Model {
    type Projection = Projection;
    type Frame = Frame;
    fn paint(self, frame: &mut Self::Frame) {
        Model::paint_focus(self, frame);
    }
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

fn dispatch(command: DeviceSyncCommand) {
    let DeviceSyncCommand {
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
pub struct DeviceSyncPilot;

#[module]
impl DeviceSyncPilot {
    pub fn frame(surface: u32, _cx: &mut ModuleCx) -> Memo<Frame> {
        Sessions::<Model>::frame(surface)
    }
    pub fn send(command: DeviceSyncCommand, _cx: &mut ModuleCx) {
        dispatch(command);
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    use iptv_runtime::model::{SyncCounts, SyncFailure, SyncPhase, SyncScope, SyncStatus};
    use nsh_core::element::{Runtime, create_root};
    use nsh_core::prelude::*;

    use super::{DeviceSyncCommand, Frame, Model, Sessions, bind, dispatch};
    use crate::host::qr_scan::{CameraKind, PhotoScan};
    use crate::kit::facts::{InputFacts, Kit, ThemeFacts, TouchHook};
    use crate::library_ui::device_sync::model::supports_tsx;
    use crate::stores::device_sync::{
        DeviceSyncPort, DeviceSyncStore, Extras, SetupTarget, SyncRole, SyncStage,
    };
    use crate::stores::ports::BoxFuture;

    #[derive(Default)]
    struct SyntheticPort {
        canceled: Cell<usize>,
        left: Cell<usize>,
        status: RefCell<SyncStatus>,
    }

    impl DeviceSyncPort for SyntheticPort {
        fn current_status(&self) -> SyncStatus {
            self.status.borrow().clone()
        }
        fn set_scope(&self, _scope: SyncScope) {}
        fn show_code(&self, _role: SyncRole) {}
        fn answer(&self, _id: u64, _approve: bool) {}
        fn find_devices(&self, _role: SyncRole) {}
        fn use_code(&self, _role: SyncRole, _code: &str) {}
        fn send_setup(&self, _target: SetupTarget, _extras: Extras) -> Box<dyn FnOnce()> {
            Box::new(|| {})
        }
        fn connect(&self, _id: &str, _number: Option<String>) {}
        fn cancel(&self) {
            self.canceled.set(self.canceled.get() + 1);
        }
        fn leave(&self) {
            self.left.set(self.left.get() + 1);
        }
        fn has_text(&self) -> bool {
            false
        }
        fn camera(&self) -> BoxFuture<CameraKind> {
            Box::pin(async { CameraKind::None })
        }
        fn take_photo(&self) -> BoxFuture<PhotoScan> {
            Box::pin(async { PhotoScan::Canceled })
        }
        fn can_share_text(&self) -> BoxFuture<bool> {
            Box::pin(async { false })
        }
        fn share_text(&self, _text: String) -> BoxFuture<bool> {
            Box::pin(async { false })
        }
        fn copy_text(&self, _text: String) -> BoxFuture<bool> {
            Box::pin(async { false })
        }
        fn copied_text(&self) -> BoxFuture<String> {
            Box::pin(async { String::new() })
        }
        fn spawn(&self, _task: BoxFuture<()>) {}
    }

    fn current_frame(surface: usize) -> Frame {
        Sessions::<Model>::frame(surface as u32).get()
    }

    #[test]
    fn secret_states_stay_native_while_status_progress_cancel_and_stale_checks_work_in_tsx() {
        let rt = Runtime::default();
        let _entered = rt.enter();
        let port = Rc::new(SyntheticPort::default());
        let touches = Rc::new(Cell::new(0usize));
        let t_hook = Rc::clone(&touches);

        let (owner, (store, covered)) = create_root(|| {
            let store = DeviceSyncStore::new(None, Rc::clone(&port) as Rc<dyn DeviceSyncPort>);
            let covered = signal(false);
            let kit = Kit::new(
                ThemeFacts::new(signal(crate::theme::Theme::default())),
                InputFacts::new(signal(crate::Input::Keys)),
            );
            let model = Model::mount(store)
                .with_kit(kit)
                .with_cover(move || covered.get());
            let touch = TouchHook::new(move || t_hook.set(t_hook.get() + 1));
            bind(0, model, touch);
            (store, covered)
        });

        // 1. Non-sensitive Starting state projects into TSX.
        store.open_share();
        assert_eq!(store.stage(), SyncStage::Starting);
        assert!(supports_tsx(store));
        let starting = current_frame(0);
        assert!(starting.open);
        assert!(starting.rows.iter().any(|r| r.id == "sync-stage"));

        // 2. Secret-bearing Code state (QR SVG + pairing ticket + device name) MUST stay native.
        store.on_runtime_status(SyncStatus {
            phase: SyncPhase::Sharing {
                ticket: "PATINA-SYNC:2:SECRET-PAIRING-TICKET".into(),
                device_name: Some("Living Room TV".into()),
                request: None,
            },
            ..SyncStatus::default()
        });
        assert_eq!(store.stage(), SyncStage::Code);
        assert!(!supports_tsx(store), "QR/code stage must stay native");
        let during_code = current_frame(0);
        assert!(
            !during_code.open,
            "JS frame must be closed during secret Code stage"
        );
        assert!(
            !format!("{during_code:?}").contains("SECRET-PAIRING-TICKET"),
            "pairing ticket must never cross JS"
        );

        // 3. Importing with verification number MUST stay native (no pairing number in JS).
        store.open_import();
        store.on_runtime_status(SyncStatus {
            phase: SyncPhase::Importing {
                device_name: "Secret Peer Name".into(),
                code: Some("654321".into()),
            },
            ..SyncStatus::default()
        });
        assert!(
            !supports_tsx(store),
            "Importing with pairing number must stay native"
        );
        let during_code_import = current_frame(0);
        assert!(!during_code_import.open);
        assert!(!format!("{during_code_import:?}").contains("654321"));

        // 3b. Importing with a peer network/device name MUST stay native (no peer identity in JS).
        store.on_runtime_status(SyncStatus {
            phase: SyncPhase::Importing {
                device_name: "Secret Peer Name".into(),
                code: None,
            },
            ..SyncStatus::default()
        });
        assert!(
            !supports_tsx(store),
            "Importing with peer identity must stay native"
        );
        let during_named_import = current_frame(0);
        assert!(!during_named_import.open);
        assert!(
            !format!("{during_named_import:?}").contains("Secret Peer Name"),
            "peer network identity must never cross JS"
        );

        // 4. Non-sensitive Importing transfer progress (no pairing number, no peer identity)
        //    projects into TSX.
        store.on_runtime_status(SyncStatus {
            phase: SyncPhase::Importing {
                device_name: String::new(),
                code: None,
            },
            ..SyncStatus::default()
        });
        assert!(supports_tsx(store));
        let importing = current_frame(0);
        assert!(importing.open);
        let cancel_act = importing
            .actions
            .iter()
            .find(|a| a.id == "sync-cancel")
            .expect("Cancel button exposed during transfer")
            .action;

        // 5. Covered negative control: covered=true fences Cancel even with current version.
        let cancels_before = port.canceled.get();
        covered.set(true);
        let when_covered = current_frame(0);
        assert!(when_covered.covered);
        dispatch(DeviceSyncCommand {
            surface: when_covered.surface,
            mount: when_covered.mount,
            version: when_covered.version,
            action: when_covered.actions[0].action,
        });
        assert_eq!(
            port.canceled.get(),
            cancels_before,
            "covered Cancel must be rejected"
        );
        covered.set(false);

        // 6. Transition to Imported outcome (no peer identity) bumps version; stale Cancel from Transferring is rejected.
        store.on_runtime_status(SyncStatus {
            phase: SyncPhase::Imported {
                device_name: String::new(),
                counts: SyncCounts {
                    playlists: 2,
                    favorites: 5,
                    history: 1,
                },
            },
            ..SyncStatus::default()
        });
        let imported = current_frame(0);
        assert!(imported.version > importing.version);
        assert!(imported.rows.iter().any(|r| r.id == "sync-done"));
        assert!(
            imported
                .rows
                .iter()
                .any(|r| r.id == "sync-count-playlists" && r.value == "2")
        );
        dispatch(DeviceSyncCommand {
            surface: importing.surface,
            mount: importing.mount,
            version: importing.version,
            action: cancel_act,
        });
        assert_eq!(
            port.canceled.get(),
            cancels_before,
            "stale Cancel from Transferring must be rejected"
        );

        // 7. Failed stage projects localized failure and Close action closes cleanly.
        store.on_runtime_status(SyncStatus {
            phase: SyncPhase::Failed(SyncFailure::Expired),
            ..SyncStatus::default()
        });
        let failed = current_frame(0);
        assert_eq!(failed.warning_test_id, "sync-failure");
        assert!(!failed.warning.is_empty());
        let close_act = failed
            .actions
            .iter()
            .find(|a| a.id == "sync-close")
            .expect("Close action exposed on failure")
            .action;
        dispatch(DeviceSyncCommand {
            surface: failed.surface,
            mount: failed.mount,
            version: failed.version,
            action: close_act,
        });
        assert!(!store.is_open());

        owner.dispose();
    }

    #[test]
    fn pointer_focus_paint_keeps_device_sync_command_stamp_and_preserves_cover_fencing() {
        let rt = Runtime::default();
        let _entered = rt.enter();
        let port = Rc::new(SyntheticPort::default());
        let port_for_root = Rc::clone(&port);
        let (owner, (store, input, covered)) = create_root(move || {
            let store = DeviceSyncStore::new(None, port_for_root as Rc<dyn DeviceSyncPort>);
            let input = signal(crate::Input::Keys);
            let covered = signal(false);
            let kit = Kit::new(
                ThemeFacts::new(signal(crate::theme::Theme::default())),
                InputFacts::new(input),
            );
            let model = Model::mount(store)
                .with_kit(kit)
                .with_cover(move || covered.get());
            bind(0, model, TouchHook::new(|| {}));
            (store, input, covered)
        });

        store.open_share();
        let frame0 = Sessions::<Model>::frame(0);
        let before = frame0.get();
        assert!(before.open);
        assert!(before.actions.iter().any(|a| a.focused));
        let close_act = before
            .actions
            .iter()
            .find(|a| a.id == "sync-close")
            .expect("Close action")
            .action;

        // keys_shown -> pointer clears focus highlight without bumping version.
        input.set(crate::Input::Pointer);
        let painted = frame0.get();
        assert!(
            painted.actions.iter().all(|a| !a.focused),
            "pointer paint must hide keyboard focus highlight"
        );
        assert_eq!(
            painted.version, before.version,
            "keys_shown -> pointer paint must not invalidate the DeviceSync command stamp"
        );

        // Cover must still bump version and fence pre-cover stamps.
        covered.set(true);
        let while_covered = frame0.get();
        assert!(while_covered.version > before.version);
        dispatch(DeviceSyncCommand {
            surface: before.surface,
            mount: before.mount,
            version: before.version,
            action: close_act,
        });
        assert!(store.is_open(), "cover must still fence stale Close");

        // Uncover, re-arm keys_shown -> pointer, and verify pre-pointer-down Close executes.
        covered.set(false);
        input.set(crate::Input::Keys);
        let ready = frame0.get();
        assert!(ready.version > while_covered.version);
        assert!(ready.actions.iter().any(|a| a.focused));
        let ready_close = ready
            .actions
            .iter()
            .find(|a| a.id == "sync-close")
            .expect("Close action after uncover")
            .action;
        input.set(crate::Input::Pointer);
        assert_eq!(frame0.get().version, ready.version);
        dispatch(DeviceSyncCommand {
            surface: ready.surface,
            mount: ready.mount,
            version: ready.version,
            action: ready_close,
        });
        assert!(
            !store.is_open(),
            "pre-pointer-down Close must execute after focus paint"
        );
        assert_eq!(port.left.get(), 1);

        owner.dispose();
    }
}
