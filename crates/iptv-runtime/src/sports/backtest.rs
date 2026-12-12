//! Evaluate rule support against a fresh local schedule snapshot for one source.

use std::collections::{BTreeMap, BTreeSet};

use iptv_core::live::Identity;
use iptv_core::sports::profile::{
    AiringClaim, BacktestReport, BoundProfile, ChannelClass, FixtureCoverage, KickoffTiming,
    RuleBacktest,
};
use iptv_core::sports::{
    Event, EventKey, EventStatus, Interval, LeagueKey, TeamKey, identity::EventLinks,
};
use iptv_library::SourceId;

type Pair<'a> = [&'a TeamKey; 2];
type Kickoffs<'a> = Vec<(i64, &'a EventKey)>;

/// The runtime's coherent fixture observations and their schedule coverage.
#[derive(Clone, Copy, Debug)]
pub struct BacktestSchedule<'a> {
    /// Window reported to the user. Provide coverage beyond its edges to score
    /// fixtures there when the full kickoff tolerance crosses the report boundary.
    pub window: Interval,
    /// Time ranges with complete, fresh fixture coverage by league in this snapshot.
    pub covered: &'a BTreeMap<LeagueKey, Interval>,
    /// Independently normalized fixtures from the same fresh schedule as `covered`.
    pub fixtures: &'a [Event],
}

/// One fresh, eligible listing that plausibly carries live sports before interpreting the profile.
/// The runtime supplies a listing even when interpretation yields no participants or rule IDs.
#[derive(Clone, Copy, Debug)]
pub struct BacktestClaim<'a> {
    /// Exact local channel identity in the evaluated guide snapshot.
    pub channel: &'a Identity,
    /// Published guide start in UTC, before profile time corrections.
    pub listed_start: i64,
    /// Original interval if the guide published a trustworthy stop.
    pub published_interval: Option<Interval>,
    /// The interpretation and its contributing rule IDs, including any aliases used.
    pub claim: &'a AiringClaim,
    /// Independently resolved league, when unique.
    pub league: Option<&'a LeagueKey>,
    /// The resolved, distinct participants, when both are known.
    pub participants: Option<Pair<'a>>,
    /// Canonical team independently established for a dedicated team channel.
    pub channel_team: Option<&'a TeamKey>,
}

/// Local diagnostics for a single source and snapshot. Recompute after either input refreshes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceBacktest {
    /// Playlist whose guide listings and profile were evaluated.
    pub source: SourceId,
    /// Scope to check before publishing if the source was recreated during evaluation.
    pub source_incarnation: String,
    /// One row for each profile rule in document order.
    pub report: BacktestReport,
    /// Schedule-wide coverage used for the source's local trend.
    pub coverage: FixtureCoverage,
    /// Plausible sports listings without a unique explanation, excluding filler and replay.
    pub unresolved_airings: u32,
    /// Evaluable schedule fixtures without an explained listing. A source may omit these games.
    pub unexplained_fixtures: Vec<EventKey>,
}

enum Outcome<'a> {
    Explained(&'a EventKey),
    Contradicted,
    Ambiguous,
}

#[derive(Default)]
struct RuleCounts<'a> {
    explained: u32,
    contradicted: u32,
    ambiguous: u32,
    fixtures: BTreeSet<&'a EventKey>,
}

impl<'a> RuleCounts<'a> {
    fn record(&mut self, outcome: &Outcome<'a>, eligible: &BTreeSet<&EventKey>) {
        let count = match outcome {
            Outcome::Explained(event) => {
                if eligible.contains(event) {
                    self.fixtures.insert(event);
                }
                &mut self.explained
            }
            Outcome::Contradicted => &mut self.contradicted,
            Outcome::Ambiguous => &mut self.ambiguous,
        };
        *count = count.saturating_add(1);
    }
}

