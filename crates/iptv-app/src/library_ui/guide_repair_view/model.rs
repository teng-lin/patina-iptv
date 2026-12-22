//! Feature-local model and versioned projection for the Guide Repair
//! `mixed-screens` panel chrome and nonvirtualized mapping actions.
//!
//! Keeps keyboard navigation, persistence, matching decisions, channel IDs, and
//! plan digests private on the Rust side. Action indices are scoped to a single
//! projection; any guide-source refresh, preview digest change, or covering
//! modal invalidates stale candidate actions.

use iptv_library::guide_repair as repair_model;
use iptv_presentation::library::guide_repair_screen::Row;
use nsh_core::prelude::*;

use super::{detail, error, time_label, title};
use crate::kit::facts::Kit;
use crate::kit::i18n::tr;
use crate::stores::guide_repair::GuideRepairStore;

#[derive(Clone, Copy)]
pub(crate) struct Model {
    store: GuideRepairStore,
    kit: Kit,
    covered: Memo<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Action {
    Close,
    Row(Row),
}

#[derive(Clone, Default, PartialEq, Eq)]
struct StateKey {
    preview_id: Option<String>,
    preview_digest: Option<[u8; 32]>,
    request: Option<repair_model::Request>,
    generation: u64,
    mapping_offset: usize,
    indirect_offset: usize,
    next_mapping: Option<usize>,
    next_indirect: Option<usize>,
    commit_id: Option<String>,
}

#[derive(Clone, Default, PartialEq)]
pub(crate) struct Projection {
    pub(crate) frame: GuideRepairFrame,
    actions: Vec<Action>,
    interactive: bool,
    /// Private state key so request edits (including target/replacement/addition
    /// changes), page cursor changes, guide-source refreshes, or preview digest
    /// changes always bump the session revision even if visible labels stay identical.
    state_key: StateKey,
}

impl Projection {
    pub(crate) fn resolve(&self, index: u32) -> Option<impl FnOnce(Model) + use<>> {
        if !self.interactive {
            return None;
        }
        let action = self.actions.get(index.checked_sub(1)? as usize)?.clone();
        Some(move |model: Model| model.apply(action))
    }
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct GuideRepairRow {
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
pub struct GuideRepairAction {
    pub id: String,
    pub title: String,
    pub primary: bool,
    pub focused: bool,
    pub disabled: bool,
    pub action: u32,
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct GuideRepairFrame {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub open: bool,
    pub covered: bool,
    pub kicker: String,
    pub title: String,
    pub subtitle: String,
    pub warning: String,
    pub rows: Vec<GuideRepairRow>,
    pub actions: Vec<GuideRepairAction>,
}

pub(super) fn is_virtualized_row(row: &Row) -> bool {
    matches!(row, Row::Mapping(_) | Row::Remove(_) | Row::History(_))
}

fn action_id(row: &Row) -> &'static str {
    match row {
        Row::Preview => "guide-repair-action-preview",
        Row::Apply => "guide-repair-action-apply",
        Row::MoreMappings => "guide-repair-action-more-mappings",
        Row::MoreIndirect => "guide-repair-action-more-indirect",
        Row::Verify => "guide-repair-action-verify",
        Row::Status => "guide-repair-action-status",
        Row::Undo => "guide-repair-action-undo",
        Row::Cancel => "guide-repair-action-cancel",
        Row::SelectMore => "guide-repair-action-select-more",
        Row::Clear => "guide-repair-action-clear",
        Row::Back => "guide-repair-action-back",
        Row::Mapping(_) | Row::Remove(_) | Row::History(_) => "guide-repair-row",
    }
}

fn is_primary_action(row: &Row) -> bool {
    matches!(row, Row::Preview | Row::Apply | Row::Verify)
}

impl Model {
    pub(crate) fn mount(
        store: GuideRepairStore,
        kit: Kit,
        covered: impl Fn() -> bool + 'static,
    ) -> Self {
        Self {
            store,
            kit,
            covered: computed(covered),
        }
    }

    pub(crate) fn visible(self) -> bool {
        self.store.is_open()
    }

    pub(crate) fn paint_focus(self, frame: &mut GuideRepairFrame) {
        if self.kit.keys_shown()
            && let Some(focused) = self.store.read_screen(|screen| action_id(&screen.focus))
            && let Some(button) = frame.actions.iter_mut().find(|button| button.id == focused)
        {
            button.focused = true;
        }
    }

    pub(crate) fn project(self) -> Projection {
        if !self.visible() {
            return Projection::default();
        }
        let store = self.store;
        let covered = self.covered.get();

        let Some(snapshot) = store.read_screen(|s| {
            let kicker = format!(
                "{} — {}",
                time_label(store, s.request.window.from),
                time_label(store, s.request.window.to)
            );
            let error_text = s.error.as_ref().map(error).unwrap_or_default().to_owned();
            let outcome_text = s.outcome.as_ref().map(|o| {
                if o.commit.undone {
                    tr("Guide changes undone")
                } else if s.verification.as_ref().is_some_and(|v| v.verified_coverage) {
                    tr("Guide coverage verified")
                } else if o.effective == repair_model::Effective::Failed {
                    tr("Guide choices saved; guide refresh failed")
                } else {
                    tr("Guide choices saved; verification pending")
                }
                .to_owned()
            });
            let preview_summary = s.preview.as_ref().map(|p| {
                format!(
                    "{}: {} · {}: {}",
                    tr("Guide data"),
                    p.mapping_count,
                    tr("Other channels affected"),
                    p.indirect_count
                )
            });
            let incomplete_warning = if s.preview.as_ref().is_some_and(|p| !p.indirect_complete) {
                tr("Some guide inputs are unavailable; preview effects may be incomplete")
                    .to_owned()
            } else {
                String::new()
            };
            let verification_text = s.verification.as_ref().map(|v| {
                format!(
                    "{}: {} / {}",
                    tr("Program coverage available"),
                    v.programs_available,
                    v.channels
                )
            });
            let state_key = StateKey {
                preview_id: s.preview.as_ref().map(|p| p.id.clone()),
                preview_digest: s.preview.as_ref().map(|p| p.digest),
                request: Some(s.request.clone()),
                generation: s.generation,
                mapping_offset: s.mapping_offset,
                indirect_offset: s.indirect_offset,
                next_mapping: s.preview.as_ref().and_then(|p| p.next_mapping),
                next_indirect: s.preview.as_ref().and_then(|p| p.next_indirect),
                commit_id: s.outcome.as_ref().map(|o| o.commit.id.clone()),
            };
            (
                kicker,
                s.busy,
                error_text,
                outcome_text,
                preview_summary,
                incomplete_warning,
                verification_text,
                s.rows(),
                state_key,
            )
        }) else {
            return Projection::default();
        };

        let (
            kicker,
            busy,
            error_text,
            outcome_text,
            preview_summary,
            incomplete_warning,
            verification_text,
            all_rows,
            state_key,
        ) = snapshot;

        let mut actions = Vec::new();
        let mut register = |action: Action| {
            actions.push(action);
            u32::try_from(actions.len()).expect("guide repair action count fits in u32")
        };

        let mut status_rows = Vec::new();
        if busy {
            status_rows.push(GuideRepairRow {
                id: "guide-repair-loading".to_owned(),
                title: tr("Loading…").to_owned(),
                ..GuideRepairRow::default()
            });
        }
        if !error_text.is_empty() {
            status_rows.push(GuideRepairRow {
                id: "guide-repair-error".to_owned(),
                title: error_text,
                ..GuideRepairRow::default()
            });
        }
        if let Some(text) = outcome_text {
            status_rows.push(GuideRepairRow {
                id: "guide-repair-outcome".to_owned(),
                title: text,
                ..GuideRepairRow::default()
            });
        }
        if let Some(text) = preview_summary {
            status_rows.push(GuideRepairRow {
                id: "guide-repair-preview".to_owned(),
                title: text,
                ..GuideRepairRow::default()
            });
        }
        if let Some(text) = verification_text {
            status_rows.push(GuideRepairRow {
                id: "guide-repair-verification".to_owned(),
                title: text,
                ..GuideRepairRow::default()
            });
        }

        let mut action_buttons = Vec::new();
        action_buttons.push(GuideRepairAction {
            id: "guide-repair-close".to_owned(),
            title: tr("Close").to_owned(),
            primary: false,
            focused: false,
            disabled: covered,
            action: register(Action::Close),
        });

        for row in all_rows.into_iter().filter(|r| !is_virtualized_row(r)) {
            let label = title(store, &row);
            let sub = detail(store, &row);
            let button_title = if sub.is_empty() {
                label
            } else {
                format!("{label} · {sub}")
            };
            action_buttons.push(GuideRepairAction {
                id: action_id(&row).to_owned(),
                title: button_title,
                primary: is_primary_action(&row),
                focused: false,
                disabled: covered,
                action: register(Action::Row(row)),
            });
        }

        let frame = GuideRepairFrame {
            open: true,
            covered,
            kicker,
            title: tr("Repair guide data").to_owned(),
            subtitle: tr("Program coverage does not verify channel identity").to_owned(),
            warning: incomplete_warning,
            rows: status_rows,
            actions: action_buttons,
            ..GuideRepairFrame::default()
        };

        Projection {
            frame,
            actions,
            interactive: !covered,
            state_key,
        }
    }

    pub(super) fn apply(self, action: Action) {
        if !self.visible() || self.covered.get_untracked() {
            return;
        }
        match action {
            Action::Close => self.store.close(),
            Action::Row(row) => self.store.activate(row),
        }
    }
}
