//! Read a local playlist and guide for the finder, and fetch the public schedule.
use crate::inspection::{ChannelRef, SportsAiring, SportsChannel, SportsEvidence, TimeWindow};
use crate::sports::fixtures::{FixtureProvider, FixtureRecord, FixtureWindow, espn::Espn};
use crate::{Ports, Runtime};
use iptv_core::sports::leagues::{EventShape, LEAGUES, Schedule};
use iptv_core::sports::{Interval, LeagueKey};
use iptv_epg::{
    ChannelKey, FeedId, MatchIndex, MatchKind, Overrides, ParseOptions, PlaylistChannel, XmltvItem,
    XmltvParser, XmltvProgram,
};
use iptv_import::CancelToken;
use iptv_library::SourceId;
use iptv_providers::m3u::M3uParser;
use std::collections::HashMap;
use std::io;
use std::path::Path;

const CHUNK: usize = 1 << 20;
const FEED: FeedId = FeedId(1);
/// Used for a last listing that has no stop time.
const OPEN_LISTING: i64 = 3 * 3_600;

/// Read a playlist and the listings that overlap `window`.
///
/// # Errors
///
/// Returns an error for a playlist or guide that can't be parsed. The message
/// contains no channel names or addresses.
pub fn evidence(playlist: &[u8], guide: &[u8], window: Interval) -> io::Result<SportsEvidence> {
    let invalid = |what: &'static str| io::Error::new(io::ErrorKind::InvalidData, what);
    let mut parser = M3uParser::new();
    for chunk in playlist.chunks(CHUNK) {
        parser
            .try_feed(chunk)
            .map_err(|_| invalid("the playlist is too large"))?;
    }
    let playlist = parser.finish();
    if playlist.error.is_some() {
        return Err(invalid("the playlist is too large"));
    }
    if playlist.channels.items.is_empty() {
        return Err(invalid("the playlist has no channels"));
    }
    let groups: HashMap<_, _> = playlist
        .groups
        .iter()
        .map(|group| (&group.id, group.name.as_str()))
        .collect();

    let mut listed = Vec::new();
    let mut programmes: HashMap<String, Vec<XmltvProgram>> = HashMap::new();
    let mut reader = XmltvParser::new(ParseOptions::default());
    let mut keep = |item: XmltvItem| match item {
        XmltvItem::Channel(channel) => listed.push(channel),
        XmltvItem::Program(program) => {
            // Without a stop, a listing lasts until the next one, so keep early starts.
            if program.start < window.end()
                && program.stop.is_none_or(|stop| stop > window.start())
                && program.start > window.start() - 86_400
            {
                programmes
                    .entry(program.channel.clone())
                    .or_default()
                    .push(program);
            }
        }
    };
    for chunk in guide.chunks(CHUNK) {
        reader
            .feed(chunk, &mut keep)
            .map_err(|_| invalid("the guide can't be read"))?;
    }
    reader
        .finish(&mut keep)
        .map_err(|_| invalid("the guide can't be read"))?;
    for list in programmes.values_mut() {
        list.sort_by_key(|program| program.start);
    }

    let channels: Vec<_> = playlist
        .channels
        .items
        .iter()
        .filter(|channel| !channel.radio)
        .collect();
    let keys: Vec<_> = channels
        .iter()
        .map(|channel| ChannelKey::new(channel.id.as_str()))
        .collect();
    let mut index = MatchIndex::new();
    index.add_source(FEED, 0, &listed);
    let bound = index.match_channels(
        channels
            .iter()
            .zip(&keys)
            .map(|(channel, key)| PlaylistChannel {
                key,
                tvg_id: channel.epg_id.as_deref(),
                name: &channel.name,
                tvg_name: channel.epg_name.as_deref(),
            }),
        &Overrides::default(),
    );

    let mut result = SportsEvidence {
        airings: Vec::new(),
        channels: Vec::with_capacity(channels.len()),
        complete: true,
        stale: false,
        follows: Vec::new(),
    };
    for (channel, key) in channels.into_iter().zip(&keys) {
        let binding = bound.matches.get(key).and_then(|found| found.first());
        let list = binding
            .and_then(|found| programmes.get(&found.epg_id))
            .map_or(&[][..], Vec::as_slice);
        let reference = ChannelRef {
            source: SourceId(1),
            content: channel.id.clone(),
        };
        let shift = i64::from(channel.epg_shift_minutes.unwrap_or(0)) * 60;
        let mut occupied = Vec::new();
        for (at, program) in list.iter().enumerate() {
            let next = list.get(at + 1).map(|next| next.start);
            let from = program.start + shift;
            let to = shift
                + program
                    .stop
                    .or(next)
                    .unwrap_or(program.start + OPEN_LISTING);
            if to <= window.start() || from >= window.end() || to <= from {
                continue;
            }
            occupied.push(TimeWindow { from, to });
            result.airings.push(SportsAiring {
                channel: reference.clone(),
                source_incarnation: "file".into(),
                source_name: "Playlist file".into(),
                channel_name: channel.name.clone(),
                station_name: Some(channel.name.clone()),
                station: None,
                station_verified: binding.is_some_and(|found| found.kind == MatchKind::TvgId),
                from,
                to,
                title: program.title.clone(),
                sub_title: program.sub_title.clone(),
                category: program.categories.join(" "),
                description: program.desc.clone(),
                explicit_end: program.stop.is_some(),
                overlap_trimmed: false,
                broadcast: program.broadcast,
                fresh_until: None,
                revision: String::new(),
            });
        }
        result.channels.push(SportsChannel {
            key: reference,
            source_incarnation: "file".into(),
            source_name: "Playlist file".into(),
            name: channel.name.clone(),
            station_name: Some(channel.name.clone()),
            epg_id: channel.epg_id.clone(),
            epg_name: channel.epg_name.clone(),
            group_name: match channel.groups.as_slice() {
                [only] => groups.get(only).map(|name| (*name).to_owned()),
                _ => None,
            },
            unlisted: occupied.is_empty(),
            occupied,
        });
    }
    Ok(result)
}