/// Score a profile against one runtime publication, with each eligible listing supplied once.
/// The coverage denominator includes every evaluable two-team fixture in the window.
/// Missing fixture coverage produces no rule support. Explicit replays and filler are
/// outside this first-run backtest. An unmarked claim is contradicted if the covered
/// schedule has no matching fixture within kickoff tolerance. These diagnostics carry
/// no playback authority.
pub fn evaluate<'a>(
    profile: &BoundProfile,
    schedule: BacktestSchedule<'_>,
    claims: impl IntoIterator<Item = BacktestClaim<'a>>,
) -> SourceBacktest {
    evaluate_scope(profile, schedule, claims, None, super::league_timing)
}

// A report counts a short lead-in only if it explains an in-window fixture.
#[cfg(feature = "native")]
pub(super) fn evaluate_report<'a>(
    profile: &BoundProfile,
    schedule: BacktestSchedule<'_>,
    claims: impl IntoIterator<Item = BacktestClaim<'a>>,
    links: &EventLinks,
    timing_for: impl Fn(&str) -> KickoffTiming,
) -> SourceBacktest {
    evaluate_scope(profile, schedule, claims, Some(links), timing_for)
}

fn evaluate_scope<'a>(
    profile: &BoundProfile,
    schedule: BacktestSchedule<'_>,
    claims: impl IntoIterator<Item = BacktestClaim<'a>>,
    report_links: Option<&EventLinks>,
    timing_for: impl Fn(&str) -> KickoffTiming,
) -> SourceBacktest {
    let mut eligible = BTreeSet::new();
    let mut index = BTreeMap::<(&LeagueKey, Pair<'_>), Kickoffs<'_>>::new();
    for fixture in schedule.fixtures {
        let (Some(covered), Some(kickoff), [first, second]) = (
            schedule.covered.get(&fixture.league),
            known_kickoff(fixture),
            fixture.participants.as_slice(),
        ) else {
            continue;
        };
        let Some(pair) = distinct_pair([&first.key, &second.key]) else {
            continue;
        };
        if !covered.contains(kickoff) {
            continue;
        }
        let key = report_links
            .and_then(|links| links.canonical(&fixture.key))
            .unwrap_or(&fixture.key);
        if eligible_kickoff(
            timing_for(&fixture.league.0),
            schedule.window,
            *covered,
            kickoff,
        ) {
            eligible.insert(key);
        }
        index
            .entry((&fixture.league, pair))
            .or_default()
            .push((kickoff, key));
    }
    for kickoffs in index.values_mut() {
        kickoffs.sort_unstable();
        kickoffs.dedup();
    }

    let rule_indices: BTreeMap<_, _> = profile
        .rule_ids()
        .enumerate()
        .map(|(i, id)| (id, i))
        .collect();
    let mut counts: Vec<_> = profile.rule_ids().map(|_| RuleCounts::default()).collect();
    let mut found = BTreeSet::new();
    let mut unresolved_airings = 0u32;
    for listing in claims {
        let in_window = schedule.window.contains(listing.listed_start);
        let in_lead = report_links.is_some()
            && listing.league.is_some_and(|league| {
                let start = schedule.window.start();
                let padding = timing_for(&league.0).lead_padding();
                (start.saturating_sub(padding)..start).contains(&listing.listed_start)
            });
        if !profile.contains_channel(listing.channel)
            || !(in_window || in_lead)
            || listing.claim.flags.filler
            || listing.claim.flags.replay
        {
            continue;
        }
        let outcome = outcome(
            listing,
            &schedule,
            &index,
            report_links.is_some(),
            &timing_for,
        );
        match &outcome {
            Some(Outcome::Explained(event)) => {
                if eligible.contains(event) {
                    found.insert(*event);
                }
            }
            _ if in_window => unresolved_airings = unresolved_airings.saturating_add(1),
            _ => {}
        }
        let Some(outcome) = outcome.filter(|_| in_window) else {
            continue;
        };
        let contributing: BTreeSet<_> = listing
            .claim
            .rule_ids
            .iter()
            .filter_map(|id| rule_indices.get(id.as_str()))
            .copied()
            .collect();
        for index in contributing {
            counts[index].record(&outcome, &eligible);
        }
    }

    let eligible_count = metric_count(eligible.len());
    let rules = profile
        .rule_ids()
        .zip(counts)
        .map(|(id, counts)| {
            let explained = metric_count(counts.fixtures.len());
            RuleBacktest {
                rule_id: id.to_owned(),
                explained: counts.explained,
                contradicted: counts.contradicted,
                ambiguous: counts.ambiguous,
                coverage: FixtureCoverage {
                    explained,
                    eligible: eligible_count,
                },
            }
        })
        .collect();
    SourceBacktest {
        source: SourceId(profile.source()),
        source_incarnation: profile.incarnation().to_owned(),
        report: BacktestReport { rules },
        coverage: FixtureCoverage {
            explained: metric_count(found.len()),
            eligible: eligible_count,
        },
        unresolved_airings,
        unexplained_fixtures: eligible
            .difference(&found)
            .map(|&event| event.clone())
            .collect(),
    }
}

fn outcome<'a>(
    listing: BacktestClaim<'_>,
    schedule: &BacktestSchedule<'_>,
    index: &BTreeMap<(&LeagueKey, Pair<'_>), Kickoffs<'a>>,
    merge_verified: bool,
    timing_for: &impl Fn(&str) -> KickoffTiming,
) -> Option<Outcome<'a>> {
    let kickoff = listing.claim.kickoff?;
    let league = listing.league?;
    let pair = distinct_pair(listing.participants?)?;
    let covered = schedule.covered.get(league)?;
    let timing = timing_for(&league.0);
    let (earliest, latest) = timing.kickoff_bounds(kickoff, listing.published_interval)?;
    // A clipped horizon cannot establish uniqueness or absence at the edge.
    if !covered.contains(earliest) || !covered.contains(latest) {
        return None;
    }
    if listing.claim.channel_class == ChannelClass::Team
        && listing
            .channel_team
            .is_some_and(|team| !team.0.is_empty() && !pair.contains(&team))
    {
        return Some(Outcome::Contradicted);
    }
    let Some(kickoffs) = index.get(&(league, pair)) else {
        return Some(Outcome::Contradicted);
    };
    let start = kickoffs.partition_point(|(time, _)| *time < earliest);
    let end = kickoffs.partition_point(|(time, _)| *time <= latest);
    let mut matching = kickoffs[start..end]
        .iter()
        .filter(|(time, _)| timing.aligns_airing(*time, kickoff, listing.published_interval));
    let Some((_, event)) = matching.next() else {
        return Some(Outcome::Contradicted);
    };
    let ambiguous = matching.any(|(_, other)| !merge_verified || other != event);
    Some(if ambiguous {
        Outcome::Ambiguous
    } else {
        Outcome::Explained(event)
    })
}

