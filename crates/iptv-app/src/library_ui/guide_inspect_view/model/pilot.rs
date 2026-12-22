//! Versioned read-only display projection for the Guide Inspect mixed-pilot panel.
//!
//! Only ordinary localized copy, formatted time window, status/error notices,
//! and typed Close/Back action indices cross into TSX. Raw XMLTV links,
//! credentials, source/channel/candidate identities, and cursors stay in Rust.

use iptv_library::inspection::{CandidateRef, ChannelRef};
use iptv_presentation::library::guide_inspect::Mode;
use nsh_core::prelude::*;

use super::super::time_label;
use super::{Action, Model};
use crate::kit::guide_source::inspection_error_text;
use crate::kit::i18n::tr;

/// Private state identity kept in Rust so mode, subject/candidate, typing, and
/// cover transitions always advance the projection version even when visible
/// header copy is unchanged.
#[derive(Clone, Default, PartialEq, Eq)]
struct StateKey {
    mode: Option<Mode>,
    subject: Option<ChannelRef>,
    selected: Option<CandidateRef>,
    typing: bool,
    interactive: bool,
}

#[derive(Clone, Default, PartialEq)]
pub(crate) struct Projection {
    pub(crate) frame: GuideInspectFrame,
    actions: Vec<Action>,
    state: StateKey,
}

impl Projection {
    pub(crate) fn resolve(&self, index: u32) -> Option<impl FnOnce(Model) + use<>> {
        if !self.state.interactive {
            return None;
        }
        let action = self.actions.get(index.checked_sub(1)? as usize)?.clone();
        Some(move |model: Model| model.apply(action))
    }
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct GuideInspectFrame {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub open: bool,
    pub title: String,
    pub window_label: String,
    pub disclaimer: String,
    pub busy: bool,
    pub busy_label: String,
    pub error: String,
    pub current_summary: String,
    pub empty_samples: String,
    pub close_label: String,
    pub close: u32,
    pub back_label: String,
    pub back: u32,
}

impl Model {
    pub(crate) fn project(self) -> Projection {
        if !self.visible() {
            return Projection::default();
        }
        let store = self.store;
        let interactive = self.interactive();
        let back_controls = self.back_controls.get();
        let Some((
            mode,
            subject,
            selected,
            typing,
            window_label,
            busy,
            error,
            current_summary,
            empty_samples,
        )) = store.read_screen(|s| {
            let window_label = format!(
                "{} — {}",
                time_label(store, s.window.from),
                time_label(store, s.window.to)
            );
            let error = s
                .error
                .clone()
                .map(|err| inspection_error_text(err).to_owned())
                .unwrap_or_default();
            let current_summary = if s.mode == Mode::Candidates && !s.current.is_empty() {
                format!(
                    "{}: {}",
                    tr("Current"),
                    s.current
                        .iter()
                        .map(|p| p.title.as_str())
                        .collect::<Vec<_>>()
                        .join(" · ")
                )
            } else {
                String::new()
            };
            let empty_samples = if s.mode == Mode::Samples && s.samples.is_empty() {
                tr("No programs in this interval").to_owned()
            } else {
                String::new()
            };
            (
                s.mode,
                s.subject.clone(),
                s.selected.clone(),
                s.typing,
                window_label,
                s.busy,
                error,
                current_summary,
                empty_samples,
            )
        })
        else {
            return Projection::default();
        };

        let mut actions = Vec::new();
        let mut register = |action: Action| {
            actions.push(action);
            u32::try_from(actions.len()).expect("guide inspect action count fits in u32")
        };

        let (close_label, close) = if interactive && back_controls {
            (tr("Close").to_owned(), register(Action::Close))
        } else {
            (String::new(), 0)
        };
        let (back_label, back) = if interactive && back_controls && mode != Mode::Audit {
            (tr("Back").to_owned(), register(Action::Back))
        } else {
            (String::new(), 0)
        };

        let frame = GuideInspectFrame {
            open: true,
            title: tr("Inspect guide coverage").to_owned(),
            window_label,
            disclaimer: tr("Program coverage does not verify channel identity").to_owned(),
            busy,
            busy_label: if busy {
                tr("Loading…").to_owned()
            } else {
                String::new()
            },
            error,
            current_summary,
            empty_samples,
            close_label,
            close,
            back_label,
            back,
            ..GuideInspectFrame::default()
        };

        Projection {
            frame,
            actions,
            state: StateKey {
                mode: Some(mode),
                subject,
                selected,
                typing,
                interactive,
            },
        }
    }
}
