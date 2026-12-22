//! Versioned display projection for the Sports Hub mixed-pilot slice.
//! Keep event/group keys private in Rust; mask scores unless `Scores::Visible`
//! and never expose postponed scores.

use iptv_core::sports::{Event, EventStatus};
use iptv_presentation::sports::{GroupKey, Scores};
use nsh_core::prelude::*;

use super::{Action, Model};
use crate::stores::sports::{Pane, SportsControl};

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct SportsItem {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub score: String,
    pub active: bool,
    pub is_switch: bool,
    pub checked: bool,
    pub action: u32,
    pub details_action: u32,
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct SportsFrame {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub visible: bool,
    pub agenda: bool,
    pub title: String,
    pub league: String,
    pub focused_title: String,
    pub event_time: String,
    pub watch_state: String,
    pub ok_hint: String,
    pub fixture_status: String,
    pub empty_message: String,
    pub scores_visible: bool,
    pub back: u32,
    pub groups: Vec<SportsItem>,
    pub controls: Vec<SportsItem>,
    pub events: Vec<SportsItem>,
}

#[derive(Clone, Default, PartialEq)]
pub(crate) struct SportsProjection {
    pub(crate) frame: SportsFrame,
    actions: Vec<Action>,
}

impl SportsProjection {
    pub(crate) fn resolve(&self, index: u32) -> Option<impl FnOnce(Model) -> bool + use<>> {
        let action = self.actions.get(index.checked_sub(1)? as usize)?.clone();
        Some(move |model: Model| model.apply(action))
    }
}

fn event_title(event: &Event) -> String {
    if event.participants.len() >= 2 {
        format!(
            "{} vs {}",
            event.participants[0].name, event.participants[1].name
        )
    } else if let Some(first) = event.participants.first() {
        first.name.clone()
    } else {
        event.key.0.clone()
    }
}

fn masked_score(event: &Event, scores: Scores) -> String {
    if event.status == EventStatus::Postponed {
        return String::new();
    }
    match scores.for_event(event) {
        Some([a, b]) => format!("{a}–{b}"),
        None => String::new(),
    }
}

fn control_id(control: &SportsControl) -> &'static str {
    match control {
        SportsControl::Now => "sports-control-now",
        SportsControl::Search => "sports-control-search",
        SportsControl::Scores => "sports-scores-toggle",
        SportsControl::AddPlaylist => "sports-control-add-playlist",
        SportsControl::Settings => "sports-control-settings",
        SportsControl::Refresh => "sports-control-refresh",
        SportsControl::Next(_) => "sports-control-next",
    }
}

fn group_id(group: &GroupKey) -> String {
    match group {
        GroupKey::Today => "sports-group-today".to_owned(),
        GroupKey::Following => "sports-group-following".to_owned(),
        GroupKey::League(key) => format!("sports-group-league-{}", key.0),
        GroupKey::Edition(edition) => format!("sports-group-edition-{edition}"),
    }
}

impl Model {
    pub(crate) fn project(self) -> SportsProjection {
        let store = self.store;
        let mut actions = Vec::new();
        let mut register = |action: Action| {
            actions.push(action);
            u32::try_from(actions.len()).expect("sports action count fits in u32")
        };

        let focus = store.focus();
        let agenda = self.agenda.get();
        let global_scores = store.scores(None);
        let scores_visible = global_scores == Scores::Visible;

        let back = register(Action::Back);

        let groups = store
            .groups()
            .into_iter()
            .map(|group| {
                let active = focus.group == group;
                let id = group_id(&group);
                let title = super::super::group_label(&group);
                let details_action = if agenda {
                    register(Action::OpenGroupOptions(group.clone()))
                } else {
                    0
                };
                let action = register(Action::SelectGroup(group));
                SportsItem {
                    id,
                    title,
                    subtitle: String::new(),
                    score: String::new(),
                    active,
                    is_switch: false,
                    checked: false,
                    action,
                    details_action,
                }
            })
            .collect();

        let header = store.hub_header();
        let pane = store.pane();
        let controls = store
            .controls()
            .into_iter()
            .filter(|control| {
                !super::super::timeline::schedule_line_control(
                    control,
                    header.next_schedule.as_ref(),
                )
            })
            .map(|control| {
                let id = control_id(&control).to_owned();
                let title = super::super::control_label(&control, store);
                let active = pane == Pane::Controls(control.clone());
                let is_switch = matches!(control, SportsControl::Scores);
                let checked = is_switch && scores_visible;
                let action = register(Action::Control(control));
                SportsItem {
                    id,
                    title,
                    subtitle: String::new(),
                    score: String::new(),
                    active,
                    is_switch,
                    checked,
                    action,
                    details_action: 0,
                }
            })
            .collect();

        let mut frame = SportsFrame {
            visible: true,
            agenda,
            title: super::super::group_label(&focus.group),
            scores_visible,
            back,
            groups,
            controls,
            ..SportsFrame::default()
        };
        if agenda {
            // The virtualized native agenda reads events directly from the store.
            return SportsProjection { frame, actions };
        }

        let now = store.now();
        let group_events = store.group_events(&focus.group);
        let absences = store.absences(&focus.group);
        let mut events = Vec::new();
        for (row_index, row) in store.rows(&group_events, &absences).into_iter().enumerate() {
            for (event_index, event) in row.events.into_iter().enumerate() {
                let scores = store.scores(Some(&event.key));
                let active = focus.event.as_ref() == Some(&event.key)
                    && (focus.row.is_none() || focus.row.as_ref() == Some(&row.key));
                let title = event_title(event);
                let subtitle = super::super::hub_event_time(event, scores, now);
                let score = masked_score(event, scores);
                let action = register(Action::ActivateEvent {
                    row: Some(row.key.clone()),
                    key: event.key.clone(),
                });
                let details_action = register(Action::OpenEventDetails {
                    row: Some(row.key.clone()),
                    key: event.key.clone(),
                });
                events.push(SportsItem {
                    id: format!("sports-event-{row_index}-{event_index}"),
                    title,
                    subtitle,
                    score,
                    active,
                    is_switch: false,
                    checked: false,
                    action,
                    details_action,
                });
            }
        }

        if events.is_empty() {
            frame.empty_message = super::super::empty_state_text(store);
        }
        frame.events = events;
        frame.league = super::super::header_league_text(&header);
        frame.focused_title = super::super::header_focused_title_text(store, &header);
        frame.event_time = super::super::header_event_time_text(store, &header);
        frame.watch_state = super::super::header_watch_state_text(&header);
        frame.ok_hint = super::super::header_ok_hint_text(&header);
        frame.fixture_status = super::super::fixture_stale_notice(store);
        SportsProjection { frame, actions }
    }
}
