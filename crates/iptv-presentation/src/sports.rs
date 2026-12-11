//! Native-independent Sports guide rows, focus and timeline.

pub mod editions;
mod focus;
pub mod matching_health;
mod panel;
pub mod reminders;
mod timeline;
pub mod watching;

pub use watching::looks_scored;

use std::collections::{BTreeMap, BTreeSet};

use iptv_core::sports::{Event, LeagueKey, Team, TeamKey};

pub use focus::Focus;
pub use panel::{Follow, Panel, PanelLine, PanelOutcome, PanelRows, PanelTag};
pub use timeline::{Coverage, Timeline};

/// A Sports destination whose identity survives changes in labels or ordering.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum GroupKey {
    /// The default overview of games today.
    Today,
    /// Sports, leagues, teams and editions followed by the viewer.
    Following,
    /// A canonical league.
    League(LeagueKey),
    /// A temporary tournament edition.
    Edition(String),
}

/// The row on which a game's focus originated.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum RowKey {
    /// Timed fixtures with a given canonical participant.
    Team(TeamKey),
    /// Timed fixtures whose participants do not resolve to canonical teams.
    Unresolved,
    /// Fixtures without a known start, shown outside the time grid.
    Unscheduled,
}

/// Games arranged under a shared team in a particular group.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row<'a> {
    /// Stable focus identity within a group.
    pub key: RowKey,
    /// A team's display name and initials where resolved.
    pub team: Option<&'a Team>,
    /// Read-only games from the owning snapshot, sorted by time then identity.
    pub events: Vec<&'a Event>,
}

/// Projects the selected group's events into keyed rows, sharing each timed fixture
/// across all of its participating teams and putting TBD events on one strip.
pub fn rows(events: &[Event]) -> Vec<Row<'_>> {
    rows_with_byes(events, &[])
}

/// [`rows`], plus an empty row for each of `byes` that plays no game here:
/// a team on its bye week.
pub fn rows_with_byes<'a>(events: &'a [Event], byes: &'a [Team]) -> Vec<Row<'a>> {
    let mut by_key = BTreeMap::new();
    for team in byes {
        by_key
            .entry(RowKey::Team(team.key.clone()))
            .or_insert_with(|| Row {
                key: RowKey::Team(team.key.clone()),
                team: Some(team),
                events: Vec::new(),
            });
    }
    for event in events {
        if event.interval.is_none() {
            push(&mut by_key, RowKey::Unscheduled, None, event);
        } else if event.participants.is_empty() {
            push(&mut by_key, RowKey::Unresolved, None, event);
        } else {
            for team in &event.participants {
                push(
                    &mut by_key,
                    RowKey::Team(team.key.clone()),
                    Some(team),
                    event,
                );
            }
        }
    }

    let mut rows: Vec<_> = by_key.into_values().collect();
    rows.sort_by_cached_key(|row| {
        (
            row.team.is_none(),
            row.team.map(|team| team.name.to_lowercase()),
        )
    });
    for row in &mut rows {
        row.events.sort_by_key(|event| (event.interval, &event.key));
        let mut seen = BTreeSet::new();
        row.events.retain(|event| seen.insert(&event.key));
    }
    rows
}

impl Row<'_> {
    /// A team with no game in view: its bye week.
    pub fn is_bye(&self) -> bool {
        self.team.is_some() && self.events.is_empty()
    }
}

/// How the hub orders a group's rows: the fan's teams first, then teams
/// playing now, then by kickoff, then teams with no game left (bye weeks
/// last). Teams of the same standing keep their order. Two saved teams
/// both playing keep kickoff order between them.
pub fn order_rows(rows: &mut [Row<'_>], favorites: &BTreeSet<TeamKey>, now: i64) {
    rows.sort_by_cached_key(|row| {
        let favorite = matches!(&row.key, RowKey::Team(team) if favorites.contains(team));
        let live = row.events.iter().find(|event| {
            event.status != iptv_core::sports::EventStatus::Final
                && event
                    .interval
                    .is_some_and(|interval| interval.contains(now))
        });
        let next = row
            .events
            .iter()
            .filter_map(|event| event.interval)
            .filter(|interval| interval.start() >= now)
            .map(|interval| interval.start())
            .min();
        let (standing, kickoff) = match (live, next) {
            (Some(event), _) => (0, event.interval.map_or(i64::MAX, |i| i.start())),
            (None, Some(kickoff)) => (1, kickoff),
            (None, None) if row.events.is_empty() => (3, i64::MAX),
            (None, None) => (2, i64::MAX),
        };
        (row.team.is_none(), !favorite, standing, kickoff)
    });
}

fn push<'a>(
    rows: &mut BTreeMap<RowKey, Row<'a>>,
    key: RowKey,
    team: Option<&'a Team>,
    event: &'a Event,
) {
    rows.entry(key.clone())
        .or_insert_with(|| Row {
            key,
            team,
            events: Vec::new(),
        })
        .events
        .push(event);
}

/// Viewer-controlled policy for every surface before deliberate playback.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scores {
    /// Keep scores and score-derived presentation out of labels.
    #[default]
    Hidden,
    /// Show normalized scores, when recorded.
    Visible,
}

impl Scores {
    /// The score pair an interface can show or announce.
    pub fn for_event(self, event: &Event) -> Option<[u16; 2]> {
        match self {
            Self::Hidden => None,
            Self::Visible => event.scores,
        }
    }
}

/// A score-safe composed title using only normalized participant names.
/// Empty names yield an empty string so the view can use a localized fallback.
pub fn event_title(event: &Event) -> String {
    event
        .participants
        .iter()
        .map(|team| team.name.as_str())
        .filter(|name| !name.is_empty())
        .collect::<Vec<_>>()
        .join(" – ")
}
