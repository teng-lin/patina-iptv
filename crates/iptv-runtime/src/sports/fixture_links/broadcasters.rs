//! ESPN broadcaster metadata can suggest local channels without creating airing proof.
use super::{SportsOption, SportsSnapshot, automatic, directory, fixtures};
use crate::inspection::{ChannelRef, SportsChannel};
use crate::sports::{TeamFeed, local};
use iptv_core::live::Identity;
use iptv_core::sports::mappings::{Binding, Item, Priority, Target, priority as mapping_priority};
use iptv_core::sports::{
    BroadcastOffer, EventKey, EventStatus, FixtureRef, Interval, TeamKey, WatchStatus,
    leagues::matchup_for,
};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

const MAX_PER_GAME: usize = 8;
const MAX_SUGGESTIONS: usize = 2_000;

type Pair = [TeamKey; 2];

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Matchup {
    Canonical(Pair),
    Names([String; 2]),
}

pub(in crate::sports) struct Game {
    identity: FixtureRef,
    key: EventKey,
    interval: Interval,
    teams: Option<Pair>,
    team_names: Option<[String; 2]>,
    upcoming_or_live: bool,
    /// May still occupy a numbered slot. The interval's end is only typical,
    /// so a game reported live keeps its slot when it runs long.
    unfinished: bool,
    live: bool,
    offers: Vec<BroadcastOffer>,
}

impl Game {
    fn from_record(record: &fixtures::FixtureRecord, now: i64) -> Option<Self> {
        let interval = record.event.interval?;
        if !automatic::applies(record) {
            return None;
        }
        let mut teams = automatic::canonical_teams(record);
        if let Some(teams) = &mut teams {
            teams.sort_unstable();
        }
        let team_names = match record.event.participants.as_slice() {
            [left, right] => {
                let mut names = [
                    iptv_search::fold(&left.name),
                    iptv_search::fold(&right.name),
                ];
                names.sort_unstable();
                (!names[0].is_empty() && names[0] != names[1]).then_some(names)
            }
            _ => None,
        };
        let upcoming_or_live = record.event.status != EventStatus::Final && interval.end() > now;
        Some(Self {
            identity: record.identity.clone(),
            key: record.event.key.clone(),
            interval,
            teams,
            team_names,
            upcoming_or_live,
            unfinished: upcoming_or_live || record.event.status == EventStatus::Live,
            live: record.event.status == EventStatus::Live
                || (record.event.status == EventStatus::Scheduled && interval.contains(now)),
            offers: record.broadcasts.clone(),
        })
    }

    /// Whether hints built for `self` still describe `current`. `live` only
    /// orders reads, so a game that starts during a read keeps its hints.
    fn same_publication(&self, current: &Self) -> bool {
        let Self {
            identity,
            key,
            interval,
            teams,
            team_names,
            upcoming_or_live,
            unfinished,
            live: _,
            offers,
        } = self;
        *identity == current.identity
            && *key == current.key
            && *interval == current.interval
            && *teams == current.teams
            && *team_names == current.team_names
            && *upcoming_or_live == current.upcoming_or_live
            && *unfinished == current.unfinished
            && *offers == current.offers
    }
}

pub(in crate::sports) fn games(observed: &fixtures::Observations, now: i64) -> Vec<Game> {
    let mut games: Vec<_> = observed
        .fresh_records()
        .filter_map(|record| Game::from_record(record, now))
        .collect();
    games.sort_unstable_by_key(|game| game.interval);
    games
}

pub(in crate::sports) struct Suggestions {
    game: Game,
    pub(in crate::sports) options: Vec<SuggestedChannel>,
}

pub(in crate::sports) struct SuggestedChannel {
    pub(in crate::sports) choice: SportsOption,
    // Keep every alias so a newly published game can invalidate this slot alone.
    named_slot: Option<BTreeSet<Matchup>>,
}

impl SuggestedChannel {
    fn competes_with(&self, game: &Game) -> bool {
        self.named_slot.as_ref().is_some_and(|matchups| {
            matchups.iter().any(|alias| match alias {
                Matchup::Canonical(pair) => game.teams.as_ref() == Some(pair),
                Matchup::Names(names) => game.team_names.as_ref() == Some(names),
            })
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(in crate::sports) struct Station {
    pub(in crate::sports) name: String,
    pub(in crate::sports) language: Option<&'static str>,
    pub(in crate::sports) country: Option<&'static str>,
    side: Option<&'static str>,
}

pub(in crate::sports) struct Label {
    pub(in crate::sports) station: Station,
    pub(in crate::sports) quality: u8,
    inferred_network: bool,
}

fn language(word: &str) -> Option<&'static str> {
    match word {
        "en" | "eng" | "english" => Some("en"),
        "es" | "spa" | "spanish" | "espanol" | "castellano" | "deportes" => Some("es"),
        "fr" | "fra" | "fre" | "french" | "francais" => Some("fr"),
        "pt" | "por" | "portuguese" | "portugues" => Some("pt"),
        "de" | "deu" | "ger" | "german" | "deutsch" => Some("de"),
        "it" | "ita" | "italian" | "italiano" => Some("it"),
        _ => None,
    }
}

fn country(value: &str) -> Option<&'static str> {
    match value {
        "us" | "usa" | "united states" => Some("us"),
        "ca" | "can" | "canada" => Some("ca"),
        "uk" | "gb" | "united kingdom" => Some("gb"),
        "au" | "aus" | "australia" => Some("au"),
        "mx" | "mex" | "mexico" => Some("mx"),
        "es" | "esp" | "spain" | "espana" => Some("es"),
        _ => None,
    }
}

fn side(word: &str) -> Option<&'static str> {
    match word {
        "home" => Some("home"),
        "away" => Some("away"),
        _ => None,
    }
}

fn quality(word: &str) -> u8 {
    match word {
        "4k" | "2160p" | "uhd" => 4,
        "1080p" | "fhd" => 3,
        "720p" | "hd" => 2,
        "sd" => 1,
        _ => 0,
    }
}

fn call_sign(word: &str) -> bool {
    word.len() == 4
        && word.starts_with(['k', 'w'])
        && word.bytes().all(|byte| byte.is_ascii_lowercase())
}

fn network_affiliation(words: &[String]) -> Option<&'static str> {
    affiliation(words, call_sign)
}

