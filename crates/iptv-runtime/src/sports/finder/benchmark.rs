//! Compare the finder with the Sports projection's own channel order.
use super::*;
use crate::inspection::TimeWindow;
use crate::sports::mappings::FeedPlan;
use crate::sports::{finish_snapshot, fixtures, project_guide, retrieval::Retrieval};
use iptv_core::sports::{BroadcastOffer, FixtureRef, LeagueKey, WatchStatus};
use iptv_epg::Broadcast;
use iptv_library::SourceId;
use iptv_providers::ContentId;
use std::convert::Infallible;
use std::time::Instant;

/// 27 December 2026, 18:00 UTC.
pub(super) const FIRST_KICKOFF: i64 = 1_798_394_400;
const CASES: &str = include_str!("benchmark.txt");

pub(super) fn game(id: &str, away: &str, home: &str, minutes: i64, on: &[&str]) -> FixtureRecord {
    let start = FIRST_KICKOFF + minutes * MINUTE;
    FixtureRecord {
        identity: FixtureRef {
            provider: "espn".into(),
            sport: "football".into(),
            league: "nfl".into(),
            event: id.into(),
        },
        event: Event {
            key: iptv_core::sports::EventKey(format!("schedule:{id}")),
            league: LeagueKey("nfl".into()),
            participants: [away, home]
                .map(|name| directory::team_from_name("nfl", name).expect("a roster team"))
                .into(),
            interval: Interval::new(start, start + 195 * MINUTE),
            status: EventStatus::Scheduled,
            scores: None,
        },
        matchup_names: Vec::new(),
        matchup_abbreviations: Vec::new(),
        event_label: None,
        roles: vec![fixtures::Role::Away, fixtures::Role::Home],
        season: Some("2026".into()),
        edition: None,
        broadcasts: on
            .iter()
            .map(|network| BroadcastOffer {
                network: (*network).into(),
                affiliate: None,
                language: Some("en".into()),
                region: Some("National".into()),
            })
            .collect(),
        logos: Vec::new(),
        directory_logos: Vec::new(),
        completed_at: None,
    }
}

pub(super) struct Row<'a> {
    pub name: &'a str,
    pub group: &'a str,
    pub listings: &'a str,
}

