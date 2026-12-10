//! Converts one accepted guide snapshot into local Sports events and exact choices.
use super::{GuideCoverage, LocalProof, SportsOption, SportsSnapshot, directory};
use crate::inspection::{
    InspectionError, InspectionResult, SportsAiring, SportsChannel, SportsDismissal,
    SportsEvidence, sports_observation_key,
};
use iptv_core::live::Identity;
use iptv_core::sports::{
    Access, AiringIdentity, AiringKind, Event, EventKey, EventStatus, Evidence, Interval,
    StationTrust, TimingTrust, WatchOption, WatchStatus, classify, leagues::league,
};
use std::collections::BTreeMap;

const MAX_DISCOVERY: usize = 2_000;

pub(super) fn project<E>(
    evidence: SportsEvidence,
    window: Interval,
    now: i64,
    mut dismissed: impl FnMut(&SportsDismissal) -> Result<bool, E>,
) -> Result<(SportsSnapshot, Vec<SportsChannel>), E> {
    let coverage = if evidence.complete {
        GuideCoverage::Complete
    } else if evidence.stale {
        GuideCoverage::Stale
    } else {
        GuideCoverage::Unknown
    };
    let mut snapshot = SportsSnapshot {
        coverage,
        follows: evidence.follows.into(),
        ..Default::default()
    };
    let mut events = BTreeMap::new();
    for airing in evidence.airings {
        let Some(airing_interval) = Interval::new(airing.from, airing.to) else {
            continue;
        };
        let Some((event, kind)) = from_guide(&airing, airing_interval, now) else {
            continue;
        };
        if snapshot.options.len() >= MAX_DISCOVERY {
            snapshot.coverage = GuideCoverage::Unknown;
            break;
        }
        let option = option(&event, kind, airing, airing_interval, now, &mut dismissed)?;
        insert(&mut events, event);
        snapshot.options.push(option);
    }
    for channel in evidence.channels.iter().filter(|channel| channel.unlisted) {
        // A channel label by itself can aid discovery when no listing is
        // published, but supplies no trustworthy date or broadcast window.
        let Some(listing) = directory::channel_listing(&channel.name) else {
            continue;
        };
        if snapshot.options.len() >= MAX_DISCOVERY {
            snapshot.coverage = GuideCoverage::Unknown;
            break;
        }
        let key = EventKey(sports_observation_key([
            "slot-v1",
            channel.key.content.as_str(),
            &channel.source_incarnation,
            &channel.name,
        ]));
        let event = Event {
            key: key.clone(),
            league: listing.league,
            participants: listing.teams,
            interval: None,
            status: EventStatus::Unknown,
            scores: None,
        };
        snapshot.options.push(channel_hint(channel, key, window));
        insert(&mut events, event);
    }
    snapshot.events = events.into_values().collect();
    snapshot.events.sort_by(|a, b| {
        (a.interval.is_none(), a.interval, &a.key).cmp(&(b.interval.is_none(), b.interval, &b.key))
    });
    snapshot.options.sort_by(|a, b| rank(a).cmp(&rank(b)));
    snapshot.search = snapshot
        .events
        .iter()
        .map(|event| {
            (
                event.key.clone(),
                directory::alias_words(&event.league, &event.participants),
            )
        })
        .collect();
    Ok((snapshot, evidence.channels))
}

pub(super) fn channel_hint(
    channel: &SportsChannel,
    event: EventKey,
    airing: Interval,
) -> SportsOption {
    SportsOption {
        option: WatchOption {
            event,
            channel: Identity {
                source: channel.key.source.0,
                incarnation: channel.source_incarnation.clone(),
                channel: channel.key.content.as_str().to_owned(),
            },
            airing,
            revision: String::new(),
            name: channel.name.to_owned(),
            status: WatchStatus::Possible,
        },
        source_name: channel.source_name.clone(),
        canonical: None,
        proof: None,
    }
}

pub(super) fn rank(option: &SportsOption) -> (&EventKey, u8, &str, i64, &str) {
    let value = &option.option;
    let status = match value.status {
        WatchStatus::Confirmed => 0,
        WatchStatus::Possible => 1,
        WatchStatus::Stale => 2,
        WatchStatus::Restricted => 3,
    };
    (
        &value.event,
        status,
        option.source_name(),
        value.channel.source,
        &value.channel.channel,
    )
}

