//! Feature-local model and display-only projection for non-sensitive Device Sync
//! status, transfer progress, cancel, and outcome views (`mixed-screens`).
//!
//! Strict secret boundary:
//! - QR codes (`SyncStage::Code`, `SyncStage::Finder`), camera/viewfinder
//!   (`SyncStage::Scan`, `SyncStage::Finder`), pairing numbers/pads
//!   (`SyncStage::Number`, `SyncStage::Asked`, `SyncStage::Importing` while a
//!   verification number is shown), and nearby network device lists stay native
//!   in Rust.
//! - Neither QR SVG, pairing codes, secrets, nor peer network/device identities
//!   ever cross into JS.

use nsh_core::prelude::*;

use super::{failure_text, title};
use crate::kit::facts::Kit;
use crate::kit::i18n::tr;
use crate::stores::device_sync::{DeviceSyncStore, SyncFocus, SyncRole, SyncStage};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Close,
    Cancel,
    Again,
}

#[derive(Clone, Copy)]
pub(crate) struct Model {
    store: DeviceSyncStore,
    kit: Option<Kit>,
    covered: Option<Memo<bool>>,
}

/// True only for states that carry no QR code, pairing code, camera surface,
/// nearby network device list, or peer verification number.
pub(crate) fn supports_tsx(store: DeviceSyncStore) -> bool {
    if !store.is_open() {
        return false;
    }
    let has_nearby = store.nearby().is_some_and(|devices| !devices.is_empty());
    match store.stage() {
        SyncStage::Starting | SyncStage::Failed(_) => !has_nearby,
        SyncStage::Sending | SyncStage::Shared | SyncStage::Imported { .. } => {
            store.peer().name.is_empty()
        }
        SyncStage::Importing => {
            let peer = store.peer();
            peer.number.is_none() && peer.name.is_empty()
        }
        SyncStage::Setup
        | SyncStage::Code
        | SyncStage::Scan
        | SyncStage::Number
        | SyncStage::Asked(_)
        | SyncStage::Finder => false,
    }
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct DeviceSyncRow {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub value: String,
    pub note: String,
    pub focused: bool,
    pub disabled: bool,
    pub action: u32,
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct DeviceSyncAction {
    pub id: String,
    pub title: String,
    pub primary: bool,
    pub focused: bool,
    pub disabled: bool,
    pub action: u32,
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct DeviceSyncFrame {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub open: bool,
    pub covered: bool,
    pub kicker: String,
    pub title: String,
    pub subtitle: String,
    pub warning: String,
    pub warning_test_id: String,
    pub rows: Vec<DeviceSyncRow>,
    pub actions: Vec<DeviceSyncAction>,
    pub panel_bg: String,
    pub alt_bg: String,
    pub accent_light: String,
    pub text_factor: f64,
}

#[derive(Clone, Default, PartialEq)]
pub(crate) struct DeviceSyncProjection {
    pub(crate) frame: DeviceSyncFrame,
    actions: Vec<Action>,
    interactive: bool,
    stage: Option<SyncStage>,
}

impl DeviceSyncProjection {
    pub(crate) fn resolve(&self, index: u32) -> Option<impl FnOnce(Model) + use<>> {
        if !self.interactive {
            return None;
        }
        let action = *self.actions.get(index.checked_sub(1)? as usize)?;
        Some(move |model: Model| {
            model.apply(action);
        })
    }
}

fn hex(rgb: u32) -> String {
    format!("#{:06X}", rgb & 0xFFFFFF)
}

impl Model {
    pub(crate) fn mount(store: DeviceSyncStore) -> Self {
        Self {
            store,
            kit: None,
            covered: None,
        }
    }

    pub(crate) fn with_kit(mut self, kit: Kit) -> Self {
        self.kit = Some(kit);
        self
    }

    pub(crate) fn with_cover(mut self, covered: impl Fn() -> bool + 'static) -> Self {
        self.covered = Some(computed(covered));
        self
    }

    pub(crate) fn visible(self) -> bool {
        supports_tsx(self.store)
    }

    pub(crate) fn apply(self, action: Action) {
        if !self.visible() || self.covered.is_some_and(|c| c.get_untracked()) {
            return;
        }
        let target = match action {
            Action::Close => SyncFocus::Close,
            Action::Cancel => SyncFocus::Cancel,
            Action::Again => SyncFocus::Again,
        };
        self.store.press(&target);
    }

    pub(crate) fn project(self) -> DeviceSyncProjection {
        if !self.visible() {
            return DeviceSyncProjection::default();
        }
        let store = self.store;
        let stage = store.stage();
        let role = store.role();
        let focus = store.focus();
        let covered = self.covered.is_some_and(|c| c.get());

        let (panel_bg, alt_bg, accent_light, text_factor) = match self.kit {
            Some(kit) => kit.with_theme(|t| {
                (
                    hex(t.background.panel),
                    hex(t.background.alt),
                    hex(t.accent.light),
                    1.0,
                )
            }),
            None => (
                "#111820".to_owned(),
                "#1B2631".to_owned(),
                "#E8EDF0".to_owned(),
                1.0,
            ),
        };

        let mut actions = Vec::new();
        let mut register = |action: Action| {
            actions.push(action);
            u32::try_from(actions.len()).expect("device sync action count fits in u32")
        };

        let mut rows = Vec::new();
        let mut buttons = Vec::new();
        let mut warning = String::new();
        let mut warning_test_id = String::new();

        let instructions = match role {
            SyncRole::Share => {
                tr("On the other device, open Patina and choose Import from another device.")
            }
            SyncRole::Import => tr(
                "On the device that has your playlists, go to Settings → Playlists → Share with another device.",
            ),
        };

        let subtitle = match stage {
            SyncStage::Starting | SyncStage::Failed(_) => instructions.to_owned(),
            _ => String::new(),
        };

        match stage {
            SyncStage::Starting => {
                rows.push(DeviceSyncRow {
                    id: "sync-stage".to_owned(),
                    title: tr("Preparing the code…").to_owned(),
                    ..DeviceSyncRow::default()
                });
                buttons.push(DeviceSyncAction {
                    id: "sync-close".to_owned(),
                    title: tr("Close").to_owned(),
                    primary: false,
                    focused: focus == SyncFocus::Close,
                    disabled: covered,
                    action: register(Action::Close),
                });
            }
            SyncStage::Sending => {
                rows.push(DeviceSyncRow {
                    id: "sync-stage".to_owned(),
                    title: tr("Sending your library…").to_owned(),
                    ..DeviceSyncRow::default()
                });
                buttons.push(DeviceSyncAction {
                    id: "sync-close".to_owned(),
                    title: tr("Close").to_owned(),
                    primary: false,
                    focused: focus == SyncFocus::Close,
                    disabled: covered,
                    action: register(Action::Close),
                });
            }
            SyncStage::Importing => {
                rows.push(DeviceSyncRow {
                    id: "sync-stage".to_owned(),
                    title: tr("Importing your library…").to_owned(),
                    ..DeviceSyncRow::default()
                });
                buttons.push(DeviceSyncAction {
                    id: "sync-cancel".to_owned(),
                    title: tr("Cancel").to_owned(),
                    primary: false,
                    focused: focus == SyncFocus::Cancel,
                    disabled: covered,
                    action: register(Action::Cancel),
                });
            }
            SyncStage::Shared => {
                let counts = store.peer().counts;
                rows.push(DeviceSyncRow {
                    id: "sync-done".to_owned(),
                    title: tr("Library shared").to_owned(),
                    subtitle: if counts.is_empty() {
                        tr("Everything was already here.").to_owned()
                    } else {
                        String::new()
                    },
                    ..DeviceSyncRow::default()
                });
                if !counts.is_empty() {
                    rows.push(DeviceSyncRow {
                        id: "sync-count-playlists".to_owned(),
                        title: tr("Playlists").to_owned(),
                        value: counts.playlists.to_string(),
                        ..DeviceSyncRow::default()
                    });
                    rows.push(DeviceSyncRow {
                        id: "sync-count-favorites".to_owned(),
                        title: tr("Favorites").to_owned(),
                        value: counts.favorites.to_string(),
                        ..DeviceSyncRow::default()
                    });
                    rows.push(DeviceSyncRow {
                        id: "sync-count-history".to_owned(),
                        title: tr("Watch history").to_owned(),
                        value: counts.history.to_string(),
                        ..DeviceSyncRow::default()
                    });
                }
                buttons.push(DeviceSyncAction {
                    id: "sync-again".to_owned(),
                    title: tr("Share with one more device").to_owned(),
                    primary: false,
                    focused: focus == SyncFocus::Again,
                    disabled: covered,
                    action: register(Action::Again),
                });
                buttons.push(DeviceSyncAction {
                    id: "sync-done-close".to_owned(),
                    title: tr("Done").to_owned(),
                    primary: true,
                    focused: focus == SyncFocus::Close,
                    disabled: covered,
                    action: register(Action::Close),
                });
            }
            SyncStage::Imported { loading } => {
                let counts = store.peer().counts;
                rows.push(DeviceSyncRow {
                    id: "sync-done".to_owned(),
                    title: tr("Library imported").to_owned(),
                    subtitle: if counts.is_empty() {
                        tr("Everything was already here.").to_owned()
                    } else {
                        String::new()
                    },
                    ..DeviceSyncRow::default()
                });
                if !counts.is_empty() {
                    rows.push(DeviceSyncRow {
                        id: "sync-count-playlists".to_owned(),
                        title: tr("Playlists").to_owned(),
                        value: counts.playlists.to_string(),
                        ..DeviceSyncRow::default()
                    });
                    rows.push(DeviceSyncRow {
                        id: "sync-count-favorites".to_owned(),
                        title: tr("Favorites").to_owned(),
                        value: counts.favorites.to_string(),
                        ..DeviceSyncRow::default()
                    });
                    rows.push(DeviceSyncRow {
                        id: "sync-count-history".to_owned(),
                        title: tr("Watch history").to_owned(),
                        value: counts.history.to_string(),
                        ..DeviceSyncRow::default()
                    });
                }
                if loading {
                    rows.push(DeviceSyncRow {
                        id: "sync-loading".to_owned(),
                        title: tr("Loading…").to_owned(),
                        ..DeviceSyncRow::default()
                    });
                }
                buttons.push(DeviceSyncAction {
                    id: "sync-done-close".to_owned(),
                    title: tr("Done").to_owned(),
                    primary: true,
                    focused: focus == SyncFocus::Close,
                    disabled: covered,
                    action: register(Action::Close),
                });
            }
            SyncStage::Failed(reason) => {
                warning = failure_text(reason).to_owned();
                warning_test_id = "sync-failure".to_owned();
                buttons.push(DeviceSyncAction {
                    id: "sync-again".to_owned(),
                    title: match reason {
                        crate::stores::device_sync::SyncFailure::Expired => tr("Show a new code"),
                        _ => tr("Try again"),
                    }
                    .to_owned(),
                    primary: true,
                    focused: focus == SyncFocus::Again,
                    disabled: covered,
                    action: register(Action::Again),
                });
                buttons.push(DeviceSyncAction {
                    id: "sync-close".to_owned(),
                    title: tr("Close").to_owned(),
                    primary: false,
                    focused: focus == SyncFocus::Close,
                    disabled: covered,
                    action: register(Action::Close),
                });
            }
            _ => return DeviceSyncProjection::default(),
        }

        let frame = DeviceSyncFrame {
            open: true,
            covered,
            kicker: tr("Device sync").to_owned(),
            title: title(role).to_owned(),
            subtitle,
            warning,
            warning_test_id,
            rows,
            actions: buttons,
            panel_bg,
            alt_bg,
            accent_light,
            text_factor,
            ..DeviceSyncFrame::default()
        };

        DeviceSyncProjection {
            frame,
            actions,
            interactive: !covered,
            stage: Some(stage),
        }
    }

    pub(crate) fn paint_focus(self, frame: &mut DeviceSyncFrame) {
        if !self.kit.is_none_or(|kit| kit.keys_shown()) {
            for action in &mut frame.actions {
                action.focused = false;
            }
        }
    }
}