/// Older stations have three-letter call signs, which are too short to trust alone.
fn dashed_affiliation(name: &str) -> Option<&'static str> {
    let short_call = |word: &str| {
        word.len() == 3
            && word.starts_with(['k', 'w'])
            && name.to_ascii_lowercase().contains(&format!("({word})"))
    };
    affiliation(&iptv_search::tokens(name), |word| {
        call_sign(word) || short_call(word)
    })
}

fn affiliation(words: &[String], call: impl Fn(&str) -> bool) -> Option<&'static str> {
    if words.iter().any(|word| {
        matches!(
            word.as_str(),
            "sports" | "news" | "business" | "deportes" | "plus"
        )
    }) {
        return None;
    }
    let local_edition = words
        .iter()
        .any(|word| call(word) || matches!(word.as_str(), "east" | "west"));
    ["abc", "cbs", "nbc", "fox", "cw"]
        .into_iter()
        .find(|network| {
            let digits =
                |tail: &str| !tail.is_empty() && tail.bytes().all(|byte| byte.is_ascii_digit());
            words
                .iter()
                .any(|word| word.strip_prefix(network).is_some_and(digits))
                || words
                    .windows(2)
                    .any(|pair| pair[0] == *network && digits(&pair[1]))
                || (local_edition && words.iter().any(|word| word == network))
        })
}

impl Label {
    fn new(label: &str) -> Self {
        Self::parse(label).0
    }

    // Keep token boundaries for exact regional aliases on fixture offers.
    fn parse(label: &str) -> (Self, Vec<String>) {
        let label = label.trim();
        let prefix = label
            .strip_prefix('[')
            .and_then(|rest| rest.split_once(']'))
            .or_else(|| label.split_once(['|', ':']))
            .or_else(|| label.split_once(" - "))
            .and_then(|(prefix, body)| Some((country(&iptv_search::fold(prefix))?, body)));
        let (country, name) = prefix.map_or((None, label), |(country, name)| (Some(country), name));
        let mut words = iptv_search::tokens(name);
        let quality_rank = words.iter().map(|word| quality(word)).max().unwrap_or(0);
        words.retain(|word| {
            quality(word) == 0
                && !matches!(
                    word.as_str(),
                    "hevc" | "h264" | "h265" | "1080i" | "hdr" | "50fps" | "60fps"
                )
        });

        let mut audio = words.last().and_then(|word| language(word));
        if audio.is_some() && words.last().is_some_and(|word| word != "deportes") {
            words.pop();
            if audio == Some("es") && words.last().is_some_and(|word| word == "en") {
                words.pop();
            }
        }
        let edition = words.last().and_then(|word| side(word));
        if edition.is_some() {
            words.pop();
        }
        audio = audio.or_else(|| words.iter().any(|word| word == "deportes").then_some("es"));
        if let [call, suffix] = words.as_slice()
            && call_sign(call)
            && matches!(suffix.as_str(), "dt" | "tv")
        {
            words.pop();
        }
        let label = Self {
            station: Station {
                name: words.concat(),
                language: audio,
                country,
                side: edition,
            },
            quality: quality_rank,
            inferred_network: false,
        };
        (label, words)
    }

    fn epg_id(id: &str) -> Self {
        let Some((name, area)) = id.rsplit_once('.') else {
            return Self::new(id);
        };
        let Some(country) = country(&area.to_ascii_lowercase()) else {
            return Self::new(id);
        };
        let mut label = Self::new(name);
        label.station.country = Some(country);
        label
    }
}

pub(in crate::sports) struct Channel<'a> {
    row: &'a SportsChannel,
    pub(in crate::sports) label: Label,
    pub(in crate::sports) aliases: Vec<Label>,
    matchups: BTreeSet<Matchup>,
    pub(in crate::sports) event_slot: bool,
    pub(in crate::sports) replay: bool,
}

impl<'a> Channel<'a> {
    fn new(row: &'a SportsChannel) -> Self {
        Self::build(row, false)
    }

    /// Read `CBS - OH - Cleveland (WAAA)` as a local station. [`Channel::new`]
    /// takes its dashes for "versus" and treats the station as an event slot.
    pub(in crate::sports) fn with_dashed_stations(row: &'a SportsChannel) -> Self {
        Self::build(row, true)
    }

