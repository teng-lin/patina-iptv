//! Reversible fixture linkage over exact approved provider and airing identities.
use super::{SportsOption, SportsSnapshot, directory, fixtures};
#[cfg(any(test, feature = "test-support"))]
use iptv_core::sports::TeamKey;
use iptv_core::sports::identity::{EventLinks, EventRecord, LinkAuthority, VerifiedLink};
use iptv_core::sports::{EventStatus, FixtureRef, Team};
use iptv_library::inspection::{SportsDismissal, SportsFixtureApproval};
use std::collections::BTreeMap;

/// An assessor explicitly links this approved fixture reference and participant mapping
/// to an already corroborated airing. No name match alone creates this authority.
#[cfg(any(test, feature = "test-support"))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixtureLinkApproval {
    pub(super) row: SportsFixtureApproval,
}

#[cfg(any(test, feature = "test-support"))]
impl FixtureLinkApproval {
    /// Records reviewed fixture team keys ordered like the local event's participants.
    pub fn new(
        fixture: FixtureRef,
        local: &SportsOption,
        fixture_teams: [TeamKey; 2],
        revision: String,
    ) -> Option<Self> {
        let proof = local.proof().ok()?;
        if !proof.initially_confirmed
            || fixture.league != proof.event.league.0
            || fixture_teams[0] == fixture_teams[1]
            || revision.is_empty()
        {
            return None;
        }
        Some(Self {
            row: SportsFixtureApproval {
                fixture: iptv_library::inspection::SportsFixtureRef {
                    provider: fixture.provider,
                    sport: fixture.sport,
                    league: fixture.league,
                    event: fixture.event,
                },
                airing: proof.dismissal.clone(),
                fixture_teams: fixture_teams.map(|team| team.0),
                review_revision: revision,
                persisted_at: 0,
            },
        })
    }
}

