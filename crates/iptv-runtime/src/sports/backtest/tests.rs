use iptv_core::sports::profile::{AiringFlags, ValidatedProfile};
use iptv_core::sports::{Team, leagues::matchup_for};

use super::*;

fn profile() -> BoundProfile {
    ValidatedProfile::from_json(br#"{"schema":0,"rules":[
        {"id":"title","origin":"user","action":{"kind":"title","pattern":"(?<away>.+) @ (?<home>.+)"}},
        {"id":"class","origin":"user","action":{"kind":"channel_class","class":"team","pattern":".+"}},
        {"id":"unused","origin":"assistant","action":{"kind":"unmarked_replay"}}
    ]}"#)
        .unwrap()
        .bind(7, "demo-v1")
        .unwrap()
}

fn fixture(league: &LeagueKey, id: &str, kickoff: i64, teams: [&TeamKey; 2]) -> Event {
    Event {
        key: EventKey(id.into()),
        league: league.clone(),
        participants: teams
            .into_iter()
            .map(|key| Team {
                key: key.clone(),
                name: key.0.clone(),
                initials: String::new(),
                short_name: None,
            })
            .collect(),
        interval: Interval::new(kickoff, kickoff + 3_600),
        status: EventStatus::Scheduled,
        scores: None,
    }
}

fn claim(kickoff: i64, rule_ids: &[&str]) -> AiringClaim {
    AiringClaim {
        kickoff: Some(kickoff),
        rule_ids: rule_ids.iter().map(|&id| id.to_owned()).collect(),
        ..Default::default()
    }
}

