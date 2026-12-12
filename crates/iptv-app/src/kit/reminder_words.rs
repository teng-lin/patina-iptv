//! Wording for saved Sports reminders and their advance notices.

use iptv_core::sports::{Event, LeagueKey, VenueRole};
use iptv_runtime::sports::ReminderTime;

use super::{
    clock,
    i18n::{tr, trf},
    sports_words,
};

pub(crate) fn start(time: ReminderTime, league: &LeagueKey, now: i64) -> String {
    let label = clock::label(time.interval().start(), now);
    match time {
        ReminderTime::Kickoff(_) => {
            sports_words::StartWording::for_league(league).reminder_time(label)
        }
        ReminderTime::Airing(_) => trf("Airing at {time}", &[("time", label.as_str().into())]),
    }
}

pub(crate) fn saved(
    time: ReminderTime,
    league: &LeagueKey,
    lead: u32,
    now: i64,
    just_saved: bool,
) -> String {
    let game = time.interval().start();
    let due = game.saturating_sub(i64::from(lead));
    let label = start(time, league, now);
    let status = if now < due {
        sports_words::reminder_set_for(due)
    } else if just_saved && now < game {
        tr("Reminder sent now").to_owned()
    } else {
        tr("Reminder saved").to_owned()
    };
    format!("{status} · {label}")
}

pub(crate) fn matchup(event: &Event, roles: &[VenueRole]) -> String {
    let matched = event.matchup(roles);
    let Some(pair) = matched.pair() else {
        return sports_words::sport_title(event);
    };
    let names = pair.map(|side| side.team.name.as_str());
    let [first, second] = if names.iter().map(|name| name.chars().count()).sum::<usize>() <= 24 {
        names.map(str::to_owned)
    } else {
        pair.map(|side| {
            let team = side.team;
            let initials = team.initials.trim();
            if initials.is_empty() {
                team.name
                    .split_whitespace()
                    .next()
                    .unwrap_or_default()
                    .chars()
                    .take(10)
                    .collect()
            } else {
                initials.chars().take(6).collect::<String>().to_uppercase()
            }
        })
    };
    format!("{first} – {second}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use iptv_core::sports::{EventKey, EventStatus, Interval, Team, TeamKey};

    #[test]
    fn an_overdue_lead_time_names_immediate_delivery_and_its_time_source() {
        let league = LeagueKey("nfl".to_owned());
        let game = Interval::new(1_800_000_000, 1_800_004_000).unwrap();
        let official = ReminderTime::Kickoff(game);
        let guide = ReminderTime::Airing(game);
        let now = game.start() - 300;
        assert_eq!(
            saved(official, &league, 600, now, true),
            format!(
                "Reminder sent now · Kickoff at {}",
                clock::label(game.start(), now)
            )
        );
        assert!(
            saved(guide, &league, 600, now, true).starts_with("Reminder sent now · Airing at ")
        );
        assert!(saved(official, &league, 600, now - 600, true).starts_with("Reminder set for "));
    }

    #[test]
    fn a_long_matchup_fits_in_a_notification_title() {
        let team = |name: &str, code: &str| Team {
            key: TeamKey(code.to_owned()),
            name: name.to_owned(),
            initials: code.to_owned(),
        };
        let event = Event {
            key: EventKey("generated-matchup".to_owned()),
            league: LeagueKey("nba".to_owned()),
            participants: vec![
                team("West Tanglewood and Briar County Current", "aBCC"),
                team("Upper Great Marsh Commonwealth Defenders", "GMCD"),
            ],
            interval: None,
            status: EventStatus::Scheduled,
            scores: Some([20, 26]),
        };
        assert_eq!(matchup(&event, &[]), "ABCC – GMCD");
    }
}