pub(super) fn project(
    snapshot: &mut SportsSnapshot,
    fixtures: fixtures::FixtureSnapshot,
    now: i64,
) {
    snapshot.fixture_coverage = fixtures.coverage;
    let mut originals: BTreeMap<_, _> = snapshot
        .events
        .iter()
        .map(|event| (event.key.clone(), None))
        .chain(
            fixtures
                .records
                .iter()
                .map(|record| (record.event.key.clone(), None)),
        )
        .collect();
    let mut active = BTreeMap::<FixtureRef, Vec<&SportsFixtureApproval>>::new();
    let mut verified = Vec::new();
    let mut published_mappings = BTreeMap::new();
    if fixtures.coverage == fixtures::FixtureCoverage::Complete {
        let airings: BTreeMap<&SportsDismissal, &SportsOption> = snapshot
            .options
            .iter()
            .filter_map(|option| {
                let proof = option.proof().ok()?;
                (proof.initially_confirmed && proof.fresh_until.is_some_and(|until| now < until))
                    .then_some((&proof.dismissal, option))
            })
            .collect();
        for approval in &snapshot.fixture_approvals {
            let Some(local) = airings.get(&approval.airing) else {
                continue;
            };
            let Some(known) = originals.get_mut(&local.option.event) else {
                continue;
            };
            let first = approval.persisted_at;
            *known = Some(known.map_or(first, |recorded: i64| recorded.min(first)));
            let fixture = &approval.fixture;
            active
                .entry(FixtureRef {
                    provider: fixture.provider.clone(),
                    sport: fixture.sport.clone(),
                    league: fixture.league.clone(),
                    event: fixture.event.clone(),
                })
                .or_default()
                .push(approval);
        }
        for record in &fixtures.records {
            let Some(approvals) = active.get(&record.identity) else {
                continue;
            };
            let corroborated: Vec<_> = approvals
                .iter()
                .filter_map(|approval| {
                    let option = airings.get(&approval.airing)?;
                    same_fixture(record, option, approval).then_some((*approval, *option))
                })
                .collect();
            let Some((_, first_option)) = corroborated.first() else {
                continue;
            };
            let Some(first) = first_option.proof.as_ref() else {
                continue;
            };
            // Conflicting reviewed pairings need a new review rather than a
            // merge based on the shared upstream ID.
            if corroborated.iter().any(|(_, option)| {
                option.proof.as_ref().is_none_or(|proof| {
                    !same_teams(&first.event.participants, &proof.event.participants)
                })
            }) {
                continue;
            }
            for (approval, option) in corroborated {
                published_mappings.insert(
                    (record.identity.clone(), option.option.event.clone()),
                    approval,
                );
                verified.push(VerifiedLink {
                    first: option.option.event.clone(),
                    second: record.event.key.clone(),
                    authority: LinkAuthority::Fixture(record.identity.clone()),
                    revision: approval.review_revision.clone(),
                });
            }
        }
    }
    let originals: Vec<_> = originals
        .into_iter()
        .map(|(key, persisted_at)| EventRecord { key, persisted_at })
        .collect();
    let links = EventLinks::from_verified(&originals, &verified);
    let mut events: BTreeMap<_, _> = std::mem::take(&mut snapshot.events)
        .into_iter()
        .map(|event| (event.key.clone(), event))
        .collect();
    for record in fixtures.records {
        let fixture_event = &record.event;
        let canonical = links
            .canonical(&fixture_event.key)
            .unwrap_or(&fixture_event.key);
        if let Some(local) = events.get_mut(canonical) {
            // An equal opaque key alone cannot join provider and lineup data.
            if canonical == &fixture_event.key {
                continue;
            }
            if let Some(approval) =
                published_mappings.get(&(record.identity.clone(), canonical.clone()))
            {
                local.scores = scores_in_local_order(&record, approval);
                snapshot.fixture_events.insert(canonical.clone());
                snapshot
                    .search
                    .entry(canonical.clone())
                    .or_default()
                    .extend(directory::alias_words(
                        &fixture_event.league,
                        &fixture_event.participants,
                    ));
            }
        } else {
            snapshot.fixture_events.insert(fixture_event.key.clone());
            events.insert(fixture_event.key.clone(), record.event);
        }
    }
    for option in &mut snapshot.options {
        let Some(canonical) = links
            .canonical(&option.option.event)
            .filter(|key| **key != option.option.event)
        else {
            continue;
        };
        option.canonical = Some(canonical.clone());
        option.option.event = canonical.clone();
    }
    for (key, event) in events {
        let selected = links.canonical(&key).unwrap_or(&key);
        if selected != &key {
            continue;
        }
        snapshot
            .search
            .entry(key)
            .or_insert_with(|| directory::alias_words(&event.league, &event.participants));
        snapshot.events.push(event);
    }
    snapshot.links = links;
}

fn same_fixture(
    record: &fixtures::FixtureRecord,
    option: &SportsOption,
    approval: &SportsFixtureApproval,
) -> bool {
    let Some(proof) = option.proof().ok() else {
        return false;
    };
    !matches!(
        record.event.status,
        EventStatus::Canceled | EventStatus::Postponed
    ) && record.event.league == proof.event.league
        && record
            .event
            .interval
            .is_some_and(|interval| interval.start() == proof.airing.start())
        && matches!(record.event.participants.as_slice(), [first, second] if
            (first.key.0 == approval.fixture_teams[0] && second.key.0 == approval.fixture_teams[1])
            || (first.key.0 == approval.fixture_teams[1] && second.key.0 == approval.fixture_teams[0]))
}

fn same_teams(first: &[Team], second: &[Team]) -> bool {
    matches!((first, second), ([a, b], [c, d])
        if (a.key == c.key && b.key == d.key) || (a.key == d.key && b.key == c.key))
}

fn scores_in_local_order(
    record: &fixtures::FixtureRecord,
    approval: &SportsFixtureApproval,
) -> Option<[u16; 2]> {
    let [first, second] = record.event.scores?;
    let [away, home] = record.event.participants.as_slice() else {
        return None;
    };
    if away.key.0 == approval.fixture_teams[0] && home.key.0 == approval.fixture_teams[1] {
        Some([first, second])
    } else if away.key.0 == approval.fixture_teams[1] && home.key.0 == approval.fixture_teams[0] {
        Some([second, first])
    } else {
        None
    }
}
