//! Versioned display projection for the Sports Hub mixed-pilot slice.
//! Keep event/group keys private in Rust; mask scores unless `Scores::Visible`.

use iptv_core::sports::Event;
use iptv_presentation::sports::Scores;
use nsh_core::prelude::*;

use super::{Action, Model};
use crate::kit::i18n::tr;

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct SportsItem {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub score: String,
    pub active: bool,
    pub action: u32,
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct SportsFrame {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub visible: bool,
    pub title: String,
    pub scores_label: String,
    pub scores_visible: bool,
    pub back: u32,
    pub toggle_scores: u32,
    pub groups: Vec<SportsItem>,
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
    match (scores, event.scores) {
        (Scores::Visible, Some([a, b])) => format!("{a}–{b}"),
        _ => String::new(),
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
        let global_scores = store.scores(None);
        let scores_visible = global_scores == Scores::Visible;
        let scores_label = if scores_visible {
            tr("Hide scores").into()
        } else {
            tr("Show scores").into()
        };

        let back = register(Action::Back);
        let toggle_scores = register(Action::ToggleScores);

        let groups = store
            .groups()
            .into_iter()
            .enumerate()
            .map(|(index, group)| {
                let active = focus.group == group;
                let title = super::super::group_label(&group);
                let action = register(Action::SelectGroup(group));
                SportsItem {
                    id: format!("sports-group-{index}"),
                    title,
                    subtitle: String::new(),
                    score: String::new(),
                    active,
                    action,
                }
            })
            .collect();

        let now = store.now();
        let events = store
            .group_events(&focus.group)
            .into_iter()
            .enumerate()
            .map(|(index, event)| {
                let scores = store.scores(Some(&event.key));
                let active = focus.event.as_ref() == Some(&event.key);
                let title = event_title(&event);
                let subtitle = super::super::hub_event_time(&event, scores, now);
                let score = masked_score(&event, scores);
                let action = register(Action::ActivateEvent(event.key));
                SportsItem {
                    id: format!("sports-event-{index}"),
                    title,
                    subtitle,
                    score,
                    active,
                    action,
                }
            })
            .collect();

        let frame = SportsFrame {
            visible: true,
            title: super::super::group_label(&focus.group),
            scores_label,
            scores_visible,
            back,
            toggle_scores,
            groups,
            events,
            ..SportsFrame::default()
        };
        SportsProjection { frame, actions }
    }
}