#[test]
fn computes_exclusive_rule_outcomes_and_distinct_source_coverage() {
    let profile = profile();
    let league = LeagueKey("demo-league".into());
    let [north, lake, bay, red] =
        ["demo:north", "demo:lake", "demo:bay", "demo:red"].map(|name| TeamKey(name.into()));
    let id = Identity {
        source: 7,
        incarnation: "demo-v1".into(),
        channel: "demo-channel".into(),
    };
    let another_channel = Identity {
        channel: "demo-channel-2".into(),
        ..id.clone()
    };
    let other_playlist = Identity {
        source: 8,
        ..id.clone()
    };
    let other_incarnation = Identity {
        incarnation: "demo-v2".into(),
        ..id.clone()
    };
    let first = fixture(&league, "demo-1", 5_000, [&north, &lake]);
    let second = fixture(&league, "demo-2", 10_000, [&bay, &red]);
    let third = fixture(&league, "demo-3", 10_900, [&bay, &red]);
    let fourth = fixture(&league, "demo-4", 14_000, [&north, &red]);
    let canceled = Event {
        status: EventStatus::Canceled,
        ..fixture(&league, "demo-cancelled", 5_000, [&north, &lake])
    };
    let not_a_match = Event {
        participants: Vec::new(),
        ..fixture(&league, "demo-race", 5_000, [&north, &lake])
    };
    let clipped_fixture = fixture(&league, "demo-edge", 899, [&north, &red]);
    let covered = BTreeMap::from([(league.clone(), Interval::new(0, 25_000).unwrap())]);
    let fixtures = [
        first.clone(),
        first,
        second,
        third,
        fourth,
        canceled,
        not_a_match,
        clipped_fixture,
    ];
    let schedule = BacktestSchedule {
        window: Interval::new(0, 20_000).unwrap(),
        covered: &covered,
        fixtures: &fixtures,
    };
    let explained = claim(5_900, &["title", "class", "title", "not-local"]);
    let simulcast = claim(5_000, &["title"]);
    let ambiguity = claim(10_900, &["title"]);
    let fourth_claim = claim(14_000, &["title"]);
    let no_fixture = claim(6_000, &["title"]);
    let live_far = AiringClaim {
        flags: AiringFlags {
            live: true,
            ..Default::default()
        },
        ..claim(7_000, &["title"])
    };
    let wrong_team = AiringClaim {
        channel_class: ChannelClass::Team,
        ..claim(5_000, &["class"])
    };
    let replay = AiringClaim {
        flags: AiringFlags {
            replay: true,
            ..Default::default()
        },
        ..claim(5_000, &["title"])
    };
    let filler = AiringClaim {
        flags: AiringFlags {
            filler: true,
            ..Default::default()
        },
        ..claim(9_500, &["title"])
    };
    let clipped = claim(899, &["title"]);
    let plain_late = claim(7_000, &["title"]);
    let unresolved = LeagueKey("demo-uncovered".into());
    let listing = |listed_start, claim, teams| BacktestClaim {
        listed_start,
        published_interval: None,
        channel: &id,
        claim,
        league: Some(&league),
        participants: Some(teams),
        channel_team: None,
    };

    let result = evaluate(
        &profile,
        schedule,
        [
            listing(5_900, &explained, [&lake, &north]),
            BacktestClaim {
                channel: &another_channel,
                ..listing(5_000, &simulcast, [&north, &lake])
            },
            listing(10_900, &ambiguity, [&bay, &red]),
            listing(14_000, &fourth_claim, [&north, &red]),
            listing(6_000, &no_fixture, [&north, &bay]),
            listing(7_000, &live_far, [&north, &lake]),
            BacktestClaim {
                channel_team: Some(&bay),
                ..listing(5_000, &wrong_team, [&north, &lake])
            },
            listing(5_000, &replay, [&north, &lake]),
            listing(9_500, &filler, [&bay, &red]),
            listing(899, &clipped, [&north, &red]),
            listing(7_000, &plain_late, [&north, &lake]),
            BacktestClaim {
                league: Some(&unresolved),
                ..listing(6_000, &no_fixture, [&north, &bay])
            },
            BacktestClaim {
                channel: &other_playlist,
                ..listing(6_000, &no_fixture, [&north, &bay])
            },
            BacktestClaim {
                channel: &other_incarnation,
                ..listing(6_000, &no_fixture, [&north, &bay])
            },
            listing(20_000, &no_fixture, [&north, &bay]),
        ],
    );
    let coverage = FixtureCoverage {
        explained: 2,
        eligible: 4,
    };
    assert_eq!(
        result,
        SourceBacktest {
            source: SourceId(7),
            source_incarnation: "demo-v1".into(),
            report: BacktestReport {
                rules: vec![
                    RuleBacktest {
                        rule_id: "title".into(),
                        explained: 3,
                        contradicted: 3,
                        ambiguous: 1,
                        coverage,
                    },
                    RuleBacktest {
                        rule_id: "class".into(),
                        explained: 1,
                        contradicted: 1,
                        ambiguous: 0,
                        coverage: FixtureCoverage {
                            explained: 1,
                            eligible: 4,
                        },
                    },
                    RuleBacktest {
                        rule_id: "unused".into(),
                        explained: 0,
                        contradicted: 0,
                        ambiguous: 0,
                        coverage: FixtureCoverage {
                            explained: 0,
                            eligible: 4,
                        },
                    },
                ]
            },
            coverage,
            unresolved_airings: 7,
            unexplained_fixtures: vec![EventKey("demo-2".into()), EventKey("demo-3".into())],
        }
    );

    // The new guide format still looks like sports to the runtime, but the profile
    // extracts no matchup or kickoff. The source has two airings to investigate.
    let broken_claim = AiringClaim::default();
    let format_break = evaluate(
        &profile,
        schedule,
        [5_000, 14_000].map(|listed_start| BacktestClaim {
            channel: &id,
            listed_start,
            published_interval: None,
            claim: &broken_claim,
            league: Some(&league),
            participants: None,
            channel_team: None,
        }),
    );
    assert_eq!(format_break.unresolved_airings, 2);
    assert_eq!(
        format_break.coverage,
        FixtureCoverage {
            explained: 0,
            eligible: 4,
        }
    );
    assert_eq!(
        format_break.unexplained_fixtures,
        ["demo-1", "demo-2", "demo-3", "demo-4"].map(|key| EventKey(key.into())),
    );
    assert!(format_break.report.rules.iter().all(|row| {
        row.explained == 0
            && row.contradicted == 0
            && row.ambiguous == 0
            && row.coverage == format_break.coverage
    }));

    // Independent fixture evidence can explain a listing without giving credit
    // to any profile rule when the generic engine supplied the participants.
    let generic_claim = claim(5_000, &[]);
    let generic = evaluate(
        &profile,
        schedule,
        [listing(5_000, &generic_claim, [&north, &lake])],
    );
    assert_eq!(generic.coverage.explained, 1);
    assert_eq!(generic.unresolved_airings, 0);
    assert!(generic.report.rules.iter().all(|row| row.explained == 0));

    let stale = evaluate(
        &profile,
        BacktestSchedule {
            covered: &BTreeMap::new(),
            ..schedule
        },
        [listing(5_900, &explained, [&lake, &north])],
    );
    assert_eq!(stale.coverage, FixtureCoverage::default());
    assert_eq!(stale.unresolved_airings, 1);
    assert!(stale.unexplained_fixtures.is_empty());
    assert!(
        stale
            .report
            .rules
            .iter()
            .all(|row| { row.explained == 0 && row.contradicted == 0 && row.ambiguous == 0 })
    );
}