pub(super) fn evidence(rows: &[Row<'_>], now: i64) -> SportsEvidence {
    let mut result = SportsEvidence {
        airings: Vec::new(),
        channels: Vec::new(),
        complete: true,
        stale: false,
        follows: Vec::new(),
    };
    for (index, row) in rows.iter().enumerate() {
        let key = ChannelRef {
            source: SourceId(1),
            content: ContentId::from_stored(format!("row-{index:05}")),
        };
        let mut occupied = Vec::new();
        for listing in row
            .listings
            .split(" ; ")
            .map(str::trim)
            .filter(|l| !l.is_empty())
        {
            let mut parts = listing.splitn(3, ':');
            let mut minutes = || -> i64 {
                FIRST_KICKOFF + MINUTE * parts.next().unwrap().parse::<i64>().unwrap()
            };
            let (from, to) = (minutes(), minutes());
            let text = parts.next().unwrap();
            let (text, mark) = text.split_once('!').unwrap_or((text, ""));
            let (text, category) = text.split_once('^').unwrap_or((text, ""));
            let (title, subtitle) = text
                .split_once('~')
                .map_or((text, None), |(a, b)| (a, Some(b)));
            occupied.push(TimeWindow { from, to });
            result.airings.push(SportsAiring {
                channel: key.clone(),
                source_incarnation: "one".into(),
                source_name: "Lineup".into(),
                channel_name: row.name.into(),
                station_name: Some(row.name.into()),
                station: None,
                station_verified: mark != "unverified",
                from,
                to,
                title: title.into(),
                sub_title: subtitle.map(Into::into),
                category: category.into(),
                description: None,
                explicit_end: true,
                overlap_trimmed: false,
                broadcast: match mark {
                    "live" => Broadcast::Live,
                    "replay" => Broadcast::PreviouslyShown,
                    _ => Broadcast::Unknown,
                },
                fresh_until: Some(if mark == "stale" {
                    now - 60
                } else {
                    now + 86_400
                }),
                revision: format!("{index}-{from}"),
            });
        }
        result.channels.push(SportsChannel {
            key,
            source_incarnation: "one".into(),
            source_name: "Lineup".into(),
            name: row.name.into(),
            station_name: Some(row.name.into()),
            epg_id: None,
            epg_name: None,
            group_name: Some(row.group.into()),
            unlisted: occupied.is_empty(),
            occupied,
        });
    }
    result
}

/// What Sports lists for a game today, in its order: channel and whether it is Confirmed.
fn previous(
    target: &FixtureRecord,
    records: &[FixtureRecord],
    mut evidence: SportsEvidence,
    now: i64,
) -> Vec<(String, bool)> {
    let kickoff = target.event.interval.unwrap();
    let window = Interval::new(kickoff.start() - 86_400, kickoff.end() + 86_400).unwrap();
    let observed = || {
        let mut all = fixtures::Observations::default();
        all.coverage
            .insert(LeagueKey("nfl".into()), fixtures::FixtureCoverage::Complete);
        all.records.extend(records.iter().cloned());
        all
    };
    let seen = observed();
    let retrieval = Retrieval::new(seen.fresh_records());
    evidence.airings.retain(|airing| {
        retrieval.retains_listing(
            &airing.title,
            airing.sub_title.as_deref(),
            &airing.category,
            airing.description.as_deref(),
            airing.from,
        )
    });
    let games = broadcasters::games(&seen, now);
    let (mut snapshot, hints) = project_guide(
        evidence,
        window,
        now,
        &retrieval,
        games,
        &FeedPlan::default(),
        |_| Ok::<_, Infallible>(false),
    )
    .unwrap();
    // The owner saves these links before it publishes a snapshot.
    snapshot.fixture_approvals =
        super::super::fixture_links::pending_automatic_approvals(&snapshot, &seen, now);
    finish_snapshot(&mut snapshot, observed(), hints, now);
    let event = snapshot
        .links
        .canonical(&target.event.key)
        .unwrap_or(&target.event.key)
        .clone();
    snapshot
        .options
        .iter()
        .filter(|choice| choice.option.event == event)
        .filter(|choice| {
            matches!(
                choice.option.status,
                WatchStatus::Confirmed | WatchStatus::Possible | WatchStatus::Stale
            )
        })
        .map(|choice| {
            (
                choice.option.name.clone(),
                choice.option.status == WatchStatus::Confirmed,
            )
        })
        .collect()
}

#[derive(Default, Debug, PartialEq, Eq)]
struct Score {
    answerable: usize,
    first: usize,
    top_three: usize,
    /// First channel is wrong and shown as reliable.
    wrong_confident: usize,
    /// First channel is wrong at any strength.
    wrong_first: usize,
    unanswerable: usize,
    abstained_rightly: usize,
    abstained_wrongly: usize,
}

impl Score {
    /// `found` holds each channel's label and whether the answer presents it as reliable.
    fn add(&mut self, answerable: bool, found: &[(bool, bool)]) {
        if answerable {
            self.answerable += 1;
            self.first += usize::from(found.first().is_some_and(|(right, _)| *right));
            self.top_three += usize::from(found.iter().take(3).any(|(right, _)| *right));
            self.abstained_wrongly += usize::from(found.is_empty());
        } else {
            self.unanswerable += 1;
            self.abstained_rightly += usize::from(found.is_empty());
        }
        if let Some((false, confident)) = found.first() {
            self.wrong_first += 1;
            self.wrong_confident += usize::from(*confident);
        }
    }
}

pub(super) fn schedule() -> Vec<FixtureRecord> {
    CASES
        .lines()
        .filter_map(|line| line.strip_prefix("game "))
        .map(|line| {
            let fields: Vec<_> = line.split('|').map(str::trim).collect();
            let [id, away, home, minutes, on] = fields[..] else {
                panic!("bad game {line}");
            };
            let on: Vec<_> = on.split(", ").collect();
            game(id, away, home, minutes.parse().unwrap(), &on)
        })
        .collect()
}

fn row(line: &str) -> Row<'_> {
    let mut fields = line.splitn(3, '|').map(str::trim);
    Row {
        name: fields.next().unwrap(),
        group: fields.next().unwrap(),
        listings: fields.next().unwrap_or_default(),
    }
}

