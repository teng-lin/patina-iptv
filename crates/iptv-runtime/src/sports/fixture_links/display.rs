//! Groups repeated listings for browsing without establishing airing authority.

use super::{SportsSnapshot, automatic, fixtures};
use iptv_core::sports::{
    EventKey, Interval, LeagueKey, TeamKey, WatchStatus, identity::EventLinks, leagues::matchup_for,
};
use std::collections::BTreeMap;

type Matchup = (LeagueKey, [TeamKey; 2]);
pub(super) type FixtureIndex = BTreeMap<Matchup, Vec<(EventKey, Interval)>>;

pub(super) fn fixture_index(fixtures: &fixtures::Observations, links: &EventLinks) -> FixtureIndex {
    let mut index = FixtureIndex::new();
    for record in fixtures
        .fresh_records()
        .filter(|record| automatic::applies(record))
    {
        let (Some(mut pair), Some(interval)) =
            (automatic::canonical_teams(record), record.event.interval)
        else {
            continue;
        };
        pair.sort_unstable();
        let key = links
            .canonical(&record.event.key)
            .unwrap_or(&record.event.key);
        index
            .entry((record.event.league.clone(), pair))
            .or_default()
            .push((key.clone(), interval));
    }
    index
}

pub(super) fn collapse_duplicates(snapshot: &mut SportsSnapshot, fixtures: &FixtureIndex) {
    let mut local = BTreeMap::new();
    for choice in snapshot
        .options
        .iter()
        .filter(|choice| choice.can_dismiss())
    {
        let (verified, end) = local
            .entry(&choice.option.event)
            .or_insert((false, i64::MIN));
        *verified |= choice.option.status == WatchStatus::Confirmed;
        *end = (*end).max(choice.option.airing.end());
    }
    let listings: Vec<_> = snapshot
        .events
        .iter()
        .filter_map(|event| {
            let (confirmed, end) = *local.get(&event.key)?;
            let matchup = (event.league.clone(), automatic::local_pair(event)?);
            let airing = Interval::new(event.interval?.start(), end)?;
            Some((&event.key, matchup, airing, confirmed))
        })
        .collect();
    let mut exact = BTreeMap::new();
    for (key, matchup, interval, confirmed) in &listings {
        let preferred = (!confirmed, !snapshot.fixture_events.contains(*key), *key);
        let winner = exact
            .entry((matchup, interval.start()))
            .or_insert(preferred);
        *winner = (*winner).min(preferred);
    }

    let mut redirects = BTreeMap::new();
    for (key, matchup, interval, confirmed) in &listings {
        if *confirmed || snapshot.fixture_events.contains(*key) {
            continue;
        }
        let (unverified, _, exact_key) = exact[&(matchup, interval.start())];
        let target = if unverified {
            fixtures
                .get(matchup)
                .and_then(|candidates| unique_fixture(&matchup.0, candidates, *interval))
                .unwrap_or(exact_key)
        } else {
            exact_key
        };
        if *key != target {
            redirects.insert((*key).clone(), target.clone());
        }
    }
    if redirects.is_empty() {
        return;
    }
    // A display redirect carries the original proof and status with the choice.
    // Only verified links can redirect persisted identities or notifications.
    for choice in &mut snapshot.options {
        if let Some(target) = redirects.get(&choice.option.event) {
            choice.display_under(target);
        }
    }
    snapshot
        .events
        .retain(|event| !redirects.contains_key(&event.key));
    for (original, target) in redirects {
        if let Some(words) = snapshot.search.remove(&original) {
            snapshot.search.entry(target).or_default().extend(words);
        }
    }
}

fn unique_fixture<'a>(
    league: &LeagueKey,
    candidates: &'a [(EventKey, Interval)],
    listing: Interval,
) -> Option<&'a EventKey> {
    let timing = matchup_for(&league.0).timing;
    let mut aligned = candidates.iter().filter(|(_, fixture)| {
        timing.aligns(fixture.start(), listing.start()) && fixture.overlaps(listing)
    });
    let (key, _) = aligned.next()?;
    aligned.all(|(other, _)| other == key).then_some(key)
}