/// Both directions of the half-hour tolerance: a 12:00 listing explains a
/// 12:25 kickoff; a 12:27 kickoff is only counted where a listing from
/// 12:00 on could be seen, and a 12:00 one from 11:45 on.
#[test]
fn the_half_hour_tolerance_bounds_both_directions() {
    let noon = 1_765_540_800;
    assert_eq!(noon % 1_800, 0);
    let wide = Interval::new(noon - 3_600, noon + 3_600).unwrap();
    let timing = matchup_for("nfl").timing;
    let listings_covered = |covered: Interval, kickoff| {
        timing
            .listing_bounds(kickoff)
            .is_some_and(|(first, last)| covered.contains(first) && covered.contains(last))
    };
    assert_eq!(
        timing.kickoff_bounds(noon, None),
        Some((noon - 15 * 60, noon + 30 * 60 - 1))
    );
    assert_eq!(
        timing.kickoff_bounds(noon + 5 * 60, None),
        Some((noon - 10 * 60, noon + 20 * 60))
    );
    let until_sixteen_past = Interval::new(noon - 900, noon + 960).unwrap();
    assert!(!super::eligible_kickoff(
        timing,
        wide,
        until_sixteen_past,
        noon
    ));
    let whole_half_hour = Interval::new(noon - 1_800, noon + 1_801).unwrap();
    assert!(super::eligible_kickoff(timing, wide, whole_half_hour, noon));
    let from_ten_past = Interval::new(noon + 10 * 60, noon + 3_600).unwrap();
    assert!(!listings_covered(from_ten_past, noon + 27 * 60));
    assert!(listings_covered(wide, noon + 27 * 60));
    let from_quarter_to = Interval::new(noon - 15 * 60, noon + 3_600).unwrap();
    assert!(listings_covered(from_quarter_to, noon));
    let from_ten_to = Interval::new(noon - 10 * 60, noon + 3_600).unwrap();
    assert!(!listings_covered(from_ten_to, noon));
    assert!(listings_covered(from_ten_to, noon + 10 * 60));
}
#[test]
fn a_half_hour_floor_below_the_timestamp_range_is_uncovered() {
    let covered = Interval::new(i64::MIN, i64::MIN + 4_000).unwrap();
    let timing = matchup_for("nfl").timing;
    assert_eq!(timing.listing_bounds(i64::MIN), None);
    assert!(
        timing
            .listing_bounds(i64::MIN + 1_800)
            .is_some_and(|(first, last)| covered.contains(first) && covered.contains(last))
    );
}

