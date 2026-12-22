//! NSH transport for the Remote/Keyboard bindings editor ordinary UI.
//!
//! OS key capture, D-pad/keyboard focus, Back handling, and binding persistence
//! remain strictly native in Rust (`RemoteEditorStore` + `shell/input.rs`).
use super::session::{Panel, Sessions, Stamp};
use crate::kit::facts::TouchHook;
use crate::shell::remote_editor::{RemoteEditorAction, RemoteEditorModel, RemoteEditorProjection};
use nsh_core::prelude::*;

const ACTION_CLOSE: u32 = 1;
const ACTION_CONFIRM_CANCEL: u32 = 2;
const ACTION_CONFIRM_ACCEPT: u32 = 3;
const ACTION_ROW_BASE: u32 = 10;

#[derive(JsObject)]
pub struct RemoteEditorCommand {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub action: u32,
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct RemoteEditorRowFrame {
    pub id: String,
    pub label: String,
    pub focused: bool,
    pub action: u32,
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct RemoteEditorFrame {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub open: bool,
    pub title: String,
    pub close_label: String,
    pub close_action: u32,
    pub caption: String,
    pub status: String,
    pub rows: Vec<RemoteEditorRowFrame>,
    pub confirm_open: bool,
    pub confirm_question: String,
    pub confirm_cancel_label: String,
    pub confirm_accept_label: String,
    pub confirm_accept_focused: bool,
    pub confirm_cancel_action: u32,
    pub confirm_accept_action: u32,
    pub scale: f32,
    pub title_text_size: f32,
    pub body_text_size: f32,
    pub caption_text_size: f32,
    pub row_text_size: f32,
}

impl Panel for RemoteEditorModel {
    type Projection = Option<RemoteEditorProjection>;
    type Frame = RemoteEditorFrame;

    fn visible(self) -> bool {
        RemoteEditorModel::visible(self)
    }

    fn project(self) -> Self::Projection {
        RemoteEditorModel::project(self)
    }

    fn frame(p: &Self::Projection, stamp: Stamp) -> Self::Frame {
        let Some(p) = p else {
            return Self::Frame::default();
        };
        let rows = p
            .rows
            .iter()
            .enumerate()
            .map(|(idx, row)| RemoteEditorRowFrame {
                id: row.id.clone(),
                label: row.label.clone(),
                focused: row.focused,
                action: ACTION_ROW_BASE + idx as u32,
            })
            .collect();
        RemoteEditorFrame {
            surface: stamp.surface,
            mount: stamp.mount,
            version: stamp.version,
            open: true,
            title: p.title.to_owned(),
            close_label: p.close_label.to_owned(),
            close_action: ACTION_CLOSE,
            caption: p.caption.to_owned(),
            status: p.status.clone(),
            rows,
            confirm_open: p.confirm.is_some(),
            confirm_question: p.confirm_question.to_owned(),
            confirm_cancel_label: p.confirm_cancel_label.to_owned(),
            confirm_accept_label: p.confirm_accept_label.to_owned(),
            confirm_accept_focused: p.accept,
            confirm_cancel_action: ACTION_CONFIRM_CANCEL,
            confirm_accept_action: ACTION_CONFIRM_ACCEPT,
            scale: p.scale,
            title_text_size: p.title_text_size,
            body_text_size: p.body_text_size,
            caption_text_size: p.caption_text_size,
            row_text_size: p.row_text_size,
        }
    }
}

pub(crate) fn bind(
    surface: usize,
    model: RemoteEditorModel,
    touch: TouchHook,
) -> Memo<RemoteEditorFrame> {
    Sessions::bind(surface, model, Some(touch));
    Sessions::<RemoteEditorModel>::frame(surface as u32)
}

fn dispatch(command: RemoteEditorCommand) -> bool {
    Sessions::<RemoteEditorModel>::send(
        Stamp {
            surface: command.surface,
            mount: command.mount,
            version: command.version,
        },
        |p| {
            let p = p.as_ref()?;
            if p.covered {
                return None;
            }
            let action = match (p.confirm.is_some(), command.action) {
                (true, ACTION_CONFIRM_CANCEL) => RemoteEditorAction::ConfirmCancel,
                (true, ACTION_CONFIRM_ACCEPT) => RemoteEditorAction::ConfirmAccept,
                (false, ACTION_CLOSE) => RemoteEditorAction::Close,
                (false, code) if code >= ACTION_ROW_BASE => {
                    let row = p.rows.get((code - ACTION_ROW_BASE) as usize)?;
                    RemoteEditorAction::Field(row.field)
                }
                _ => return None,
            };
            Some(move |model: RemoteEditorModel| model.dispatch(action))
        },
    )
}

#[module]
pub struct RemoteEditorPilot;
#[module]
impl RemoteEditorPilot {
    pub fn send(command: RemoteEditorCommand, _cx: &mut ModuleCx) {
        let _ = dispatch(command);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kit::scale::Scale;
    use crate::stores::fakes::remote_editor::{FakeRemoteEditorPort, FakeRemoteEditorState};
    use crate::stores::remote_editor::RemoteEditorStore;
    use std::cell::Cell;
    use std::rc::Rc;

    #[test]
    fn remote_editor_pilot_refuses_stale_covered_and_cross_modal_commands() {
        use crate::stores::fakes::playback_controllers_tests::seeded::{
            SeedOptions, run_seeded_async,
        };

        run_seeded_async(SeedOptions::default(), |_env| {
            Box::pin(async move {
                let state = Rc::new(FakeRemoteEditorState::default());
                let port = FakeRemoteEditorPort {
                    state: Rc::clone(&state),
                };
                let store = RemoteEditorStore::new(port);
                let touches = Rc::new(Cell::new(0usize));
                let touch = {
                    let touches = Rc::clone(&touches);
                    TouchHook::new(move || touches.set(touches.get() + 1))
                };
                let covered = signal(false);

                store.open();
                let (first_owner, first_frame) = nsh_core::element::create_root(|| {
                    bind(
                        0,
                        RemoteEditorModel::new(
                            store,
                            Scale::new(),
                            computed(move || covered.get()),
                        ),
                        touch,
                    )
                });
                let first = untracked(|| first_frame.get());
                assert!(first.open);
                assert_eq!(first.surface, 0);
                assert!(!first.confirm_open);
                let save_row = first
                    .rows
                    .iter()
                    .find(|r| r.id == "remote-Save")
                    .expect("Save row");
                let reset_row = first
                    .rows
                    .iter()
                    .find(|r| r.id == "remote-Reset")
                    .expect("Reset row");

                // Confirm actions are refused when no confirm sheet is open.
                assert!(!dispatch(RemoteEditorCommand {
                    surface: first.surface,
                    mount: first.mount,
                    version: first.version,
                    action: first.confirm_accept_action,
                }));
                assert_eq!(touches.get(), 0);

                // Trigger Reset -> opens confirm sheet and bumps version.
                assert!(dispatch(RemoteEditorCommand {
                    surface: first.surface,
                    mount: first.mount,
                    version: first.version,
                    action: reset_row.action,
                }));
                assert_eq!(touches.get(), 1);
                let confirming = untracked(|| first_frame.get());
                assert!(confirming.confirm_open);
                assert_ne!(confirming.version, first.version);

                // Stale pre-confirm command AND live row/close commands are refused while confirming.
                assert!(!dispatch(RemoteEditorCommand {
                    surface: first.surface,
                    mount: first.mount,
                    version: first.version,
                    action: save_row.action,
                }));
                assert!(!dispatch(RemoteEditorCommand {
                    surface: confirming.surface,
                    mount: confirming.mount,
                    version: confirming.version,
                    action: confirming.close_action,
                }));
                assert!(!dispatch(RemoteEditorCommand {
                    surface: confirming.surface,
                    mount: confirming.mount,
                    version: confirming.version,
                    action: save_row.action,
                }));
                assert_eq!(touches.get(), 1);
                assert!(untracked(|| store.is_open()));

                // Foreground cover refuses commands and retires pre-cover stamp.
                covered.set(true);
                let while_covered = untracked(|| first_frame.get());
                assert_ne!(while_covered.version, confirming.version);
                assert!(!dispatch(RemoteEditorCommand {
                    surface: confirming.surface,
                    mount: confirming.mount,
                    version: confirming.version,
                    action: confirming.confirm_cancel_action,
                }));
                assert!(!dispatch(RemoteEditorCommand {
                    surface: while_covered.surface,
                    mount: while_covered.mount,
                    version: while_covered.version,
                    action: while_covered.confirm_cancel_action,
                }));
                assert_eq!(touches.get(), 1);

                // Uncover bumps version; pre-cover stamp stays retired; fresh cancel dismisses confirm.
                covered.set(false);
                let uncovered = untracked(|| first_frame.get());
                assert_ne!(uncovered.version, confirming.version);
                assert!(!dispatch(RemoteEditorCommand {
                    surface: confirming.surface,
                    mount: confirming.mount,
                    version: confirming.version,
                    action: confirming.confirm_cancel_action,
                }));
                assert!(dispatch(RemoteEditorCommand {
                    surface: uncovered.surface,
                    mount: uncovered.mount,
                    version: uncovered.version,
                    action: uncovered.confirm_cancel_action,
                }));
                assert_eq!(touches.get(), 2);
                let after_cancel = untracked(|| first_frame.get());
                assert!(!after_cancel.confirm_open);

                // Save a binding via TSX row action.
                let fresh_save = after_cancel
                    .rows
                    .iter()
                    .find(|r| r.id == "remote-Save")
                    .unwrap()
                    .action;
                assert!(dispatch(RemoteEditorCommand {
                    surface: after_cancel.surface,
                    mount: after_cancel.mount,
                    version: after_cancel.version,
                    action: fresh_save,
                }));
                assert_eq!(state.saved.borrow().len(), 1);

                // Peer surface 2 binds independently without overwriting or stranding primary surface 0.
                let peer_state = Rc::new(FakeRemoteEditorState::default());
                let peer_store = RemoteEditorStore::new(FakeRemoteEditorPort {
                    state: Rc::clone(&peer_state),
                });
                peer_store.open();
                let (peer_owner, peer_frame) = nsh_core::element::create_root(|| {
                    bind(
                        2,
                        RemoteEditorModel::new(peer_store, Scale::new(), computed(|| false)),
                        touch,
                    )
                });
                let peer = untracked(|| peer_frame.get());
                assert!(peer.open);
                assert_eq!(peer.surface, 2);
                assert_ne!(peer.mount, first.mount);

                // Cross-surface commands must be rejected.
                assert!(!dispatch(RemoteEditorCommand {
                    surface: 0,
                    mount: peer.mount,
                    version: peer.version,
                    action: peer.close_action,
                }));
                assert!(!dispatch(RemoteEditorCommand {
                    surface: 2,
                    mount: after_cancel.mount,
                    version: after_cancel.version,
                    action: after_cancel.close_action,
                }));
                assert!(untracked(|| store.is_open()));
                assert!(untracked(|| peer_store.is_open()));

                // Peer close affects only peer surface 2; primary surface 0 stays live.
                assert!(dispatch(RemoteEditorCommand {
                    surface: peer.surface,
                    mount: peer.mount,
                    version: peer.version,
                    action: peer.close_action,
                }));
                assert!(!untracked(|| peer_store.is_open()));
                assert!(untracked(|| store.is_open()));
                peer_owner.dispose();

                let still_live = untracked(|| first_frame.get());
                assert!(still_live.open);
                assert_eq!(still_live.mount, first.mount);

                // Close via TSX, reopen with fresh mount, verify old mount and delayed cleanup are safe.
                assert!(dispatch(RemoteEditorCommand {
                    surface: still_live.surface,
                    mount: still_live.mount,
                    version: still_live.version,
                    action: still_live.close_action,
                }));
                assert!(!untracked(|| store.is_open()));

                store.open();
                let (second_owner, second_frame) = nsh_core::element::create_root(|| {
                    bind(
                        0,
                        RemoteEditorModel::new(
                            store,
                            Scale::new(),
                            computed(move || covered.get()),
                        ),
                        touch,
                    )
                });
                // Delayed disposal of retired first_owner must not tear down second_owner.
                first_owner.dispose();
                let reopened = untracked(|| second_frame.get());
                assert_ne!(reopened.mount, first.mount);
                assert!(!dispatch(RemoteEditorCommand {
                    surface: still_live.surface,
                    mount: still_live.mount,
                    version: still_live.version,
                    action: still_live.close_action,
                }));
                assert!(untracked(|| store.is_open()));
                assert!(dispatch(RemoteEditorCommand {
                    surface: reopened.surface,
                    mount: reopened.mount,
                    version: reopened.version,
                    action: reopened.close_action,
                }));
                assert!(!untracked(|| store.is_open()));
                second_owner.dispose();
            })
        });
    }
}