    fn build(row: &'a SportsChannel, dashed_stations: bool) -> Self {
        let name = row.station_name.as_deref().unwrap_or(&row.name);
        let mut label = Label::new(name);
        let display = (name != row.name).then(|| Label::new(&row.name));
        if let Some(display) = &display {
            label.quality = label.quality.max(display.quality);
        }
        let epg = row.epg_name.as_deref().map(Label::new);
        let id = row.epg_id.as_deref().map(Label::epg_id);
        let mut aliases: Vec<_> = [display, epg, id].into_iter().flatten().collect();
        for alias in &aliases {
            if label.station.name.is_empty() {
                label.station.name.clone_from(&alias.station.name);
            }
            label.station.language = label.station.language.or(alias.station.language);
            label.station.country = label.station.country.or(alias.station.country);
            label.station.side = label.station.side.or(alias.station.side);
        }

        let names = std::iter::once(name)
            .chain(Some(row.name.as_str()).filter(|other| *other != name))
            .chain(row.epg_name.as_deref());
        let matchups: BTreeSet<_> = names
            .clone()
            .flat_map(|name| {
                std::iter::once(name).chain(name.rsplit(['|', ':']).next().map(str::trim))
            })
            .flat_map(|title| {
                [
                    automatic::channel_pair(title).map(Matchup::Canonical),
                    directory::slot_team_names(title).map(Matchup::Names),
                ]
                .into_iter()
                .flatten()
            })
            .collect();
        let numbered = names.clone().any(numbered_slot);
        let dashed_station = dashed_stations
            && !numbered
            && names.clone().all(|name| !prints_versus(name))
            && dashed_affiliation(name).is_some();
        let event_slot = numbered || !matchups.is_empty() && !dashed_station;
        let replay = names.clone().any(|name| {
            iptv_search::tokens(name)
                .iter()
                .any(|word| matches!(word.as_str(), "replay" | "encore" | "delayed" | "timeshift"))
        });
        if !event_slot {
            let words = iptv_search::tokens(name);
            let mut call_signs = words.iter().filter(|word| call_sign(word));
            if let Some(call) = call_signs.next().filter(|_| call_signs.next().is_none()) {
                aliases.push(Label::new(call));
            }
            let network = if dashed_station {
                dashed_affiliation(name)
            } else {
                network_affiliation(&words)
            };
            if let Some(network) = network {
                let mut alias = Label::new(network);
                alias.inferred_network = true;
                aliases.push(alias);
            }
        }
        Self {
            row,
            label,
            aliases,
            matchups,
            event_slot,
            replay,
        }
    }
}

fn prints_versus(name: &str) -> bool {
    name.contains('@')
        || iptv_search::tokens(name)
            .iter()
            .any(|word| matches!(word.as_str(), "vs" | "v" | "versus" | "at"))
}

fn numbered_slot(name: &str) -> bool {
    let words = iptv_search::tokens(name);
    words.windows(2).any(|pair| {
        pair[1].bytes().all(|byte| byte.is_ascii_digit())
            && (matches!(
                pair[0].as_str(),
                "event"
                    | "game"
                    | "slot"
                    | "feed"
                    | "feeds"
                    | "match"
                    | "popup"
                    | "ppv"
                    | "pass"
                    | "lp"
                    | "plus"
            ) || fixtures::espn_league(&pair[0]).is_some())
    })
}

fn without_country(label: &str) -> &str {
    label
        .split_once(' ')
        .filter(|(prefix, _)| country(prefix).is_some())
        .map_or(label, |(_, rest)| rest)
}

#[cfg(test)]
mod team_tests;

pub(in crate::sports) fn group_league(group: &str) -> Option<&'static str> {
    let group = iptv_search::fold(group);
    let label = without_country(&group);
    let league_name = label
        .strip_suffix(" team channels")
        .or_else(|| label.strip_suffix(" teams"))
        .unwrap_or(label);
    if let Some((prefix, suffix)) = league_name.split_once(' ')
        && let Some(league) = iptv_core::sports::leagues::league(prefix)
        && league.feed_prefixes().contains(&suffix)
    {
        return Some(league.key);
    }
    let directory::GuideLeague::Competition(league) = directory::category_league(league_name)?
    else {
        return None;
    };
    Some(league.key)
}

/// The scan order is a retrieval hint only. Cache group classification for
/// this authorized read so a renamed group cannot inherit an old decision.
pub(in crate::sports) fn active_targets(games: &[Game]) -> std::collections::HashSet<Target> {
    use iptv_core::sports::{LeagueKey, leagues::league};
    let mut targets = std::collections::HashSet::new();
    for game in games.iter().filter(|game| game.upcoming_or_live) {
        let key = &game.identity.league;
        targets.insert(Target::League(LeagueKey(key.clone())));
        if let Some(espn) = league(key).and_then(|entry| entry.espn) {
            targets.insert(Target::Sport(espn.sport.to_owned()));
        }
        targets.extend(game.teams.iter().flatten().cloned().map(Target::Team));
    }
    targets
}

// These ranks only order automatic evidence reads. Preferences and explicit
// mappings still take precedence. Never use a broadcaster hint as proof.
const LIVE_STATION: u8 = 0;
const LIVE_LEAGUE: u8 = 1;
const UPCOMING_LEAGUE: u8 = 2;
const UPCOMING_HINT: u8 = 3;
const SPORTS_GROUP: u8 = 4;
const UNRELATED: u8 = 5;