fn insert(events: &mut BTreeMap<EventKey, Event>, event: Event) {
    let existing = events
        .entry(event.key.clone())
        .or_insert_with(|| event.clone());
    // Same kickoff across verified feeds with distinct broadcast ends: fold
    // the display extent deterministically. Watch retains each actual end.
    if existing.interval < event.interval {
        *existing = event;
    }
}

fn from_guide(airing: &SportsAiring, interval: Interval, now: i64) -> Option<(Event, AiringKind)> {
    let listing = directory::parse(&airing.title, &airing.category, airing.broadcast)?;
    if matches!(listing.kind, AiringKind::Replay | AiringKind::Studio) {
        return None;
    }
    let title = iptv_search::fold(&airing.title);
    let same_title = |name: &str| title == iptv_search::fold(name);
    let kind = if same_title(&airing.channel_name)
        || airing.station_name.as_deref().is_some_and(same_title)
    {
        AiringKind::Placeholder
    } else {
        listing.kind
    };
    let key = event_key(airing, &listing, kind, interval);
    let nominal = directory::nominal_interval(&listing.league, interval.start())?;
    let status = if interval.contains(now) {
        EventStatus::Live
    } else if now >= interval.end() {
        // This is the scheduled broadcast state. The guide does not infer a score or result.
        EventStatus::Final
    } else {
        EventStatus::Scheduled
    };
    Some((
        Event {
            key,
            league: listing.league,
            participants: listing.teams,
            interval: Some(nominal),
            status,
            scores: None,
        },
        kind,
    ))
}

fn event_key(
    airing: &SportsAiring,
    listing: &directory::Listing,
    kind: AiringKind,
    interval: Interval,
) -> EventKey {
    let start = interval.start().to_string();
    let digest = if kind == AiringKind::FirstRun
        && station_trusted(airing)
        && airing.explicit_end
        && league(&listing.league.0).is_some_and(|league| league.supports_exact_team_identity())
        && let [left, right] = listing.teams.as_slice()
    {
        // A league's exact canonical pair with exactly the same kickoff has
        // one fixture in the enabled league. A time shift or an unrecognized
        // team pair must never associate one airing's identity with another.
        let mut teams = [&left.key.0, &right.key.0];
        teams.sort_unstable();
        sports_observation_key(["fixture-v1", &listing.league.0, teams[0], teams[1], &start])
    } else {
        sports_observation_key([
            "listing-v1",
            &airing.source_incarnation,
            airing.channel.content.as_str(),
            &airing.title,
            &start,
        ])
    };
    EventKey(digest)
}

fn decision(
    event: &Event,
    kind: AiringKind,
    airing: &SportsAiring,
    window: Interval,
    dismissed: bool,
    now: i64,
) -> WatchOption {
    let identity = match event.participants.as_slice() {
        [first, second] => AiringIdentity::Participants {
            league: event.league.clone(),
            teams: [first.key.clone(), second.key.clone()],
        },
        _ => AiringIdentity::Unknown,
    };
    let mut evidence = Evidence {
        option: WatchOption {
            event: event.key.clone(),
            channel: Identity {
                source: airing.channel.source.0,
                incarnation: airing.source_incarnation.clone(),
                channel: airing.channel.content.to_string(),
            },
            airing: window,
            revision: airing.revision.clone(),
            name: airing.channel_name.clone(),
            status: WatchStatus::Possible,
        },
        station: if station_trusted(airing) {
            StationTrust::Verified
        } else {
            StationTrust::Uncertain
        },
        identity,
        kind,
        timing: if airing.explicit_end {
            TimingTrust::Verified
        } else {
            TimingTrust::Inferred
        },
        fresh_until: airing.fresh_until,
        access: if dismissed {
            Access::Restricted
        } else {
            Access::Eligible
        },
    };
    evidence.option.status = classify(event, &evidence, now);
    evidence.option
}

fn station_trusted(airing: &SportsAiring) -> bool {
    airing.station_verified
        && airing
            .station_name
            .as_deref()
            .is_some_and(|name| !name.trim().is_empty() && !shifted_edition(name))
}

