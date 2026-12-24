//! Generated scoreboard and restore scenarios for league roster identities.
use super::{FixtureWindow, Interval, Namespace, TeamKey, normalize, parse_scoreboard_for};
use crate::sports::fixtures::espn;
use iptv_core::sports::LeagueKey;
use serde_json::json;

const NOW: i64 = 1_794_009_600;

#[test]
fn a_shared_roster_alias_stays_weak_on_a_thin_scoreboard() {
    use crate::sports::retrieval::{Match, NameEvidence, Retrieval};

    let scope = FixtureWindow::new(
        LeagueKey("nba".into()),
        Interval::new(NOW - 60, NOW + 86_400).unwrap(),
    )
    .unwrap();
    let date = chrono::DateTime::from_timestamp(NOW, 0)
        .unwrap()
        .to_rfc3339();
    let board = json!({"events": [{
        "id": "generated-thin-slate",
        "date": date,
        "status": {"type": {"state": "in"}},
        "competitions": [{
            "id": "generated-thin-slate",
            "competitors": [
                {"homeAway": "away", "team": {
                    "id": "a",
                    "displayName": "Briar Harbor Glimmers",
                    "shortDisplayName": "Briar Harbor",
                    "location": "Briar Harbor",
                    "name": "Harbor",
                    "abbreviation": "BHS"
                }},
                {"homeAway": "home", "team": {"id": "b", "displayName": "Lake City"}}
            ]
        }]
    }]});
    let data = serde_json::to_vec(&board).unwrap();
    let mut batch = parse_scoreboard_for(&data, &scope, espn::PROVIDER, false).unwrap();
    assert_eq!(batch.records.len(), 1);
    assert_eq!(
        batch.records[0].event.participants[0].key.0,
        "nba:briar-glimmers"
    );
    assert!(crate::sports::directory::team_from_name("nba", "Briar Harbor").is_none());
    batch.records[0].matchup_names[0].push("Sunweavers".into());
    let retrieval = Retrieval::new(&batch.records);
    let find =
        |title, description| retrieval.find(title, None, "", "Generated Arena", description, NOW);
    assert!(!matches!(
        retrieval.find(
            "NBA Basketball",
            Some("HD Harbor 4K vs Lake City"),
            "",
            "Generated Arena",
            None,
            NOW,
        ),
        Match::Unique(..)
    ));
    for subtitle in ["HD Harbor vs Lake City", "#5 HD Harbor vs Lake City"] {
        assert!(
            !matches!(
                retrieval.find(
                    "NBA: Briar Harbor Glimmers vs Lake City",
                    Some(subtitle),
                    "",
                    "Generated Arena",
                    None,
                    NOW,
                ),
                Match::Unique(..)
            ),
            "{subtitle}"
        );
    }
    assert!(matches!(
        find("NBA: Harbor vs Lake City", None),
        Match::Unique(_, NameEvidence::Title)
    ));
    let falsely_identified = [
        ("NBA: Briar Harbor vs Lake City", None),
        ("NBA: #5 Briar Harbor vs Lake City", None),
        (
            "NBA: Visiting Team vs Lake City",
            Some("Briar Harbor takes on Lake City"),
        ),
        ("NBA: Sunweavers vs Lake City", None),
        ("NBA: BHS vs Lake City", None),
    ]
    .into_iter()
    .filter_map(|(title, description)| {
        matches!(find(title, description), Match::Unique(..)).then_some(title)
    })
    .collect::<Vec<_>>();
    assert!(falsely_identified.is_empty(), "{falsely_identified:?}");
    assert!(matches!(
        find(
            "NBA: Visiting Team vs Lake City",
            Some("Briar Harbor Glimmers takes on Lake City")
        ),
        Match::Unique(_, NameEvidence::Description)
    ));
    assert!(matches!(
        find("NBA: Briar Harbor Glimmers vs Lake City", None),
        Match::Unique(_, NameEvidence::Title)
    ));
}

#[test]
fn overview_follows_use_the_same_provider_namespace_as_saved_teams() {
    use crate::sports::{
        SportsFollows,
        fixtures::{FixturePriority, FixtureScope},
    };

    let league = LeagueKey("ncaaf".into());
    let follows = SportsFollows {
        teams: [TeamKey::fixture("generated", "football", &league.0, "a")].into(),
        ..SportsFollows::default()
    };
    let scope = FixtureScope::Overview {
        score_league: None,
        follows: &follows,
    };
    assert!(matches!(
        scope.priority(&league),
        Some(FixturePriority::Followed)
    ));
}