pub(in crate::sports) fn scan_priority(
    games: &[Game],
) -> impl FnMut(Option<&str>, Option<&str>, Option<&str>) -> u8 + use<> {
    let mut leagues = BTreeMap::new();
    let mut stations = BTreeMap::new();
    // Insert live hints last so a shared station keeps its best rank.
    for live in [false, true] {
        for game in games
            .iter()
            .filter(|g| g.upcoming_or_live && g.live == live)
        {
            leagues.insert(
                game.identity.league.clone(),
                if live { LIVE_LEAGUE } else { UPCOMING_LEAGUE },
            );
            for offer in &game.offers {
                for key in Offer::new(offer).keys {
                    stations.insert(key, if live { LIVE_STATION } else { UPCOMING_HINT });
                }
            }
        }
    }
    let mut groups = BTreeMap::<String, u8>::new();
    move |group, station, epg_id| {
        let group = group.unwrap_or_default();
        let rank = groups.get(group).copied().unwrap_or_else(|| {
            let rank = match group_league(group) {
                Some(key) => leagues.get(key).copied().unwrap_or(SPORTS_GROUP),
                None => iptv_search::tokens(group)
                    .iter()
                    .map(|word| match leagues.get(word) {
                        Some(&LIVE_LEAGUE) => LIVE_LEAGUE,
                        Some(_) => UPCOMING_HINT,
                        None if matches!(word.as_str(), "sports" | "sport") => SPORTS_GROUP,
                        None => UNRELATED,
                    })
                    .min()
                    .unwrap_or(UNRELATED),
            };
            groups.insert(group.to_owned(), rank);
            rank
        });
        let league = epg_id
            .and_then(|id| id.rsplit_once('.'))
            .and_then(|(_, key)| leagues.get(&key.to_ascii_lowercase()));
        let rank = rank.min(league.copied().unwrap_or(UNRELATED));
        if !stations.is_empty()
            && let Some(name) = station
            && let Some(&hint) = stations.get(&Label::new(name).station.name)
        {
            return rank.min(hint);
        }
        rank
    }
}

// A guide ID is a team hint, never proof of an airing. Conflicting original
// labels must not silently select either team. Ignore viewer renames.
#[cfg(test)]
fn dedicated_team(row: &SportsChannel) -> Option<TeamKey> {
    team_hint(
        row.group_name.as_deref(),
        row.station_name.as_deref(),
        row.epg_id.as_deref(),
    )
}

#[cfg(test)]
fn team_hint(group: Option<&str>, station: Option<&str>, epg_id: Option<&str>) -> Option<TeamKey> {
    team_hint_for_league(group.and_then(group_league), station, epg_id)
}

pub(in crate::sports) fn mapped_team_hint(
    group: Option<&str>,
    station: Option<&str>,
    epg_id: Option<&str>,
    bindings: &[Binding],
) -> Option<TeamKey> {
    let mut leagues = bindings.iter().filter_map(|rule| match &rule.target {
        Target::League(key) if rule.priority != Priority::Ignore => Some(key.0.as_str()),
        _ => None,
    });
    let league = leagues
        .next()
        .filter(|first| leagues.all(|other| other == *first));
    let team = team_hint_for_league(
        league.or_else(|| group.and_then(group_league)),
        station,
        epg_id,
    )?;
    let priority = mapping_priority(bindings, team.league()?, std::slice::from_ref(&team));
    (priority != Some(Priority::Ignore)).then_some(team)
}

fn team_hint_for_league(
    group: Option<&str>,
    station: Option<&str>,
    epg_id: Option<&str>,
) -> Option<TeamKey> {
    let from_id = epg_id.and_then(directory::team_from_epg_id);
    let league = group.or_else(|| from_id.as_ref()?.key.league())?;
    if from_id
        .as_ref()
        .is_some_and(|team| team.key.league() != Some(league))
    {
        return None;
    }
    let station = station?;
    if station.contains('@') {
        return None;
    }
    let station = iptv_search::fold(station);
    let mut name = without_country(&station);
    if let Some((prefix, rest)) = directory::title_league(name) {
        if !prefix.accepts(league) {
            return None;
        }
        name = rest;
    }
    let metadata = iptv_core::sports::leagues::league(league)?;
    if let Some(rest) = metadata
        .feed_prefixes()
        .iter()
        .find_map(|prefix| name.strip_prefix(prefix)?.strip_prefix(' '))
    {
        name = rest;
        if directory::title_league(name).is_some_and(|(prefix, _)| !prefix.accepts(league)) {
            return None;
        }
    }
    // Keep decorations at the edge so the roster still checks the entire label.
    let team_feeds = metadata.has_team_editions();
    while let Some((rest, suffix)) = name.rsplit_once(' ') {
        if quality(suffix) == 0
            && !(team_feeds
                && (side(suffix).is_some()
                    || language(suffix).is_some()
                    || matches!(suffix, "feed" | "hevc" | "h264")))
        {
            break;
        }
        name = rest;
    }
    // The mapping catalog also calls this without Channel's event-slot filter.
    if name.split_whitespace().any(|word| {
        word.bytes().all(|byte| byte.is_ascii_digit())
            || matches!(word, "vs" | "v" | "at" | "versus")
    }) {
        return None;
    }
    let from_name = directory::team_from_name(league, name);
    match (from_id, from_name) {
        (Some(id), Some(label)) if id.key != label.key => None,
        (Some(id), _) => Some(id.key),
        (None, Some(label)) => Some(label.key),
        _ => None,
    }
}

