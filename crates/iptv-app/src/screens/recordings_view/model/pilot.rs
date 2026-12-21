//! Versioned display data for the Recordings mixed-pilot control bar.
//!
//! Action indices are scoped to a single projection; `JobId` and `DeleteChoice`
//! stay private on the Rust side.

use iptv_core::recording::Status;
use iptv_presentation::recording::status_label;
use nsh_core::prelude::*;

use super::{Action, Model};
use crate::kit::i18n::tr;

#[derive(Clone, Default, PartialEq)]
pub(crate) struct Projection {
    pub(crate) frame: RecordingsFrame,
    actions: Vec<Action>,
}

impl Projection {
    pub(crate) fn resolve(&self, index: u32) -> Option<impl FnOnce(Model) + use<>> {
        let action = self.actions.get(index.checked_sub(1)? as usize)?.clone();
        Some(move |model: Model| model.apply(action))
    }
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct RecordingsActionItem {
    pub id: String,
    pub title: String,
    pub disabled: bool,
    pub destructive: bool,
    pub action: u32,
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct RecordingsFrame {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub open: bool,
    pub close: u32,
    pub total: u32,
    pub active: u32,
    pub status_summary: String,
    pub error: String,
    pub focused_title: String,
    pub focused_status: String,
    pub focused_busy: bool,
    pub actions: Vec<RecordingsActionItem>,
    pub confirming_delete: bool,
    pub confirm_title: String,
    pub confirm_message: String,
    pub confirm_delete: u32,
    pub confirm_cancel: u32,
}

impl Model {
    pub(crate) fn project(self) -> Projection {
        let store = self.store;
        if !self.visible() {
            return Projection::default();
        }
        let mut actions = Vec::new();
        let mut register = |action: Action| {
            actions.push(action);
            u32::try_from(actions.len()).expect("recordings action count fits in u32")
        };

        let close = register(Action::Close);
        let (total, active, error, focused, delete_choice, actions_open) = store.read_screen(|s| {
            let total = s.visible().count() as u32;
            let active = s
                .visible()
                .filter(|job| job.status == Status::Recording)
                .count() as u32;
            let error = s
                .error
                .as_ref()
                .map(|message| tr(message).to_owned())
                .unwrap_or_default();
            let focused = s.focused().map(|job| (job.clone(), s.row_busy(job.id)));
            let delete_choice = s.delete_choice();
            (total, active, error, focused, delete_choice, s.actions)
        });

        let status_summary = if total == 0 {
            tr("No recordings").to_owned()
        } else if active > 0 {
            format!(
                "{active} {} · {total} {}",
                tr("Recording"),
                tr("Recordings")
            )
        } else {
            format!("{total} {}", tr("Recordings"))
        };

        let mut frame = RecordingsFrame {
            open: true,
            close,
            total,
            active,
            status_summary,
            error,
            ..RecordingsFrame::default()
        };

        if let Some(choice) = delete_choice {
            frame.confirming_delete = true;
            frame.confirm_title = tr("Delete this recording permanently?").to_owned();
            frame.confirm_message = focused
                .as_ref()
                .map(|(job, _)| job.request.title.clone())
                .unwrap_or_default();
            frame.confirm_delete = register(Action::ConfirmDelete(choice));
            frame.confirm_cancel = register(Action::CancelDelete(choice));
        }

        if let Some((job, busy)) = focused {
            frame.focused_title = job.request.title.clone();
            frame.focused_status = tr(status_label(job.status)).to_owned();
            frame.focused_busy = busy;
            if actions_open && !frame.confirming_delete {
                for recording_action in store.actions_for(&job) {
                    let action_id = register(Action::Row(job.id, recording_action));
                    let destructive = matches!(
                        recording_action,
                        iptv_presentation::recording::RecordingAction::Delete
                            | iptv_presentation::recording::RecordingAction::Cancel
                            | iptv_presentation::recording::RecordingAction::Stop
                    );
                    frame.actions.push(RecordingsActionItem {
                        id: format!("rec-action-{action_id}"),
                        title: tr(recording_action.label()).to_owned(),
                        disabled: busy,
                        destructive,
                        action: action_id,
                    });
                }
            }
        }

        Projection { frame, actions }
    }
}
