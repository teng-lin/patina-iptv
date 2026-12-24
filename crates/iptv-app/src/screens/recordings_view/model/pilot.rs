//! Versioned display data for Recordings chrome and destructive confirmation.
//!
//! Action indices are scoped to one projection; `JobId` and `DeleteChoice`
//! stay private on the Rust side.

use std::ops::Range;

use iptv_core::recording::{Job, Status};
use nsh_core::prelude::*;

use super::super::{
    action_label, action_selected, format_date_only, format_time_only, requirements, retired_lines,
    status, translated_reason,
};
use super::{Action, Model};
use crate::kit::i18n::tr;
use crate::stores::recordings::RecordingsStore;

pub(crate) const MAX_VISIBLE_ITEMS: usize = 24;

fn status_kind(status: Status) -> &'static str {
    match status {
        Status::Scheduled => "scheduled",
        Status::Recording => "recording",
        Status::Completed => "completed",
        Status::Partial => "partial",
        Status::Failed => "failed",
        Status::Canceled => "canceled",
        Status::Missed => "missed",
    }
}

fn visible_window(len: usize, focused_index: Option<usize>, limit: usize) -> Range<usize> {
    if len <= limit || limit == 0 {
        return 0..len.min(limit);
    }
    let focus = focused_index.unwrap_or(0).min(len - 1);
    let start = focus.saturating_sub(limit / 2).min(len - limit);
    start..(start + limit)
}

fn duration_secs(job: &Job) -> u32 {
    let secs = job.request.end.saturating_sub(job.request.start);
    if secs <= 0 {
        0
    } else {
        u32::try_from(secs).unwrap_or(u32::MAX)
    }
}

fn captured_mib(bytes: u64) -> Option<f32> {
    (bytes > 0).then(|| (bytes as f64 / (1024.0 * 1024.0)) as f32)
}

fn project_item(
    store: RecordingsStore,
    job: &Job,
    focused: bool,
    busy: bool,
    playing: bool,
    action: u32,
    options_action: u32,
) -> RecordingsItem {
    RecordingsItem {
        title: job.request.title.clone(),
        channel_name: job.request.channel_name.clone(),
        status_kind: status_kind(job.status).to_owned(),
        status_label: status(store, job).to_owned(),
        date_label: format_date_only(store, job.request.start),
        time_span: format!(
            "{} – {}",
            format_time_only(store, job.request.start),
            format_time_only(store, job.request.end)
        ),
        duration_secs: duration_secs(job),
        captured_mib: captured_mib(job.bytes),
        reason: translated_reason(&job.message).to_owned(),
        focused,
        busy,
        playing,
        action,
        options_action,
    }
}

#[derive(Clone, Default, PartialEq)]
pub(crate) struct Projection {
    pub(crate) frame: RecordingsFrame,
    actions: Vec<Action>,
    /// Whether the bundle draws the rows. Rust only: a change takes a new
    /// version, so row commands from the bundle's list end when the native list
    /// takes over. The items stay in the frame either way, as API 3 shows them.
    bundle_draws_rows: bool,
}

impl Projection {
    pub(crate) fn resolve(&self, index: u32) -> Option<impl FnOnce(Model) + use<>> {
        let action = self.actions.get(index.checked_sub(1)? as usize)?.clone();
        if action.needs_bundle_rows() && !self.bundle_draws_rows {
            return None;
        }
        Some(move |model: Model| model.apply(action))
    }
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct RecordingsItem {
    pub title: String,
    pub channel_name: String,
    pub status_kind: String,
    pub status_label: String,
    pub date_label: String,
    pub time_span: String,
    pub duration_secs: u32,
    pub captured_mib: Option<f32>,
    pub reason: String,
    pub focused: bool,
    pub busy: bool,
    pub playing: bool,
    pub action: u32,
    pub options_action: u32,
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
    pub full_screen: bool,
    pub title: String,
    pub close: u32,
    pub close_label: String,
    /// The remote rests on Back: there is no recording to focus.
    pub close_focused: bool,
    pub total: u32,
    pub active: u32,
    pub status_summary: String,
    pub empty_message: String,
    pub requirements_text: String,
    pub error: String,
    pub focused_title: String,
    pub focused_status: String,
    pub focused_busy: bool,
    pub items_offset: u32,
    pub items: Vec<RecordingsItem>,
    pub prev_page: u32,
    pub next_page: u32,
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
        frame.close_focused = self.close_focused();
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

        let full_screen = self.is_full_screen();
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
                full_screen,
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
            // The prompt looks the same over either list, so it stays valid.
            return Projection {
                frame,
                actions,
                bundle_draws_rows: false,
            };
        }