pub(in crate::sports) struct Offer {
    pub(in crate::sports) keys: Vec<String>,
    pub(in crate::sports) language: Option<&'static str>,
    country: Option<&'static str>,
    side: Option<&'static str>,
    specific: bool,
}

#[cfg(test)]
mod offer_tests;

impl Offer {
    pub(in crate::sports) fn new(offer: &BroadcastOffer) -> Self {
        let (label, words) = Label::parse(&offer.network);
        let network = label.station;
        let affiliate = offer
            .affiliate
            .as_deref()
            .map(|name| Label::new(name).station);
        let area = offer.region.as_deref().map(iptv_search::fold);
        let market = area.as_deref().and_then(country);
        let side = area.as_deref().and_then(side);
        let region = area.as_deref().filter(|value| {
            market.is_none()
                && side.is_none()
                && !matches!(
                    *value,
                    "" | "local" | "regional" | "national" | "international"
                )
        });
        // An unusable affiliate must not turn into a network-wide hint.
        let (mut keys, specific) = if affiliate
            .as_ref()
            .is_some_and(|label| !label.name.chars().any(char::is_alphabetic))
        {
            (Vec::new(), true)
        } else if let Some(affiliate) = &affiliate {
            let affiliate = &affiliate.name;
            (
                vec![
                    affiliate.clone(),
                    format!("{}{affiliate}", network.name),
                    format!("{affiliate}{}", network.name),
                ],
                true,
            )
        } else if let Some(region) = region {
            // Regions are literal market names. Parsing them as station labels
            // could discard a region that happens to be a language code.
            let area_words = iptv_search::tokens(region);
            let region = area_words.concat();
            let name = &network.name;
            let keys = if !name.chars().any(char::is_alphabetic) {
                Vec::new()
            } else if let Some(rest) = words.strip_prefix(area_words.as_slice()) {
                vec![name.clone(), format!("{}{region}", rest.concat())]
            } else if let Some(rest) = words.strip_suffix(area_words.as_slice()) {
                vec![name.clone(), format!("{region}{}", rest.concat())]
            } else if words
                .windows(area_words.len())
                .any(|part| part == area_words)
            {
                vec![name.clone()]
            } else {
                vec![format!("{name}{region}"), format!("{region}{name}")]
            };
            (keys, true)
        } else {
            (vec![network.name.clone()], false)
        };
        keys.retain(|key| key.chars().any(char::is_alphabetic));

        let mut result = Self {
            keys,
            language: offer
                .language
                .as_deref()
                .and_then(|value| {
                    iptv_search::tokens(value)
                        .first()
                        .and_then(|word| language(word))
                })
                .or_else(|| affiliate.as_ref().and_then(|label| label.language))
                .or(network.language),
            country: market
                .or(network.country)
                .or_else(|| affiliate.as_ref().and_then(|label| label.country)),
            side: side
                .or(network.side)
                .or_else(|| affiliate.as_ref().and_then(|label| label.side)),
            specific,
        };
        if !result.accepts(&network)
            || affiliate
                .as_ref()
                .is_some_and(|label| !result.accepts(label))
        {
            result.keys.clear();
        }
        result
    }

    pub(in crate::sports) fn accepts(&self, station: &Station) -> bool {
        let compatible = |local: Option<&str>, remote: Option<&str>| {
            local
                .zip(remote)
                .is_none_or(|(local, remote)| local == remote)
        };
        compatible(station.language, self.language)
            && compatible(station.country, self.country)
            && compatible(station.side, self.side)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Rank {
    matchup: bool,
    team: bool,
    affiliate: bool,
    audio: bool,
    market: bool,
    direct: bool,
    quality: u8,
}

fn match_offer(channel: &Channel<'_>, alias: &Label, offer: &Offer) -> Option<Rank> {
    let label = &channel.label.station;
    let audio = label.language.or(alias.station.language);
    let country = label.country.or(alias.station.country);
    let side = label.side.or(alias.station.side);
    if !offer.accepts(label) || !offer.accepts(&alias.station) {
        return None;
    }
    Some(Rank {
        matchup: false,
        team: false,
        affiliate: offer.specific,
        audio: audio.is_some() && audio == offer.language,
        market: country.is_some() && country == offer.country
            || side.is_some() && side == offer.side,
        direct: !alias.inferred_network,
        quality: channel.label.quality,
    })
}

#[cfg(test)]
pub(in crate::sports) fn collect<'a>(
    games: Vec<Game>,
    guide_window: Interval,
    rows: &[SportsChannel],
    choices: impl IntoIterator<Item = &'a SportsOption>,
) -> Vec<Suggestions> {
    collect_with_feeds(
        games,
        guide_window,
        rows,
        choices,
        &BTreeMap::new(),
        &BTreeMap::new(),
        &mut Vec::new(),
    )
}

#[cfg(test)]
pub(in crate::sports) fn collect_with_feeds<'a>(
    games: Vec<Game>,
    guide_window: Interval,
    rows: &[SportsChannel],
    choices: impl IntoIterator<Item = &'a SportsOption>,
    preferred: &BTreeMap<TeamKey, Identity>,
    rules: &BTreeMap<ChannelRef, Vec<Binding>>,
    feeds: &mut Vec<TeamFeed>,
) -> Vec<Suggestions> {
    let viewer = Viewer {
        resolver: &Default::default(),
        preferred,
        rules,
        plays: &BTreeMap::new(),
    };
    collect_for_viewer(games, guide_window, rows, choices, viewer, feeds)
}

