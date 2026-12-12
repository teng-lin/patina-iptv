//! Optional generated fixture source for full-app setup and Search scenarios.

use std::sync::Arc;

use iptv_core::sports::{
    Event, EventKey, EventStatus, FixtureRef, Interval, LeagueKey, Team, TeamKey,
};
use iptv_runtime::Runtime;
use iptv_runtime::sports::fixtures::{FixtureCoverage, FixtureRecord, Role, SyntheticProvider};

pub(crate) fn install(runtime: &Runtime) {
    let fixtures = std::env::var("PATINA_TEST_SPORTS_FIXTURES").unwrap_or_default();
    if let Some(scenario) =
        super::sports_premier_league_fixture::PremierLeagueScenario::from_fixture_name(&fixtures)
    {
        runtime.set_synthetic_sports_provider(Some(
            super::sports_premier_league_fixture::fixture_provider(
                scenario,
                crate::kit::clock::wall_unix(),
            ),
        ));
        return;
    }
    match fixtures.as_str() {
        "unavailable" => {
            runtime.set_synthetic_sports_provider(Some(Arc::new(
                SyntheticProvider::new(Vec::new(), FixtureCoverage::Unknown)
                    .with_leagues([LeagueKey("nba".into())]),
            )));
            return;
        }
        "nba-journey" | "nba-journey-partial" => {
            let coverage = if fixtures == "nba-journey" {
                FixtureCoverage::Complete
            } else {
                FixtureCoverage::Partial
            };
            let now = crate::kit::clock::wall_unix();
            runtime.set_synthetic_sports_provider(Some(Arc::new(SyntheticProvider::new(
                super::sports_nba_fixture::records(now),
                coverage,
            ))));
            return;
        }
        "1" | "matchup-fit" | "postponed" => {}
        _ => return,
    }
    let now = crate::kit::clock::wall_unix();
    let teams = [
        ("Northport", "NP", "northport"),
        ("Lake City", "LC", "lake-city"),
    ];
    let status = if fixtures == "postponed" {
        EventStatus::Postponed
    } else {
        EventStatus::Live
    };
    let mut basketball = fixture("basketball", "nba", teams, now - 120, status);
    if fixtures == "matchup-fit" {
        for (team, (full, code, short)) in basketball.event.participants.iter_mut().zip([
            (
                "Southwestern Copper Valley Mountaineers",
                "SCVM",
                "Mountaineers",
            ),
            (
                "Northern Cascades Metropolitan Thunderbirds",
                "NCMT",
                "Thunderbirds",
            ),
        ]) {
            team.name = full.to_owned();
            team.initials = code.to_owned();
            team.short_name = Some(short.to_owned());
        }
    }
    let football = fixture(
        "football",
        "nfl",
        [
            ("Ridgefield", "RF", "ridgefield"),
            ("High Plains", "HP", "high-plains"),
        ],
        now + 12 * 3600,
        EventStatus::Scheduled,
    );
    let college = fixture(
        "football",
        "ncaaf",
        [
            ("Copper State", "CS", "copper-state"),
            ("Pine Tech", "PT", "pine-tech"),
        ],
        now + 25 * 3600,
        EventStatus::Scheduled,
    );
    let mut records = vec![basketball, football, college];
    if fixtures == "matchup-fit" {
        let mut postponed = fixture(
            "soccer",
            "premier-league",
            [
                ("West Halden Metropolitan Borough", "WHAL", "halden"),
                ("Waterside Victoria Association", "WAT", "waterside"),
            ],
            now + 28 * 60,
            EventStatus::Postponed,
        );
        for (team, short) in postponed
            .event
            .participants
            .iter_mut()
            .zip(["West Halden", "Waterside"])
        {
            team.short_name = Some(short.to_owned());
        }
        records.push(postponed);
    }
    runtime.set_synthetic_sports_provider(Some(Arc::new(SyntheticProvider::new(
        records,
        FixtureCoverage::Complete,
    ))));
}

fn fixture(
    sport: &str,
    league: &str,
    teams: [(&str, &str, &str); 2],
    start: i64,
    status: EventStatus,
) -> FixtureRecord {
    FixtureRecord {
        identity: FixtureRef {
            provider: "synthetic".to_owned(),
            sport: sport.to_owned(),
            league: league.to_owned(),
            event: format!("setup-{league}"),
        },
        event: Event {
            key: EventKey(format!("synthetic/setup-{league}")),
            league: LeagueKey(league.to_owned()),
            participants: teams
                .into_iter()
                .map(|(name, initials, slug)| Team {
                    key: TeamKey(format!("{league}/{slug}")),
                    name: name.to_owned(),
                    initials: initials.to_owned(),
                    short_name: None,
                })
                .collect(),
            interval: Interval::new(start, start + 2 * 3600),
            status,
            scores: (status == EventStatus::Live).then_some([29, 24]),
        },
        matchup_names: Vec::new(),
        matchup_abbreviations: Vec::new(),
        event_label: None,
        roles: vec![Role::Away, Role::Home],
        season: None,
        edition: None,
        broadcasts: Vec::new(),
        logos: Vec::new(),
        directory_logos: Vec::new(),
    }
}
