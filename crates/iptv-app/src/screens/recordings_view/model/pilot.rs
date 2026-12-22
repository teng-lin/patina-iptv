//! Versioned display data for Recordings chrome and destructive confirmation.
//!
//! Action indices are scoped to one projection; `JobId` and `DeleteChoice`
//! stay private on the Rust side.

use iptv_core::recording::Status;
use nsh_core::prelude::*;

use super::super::{action_label, action_selected, retired_lines, status, translated_reason};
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
    pub selected: bool,
    pub action: u32,
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct RecordingsDeleteConfirm {
    pub title: String,
    pub recording_title: String,
    pub playing_warning: String,
    pub cancel_label: String,
    pub confirm_label: String,
    pub cancel_action: u32,
    pub confirm_action: u32,
    pub confirm_selected: bool,
}

#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct RecordingsNowPlaying {
    pub title: String,
    pub return_label: String,
    pub action: u32,
}

#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct RecordingsRetiredNotice {
    pub title: String,
    pub description: String,
    pub lines: String,
}

/// Visual facts for the two native-equivalent library sections. Only the
/// paint pass reads them, independently of semantic command identity.
#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct RecordingsSectionStyle {
    pub action_height: f32,
    pub horizontal_inset: f32,
    pub playing_gap: f32,
    pub playing_icon_size: f32,
    pub retired_vertical_inset: f32,
    pub retired_gap: f32,
    pub font_family: String,
    pub body_size: f32,
    pub label_size: f32,
    pub caption_size: f32,
    pub panel_color: String,
    pub window_color: String,
    pub text_color: String,
    pub secondary_color: String,
    pub play_icon_markup: String,
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct RecordingsFrame {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub open: bool,
    pub close: u32,
    pub close_label: String,
    pub total: u32,
    pub active: u32,
    pub status_summary: String,
    pub error: String,
    pub focused_title: String,
    pub focused_status: String,
    pub focused_busy: bool,
    pub actions: Vec<RecordingsActionItem>,
    pub confirm: Option<RecordingsDeleteConfirm>,
    pub now_playing: Option<RecordingsNowPlaying>,
    pub retired_notice: Option<RecordingsRetiredNotice>,
    pub section_style: RecordingsSectionStyle,
}

impl Model {
    pub(crate) fn paint_frame(self, frame: &mut RecordingsFrame) {
        let (selected_action, confirm_selected) =
            self.store.read_screen(|s| (s.action, s.delete_selected));
        if let Some(confirm) = &mut frame.confirm {
            confirm.confirm_selected = confirm_selected;
        }
        // The notice has no commands, so its publication only repaints the frame.
        if frame.confirm.is_none() && self.store.read_screen(|s| !s.retired.is_empty()) {
            frame.retired_notice = Some(RecordingsRetiredNotice {
                title: tr("Scheduled recording was removed").to_owned(),
                description: tr("These schedules were canceled. Recordings already made are kept.")
                    .to_owned(),
                lines: retired_lines(self.store),
            });
        }
        if frame.now_playing.is_some() || frame.retired_notice.is_some() {
            frame.section_style = self.section_style.get();
        }
        for (index, action) in frame.actions.iter_mut().enumerate() {
            action.selected = action_selected(selected_action, index);
        }
    }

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

        let delete_choice = store.read_screen(|s| s.delete_choice());
        if let Some(choice) = delete_choice {
            let (recording_title, focused_id) = store.read_screen(|s| {
                let title = s
                    .focused()
                    .map(|j| j.request.title.clone())
                    .unwrap_or_default();
                (title, s.focus)
            });
            let playing_warning = if store
                .playing_recorded()
                .is_some_and(|(id, _)| focused_id == Some(id))
            {
                tr("Deleting this recording will stop its playback.").to_owned()
            } else {
                String::new()
            };
            let cancel_action = register(Action::CancelDelete(choice));
            let confirm_action = register(Action::ConfirmDelete(choice));
            let frame = RecordingsFrame {
                open: true,
                confirm: Some(RecordingsDeleteConfirm {
                    title: tr("Delete this recording permanently?").to_owned(),
                    recording_title,
                    playing_warning,
                    cancel_label: tr("Cancel").to_owned(),
                    confirm_label: tr("Delete recording").to_owned(),
                    cancel_action,
                    confirm_action,
                    confirm_selected: false,
                }),
                ..RecordingsFrame::default()
            };
            return Projection { frame, actions };
        }

        let close = register(Action::Close);
        let (total, active, error, focused, actions_open) = store.read_screen(|s| {
            let total = s.visible().count() as u32;
            let active = s
                .visible()
                .filter(|job| job.status == Status::Recording)
                .count() as u32;
            let error = s
                .error
                .as_ref()
                .map(|message| translated_reason(message).to_owned())
                .unwrap_or_default();
            let focused = s.focused().map(|job| (job.clone(), s.row_busy(job.id)));
            (total, active, error, focused, s.actions)
        });

        let status_summary = if active > 0 {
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
            close_label: tr("Close").to_owned(),
            total,
            active,
            status_summary,
            error,
            ..RecordingsFrame::default()
        };

        if let Some((job, busy)) = focused {
            frame.focused_title = job.request.title.clone();
            frame.focused_status = status(store, &job).to_owned();
            frame.focused_busy = busy;
            if actions_open {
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
                        title: action_label(recording_action).to_owned(),
                        disabled: busy,
                        destructive,
                        selected: false,
                        action: action_id,
                    });
                }
            }
        }

        if let Some((id, title)) = store.playing_recorded() {
            frame.now_playing = Some(RecordingsNowPlaying {
                title,
                return_label: tr("Return to playback").to_owned(),
                action: register(Action::ReturnToPlayer(id)),
            });
        }

        Projection { frame, actions }
    }
}
