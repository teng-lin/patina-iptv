//! Optional generated fixture source for full-app setup and Search scenarios.

use std::sync::Arc;

use iptv_core::sports::{
    Event, EventKey, EventStatus, FixtureRef, Interval, LeagueKey, Team, TeamKey,
};
use iptv_runtime::Runtime;
use iptv_runtime::sports::fixtures::{FixtureCoverage, FixtureRecord, Role, SyntheticProvider};

pub(crate) fn install(runtime: &Runtime) -> bool {
    let fixtures = std::env::var("PATINA_TEST_SPORTS_FIXTURES").unwrap_or_default();
    match fixtures.as_str() {
        "unavailable" => {
            runtime.set_synthetic_sports_provider(Some(Arc::new(SyntheticProvider::new(
                Vec::new(),
                FixtureCoverage::Unknown,
            ))));
            return true;
        }
        "1" => {}
        _ => return false,
    }
    let now = crate::kit::clock::wall_unix();
    let teams = [
        ("Northport", "NP", "northport"),
        ("Lake City", "LC", "lake-city"),
    ];
    let league = LeagueKey("nba".to_owned());
    let fixture = FixtureRecord {
        identity: FixtureRef {
            provider: "synthetic".to_owned(),
            sport: "basketball".to_owned(),
            league: "nba".to_owned(),
            event: "setup-one".to_owned(),
        },
        event: Event {
            key: EventKey("synthetic/setup-one".to_owned()),
            league,
            participants: teams
                .into_iter()
                .map(|(name, initials, slug)| Team {
                    key: TeamKey(format!("nba/{slug}")),
                    name: name.to_owned(),
                    initials: initials.to_owned(),
                })
                .collect(),
            interval: Interval::new(now - 120, now + 2 * 3600),
            status: EventStatus::Live,
            scores: Some([29, 24]),
        },
        event_label: None,
        roles: vec![Role::Home, Role::Away],
        season: None,
        edition: None,
        broadcasts: Vec::new(),
        logos: Vec::new(),
        directory_logos: Vec::new(),
    };
    runtime.set_synthetic_sports_provider(Some(Arc::new(SyntheticProvider::new(
        vec![fixture],
        FixtureCoverage::Complete,
    ))));
    true
}