        let close = register(Action::Close);
        let (total, active, error, focused, actions_open, items_offset, visible_slice) = store
            .read_screen(|s| {
                let mut total = 0usize;
                let mut active = 0usize;
                let mut focused_index = None;
                for (index, job) in s.visible().enumerate() {
                    total += 1;
                    if job.status == Status::Recording {
                        active += 1;
                    }
                    if s.focus == Some(job.id) {
                        focused_index = Some(index);
                    }
                }
                let window = visible_window(total, focused_index, MAX_VISIBLE_ITEMS);
                let slice: Vec<(Job, bool, bool)> = s
                    .visible()
                    .skip(window.start)
                    .take(window.len())
                    .map(|job| (job.clone(), s.focus == Some(job.id), s.row_busy(job.id)))
                    .collect();
                let error = s
                    .error
                    .as_ref()
                    .map(|message| translated_reason(message).to_owned())
                    .unwrap_or_default();
                let focused = s.focused().map(|job| (job.clone(), s.row_busy(job.id)));
                (
                    total as u32,
                    active as u32,
                    error,
                    focused,
                    s.actions,
                    window.start as u32,
                    slice,
                )
            });

        let playing_recorded = store.playing_recorded();
        let playing_id = playing_recorded.as_ref().map(|(id, _)| *id);

        let status_summary = if active > 0 {
            format!(
                "{active} {} · {total} {}",
                tr("Recording"),
                tr("Recordings")
            )
        } else {
            format!("{total} {}", tr("Recordings"))
        };

        let items: Vec<RecordingsItem> = visible_slice
            .iter()
            .map(|(job, is_focused, busy)| {
                let (action, options_action) = if *busy {
                    (0, 0)
                } else {
                    (
                        register(Action::Activate(job.id)),
                        register(Action::Select(job.id)),
                    )
                };
                project_item(
                    store,
                    job,
                    *is_focused,
                    *busy,
                    playing_id == Some(job.id),
                    action,
                    options_action,
                )
            })
            .collect();

        let prev_page = if !actions_open && items_offset > 0 {
            register(Action::PageFocus(-(MAX_VISIBLE_ITEMS as isize)))
        } else {
            0
        };
        let next_page = if !actions_open && (items_offset as usize + items.len()) < total as usize {
            register(Action::PageFocus(MAX_VISIBLE_ITEMS as isize))
        } else {
            0
        };

        let empty_message = if total == 0 {
            tr("No recordings here. Choose a program on now in the guide, then Record.").to_owned()
        } else {
            String::new()
        };

        let mut frame = RecordingsFrame {
            open: true,
            full_screen,
            title: tr("Recordings").to_owned(),
            close,
            close_label: tr("Close").to_owned(),
            total,
            active,
            status_summary,
            empty_message,
            requirements_text: requirements(store).to_owned(),
            error,
            items_offset,
            items,
            prev_page,
            next_page,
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

        if let Some((id, title)) = playing_recorded {
            frame.now_playing = Some(RecordingsNowPlaying {
                title,
                return_label: tr("Return to playback").to_owned(),
                action: register(Action::ReturnToPlayer(id)),
            });
        }

        Projection {
            frame,
            actions,
            bundle_draws_rows: full_screen || self.is_custom_list(),
        }
    }
}

#[cfg(test)]
mod tests {
    use iptv_core::recording::Status;

    use super::{MAX_VISIBLE_ITEMS, captured_mib, duration_secs, status_kind, visible_window};
    use crate::screens::recordings_view::model::sample_job;

    #[test]
    fn visible_window_centers_around_focus_and_clamps_to_bounds() {
        assert_eq!(visible_window(0, None, MAX_VISIBLE_ITEMS), 0..0);
        assert_eq!(visible_window(5, Some(2), MAX_VISIBLE_ITEMS), 0..5);
        assert_eq!(visible_window(40, None, MAX_VISIBLE_ITEMS), 0..24);
        assert_eq!(visible_window(40, Some(0), MAX_VISIBLE_ITEMS), 0..24);
        assert_eq!(visible_window(40, Some(20), MAX_VISIBLE_ITEMS), 8..32);
        assert_eq!(visible_window(40, Some(39), MAX_VISIBLE_ITEMS), 16..40);
        assert_eq!(visible_window(40, Some(99), MAX_VISIBLE_ITEMS), 16..40);
    }

    #[test]
    fn status_kind_and_capture_facts_map_real_fields_without_fake_values() {
        assert_eq!(status_kind(Status::Scheduled), "scheduled");
        assert_eq!(status_kind(Status::Recording), "recording");
        assert_eq!(status_kind(Status::Completed), "completed");
        assert_eq!(status_kind(Status::Partial), "partial");
        assert_eq!(status_kind(Status::Failed), "failed");
        assert_eq!(status_kind(Status::Canceled), "canceled");
        assert_eq!(status_kind(Status::Missed), "missed");

        let mut job = sample_job(1, "Match", Status::Completed);
        assert_eq!(duration_secs(&job), 3600);
        assert_eq!(captured_mib(job.bytes), Some(1.0));
        assert_eq!(captured_mib(0), None);

        job.request.end = job.request.start;
        assert_eq!(duration_secs(&job), 0);
        job.request.end = job.request.start - 10;
        assert_eq!(duration_secs(&job), 0);
    }
}
