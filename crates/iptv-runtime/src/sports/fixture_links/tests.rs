use super::*;
use crate::inspection::{ChannelRef, SportsDismissal};
use crate::sports::{LocalProof, WatchOption};
use iptv_core::live::Identity;
use iptv_core::sports::{Event, EventKey, Interval, LeagueKey, WatchStatus};
use iptv_library::SourceId;
use iptv_providers::ContentId;

fn team(key: &str) -> Team {
    Team {
        key: TeamKey(key.into()),
        name: key.into(),
        initials: String::new(),
    }
}

fn game(key: &str, teams: [&str; 2]) -> Event {
    Event {
        key: EventKey(key.into()),
        league: LeagueKey("generated-league".into()),
        participants: teams.map(team).into(),
        interval: Interval::new(10_000, 20_000),
        status: EventStatus::Live,
        scores: None,
    }
}

fn option(channel: &str, event: Event) -> SportsOption {
    let interval = event.interval.unwrap();
    let option = WatchOption {
        event: event.key.clone(),
        channel: Identity {
            source: 1,
            incarnation: "generated-incarnation".into(),
            channel: channel.into(),
        },
        name: channel.into(),
        airing: interval,
        revision: "generated-airing".into(),
        status: WatchStatus::Confirmed,
    };
    SportsOption {
        proof: Some(LocalProof {
            dismissal: SportsDismissal {
                channel: ChannelRef {
                    source: SourceId(option.channel.source),
                    content: ContentId::from_stored(channel),
                },
                source_incarnation: option.channel.incarnation.clone(),
                event: event.key.0.clone(),
                revision: option.revision.clone(),
            },
            title: String::new(),
            airing: interval,
            event,
            fresh_until: Some(25_000),
            initially_confirmed: true,
        }),
        option,
        source_name: "Generated lineup".into(),
        canonical: None,
    }
}

#[test]
fn reversed_local_feeds_keep_scores_bound_to_team_identity() {
    let shown = game("generated-local", ["local-a", "local-b"]);
    let reversed = game("generated-local", ["local-b", "local-a"]);
    let primary = option("generated-primary", shown.clone());
    let alternate = option("generated-alternate", reversed);
    let identity = FixtureRef {
        provider: "generated-provider".into(),
        sport: "generated-sport".into(),
        league: "generated-league".into(),
        event: "generated-upstream".into(),
    };
    let mut imported = game("generated-fixture", ["fixture-a", "fixture-b"]);
    imported.scores = Some([23, 17]);
    let fixture = fixtures::FixtureRecord {
        identity: identity.clone(),
        event: imported,
        roles: Vec::new(),
        season: None,
        edition: None,
        broadcasts: Vec::new(),
        logos: Vec::new(),
    };
    let reviewed = |local, remote: [&str; 2]| {
        FixtureLinkApproval::new(
            identity.clone(),
            local,
            remote.map(|key| TeamKey(key.into())),
            "generated-review".into(),
        )
        .unwrap()
        .row
    };
    let projected = |alternate_review| {
        let mut snapshot = SportsSnapshot {
            events: vec![shown.clone()],
            options: vec![primary.clone(), alternate.clone()],
            fixture_approvals: vec![
                reviewed(&primary, ["fixture-a", "fixture-b"]),
                reviewed(&alternate, alternate_review),
            ],
            ..SportsSnapshot::default()
        };
        project(
            &mut snapshot,
            fixtures::FixtureSnapshot {
                records: vec![fixture.clone()],
                coverage: fixtures::FixtureCoverage::Complete,
                observed_at: Some(11_000),
            },
            11_000,
        );
        snapshot
    };

    let accepted = projected(["fixture-b", "fixture-a"]);
    assert_eq!(accepted.events.len(), 1);
    assert_eq!(accepted.events[0].key, shown.key);
    assert_eq!(accepted.events[0].scores, Some([23, 17]));

    let contradictory = projected(["fixture-a", "fixture-b"]);
    assert_eq!(contradictory.events.len(), 2);
    let local = contradictory
        .events
        .iter()
        .find(|event| event.key == shown.key)
        .unwrap();
    assert_eq!(local.scores, None);
}
