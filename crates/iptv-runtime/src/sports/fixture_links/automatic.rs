//! Positive ESPN observations matched against independently verified local airings.

use super::{SportsFixtureApproval, SportsOption, directory, fixtures};
use iptv_core::sports::{Event, EventKey, EventStatus, TeamKey, WatchStatus};
use iptv_library::inspection::SportsFixtureRef;
use std::collections::{BTreeMap, BTreeSet};

pub(super) const REVISION: &str = "auto-espn-v1";
const KICKOFF_TOLERANCE: u64 = 10 * 60;

type Pair = [TeamKey; 2];

pub(super) fn applies(record: &fixtures::FixtureRecord) -> bool {
    let Some(endpoint) =
        fixtures::espn_league(&record.event.league.0).and_then(|league| league.espn)
    else {
        return false;
    };
    record.identity.provider == "espn"
        && record.identity.sport == endpoint.sport
        && record.identity.league == record.event.league.0
        && !matches!(
            record.event.status,
            EventStatus::Canceled | EventStatus::Postponed | EventStatus::Unknown
        )
        && record.event.interval.is_some()
}

pub(super) fn kickoff_matches(first: i64, second: i64) -> bool {
    first.abs_diff(second) <= KICKOFF_TOLERANCE
}

pub(super) fn local_pair(event: &Event) -> Option<Pair> {
    let [first, second] = event.participants.as_slice() else {
        return None;
    };
    (fixtures::espn_league(&event.league.0).is_some() && first.key != second.key)
        .then(|| sorted([first.key.clone(), second.key.clone()]))
}

fn sorted(mut keys: Pair) -> Pair {
    keys.sort_unstable();
    keys
}

pub(super) fn canonical_teams(record: &fixtures::FixtureRecord) -> Option<Pair> {
    let [first, second] = record.event.participants.as_slice() else {
        return None;
    };
    let canonical = |team: &iptv_core::sports::Team| {
        let league = &record.event.league.0;
        if team
            .key
            .0
            .split_once(':')
            .is_some_and(|(prefix, key)| prefix == league && !key.is_empty())
        {
            Some(team.key.clone())
        } else {
            directory::team_from_name(league, &team.name).map(|known| known.key)
        }
    };
    let teams = [canonical(first)?, canonical(second)?];
    (teams[0] != teams[1]).then_some(teams)
}

pub(super) fn approvals<'a>(
    records: impl IntoIterator<Item = &'a fixtures::FixtureRecord>,
    options: &[SportsOption],
    now: i64,
) -> Vec<SportsFixtureApproval> {
    let mut local = BTreeMap::<Pair, Vec<&SportsOption>>::new();
    for option in options {
        if let Ok(proof) = option.proof()
            && proof.initially_confirmed
            && proof.fresh_until.is_some_and(|until| now < until)
            && let Some(pair) = local_pair(&proof.event)
        {
            local.entry(pair).or_default().push(option);
        }
    }

    let mut matching = Vec::new();
    let mut fixtures_by_event = BTreeMap::<&EventKey, BTreeSet<&EventKey>>::new();
    for record in records.into_iter().filter(|record| applies(record)) {
        let Some(canonical) = canonical_teams(record) else {
            continue;
        };
        let Some(kickoff) = record.event.interval.map(|interval| interval.start()) else {
            continue;
        };
        let Some(candidates) = local.get(&sorted(canonical.clone())) else {
            continue;
        };
        let timed: Vec<_> = candidates
            .iter()
            .copied()
            .filter(|option| {
                kickoff_matches(kickoff, option.option.airing.start())
                    && record
                        .event
                        .interval
                        .is_some_and(|interval| interval.overlaps(option.option.airing))
            })
            .collect();
        for option in &timed {
            fixtures_by_event
                .entry(&option.option.event)
                .or_default()
                .insert(&record.event.key);
        }
        // Providers can list the same kickoff a few minutes apart on verified
        // channels. Each airing must still match exactly one fixture below.
        if !timed.is_empty() {
            matching.push((record, canonical, timed));
        }
    }

    matching
        .into_iter()
        .flat_map(|(record, canonical, options)| {
            options.into_iter().filter_map({
                let fixtures_by_event = &fixtures_by_event;
                move |option| {
                    if fixtures_by_event.get(&option.option.event)?.len() != 1 {
                        return None;
                    }
                    let proof = option.proof().ok()?;
                    let [left, right] = proof.event.participants.as_slice() else {
                        return None;
                    };
                    let team_key = |key: &TeamKey| {
                        canonical
                            .iter()
                            .position(|candidate| candidate == key)
                            .map(|index| record.event.participants[index].key.0.clone())
                    };
                    Some(SportsFixtureApproval {
                        fixture: SportsFixtureRef {
                            provider: record.identity.provider.clone(),
                            sport: record.identity.sport.clone(),
                            league: record.identity.league.clone(),
                            event: record.identity.event.clone(),
                        },
                        airing: proof.dismissal.clone(),
                        fixture_teams: [team_key(&left.key)?, team_key(&right.key)?],
                        review_revision: REVISION.into(),
                        persisted_at: now,
                    })
                }
            })
        })
        .collect()
}

pub(super) fn channel_pair(name: &str) -> Option<Pair> {
    let listing = directory::channel_listing(name)?;
    let [first, second] = listing.teams.as_slice() else {
        return None;
    };
    Some(sorted([first.key.clone(), second.key.clone()]))
}

pub(super) fn name_hints<'a>(
    records: impl IntoIterator<Item = &'a fixtures::FixtureRecord>,
    options: &[SportsOption],
) -> Vec<(EventKey, SportsOption)> {
    let mut by_pair = BTreeMap::<Pair, Vec<&Event>>::new();
    for record in records.into_iter().filter(|record| applies(record)) {
        if let Some(teams) = canonical_teams(record) {
            by_pair
                .entry(sorted(teams))
                .or_default()
                .push(&record.event);
        }
    }
    options
        .iter()
        .filter(|choice| choice.option.status == WatchStatus::Possible && !choice.can_dismiss())
        .filter_map(|choice| {
            let pair = channel_pair(&choice.option.name)?;
            let [event] = by_pair.get(&pair)?.as_slice() else {
                return None;
            };
            let mut hint = choice.clone();
            hint.option.event = event.key.clone();
            hint.option.airing = event.interval?;
            Some((choice.option.event.clone(), hint))
        })
        .collect()
}
