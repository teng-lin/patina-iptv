//! Score-safe wording shared by Sports, Search and notifications.

use iptv_core::sports::leagues;
use iptv_core::sports::{
    Event, EventStatus, LeagueKey, Matchup, WatchStatus, profile::MatchupOrder,
};
use iptv_presentation::sports::{Scores, event_title, looks_scored};

use crate::kit::i18n::{tr, trf};

/// A lineup's free-form name can expose a score. Use its channel number
/// when a score-free channel label is needed.
pub(crate) fn score_safe_channel(name: &str, number: impl FnOnce() -> Option<u32>) -> String {
    if !looks_scored(name) {
        return name.to_owned();
    }
    number().map_or_else(
        || tr("Channel").to_owned(),
        |number| trf("Channel {number}", &[("number", number.into())]),
    )
}

pub(crate) fn channel_confirmed() -> &'static str {
    if crate::kit::scale::tv() {
        tr("Confirmed on this TV")
    } else {
        tr("Confirmed on this device")
    }
}

pub(crate) fn reminder_set_for(time: i64) -> String {
    let time = crate::kit::clock::label(time, crate::kit::clock::wall_unix());
    trf("Reminder set for {time}", &[("time", time.as_str().into())])
}

pub(crate) fn sport_title(event: &Event) -> String {
    let title = event_title(event);
    if title.is_empty() {
        tr("Sports airing").to_owned()
    } else {
        title
    }
}

/// A provider label is free text. Only use it if it is safe before a score reveal.
pub(crate) fn fixture_title(event: &Event, label: Option<&str>) -> String {
    label
        .filter(|label| !looks_scored(label))
        .map_or_else(|| sport_title(event), str::to_owned)
}

/// Team names and observed order for speech, without any score data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SpokenMatchup {
    names: [String; 2],
    order: Option<MatchupOrder>,
}

impl SpokenMatchup {
    pub(crate) fn new(matchup: Matchup<'_>) -> Option<Self> {
        let pair = matchup.pair()?;
        if pair.iter().any(|side| side.team.name.is_empty()) {
            return None;
        }
        Some(Self {
            names: pair.map(|side| side.team.name.clone()),
            order: matchup.venue_order(),
        })
    }

    pub(crate) fn label(&self) -> String {
        let [first, second] = self.names.each_ref();
        match self.order {
            Some(MatchupOrder::AwayFirst) => trf(
                "{away} versus {home}",
                &[("away", first.into()), ("home", second.into())],
            ),
            Some(MatchupOrder::HomeFirst) => trf(
                "{home} versus {away}",
                &[("home", first.into()), ("away", second.into())],
            ),
            None => trf(
                "{first} versus {second}",
                &[("first", first.into()), ("second", second.into())],
            ),
        }
    }
}

pub(crate) fn event_time(event: &Event, scores: Scores) -> String {
    let status = match event.status {
        EventStatus::Scheduled => tr("Upcoming"),
        EventStatus::Live => tr("Live"),
        EventStatus::Final => tr("Final"),
        EventStatus::Postponed => tr("Postponed"),
        EventStatus::Canceled => tr("Canceled"),
        EventStatus::Unknown => tr("Time to be announced"),
    };
    let when = event.interval.map_or_else(
        || tr("Time to be announced").to_owned(),
        |range| {
            let kickoff = range.start();
            let offset = crate::kit::clock::offset_minutes(kickoff);
            let magnitude = offset.unsigned_abs();
            let sign = if offset < 0 { '−' } else { '+' };
            let zone = "UTC";
            let zone = format!("{zone}{sign}{:02}:{:02}", magnitude / 60, magnitude % 60);
            format!(
                "{} · {} ({zone})",
                crate::kit::clock::date_only(kickoff),
                crate::kit::clock::time_only(kickoff)
            )
        },
    );
    let score = scores
        .for_event(event)
        .map_or_else(String::new, |[first, second]| {
            format!(" · {first}–{second}")
        });
    if event.interval.is_none() && event.status == EventStatus::Unknown {
        when
    } else {
        format!("{status} · {when}{score}")
    }
}

pub(crate) fn watch_label(status: WatchStatus) -> &'static str {
    match status {
        WatchStatus::Confirmed => tr("On your channels"),
        WatchStatus::Possible => tr("Not sure which channel"),
        WatchStatus::Stale => tr("Airing needs verification"),
        WatchStatus::Restricted => tr("Restricted"),
    }
}

pub(crate) fn league_name(league: &LeagueKey) -> &str {
    if let Some(metadata) = leagues::league(&league.0) {
        let league_label = metadata.name;
        tr(league_label)
    } else if matches!(league.0.as_str(), "other" | "other-sports") {
        tr("Other sports")
    } else {
        &league.0
    }
}

/// A Sports group's name in the hub's list of groups.
pub(crate) fn group_label(group: &iptv_presentation::sports::GroupKey) -> String {
    use iptv_presentation::sports::GroupKey;
    match group {
        GroupKey::Today => tr("Today").to_owned(),
        GroupKey::Following => tr("Favorites").to_owned(),
        GroupKey::League(league) => league_name(league).to_owned(),
        GroupKey::Edition(edition) => edition.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iptv_core::sports::{EventKey, Team, TeamKey, VenueRole};

    #[test]
    fn speech_keeps_team_names_intact_in_venue_and_neutral_order() {
        let mut game = Event {
            key: EventKey("generated-match".into()),
            league: LeagueKey("premier-league".into()),
            participants: [
                ("thornwick", "Thornwick – East"),
                ("calderby", "Calderby Rovers"),
            ]
            .map(|(key, name)| Team {
                key: TeamKey(key.into()),
                name: name.into(),
                initials: String::new(),
            })
            .to_vec(),
            interval: None,
            status: EventStatus::Final,
            scores: Some([3, 0]),
        };
        let remembered =
            SpokenMatchup::new(game.matchup(&[VenueRole::Home, VenueRole::Away])).unwrap();
        crate::kit::i18n::in_language("es", || {
            assert_eq!(
                remembered.label(),
                "Thornwick – East contra Calderby Rovers"
            );
        });
        crate::kit::i18n::in_language("en", || {
            assert_eq!(
                remembered.label(),
                "Thornwick – East versus Calderby Rovers"
            );
            let home_first = game.matchup(&[VenueRole::Home, VenueRole::Away]);
            let [home, away] = home_first.pair().unwrap();
            assert_eq!(home.role, VenueRole::Home);
            assert_eq!(away.role, VenueRole::Away);
            assert_eq!(
                SpokenMatchup::new(home_first).unwrap().label(),
                "Thornwick – East versus Calderby Rovers"
            );
            let neutral = game.matchup(&[VenueRole::Neutral; 2]);
            assert_eq!(neutral.venue_order(), None);
            assert_eq!(
                SpokenMatchup::new(neutral).unwrap().label(),
                "Thornwick – East versus Calderby Rovers"
            );

            game.league = LeagueKey("nfl".into());
            game.participants.reverse();
            let away_first = game.matchup(&[VenueRole::Away, VenueRole::Home]);
            assert_eq!(
                SpokenMatchup::new(away_first).unwrap().label(),
                "Calderby Rovers versus Thornwick – East"
            );
        });
    }
}
