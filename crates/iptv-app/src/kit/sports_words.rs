//! Score-safe wording shared by Sports, Search and notifications.

use iptv_core::sports::leagues;
use iptv_core::sports::profile::MatchupOrder;
use iptv_core::sports::{Event, EventStatus, LeagueKey, WatchStatus};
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

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum StartWording {
    Kickoff,
    TipOff,
    Generic,
}

impl StartWording {
    pub(crate) fn for_league(league: &LeagueKey) -> Self {
        const WORDING: &[(&str, StartWording)] = &[
            ("nfl", StartWording::Kickoff),
            ("nba", StartWording::TipOff),
        ];
        WORDING
            .iter()
            .find_map(|&(key, wording)| (key == league.0).then_some(wording))
            .unwrap_or(Self::Generic)
    }

    pub(crate) fn remind_me(self, minutes: u32) -> String {
        trf(
            if self == Self::TipOff {
                "Remind me {count} minutes before tip-off"
            } else {
                "Remind me {count} minutes before kickoff"
            },
            &[("count", minutes.into())],
        )
    }

    pub(crate) fn replay(self) -> &'static str {
        tr(if self == Self::TipOff {
            "Watch from tip-off"
        } else {
            "Watch from kickoff"
        })
    }

    pub(crate) fn watch_notice(self, game: &str, channel: &str) -> String {
        trf(
            match self {
                Self::Kickoff => "Kickoff — {game} has started on {channel}",
                Self::TipOff => "Tip-off — {game} has started on {channel}",
                Self::Generic => "{game} has started on {channel}",
            },
            &[("game", game.into()), ("channel", channel.into())],
        )
    }

    pub(crate) fn reminder_time(self, time: String) -> String {
        if self == Self::TipOff {
            trf("Tip-off · {time}", &[("time", time.as_str().into())])
        } else {
            time
        }
    }
}

pub(crate) fn strip_matchup(event: &Event, order: Option<MatchupOrder>) -> String {
    let (Some(order), [first, second]) = (order, event.participants.as_slice()) else {
        return event_title(event);
    };
    let [away, home] = order.away_home(first, second);
    if away.name.is_empty() || home.name.is_empty() {
        return event_title(event);
    }
    trf(
        match leagues::matchup_for(&event.league.0).display_order {
            MatchupOrder::AwayFirst => "{away} at {home}",
            MatchupOrder::HomeFirst => "{home} versus {away}",
        },
        &[
            ("away", away.name.as_str().into()),
            ("home", home.name.as_str().into()),
        ],
    )
}

pub(crate) fn sport_title(event: &Event) -> String {
    let title = event_title(event);
    if title.is_empty() {
        tr("Sports airing").to_owned()
    } else {
        title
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
    use iptv_core::sports::{EventKey, Team, TeamKey};

    use super::*;
    use crate::kit::i18n::in_language;

    #[test]
    fn game_start_copy_uses_league_wording_in_english_and_french() {
        for (language, league, reminder, replay, notice) in [
            (
                "en",
                "nba",
                "Remind me 10 minutes before tip-off",
                "Watch from tip-off",
                "Tip-off — Bayview – Red Valley has started on Local B",
            ),
            (
                "en",
                "nfl",
                "Remind me 10 minutes before kickoff",
                "Watch from kickoff",
                "Kickoff — Bayview – Red Valley has started on Local B",
            ),
            (
                "fr",
                "nba",
                "Me rappeler 10 minutes avant l’entre-deux initial",
                "Regarder depuis l’entre-deux initial",
                "Entre-deux initial – Bayview – Red Valley a commencé sur Local B",
            ),
            (
                "fr",
                "nfl",
                "Me rappeler 10 minutes avant le début",
                "Regarder depuis le coup d’envoi",
                "Coup d’envoi – Bayview – Red Valley a commencé sur Local B",
            ),
            (
                "en",
                "ncaaf",
                "Remind me 10 minutes before kickoff",
                "Watch from kickoff",
                "Bayview – Red Valley has started on Local B",
            ),
        ] {
            in_language(language, || {
                let wording = StartWording::for_league(&LeagueKey(league.into()));
                assert_eq!(wording.remind_me(10), reminder);
                assert_eq!(wording.replay(), replay);
                assert_eq!(
                    wording.watch_notice("Bayview – Red Valley", "Local B"),
                    notice
                );
            });
        }
    }

    #[test]
    fn an_nba_advance_reminder_labels_a_start_after_midnight() {
        let time = "Sat 12 · 12:05 AM";
        let notice = in_language("en", || {
            StartWording::for_league(&LeagueKey("nba".into())).reminder_time(time.into())
        });
        assert_eq!(notice, "Tip-off · Sat 12 · 12:05 AM");
    }

    #[test]
    fn strip_matchup_follows_the_leagues_display_order() {
        let mut event = Event {
            key: EventKey("generated-matchup".into()),
            league: LeagueKey("nba".into()),
            participants: [
                ("bayview", "Bayview Bulls", "BB"),
                ("red-valley", "Red Valley", "RV"),
            ]
            .into_iter()
            .map(|(key, name, initials)| Team {
                key: TeamKey(key.into()),
                name: name.into(),
                initials: initials.into(),
            })
            .collect(),
            interval: None,
            status: EventStatus::Live,
            scores: Some([17, 24]),
        };
        let away_first = Some(MatchupOrder::AwayFirst);
        let localized = ["en", "ja", "ko"]
            .map(|language| in_language(language, || strip_matchup(&event, away_first)));
        assert_eq!(
            localized,
            [
                "Bayview Bulls at Red Valley",
                "Bayview Bulls ＠ Red Valley",
                "Bayview Bulls @ Red Valley",
            ]
        );
        in_language("en", || {
            assert_eq!(strip_matchup(&event, None), "Bayview Bulls – Red Valley");
            assert_eq!(
                strip_matchup(&event, Some(MatchupOrder::HomeFirst)),
                "Red Valley at Bayview Bulls"
            );
            event.league = LeagueKey("premier-league".into());
            assert_eq!(
                strip_matchup(&event, away_first),
                "Red Valley versus Bayview Bulls"
            );
        });
    }
}