#[test]
fn a_new_provider_directory_resolves_restored_team_keys_and_approvals() {
    use crate::{Ports, Runtime, model::DatabaseKey};
    use iptv_core::sports::{
        BrowsePreferences,
        leagues::{League, TeamKeyNamespace, TeamRoster, league},
    };
    use iptv_library::inspection::{
        ChannelRef, SportsDismissal, SportsFixtureApproval, SportsFixtureRef, SportsPreference,
    };
    use iptv_providers::{
        ContentId, SecretUrl,
        model::{M3uSourceConfig, Source, SourceConfig},
    };

    let before = League {
        roster: None,
        ..*league("ncaaf").unwrap()
    };
    let roster = TeamRoster {
        tsv: "a\tGenerated Northport\tGN\tnorthport\t\t\t2025\t2025\n\
              b\tGenerated Lake City\tGLC\tlake city\t\t\t2026",
        namespace: TeamKeyNamespace::ProviderId {
            provider: espn::PROVIDER,
            sport: "football",
        },
        season: Some(2026),
        expected_teams: 1,
        ambiguous_names: &[],
        legacy_guide_dismissals: false,
        local_markets: &[],
    };
    let after = League {
        roster: Some(roster),
        ..before
    };
    let scope = FixtureWindow::new(
        LeagueKey(before.key.into()),
        Interval::new(NOW - 60, NOW + 86_400).unwrap(),
    )
    .unwrap();
    let date = chrono::DateTime::from_timestamp(NOW, 0)
        .unwrap()
        .to_rfc3339();
    let game = json!({
        "id": "generated-fixture",
        "date": date,
        "status": {"type": {"state": "in"}},
        "competitions": [{
            "id": "generated-stadium",
            "competitors": [
                {"homeAway": "away", "score": 7, "team": {
                    "id": "a", "displayName": "Generated Lake City"
                }},
                {"homeAway": "home", "score": 12, "team": {
                    "id": "b", "displayName": "Generated Northport"
                }}
            ]
        }]
    });
    let fixture = |league| {
        normalize(
            "generated-fixture",
            &game,
            &game["competitions"][0],
            &scope,
            Namespace {
                league,
                provider: espn::PROVIDER,
            },
        )
        .unwrap()
    };
    let saved = fixture(&before);
    let [away, home] = &saved.event.participants[..] else {
        panic!("two generated teams");
    };
    assert_eq!(away.key.0, "fixture:espn:football:college-football:a");
    assert_eq!(home.key.0, "fixture:espn:football:college-football:b");
    let follow = SportsPreference::Team(away.key.0.clone());
    let preferences = BrowsePreferences {
        team_order: vec![home.key.clone(), away.key.clone()],
        hidden_teams: [(home.key.clone(), home.name.clone())].into(),
        ..BrowsePreferences::default()
    };

    let directory = tempfile::tempdir().unwrap();
    let original = directory.path().join("original");
    let restored = directory.path().join("restored");
    std::fs::create_dir(&restored).unwrap();
    let snapshot = restored.join("iptv.sqlite");
    let open = |path| {
        let owner = Runtime::new(Ports::new(path, |_| {
            Ok(DatabaseKey::from_bytes([0x96; 32]))
        }));
        owner.start_services();
        owner
    };
    let owner = open(original);
    let services = owner.services();
    let fixture_teams = [away.key.0.clone(), home.key.0.clone()];
    let saved_fixture = saved.identity.clone();
    let saved_follow = follow.clone();
    let saved_preferences = preferences.clone();
    let approval = services
        .block_on(services.call(move |store| {
            store.set_clock(|| NOW);
            let source = store.add_source(&Source {
                name: "Generated lineup".into(),
                config: SourceConfig::M3u(M3uSourceConfig {
                    location: SecretUrl::new("http://127.0.0.1/generated.m3u"),
                    user_agent: None,
                    referrer: None,
                    origin: None,
                }),
            })?;
            let approval = SportsFixtureApproval {
                fixture: SportsFixtureRef {
                    provider: saved_fixture.provider,
                    sport: saved_fixture.sport,
                    league: saved_fixture.league,
                    event: saved_fixture.event,
                },
                airing: SportsDismissal {
                    channel: ChannelRef {
                        source,
                        content: ContentId::from_stored("generated-station"),
                    },
                    source_incarnation: store.source_incarnation(source)?,
                    event: "generated-game".into(),
                    revision: "generated-airing".into(),
                },
                fixture_teams,
                review_revision: "generated-review".into(),
                persisted_at: NOW,
            };
            store.set_sports_follow(&saved_follow, true)?;
            store.save_sports_browse_preferences(&saved_preferences)?;
            store.replace_sports_fixture_approvals(std::slice::from_ref(&approval))?;
            store.snapshot_to(&snapshot)?;
            store.seal_snapshot(&snapshot)?;
            Ok(approval)
        }))
        .unwrap();

    let restored = open(restored);
    let services = restored.services();
    let (follows, browse, approvals) = services
        .block_on(services.call(|store| {
            Ok((
                store.sports_follows()?,
                store.sports_browse_preferences()?,
                store.sports_fixture_approvals()?,
            ))
        }))
        .unwrap();
    assert_eq!(follows, [follow]);
    assert_eq!(browse, preferences);
    let [review]: [_; 1] = approvals.try_into().unwrap();
    assert_eq!(review, approval);
    let current = fixture(&after);
    assert_eq!(current.event.scores, Some([7, 12]));
    assert_eq!(current.identity.event, review.fixture.event);
    for (team, approved_key) in current.event.participants.iter().zip(review.fixture_teams) {
        let entry = roster
            .entry_for_key(after.key, &TeamKey(approved_key))
            .unwrap();
        assert_eq!(roster.namespace.key(after.key, entry.key), team.key);
        assert_ne!(
            entry.name, team.name,
            "a provider label cannot rekey a team"
        );
    }
    assert_eq!(current, saved);
    assert!(roster.active_entries().all(|entry| entry.key != "a"));
    assert!(crate::sports::team_enabled(&away.key));
}