/// Score every case. `alter` can break the answer, to show that the scores notice.
fn run(alter: impl Fn(&mut Answer)) -> (Score, Score, Vec<String>) {
    let records = schedule();
    let shared: Vec<_> = CASES
        .lines()
        .filter_map(|line| line.strip_prefix("all "))
        .collect();
    let (mut old, mut new) = (Score::default(), Score::default());
    let mut failures = Vec::new();
    let mut ids = BTreeSet::new();
    for block in CASES.split("\ncase ").skip(1) {
        let mut lines = block.lines().filter(|line| !line.trim().is_empty());
        let head: Vec<_> = lines.next().unwrap().split('|').map(str::trim).collect();
        let [id, first, second, expected] = head[..] else {
            panic!("bad case {head:?}");
        };
        assert!(ids.insert(id), "case {id} appears twice");
        let labeled: Vec<_> = lines
            .map(|line| match line.split_at(2) {
                ("+ ", rest) => (true, row(rest)),
                ("- ", rest) => (false, row(rest)),
                _ => panic!("bad row in {id}: {line}"),
            })
            .collect();
        let answerable = match expected {
            "answer" => true,
            "abstain" => false,
            _ => panic!("bad label in {id}"),
        };
        assert_eq!(answerable, labeled.iter().any(|(right, _)| *right), "{id}");
        let right: BTreeSet<_> = labeled
            .iter()
            .filter(|(right, _)| *right)
            .map(|(_, row)| row.name.to_owned())
            .collect();
        let rows: Vec<_> = shared
            .iter()
            .map(|line| row(line))
            .chain(labeled.into_iter().map(|(_, row)| row))
            .collect();
        let query = GameQuery {
            teams: [first, second],
            league: Some("nfl"),
            day: None,
        };
        let early = FIRST_KICKOFF - 60;
        let target = fixture(&query, &records, early).ok();
        let now = target
            .and_then(|record| record.event.interval)
            .map_or(early, |slot| slot.start() + 60);
        let viewer = Viewer {
            rules: &BTreeMap::new(),
            resolver: &Resolver::default(),
        };
        let mut answer = find(&query, &records, &evidence(&rows, now), viewer, now);
        alter(&mut answer);
        let found: Vec<_> = answer
            .channels
            .iter()
            .map(|found| (right.contains(&found.name), found.tier <= Tier::Likely))
            .collect();
        let before = new.first + new.abstained_rightly;
        new.add(answerable, &found);
        if new.first + new.abstained_rightly == before {
            failures.push(format!(
                "{id}: {:?} {:?}",
                answer.channels, answer.abstained
            ));
        }
        // Sports has no search by team names, so it gets the fixture for free.
        let found: Vec<_> = target
            .map(|target| previous(target, &records, evidence(&rows, now), now))
            .unwrap_or_default()
            .into_iter()
            .map(|(name, confirmed)| (right.contains(&name), confirmed))
            .collect();
        old.add(answerable, &found);
    }
    (old, new, failures)
}

#[test]
fn labeled_lineups_compare_the_finder_with_the_sports_order() {
    let (old, new, failures) = run(|_| {});
    println!("before {old:?}\nafter  {new:?}\n{}", failures.join("\n"));
    assert_eq!(failures, Vec::<String>::new());
    assert_eq!(new.wrong_confident, 0);
}