#[cfg(feature = "native")]
pub(super) fn eligible_event(
    event: &Event,
    window: Interval,
    covered: Interval,
    timing: KickoffTiming,
) -> bool {
    let [first, second] = event.participants.as_slice() else {
        return false;
    };
    distinct_pair([&first.key, &second.key]).is_some()
        && known_kickoff(event)
            .is_some_and(|kickoff| eligible_kickoff(timing, window, covered, kickoff))
}

fn eligible_kickoff(
    timing: KickoffTiming,
    window: Interval,
    covered: Interval,
    kickoff: i64,
) -> bool {
    window.contains(kickoff)
        && timing
            .attribution_horizon(kickoff)
            .is_some_and(|(first, last)| covered.contains(first) && covered.contains(last))
}

fn known_kickoff(fixture: &Event) -> Option<i64> {
    if matches!(
        fixture.status,
        EventStatus::Postponed | EventStatus::Canceled | EventStatus::Unknown
    ) || fixture.key.0.is_empty()
        || fixture.league.0.is_empty()
    {
        return None;
    }
    Some(fixture.interval?.start())
}

fn distinct_pair(mut pair: Pair<'_>) -> Option<Pair<'_>> {
    if pair[0] == pair[1] || pair.iter().any(|team| team.0.is_empty()) {
        return None;
    }
    pair.sort_unstable();
    Some(pair)
}

fn metric_count(count: usize) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests;