fn shifted_edition(name: &str) -> bool {
    let words = iptv_search::tokens(name);
    words
        .windows(2)
        .any(|pair| pair[0] == "plus" && pair[1].parse::<u8>().is_ok())
        || words
            .iter()
            .any(|word| matches!(word.as_str(), "timeshift" | "delayed" | "encore"))
}

fn option<E>(
    event: &Event,
    kind: AiringKind,
    airing: SportsAiring,
    window: Interval,
    now: i64,
    dismissed: impl FnOnce(&SportsDismissal) -> Result<bool, E>,
) -> Result<SportsOption, E> {
    let dismissal = SportsDismissal {
        channel: airing.channel.clone(),
        source_incarnation: airing.source_incarnation.clone(),
        event: event.key.0.clone(),
        revision: airing.revision.clone(),
    };
    let dismissed = dismissed(&dismissal)?;
    let option = decision(event, kind, &airing, window, dismissed, now);
    let initially_confirmed = option.status == WatchStatus::Confirmed
        || dismissed
            && decision(event, kind, &airing, window, false, now).status == WatchStatus::Confirmed;
    Ok(SportsOption {
        option,
        source_name: airing.source_name,
        canonical: None,
        proof: Some(LocalProof {
            dismissal,
            title: airing.title,
            airing: window,
            event: event.clone(),
            fresh_until: airing.fresh_until,
            initially_confirmed,
        }),
    })
}

pub(super) fn recheck(
    evidence: SportsEvidence,
    proof: &LocalProof,
    now: i64,
    dismissed: bool,
) -> InspectionResult<i64> {
    let subject = &proof.dismissal.channel;
    let Some(airing) = evidence.airings.into_iter().find(|airing| {
        &airing.channel == subject
            && airing.source_incarnation == proof.dismissal.source_incarnation
            && airing.revision == proof.dismissal.revision
            && airing.from == proof.airing.start()
            && airing.to == proof.airing.end()
            && airing.title == proof.title
    }) else {
        return Err(InspectionError::StaleEvidence);
    };
    let Some((event, kind)) =
        from_guide(&airing, proof.airing, now).filter(|(event, _)| event.key == proof.event.key)
    else {
        return Err(InspectionError::StaleEvidence);
    };
    let value = decision(&event, kind, &airing, proof.airing, dismissed, now);
    if value.status == WatchStatus::Confirmed
        && let Some(until) = airing.fresh_until
    {
        Ok(until)
    } else {
        Err(if dismissed {
            InspectionError::PermissionDenied
        } else {
            InspectionError::StaleEvidence
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inspection::ChannelRef;
    use iptv_epg::Broadcast;
    use iptv_library::SourceId;
    use iptv_providers::ContentId;

    #[test]
    fn nfl_airings_share_identity_only_with_verified_teams_and_exact_kickoff() {
        const START: i64 = 1_800_000_000;
        let mut airing = SportsAiring {
            channel: ChannelRef {
                source: SourceId(1),
                content: ContentId::from_stored("generated-first"),
            },
            source_incarnation: "generated-source-one".into(),
            source_name: "Generated lineup".into(),
            channel_name: "Generated station".into(),
            station_name: Some("Generated station".into()),
            station: None,
            station_verified: true,
            from: START,
            to: START + 240 * 60,
            title: "NFL: Ridgefield at High Plains".into(),
            category: "NFL".into(),
            explicit_end: true,
            broadcast: Broadcast::Live,
            fresh_until: Some(START + 360 * 60),
            revision: "generated-revision".into(),
        };
        let event = |airing: &SportsAiring| {
            let interval = Interval::new(airing.from, airing.to).unwrap();
            from_guide(airing, interval, START).unwrap().0
        };
        let first = event(&airing);
        assert_eq!(first.interval.unwrap().duration(), 180 * 60);

        airing.channel.source = SourceId(2);
        airing.channel.content = ContentId::from_stored("generated-second");
        airing.source_incarnation = "generated-source-two".into();
        airing.title = "NFL: High Plains vs Ridgefield".into();
        assert_eq!(event(&airing).key, first.key);

        airing.from += 1;
        assert_ne!(event(&airing).key, first.key);
        airing.from = START;
        airing.station_verified = false;
        assert_ne!(event(&airing).key, first.key);
    }
}
