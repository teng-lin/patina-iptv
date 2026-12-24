//! Previously matched channels can guide the bounded scan. Only the current
//! authorized guide read can supply listings, event links and Watch proofs.

use super::{fixture_links::automatic, fixtures, league_enabled};
use iptv_core::sports::{EventStatus, Interval};
use iptv_library::inspection::SportsFixtureApproval;
use std::collections::HashSet;

pub(super) fn live_channels<'a>(
    approvals: &'a [SportsFixtureApproval],
    observed: &fixtures::Observations,
    window: Interval,
    now: i64,
) -> HashSet<(i64, &'a str, &'a str)> {
    if approvals.is_empty() || !window.contains(now) {
        return HashSet::new();
    }
    let live: HashSet<_> = observed
        .fresh_records()
        .filter_map(|record| {
            let id = &record.identity;
            let event = &record.event;
            let [left, right] = event.participants.as_slice() else {
                return None;
            };
            if !matches!(event.status, EventStatus::Live | EventStatus::Scheduled)
                || !event.interval?.contains(now)
                || !league_enabled(&id.league)
                || !automatic::applies(record)
                || left.key == right.key
            {
                return None;
            }
            // Stored pairs follow local order, which can differ from provider order.
            let mut teams = [&left.key.0, &right.key.0];
            teams.sort_unstable();
            Some((&id.provider, &id.sport, &id.league, &id.event, teams))
        })
        .collect();
    approvals
        .iter()
        .filter_map(|saved| {
            let id = &saved.fixture;
            let mut teams = saved.fixture_teams.each_ref();
            teams.sort_unstable();
            let airing = &saved.airing;
            live.contains(&(&id.provider, &id.sport, &id.league, &id.event, teams))
                .then_some((
                    airing.channel.source.0,
                    airing.source_incarnation.as_str(),
                    airing.channel.content.as_str(),
                ))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use iptv_core::sports::{Event, EventKey, FixtureRef, LeagueKey, Team, TeamKey};
    use iptv_library::{
        SourceId,
        inspection::{ChannelRef, SportsDismissal, SportsFixtureRef},
    };
    use iptv_providers::ContentId;

    fn inputs() -> (SportsFixtureApproval, fixtures::Observations) {
        let fixture = SportsFixtureRef {
            provider: "espn".into(),
            sport: "soccer".into(),
            league: "premier-league".into(),
            event: "generated-game".into(),
        };
        let record = fixtures::FixtureRecord {
            identity: FixtureRef {
                provider: fixture.provider.clone(),
                sport: fixture.sport.clone(),
                league: fixture.league.clone(),
                event: fixture.event.clone(),
            },
            event: Event {
                key: EventKey("generated-game".into()),
                league: LeagueKey(fixture.league.clone()),
                participants: ["north", "south"]
                    .map(|name| Team {
                        key: TeamKey(name.into()),
                        name: name.into(),
                        initials: name.into(),
                        short_name: None,
                    })
                    .into(),
                interval: Interval::new(100, 200),
                status: EventStatus::Scheduled,
                scores: None,
            },
            matchup_names: vec![],
            matchup_abbreviations: vec![],
            event_label: None,
            roles: vec![],
            season: None,
            edition: None,
            broadcasts: vec![],
            logos: vec![],
            directory_logos: vec![],
            completed_at: None,
        };
        let saved = SportsFixtureApproval {
            fixture,
            airing: SportsDismissal {
                channel: ChannelRef {
                    source: SourceId(7),
                    content: ContentId::from_stored("feed"),
                },
                source_incarnation: "original".into(),
                event: "generated-local".into(),
                revision: "generated-revision".into(),
            },
            fixture_teams: ["south".into(), "north".into()],
            review_revision: "generated".into(),
            persisted_at: 90,
        };
        let observed = fixtures::Observations {
            fresh_authority: Some([record.identity.clone()].into()),
            records: vec![record],
            ..Default::default()
        };
        (saved, observed)
    }

    #[test]
    fn restored_pair_prioritizes_only_the_original_channel_during_play() {
        let (saved, mut observed) = inputs();
        let approvals = [saved];
        let window = Interval::new(50, 250).unwrap();
        let at = |now| live_channels(&approvals, &observed, window, now);
        assert!(at(99).is_empty());
        assert_eq!(at(100), HashSet::from([(7, "original", "feed")]));
        assert!(at(200).is_empty());
        assert!(
            live_channels(&approvals, &observed, Interval::new(50, 100).unwrap(), 100).is_empty()
        );
        observed.records[0].event.status = EventStatus::Live;
        assert_eq!(live_channels(&approvals, &observed, window, 199).len(), 1);
        observed.fresh_authority = Some(Default::default());
        assert!(live_channels(&approvals, &observed, window, 199).is_empty());
    }

    #[test]
    fn changed_fixture_or_called_off_game_loses_priority() {
        let (saved, mut observed) = inputs();
        let window = Interval::new(100, 200).unwrap();
        let eligible = |row: &SportsFixtureApproval| {
            !live_channels(std::slice::from_ref(row), &observed, window, 150).is_empty()
        };
        assert!(eligible(&saved));
        let mut other = saved.clone();
        other.fixture.provider.push('2');
        assert!(!eligible(&other));
        let mut other = saved.clone();
        other.fixture.sport.push('2');
        assert!(!eligible(&other));
        let mut other = saved.clone();
        other.fixture.event.push('2');
        assert!(!eligible(&other));
        let mut other = saved.clone();
        other.fixture.league.push('2');
        assert!(!eligible(&other));
        let mut other = saved.clone();
        other.fixture_teams[0].push('2');
        assert!(!eligible(&other));
        let approvals = [saved];
        for status in [
            EventStatus::Final,
            EventStatus::Canceled,
            EventStatus::Postponed,
            EventStatus::Unknown,
        ] {
            observed.records[0].event.status = status;
            assert!(live_channels(&approvals, &observed, window, 150).is_empty());
        }
    }
}