#[test]
fn eligible_fixtures_require_coverage_for_the_full_attribution_horizon() {
    let noon = 1_765_540_800;
    let league = LeagueKey("demo-league".into());
    let teams = ["demo:north", "demo:lake"].map(|id| TeamKey(id.into()));
    let pair = [&teams[0], &teams[1]];
    let fixtures = [fixture(&league, "demo-game", noon + 25 * 60, pair)];
    let channel = Identity {
        source: 7,
        incarnation: "demo-v1".into(),
        channel: "demo-channel".into(),
    };
    let listing = noon + 35 * 60;
    let claim = claim(listing, &["title"]);
    let score = |start, end| {
        let covered = BTreeMap::from([(league.clone(), Interval::new(start, end).unwrap())]);
        evaluate(
            &profile(),
            BacktestSchedule {
                window: Interval::new(noon, noon + 3_600).unwrap(),
                covered: &covered,
                fixtures: &fixtures,
            },
            [BacktestClaim {
                channel: &channel,
                listed_start: listing,
                published_interval: None,
                claim: &claim,
                league: Some(&league),
                participants: Some(pair),
                channel_team: None,
            }],
        )
    };

    let incomplete = score(noon, noon + 41 * 60);
    assert_eq!(incomplete.coverage, FixtureCoverage::default());
    assert!(incomplete.unexplained_fixtures.is_empty());
    assert_eq!(incomplete.unresolved_airings, 1);

    // A 12:30 listing could also explain the fixture, so its competing
    // kickoff range needs to include the last second before 13:00.
    assert_eq!(score(noon - 15 * 60, noon + 3_599).coverage.eligible, 0);
    let full = score(noon - 15 * 60, noon + 3_600);
    assert_eq!(
        full.coverage,
        FixtureCoverage {
            eligible: 1,
            explained: 1,
        }
    );
    assert_eq!(full.unresolved_airings, 0);
}

#[cfg(feature = "native")]
#[test]
fn report_lead_in_can_explain_a_game_without_counting_other_early_airings() {
    let profile = profile();
    let league = LeagueKey("demo-league".into());
    let [north, lake, bay] = ["demo:north", "demo:lake", "demo:bay"].map(|id| TeamKey(id.into()));
    let fixtures = [fixture(&league, "demo-game", 5_400, [&north, &lake])];
    let covered = BTreeMap::from([(league.clone(), Interval::new(3_200, 16_000).unwrap())]);
    let schedule = BacktestSchedule {
        window: Interval::new(5_000, 15_000).unwrap(),
        covered: &covered,
        fixtures: &fixtures,
    };
    let channel = Identity {
        source: 7,
        incarnation: "demo-v1".into(),
        channel: "demo-channel".into(),
    };
    let claim = claim(4_800, &[]);
    let listings = [[&north, &lake], [&north, &bay]].map(|pair| BacktestClaim {
        channel: &channel,
        listed_start: 4_800,
        published_interval: None,
        claim: &claim,
        league: Some(&league),
        participants: Some(pair),
        channel_team: None,
    });
    assert_eq!(evaluate(&profile, schedule, listings).coverage.explained, 0);
    let report = evaluate_report(
        &profile,
        schedule,
        listings,
        &EventLinks::default(),
        crate::sports::league_timing,
    );
    assert_eq!(
        report.coverage,
        FixtureCoverage {
            eligible: 1,
            explained: 1
        }
    );
    assert_eq!(report.unresolved_airings, 0);
}

/// A listing on the hour fits a kickoff 25 minutes later, so the report's
/// lead-in reaches back a half hour: a 12:00 listing explains a 12:25 game
/// in a window that starts at 12:20.
#[cfg(feature = "native")]
#[test]
fn report_lead_in_reaches_back_a_half_hour() {
    let noon = 1_765_540_800;
    let profile = profile();
    let league = LeagueKey("demo-league".into());
    let [north, lake] = ["demo:north", "demo:lake"].map(|id| TeamKey(id.into()));
    let fixtures = [fixture(
        &league,
        "demo-game",
        noon + 25 * 60,
        [&north, &lake],
    )];
    let covered = BTreeMap::from([(
        league.clone(),
        Interval::new(noon - 3_600, noon + 7_200).unwrap(),
    )]);
    let schedule = BacktestSchedule {
        window: Interval::new(noon + 20 * 60, noon + 3_600).unwrap(),
        covered: &covered,
        fixtures: &fixtures,
    };
    let channel = Identity {
        source: 7,
        incarnation: "demo-v1".into(),
        channel: "demo-channel".into(),
    };
    let claim = claim(noon, &[]);
    let listings = [BacktestClaim {
        channel: &channel,
        listed_start: noon,
        published_interval: None,
        claim: &claim,
        league: Some(&league),
        participants: Some([&north, &lake]),
        channel_team: None,
    }];
    let report = evaluate_report(
        &profile,
        schedule,
        listings,
        &EventLinks::default(),
        crate::sports::league_timing,
    );
    assert_eq!(
        report.coverage,
        FixtureCoverage {
            eligible: 1,
            explained: 1
        }
    );
}