/// Fetch public schedules for the given window. The request holds only the
/// league and dates. `directory` is an empty private directory for the client.
///
/// # Errors
///
/// Returns an error when `wanted` is unknown or its schedule is unavailable.
pub async fn schedule(
    directory: &Path,
    wanted: Option<&str>,
    window: Interval,
) -> io::Result<Vec<FixtureRecord>> {
    let window = Interval::new(
        window.start(),
        window
            .end()
            .min(window.start() + Schedule::MAX_QUERY_SECONDS),
    )
    .ok_or_else(|| io::Error::other("the period is empty"))?;
    let owner = Runtime::new(Ports::new(directory.to_owned(), |_| {
        Err(crate::Error::key_unavailable("the finder opens no profile"))
    }));
    let provider = Espn::new(owner.network().as_ref(), owner.services())
        .map_err(|_| io::Error::other("cannot start the schedule client"))?
        .for_coverage();
    let mut records = Vec::new();
    let mut answered = false;
    for league in LEAGUES.iter().filter(|league| {
        league.shape == EventShape::TeamMatch
            && league.espn.is_some_and(|espn| espn.discovery_enabled)
            && wanted.is_none_or(|key| key == league.key)
    }) {
        let scope = FixtureWindow::new(LeagueKey(league.key.to_owned()), window)
            .ok_or_else(|| io::Error::other("the period is too long"))?;
        if let Ok(batch) = provider.fixtures(scope, CancelToken::default()).await {
            answered = true;
            records.extend(batch.records);
        }
    }
    if answered {
        Ok(records)
    } else {
        Err(io::Error::other("no schedule is available"))
    }
}