/// Reviewed suggestions and separate viewer ranking inputs. Neither grants playback.
#[derive(Clone, Copy)]
pub(in crate::sports) struct Viewer<'a> {
    pub resolver: &'a iptv_core::resolver::Resolver,
    pub preferred: &'a BTreeMap<TeamKey, Identity>,
    pub rules: &'a BTreeMap<ChannelRef, Vec<Binding>>,
    /// Live plays by channel. Channels outside the authorized read are ignored.
    pub plays: &'a BTreeMap<ChannelRef, u32>,
}

/// The value most of the viewer's channels carry. Unlabeled channels count
/// against it, so one labeled channel cannot speak for the rest.
fn usual(values: &[Option<&'static str>]) -> Option<&'static str> {
    values.iter().copied().flatten().find(|value| {
        2 * values
            .iter()
            .filter(|other| **other == Some(*value))
            .count()
            > values.len()
    })
}

pub(in crate::sports) fn collect_for_viewer<'a>(
    games: Vec<Game>,
    guide_window: Interval,
    rows: &[SportsChannel],
    choices: impl IntoIterator<Item = &'a SportsOption>,
    viewer: Viewer<'_>,
    feeds: &mut Vec<TeamFeed>,
) -> Vec<Suggestions> {
    let Viewer {
        resolver,
        preferred,
        rules,
        plays,
    } = viewer;
    let mut mapped = std::collections::HashMap::<&Identity, Vec<&TeamKey>>::new();
    for (team, channel) in preferred {
        mapped.entry(channel).or_default().push(team);
    }
    let offers: Vec<Vec<_>> = games
        .iter()
        .map(|game| game.offers.iter().map(Offer::new).collect())
        .collect();
    let wanted: BTreeSet<_> = offers
        .iter()
        .flatten()
        .flat_map(|offer| &offer.keys)
        .collect();
    let channels: Vec<_> = rows.iter().map(Channel::new).collect();
    let choices: Vec<_> = choices.into_iter().collect();
    let listed: std::collections::HashSet<_> = choices
        .iter()
        .map(|choice| &choice.option.channel)
        .collect();
    let mut priority = scan_priority(&games);
    let mut assigned = BTreeMap::new();
    let mut preferred_indices = BTreeMap::new();
    let mut by_team = BTreeMap::<TeamKey, Vec<usize>>::new();
    // Identical provider labels across eligible sources are ambiguous.
    let mut proposed = BTreeMap::new();
    let mut by_station = BTreeMap::<&str, Vec<(usize, &Label)>>::new();
    let mut fixtures_by_matchup = BTreeMap::<Matchup, Vec<usize>>::new();
    for (index, game) in games.iter().enumerate() {
        if !game.unfinished {
            continue;
        }
        for matchup in [
            game.teams.clone().map(Matchup::Canonical),
            game.team_names.clone().map(Matchup::Names),
        ]
        .into_iter()
        .flatten()
        {
            fixtures_by_matchup.entry(matchup).or_default().push(index);
        }
    }
    let mut slots_by_fixture = vec![Vec::new(); games.len()];
    for (index, channel) in channels.iter().enumerate() {
        if channel.replay {
            continue;
        }
        let mut fixtures = channel
            .matchups
            .iter()
            .filter_map(|matchup| fixtures_by_matchup.get(matchup))
            .flatten();
        if let Some(first) = fixtures.next()
            && fixtures.all(|other| other == first)
        {
            slots_by_fixture[*first].push(index);
        }
        let bindings = rules.get(&channel.row.key).map_or(&[][..], Vec::as_slice);
        if !bindings.is_empty() {
            assigned.insert(index, bindings);
        }
        if !channel.event_slot {
            let row = channel.row;
            let identity = Identity {
                source: row.key.source.0,
                incarnation: row.source_incarnation.clone(),
                channel: row.key.content.to_string(),
            };
            let detected = mapped_team_hint(
                row.group_name.as_deref(),
                row.station_name.as_deref(),
                row.epg_id.as_deref(),
                bindings,
            );
            if detected.is_none()
                && !mapped.contains_key(&identity)
                && bindings.is_empty()
                && let (Some(group), Some(station)) = (&row.group_name, &row.station_name)
            {
                for (team, expires) in resolver.teams(Some(group), Some(station)) {
                    proposed
                        .entry((team, group, station))
                        .and_modify(|slot| *slot = None)
                        .or_insert(Some((index, expires)));
                }
            }
            if let Some(team) = &detected {
                by_team.entry(team.clone()).or_default().push(index);
            }
            if let Some(teams) = mapped.get(&identity) {
                for &team in teams {
                    if detected.is_none() {
                        by_team.entry(team.clone()).or_default().push(index);
                    }
                    if detected.as_ref().is_none_or(|known| known == team) {
                        preferred_indices.insert(team, index);
                    }
                }
            }
            if detected.is_some()
                || bindings.iter().any(|rule| {
                    matches!(rule.subject.item, Item::Channel(_))
                        && rule.priority != Priority::Ignore
                })
                || mapped.contains_key(&identity)
                || priority(
                    row.group_name.as_deref(),
                    row.station_name.as_deref(),
                    row.epg_id.as_deref(),
                ) < UNRELATED
                || listed.contains(&identity)
            {
                feeds.push(TeamFeed {
                    channel: identity,
                    name: row.name.clone(),
                    source: row.source_name.clone(),
                    team: detected,
                });
            }
            for alias in std::iter::once(&channel.label).chain(&channel.aliases) {
                if wanted.contains(&alias.station.name) {
                    by_station
                        .entry(&alias.station.name)
                        .or_default()
                        .push((index, alias));
                }
            }
        }
    }
    let mut by_channel = BTreeMap::<(i64, &str), Vec<&SportsOption>>::new();
    for choice in choices.into_iter().filter(|choice| choice.can_dismiss()) {
        let channel = &choice.option.channel;
        by_channel
            .entry((channel.source, &channel.channel))
            .or_default()
            .push(choice);
    }

    let played = |index: usize| plays.get(&channels[index].row.key).copied().unwrap_or(0);
    let watched: Vec<_> = channels
        .iter()
        .enumerate()
        .filter(|(index, channel)| {
            let key = &channel.row.key;
            played(*index) > 0
                || preferred.values().any(|saved| {
                    saved.source == key.source.0
                        && saved.incarnation == channel.row.source_incarnation
                        && saved.channel == key.content.as_str()
                })
        })
        .map(|(_, channel)| &channel.label.station)
        .collect();
    let usual_language = usual(&watched.iter().map(|s| s.language).collect::<Vec<_>>());
    let usual_country = usual(&watched.iter().map(|s| s.country).collect::<Vec<_>>());

    let mut resolved = BTreeMap::<&str, Vec<_>>::new();
    for ((team, _, _), row) in proposed {
        if let Some(pair) = row {
            resolved.entry(team).or_default().push(pair);
        }
    }
    let mut remaining = MAX_SUGGESTIONS;
    let mut output = Vec::new();
    for ((game, slots), broadcasters) in games.into_iter().zip(slots_by_fixture).zip(&offers) {
        if remaining == 0 {
            break;
        }
        if !game.upcoming_or_live {
            continue;
        }
        let mut matches = BTreeMap::new();
        for offer in broadcasters {
            for (index, alias) in offer
                .keys
                .iter()
                .filter_map(|key| by_station.get(key.as_str()))
                .flatten()
                .copied()
            {
                if let Some(rank) = match_offer(&channels[index], alias, offer) {
                    matches
                        .entry(index)
                        .and_modify(|prior: &mut Rank| *prior = (*prior).max(rank))
                        .or_insert(rank);
                }
            }
        }
        // A dedicated station can carry successive fixtures for the same
        // team. Unlike a named event slot, it is not tied to a single game.
        for team in game.teams.iter().flatten() {
            // Only offer rules valid through the entire game, so a short
            // assignment cannot expire inside the cached fixture interval.
            let extra = resolved
                .get(team.0.as_str())
                .into_iter()
                .flatten()
                .filter(|(_, expires)| expires.is_none_or(|end| game.interval.end() <= end))
                .map(|(index, _)| index);
            for &index in by_team.get(team).into_iter().flatten().chain(extra) {
                let channel = &channels[index];
                // Independent broadcaster evidence retains its own rank and rules.
                matches.entry(index).or_insert(Rank {
                    matchup: false,
                    team: true,
                    affiliate: false,
                    audio: false,
                    market: false,
                    direct: true,
                    quality: channel.label.quality,
                });
            }
        }
        for index in slots {
            matches.insert(
                index,
                Rank {
                    matchup: true,
                    team: false,
                    affiliate: false,
                    audio: false,
                    market: false,
                    direct: true,
                    quality: channels[index].label.quality,
                },
            );
        }

        let teams = game.teams.as_ref().map_or(&[][..], |pair| pair.as_slice());
        let mut preferences = BTreeMap::new();
        for (&index, &bindings) in &assigned {
            let Some(priority) = mapping_priority(bindings, &game.identity.league, teams) else {
                continue;
            };
            if priority == Priority::Ignore {
                // An explicit team pin is more specific than a group exclusion.
                // Only inferred choices live here. Verified guide options stay intact.
                if !teams
                    .iter()
                    .any(|team| preferred_indices.get(team) == Some(&index))
                {
                    matches.remove(&index);
                }
                continue;
            }
            preferences.insert(index, priority);
            // A whole sport or league group narrows retrieval, but it doesn't
            // imply that every member carries every game.
            if !channels[index].event_slot
                && bindings.iter().any(|rule| {
                    rule.priority == priority
                        && rule.target.applies(&game.identity.league, teams)
                        && (matches!(rule.subject.item, Item::Channel(_))
                            || matches!(rule.target, Target::Team(_)))
                })
            {
                matches.entry(index).or_insert(Rank {
                    matchup: false,
                    team: true,
                    affiliate: false,
                    audio: false,
                    market: false,
                    direct: true,
                    quality: channels[index].label.quality,
                });
            }
        }
        let mut ranked: Vec<_> = matches.into_iter().collect();
        ranked.sort_unstable_by_key(|&(index, rank)| {
            let station = &channels[index].label.station;
            let preferred = game
                .teams
                .iter()
                .flatten()
                .any(|team| preferred_indices.get(team) == Some(&index));
            (
                !preferred,
                match preferences.get(&index) {
                    Some(Priority::Preferred) => 0,
                    Some(Priority::Fallback) => 2,
                    _ => 3,
                },
                // A channel named for this game is evidence. Habit comes after it.
                !rank.matchup,
                Reverse(played(index)),
                usual_language.is_none() || station.language != usual_language,
                usual_country.is_none() || station.country != usual_country,
                Reverse(rank),
                &channels[index].row.key,
            )
        });
        let existing = |index: usize| {
            let key = &channels[index].row.key;
            by_channel.get(&(key.source.0, key.content.as_str()))
        };
        // A definite guide airing takes precedence over a guessed copy of the same station.
        let mut stations: BTreeSet<_> = ranked
            .iter()
            .filter(|(index, _)| {
                !channels[*index].label.station.name.is_empty()
                    && existing(*index).is_some_and(|choices| {
                        choices.iter().any(|choice| {
                            choice.option.status == WatchStatus::Confirmed
                                && covers_game(choice, &game)
                        })
                    })
            })
            .map(|(index, _)| {
                let entry = &channels[*index];
                (entry.row.key.source, &entry.label.station)
            })
            .collect();
        let options: Vec<_> = ranked
            .into_iter()
            .filter(|(index, rank)| {
                let entry = &channels[*index];
                // Keep occupied rows through the confirmed-station pass above
                // so unlisted quality variants cannot duplicate a proven feed.
                if rank.team
                    && (game.interval.start() < guide_window.start()
                        || game.interval.end() > guide_window.end()
                        || entry.row.occupied.iter().any(|span| {
                            span.from < game.interval.end() && game.interval.start() < span.to
                        }))
                {
                    return false;
                }
                !existing(*index)
                    .is_some_and(|choices| choices.iter().any(|choice| covers_game(choice, &game)))
                    && (entry.label.station.name.is_empty()
                        || stations.insert((entry.row.key.source, &entry.label.station)))
            })
            .take(MAX_PER_GAME.min(remaining))
            .map(|(index, rank)| SuggestedChannel {
                choice: local::channel_hint(channels[index].row, game.key.clone(), game.interval),
                named_slot: rank.matchup.then(|| channels[index].matchups.clone()),
            })
            .collect();
        if !options.is_empty() {
            remaining -= options.len();
            output.push(Suggestions { game, options });
        }
    }
    output
}

fn covers_game(choice: &SportsOption, game: &Game) -> bool {
    let airing = choice.option.airing;
    if !airing.overlaps(game.interval) {
        return false;
    }
    let aligned = matchup_for(&game.identity.league)
        .timing
        .aligns(game.interval.start(), airing.start());
    let authoritative = matches!(
        choice.option.status,
        WatchStatus::Confirmed | WatchStatus::Restricted
    );
    (authoritative && (aligned || airing.contains(game.interval.start())))
        || (aligned
            && game.teams.as_ref().is_some_and(|teams| {
                choice
                    .proof()
                    .is_ok_and(|proof| automatic::local_pair(&proof.event).as_ref() == Some(teams))
            }))
}

pub(in crate::sports) fn current(
    suggestions: Vec<Suggestions>,
    observed: &fixtures::Observations,
    now: i64,
) -> Vec<SportsOption> {
    if suggestions.is_empty() {
        return Vec::new();
    }
    // Fixtures can change while the authorized lineup read is in flight.
    let current: BTreeMap<_, _> = observed
        .fresh_records()
        .filter_map(|record| Game::from_record(record, now))
        .map(|game| (game.identity.clone(), game))
        .collect();
    suggestions
        .into_iter()
        .filter(|set| {
            current
                .get(&set.game.identity)
                .is_some_and(|game| set.game.same_publication(game))
        })
        .flat_map(|mut set| {
            set.options.retain(|option| {
                option.named_slot.is_none()
                    || !current.values().any(|other| {
                        other.unfinished
                            && other.identity != set.game.identity
                            && option.competes_with(other)
                    })
            });
            set.options.into_iter().map(|option| option.choice)
        })
        .collect()
}

pub(in crate::sports) fn attach(snapshot: &mut SportsSnapshot, options: Vec<SportsOption>) {
    if options.is_empty() {
        return;
    }
    let key = |choice: &SportsOption| {
        let channel = &choice.option.channel;
        (
            choice.option.event.clone(),
            channel.source,
            channel.incarnation.clone(),
            channel.channel.clone(),
        )
    };
    let mut published: BTreeSet<_> = snapshot.options.iter().map(key).collect();
    for mut choice in options {
        if let Some(canonical) = snapshot.links.projected(&choice.option.event) {
            choice.option.event = canonical.clone();
        }
        if snapshot.fixture_events.contains(&choice.option.event) && published.insert(key(&choice))
        {
            snapshot.options.push(choice);
        }
    }
}

#[cfg(test)]
mod tests;
