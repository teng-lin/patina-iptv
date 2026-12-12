//! Evaluate rule support against a fresh local schedule snapshot for one source.

use std::collections::{BTreeMap, BTreeSet};

use iptv_core::live::Identity;
use iptv_core::sports::profile::{
    AiringClaim, BacktestReport, BoundProfile, ChannelClass, FixtureCoverage, RuleBacktest,
};
use iptv_core::sports::{
    Event, EventKey, EventStatus, Interval, LeagueKey, TeamKey, identity::EventLinks,
};
use iptv_library::SourceId;

pub(super) const KICKOFF_TOLERANCE_SECS: i64 = 15 * 60;
/// A listing on the half hour can fit a kickoff up to 29 minutes later, so
/// lead-ins reach back a half hour.
pub(super) const HALF_HOUR_SECS: i64 = 30 * 60;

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
    evaluate_scope(profile, schedule, claims, None)
}

// A report counts a short lead-in only if it explains an in-window fixture.
#[cfg(feature = "native")]
pub(super) fn evaluate_report<'a>(
    profile: &BoundProfile,
    schedule: BacktestSchedule<'_>,
    claims: impl IntoIterator<Item = BacktestClaim<'a>>,
    links: &EventLinks,
) -> SourceBacktest {
    evaluate_scope(profile, schedule, claims, Some(links))
}

fn evaluate_scope<'a>(
    profile: &BoundProfile,
    schedule: BacktestSchedule<'_>,
    claims: impl IntoIterator<Item = BacktestClaim<'a>>,
    report_links: Option<&EventLinks>,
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
        if eligible_kickoff(schedule.window, *covered, kickoff) {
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
            && (schedule.window.start().saturating_sub(HALF_HOUR_SECS)..schedule.window.start())
                .contains(&listing.listed_start);
        if !profile.contains_channel(listing.channel)
            || !(in_window || in_lead)
            || listing.claim.flags.filler
            || listing.claim.flags.replay
        {
            continue;
        }
        let outcome = outcome(listing, &schedule, &index, report_links.is_some());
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
) -> Option<Outcome<'a>> {
    let kickoff = listing.claim.kickoff?;
    let league = listing.league?;
    let pair = distinct_pair(listing.participants?)?;
    let (earliest, latest) = covered_tolerance(*schedule.covered.get(league)?, kickoff)?;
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
    match &kickoffs[start..end] {
        [(_, event)] => Some(Outcome::Explained(event)),
        [] => Some(Outcome::Contradicted),
        [(_, event), other @ ..]
            if merge_verified && other.iter().all(|(_, key)| *key == *event) =>
        {
            Some(Outcome::Explained(event))
        }
        _ => Some(Outcome::Ambiguous),
    }
}

#[cfg(feature = "native")]
pub(super) fn eligible_event(event: &Event, window: Interval, covered: Interval) -> bool {
    let [first, second] = event.participants.as_slice() else {
        return false;
    };
    distinct_pair([&first.key, &second.key]).is_some()
        && known_kickoff(event).is_some_and(|kickoff| eligible_kickoff(window, covered, kickoff))
}

fn eligible_kickoff(window: Interval, covered: Interval, kickoff: i64) -> bool {
    window.contains(kickoff)
        && attribution_horizon(kickoff)
            .is_some_and(|(first, last)| covered.contains(first) && covered.contains(last))
}

fn covered_tolerance(covered: Interval, kickoff: i64) -> Option<(i64, i64)> {
    let (earliest, latest) = kickoff_bounds(kickoff)?;
    // A clipped horizon cannot establish uniqueness or absence at the edge.
    (covered.contains(earliest) && covered.contains(latest)).then_some((earliest, latest))
}

fn kickoff_bounds(kickoff: i64) -> Option<(i64, i64)> {
    let earliest = kickoff.checked_sub(KICKOFF_TOLERANCE_SECS)?;
    // A listing on the half hour also fits a kickoff later in that half
    // hour (`iptv_core::sports::evidence::kickoff_aligned`).
    let late = if kickoff.rem_euclid(HALF_HOUR_SECS) == 0 {
        HALF_HOUR_SECS - 1
    } else {
        KICKOFF_TOLERANCE_SECS
    };
    let latest = kickoff.checked_add(late)?;
    Some((earliest, latest))
}

/// All competing kickoffs for any listing that could explain this fixture.
fn attribution_horizon(kickoff: i64) -> Option<(i64, i64)> {
    let (first_listing, last_listing) = listing_bounds(kickoff)?;
    let (earliest, _) = kickoff_bounds(first_listing)?;
    let (_, mut latest) = kickoff_bounds(last_listing)?;
    // A listing on the half hour can look further ahead than a later
    // listing, so also consider the last half hour in the listing range.
    let half_hour = floor_half_hour(last_listing)?;
    if half_hour >= first_listing {
        latest = latest.max(kickoff_bounds(half_hour)?.1);
    }
    Some((earliest, latest))
}

/// Earliest and latest listings that could fit a fixture's kickoff.
fn listing_bounds(kickoff: i64) -> Option<(i64, i64)> {
    let earliest = kickoff
        .checked_sub(KICKOFF_TOLERANCE_SECS)?
        .min(floor_half_hour(kickoff)?);
    let latest = kickoff.checked_add(KICKOFF_TOLERANCE_SECS)?;
    Some((earliest, latest))
}

fn floor_half_hour(time: i64) -> Option<i64> {
    time.checked_sub(time.rem_euclid(HALF_HOUR_SECS))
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