/// Timed by hand: `cargo test --release -p iptv-runtime --lib finder::benchmark -- --nocapture`.
#[test]
fn a_large_lineup_gives_the_same_answer_as_a_small_one() {
    // The full size is for the release timing. A debug run checks the answer.
    const SCALE: usize = if cfg!(debug_assertions) { 20 } else { 1 };
    const CHANNELS: usize = 7_000 / SCALE;
    const PROGRAMMES: usize = 250_000 / SCALE;
    const CARRIER: usize = CHANNELS / 20 * 10;
    let records = schedule();
    let names: Vec<_> = (0..CHANNELS)
        .map(|n| match n % 10 {
            0 => format!(
                "US: CBS - ID - TOWN {n} (K{}{}{})",
                letter(n),
                letter(n / 26),
                letter(n / 676)
            ),
            1 => format!(
                "US: FOX - ME - TOWN {n} (W{}{}{})",
                letter(n),
                letter(n / 26),
                letter(n / 676)
            ),
            2 => format!("NFL {n}: Falcons @ Panthers"),
            _ => format!("Channel {n} HD"),
        })
        .collect();
    let per_channel = PROGRAMMES / CHANNELS + 1;
    let listings: Vec<_> = (0..CHANNELS)
        .map(|n| {
            (0..per_channel)
                .map(|at| {
                    let from = (at as i64 - 18) * 195;
                    let title = match n % 10 {
                        0 | 1 if at == 18 && n != CARRIER => {
                            "NFL Football: Patriots at Jets^Sports"
                        }
                        0 if at == 18 => "NFL Football: Browns at Ravens^Sports",
                        3 if at % 4 == 0 => "NHL Hockey: Rangers at Bruins^Sports",
                        _ => "Daily Programme^Series",
                    };
                    format!("{from}:{}:{title}", from + 195)
                })
                .collect::<Vec<_>>()
                .join(" ; ")
        })
        .collect();
    let rows: Vec<_> = names
        .iter()
        .zip(&listings)
        .map(|(name, listings)| Row {
            name,
            group: "Mixed",
            listings,
        })
        .collect();
    let now = FIRST_KICKOFF + 60;
    let lineup = evidence(&rows, now);
    assert!(lineup.channels.len() == CHANNELS && lineup.airings.len() >= PROGRAMMES);
    let query = GameQuery {
        teams: ["Browns", "Ravens"],
        league: Some("nfl"),
        day: None,
    };
    let viewer = Viewer {
        rules: &BTreeMap::new(),
        resolver: &Resolver::default(),
    };
    let start = Instant::now();
    let answer = find(&query, &records, &lineup, viewer, now);
    let new = start.elapsed();
    let start = Instant::now();
    let old = previous(&records[0], &records, lineup, now);
    println!(
        "PROBE channels={CHANNELS} programmes={} after={new:?} before={:?} (before listed {})",
        CHANNELS * per_channel,
        start.elapsed(),
        old.len()
    );
    assert_eq!(answer.channels.len(), 1);
    assert_eq!(answer.channels[0].name, names[CARRIER]);
}

fn letter(n: usize) -> char {
    char::from(b'A' + u8::try_from(n % 26).unwrap())
}

#[test]
fn the_score_notices_a_wrong_order_and_a_missing_abstention() {
    let (_, right, _) = run(|_| {});
    let (_, silent, _) = run(|answer| answer.channels.clear());
    assert_eq!(
        (silent.first, silent.abstained_wrongly),
        (0, right.answerable)
    );
    let (_, padded, _) = run(|answer| {
        answer.channels.insert(
            0,
            RankedChannel {
                channel: Identity {
                    source: 1,
                    incarnation: "one".into(),
                    channel: "wrong".into(),
                },
                name: "Wrong".into(),
                tier: Tier::Likely,
                reasons: Vec::new(),
            },
        );
    });
    assert_eq!((padded.first, padded.abstained_rightly), (0, 0));
    assert_eq!(
        padded.wrong_confident,
        padded.answerable + padded.unanswerable
    );
}
