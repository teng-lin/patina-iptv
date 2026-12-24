//! Rank a viewer's channels for one named game.
//!
//! The answer is a hint. It names channels, tiers and reasons. It holds no
//! stream address and no airing proof, so it can't start playback. Rows come
//! from an authorized [`SportsEvidence`] read, which already leaves out hidden
//! and restricted channels.

#[cfg(test)]
mod benchmark;
#[cfg(feature = "native")]
pub mod files;
mod names;
#[cfg(test)]
mod tests;

use super::directory;
use super::fixture_links::broadcasters::{self, Channel, Offer};
use super::fixtures::FixtureRecord;
use super::local;
use super::retrieval::NameEvidence;
use crate::inspection::{ChannelRef, SportsAiring, SportsChannel, SportsEvidence};
use iptv_core::live::Identity;
use iptv_core::resolver::Resolver;
use iptv_core::sports::leagues::{League, league, matchup_for};
use iptv_core::sports::mappings::{Binding, Item, Priority, Target, priority as mapping_priority};
use iptv_core::sports::{AiringKind, Event, EventStatus, Interval, TeamKey};
use names::{Cue, Names, TeamId};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;

/// Channels in one answer.
pub const MAX_CHANNELS: usize = 8;
/// Copies of one station in an answer, such as HD and backup feeds.
const MAX_COPIES: usize = 2;
/// More undecided local stations than this is a list, not an answer.
const MAX_UNDECIDED: usize = 3;
const MINUTE: i64 = 60;
/// The listing on air this long after kickoff is the one compared with the game.
const SETTLED: i64 = 30 * MINUTE;
/// A game listing can include this much pregame.
const PREGAME: i64 = 90 * MINUTE;
/// Games on one network this close together go to different local stations.
const SAME_SLOT: i64 = 120 * MINUTE;
/// A local station can air one of its network's games on a day with several.
const SAME_DAY: i64 = 300 * MINUTE;
/// Networks whose local stations choose between games.
const LOCAL_NETWORKS: [&str; 5] = ["abc", "cbs", "cw", "fox", "nbc"];

/// The game to find.
#[derive(Clone, Copy, Debug)]
pub struct GameQuery<'a> {
    /// Full names, nicknames, cities or initials, in either order.
    pub teams: [&'a str; 2],
    /// Limit the search to one league key.
    pub league: Option<&'a str>,
    /// Limit the kickoff. Without it, the next or current game is used.
    pub day: Option<Interval>,
}

/// What the viewer has decided about their channels.
#[derive(Clone, Copy)]
pub struct Viewer<'a> {
    /// Sports assignments and exclusions by channel.
    pub rules: &'a BTreeMap<ChannelRef, Vec<Binding>>,
    /// Reviewed resolver rules.
    pub resolver: &'a Resolver,
}

/// How strongly the evidence supports a channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tier {
    /// Current evidence names the game, or its only network agrees with the guide.
    VeryLikely,
    /// One good sign and nothing against it.
    Likely,
    /// Worth a look, with a stated doubt.
    Possible,
}

/// One plain reason for a channel's place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reason {
    /// The guide names both teams at kickoff.
    GuideNamesGame,
    /// The guide has an unnamed game from this league at kickoff.
    GuideShowsLeague,
    /// The guide names one of the teams at kickoff.
    GuideNamesOneTeam,
    /// The channel is named for this matchup.
    NamedForGame,
    /// The date in the channel's name matches.
    NameHasDate,
    /// The network has no competing game.
    OnlyGameOnNetwork(String),
    /// The network splits this slot, and the station is in a team's home market.
    HomeMarket {
        /// The network carrying the game.
        network: String,
        /// The place found in the channel's labels.
        city: String,
    },
    /// The network splits this slot, and the station's market is unknown.
    MarketDecides {
        /// The network carrying the game.
        network: String,
        /// Its games around that time.
        games: usize,
    },
    /// A channel dedicated to one team.
    TeamFeed(String),
    /// A reviewed rule suggests this channel for a team.
    ReviewedRule,
    /// The viewer assigned this channel.
    ViewerChoice,
    /// The channel has no listing at kickoff.
    NoListing,
    /// The guide data is out of date.
    StaleGuide,
    /// The guide may belong to another station.
    UnverifiedGuide,
    /// The guide lists something else at kickoff.
    GuideDisagrees,
    /// The channel is named for something else.
    NameDisagrees,
    /// The listing starts long before kickoff.
    StartsEarly,
    /// The names also belong to teams in another league.
    SharedNames,
    /// Commentary is in another language.
    OtherLanguage(&'static str),
}

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::GuideNamesGame => f.write_str("the guide lists this game at kickoff"),
            Self::GuideShowsLeague => {
                f.write_str("the guide lists a game from this league at kickoff, without teams")
            }
            Self::GuideNamesOneTeam => f.write_str("the guide names one of the teams at kickoff"),
            Self::NamedForGame => f.write_str("the channel is named for this game"),
            Self::NameHasDate => f.write_str("the date in its name matches"),
            Self::OnlyGameOnNetwork(network) => {
                write!(f, "{network} has the game and no other around that time")
            }
            Self::HomeMarket { network, city } => {
                write!(f, "{network} has the game, and this is its {city} station")
            }
            Self::MarketDecides { network, games } => write!(
                f,
                "{network} has {games} games around that time and the local market decides which one airs"
            ),
            Self::TeamFeed(team) => write!(f, "it is a {team} channel"),
            Self::ReviewedRule => f.write_str("a reviewed rule suggests it for this team"),
            Self::ViewerChoice => f.write_str("you assigned this channel"),
            Self::NoListing => f.write_str("no guide listing at kickoff"),
            Self::StaleGuide => f.write_str("the guide is out of date"),
            Self::UnverifiedGuide => f.write_str("the guide may belong to another station"),
            Self::GuideDisagrees => f.write_str("the guide lists something else"),
            Self::NameDisagrees => f.write_str("its name mentions something else"),
            Self::StartsEarly => f.write_str("the listing starts long before kickoff"),
            Self::SharedNames => f.write_str("these names are also used in another league"),
            Self::OtherLanguage(language) => write!(f, "commentary language: {language}"),
        }
    }
}

/// Why the finder won't suggest a channel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Abstention {
    /// No team in the schedule or roster has this name.
    UnknownTeam(String),
    /// The names fit more than one scheduled matchup.
    AmbiguousTeams,
    /// These teams don't meet in the schedule that was searched.
    NoGame,
    /// The game is postponed or canceled.
    CalledOff,
    /// The game has finished.
    Finished,
    /// Local stations carry different games and none shows its market.
    MarketDecides {
        /// The network carrying the game.
        network: String,
        /// Its games around that time.
        games: usize,
        /// Local stations that could have it.
        channels: usize,
    },
    /// No channel has enough evidence.
    NoEvidence,
}

impl fmt::Display for Abstention {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownTeam(name) => write!(f, "No team named \"{name}\" was found."),
            Self::AmbiguousTeams => {
                f.write_str("Those names fit more than one game. Use full team names.")
            }
            Self::NoGame => f.write_str("Those teams don't play each other in this period."),
            Self::CalledOff => f.write_str("That game is postponed or canceled."),
            Self::Finished => f.write_str("That game has finished."),
            Self::MarketDecides {
                network,
                games,
                channels,
            } => write!(
                f,
                "{network} has {games} games around that time. The local market decides which one airs, \
                 and none of your {channels} {network} stations can be matched to this game."
            ),
            Self::NoEvidence => f.write_str("No channel has enough evidence for this game."),
        }
    }
}

/// A ranked channel. It carries no stream address or playback permission.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RankedChannel {
    /// Which channel this is.
    pub channel: Identity,
    /// Its name in the viewer's lineup.
    pub name: String,
    /// Strength of the evidence.
    pub tier: Tier,
    /// Reasons, strongest first.
    pub reasons: Vec<Reason>,
}

/// The game that was found and the channels most likely to carry it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    /// The fixture, when the names identify one.
    pub game: Option<Event>,
    /// Networks announced for the game.
    pub networks: Vec<String>,
    /// Best first. Empty when the finder abstains.
    pub channels: Vec<RankedChannel>,
    /// Why there are no channels.
    pub abstained: Option<Abstention>,
}

impl Answer {
    fn abstain(game: Option<&FixtureRecord>, reason: Abstention) -> Self {
        Self {
            game: game.map(|record| record.event.clone()),
            networks: game.map(networks).unwrap_or_default(),
            channels: Vec::new(),
            abstained: Some(reason),
        }
    }
}

fn networks(record: &FixtureRecord) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for offer in &record.broadcasts {
        if !names.contains(&offer.network) {
            names.push(offer.network.clone());
        }
    }
    names
}

/// Find the fixture that a query names.
///
/// # Errors
///
/// Returns the reason when the names don't identify one current game.
pub fn fixture<'r>(
    query: &GameQuery<'_>,
    records: &'r [FixtureRecord],
    now: i64,
) -> Result<&'r FixtureRecord, Box<Answer>> {
    let scopes: BTreeSet<_> = records
        .iter()
        .map(|record| record.event.league.0.as_str())
        .chain(query.league)
        .filter(|key| query.league.is_none_or(|wanted| wanted == *key))
        .filter_map(league)
        .map(|league| league.key)
        .collect();
    let wanted = query.teams.map(iptv_search::fold);
    let mut known = [false; 2];
    let mut meetings = Vec::new();
    for scope in scopes.into_iter().filter_map(league) {
        let names = Names::new(scope, records);
        for (seen, name) in known.iter_mut().zip(&wanted) {
            *seen |= names.knows(name);
        }
        for record in records.iter().filter(|r| r.event.league.0 == scope.key) {
            let Some([left, right]) = names.pair(record) else {
                continue;
            };
            let calls = |first: &str, second: &str| {
                names.is_called(left, first) && names.is_called(right, second)
            };
            if (calls(&wanted[0], &wanted[1]) || calls(&wanted[1], &wanted[0]))
                && let Some(interval) = record.event.interval
                && query.day.is_none_or(|day| day.contains(interval.start()))
            {
                let mut pair = [names.key(left).clone(), names.key(right).clone()];
                pair.sort_unstable();
                meetings.push((pair, interval, record));
            }
        }
    }
    for (seen, name) in known.into_iter().zip(query.teams) {
        if !seen {
            return Err(Box::new(Answer::abstain(
                None,
                Abstention::UnknownTeam(name.to_owned()),
            )));
        }
    }
    meetings.sort_unstable_by_key(|(_, interval, _)| *interval);
    let Some((pair, _, _)) = meetings.first() else {
        return Err(Box::new(Answer::abstain(None, Abstention::NoGame)));
    };
    if meetings.iter().any(|(other, _, _)| other != pair) {
        return Err(Box::new(Answer::abstain(None, Abstention::AmbiguousTeams)));
    }
    if let Some((_, _, record)) = meetings.iter().find(|(_, interval, record)| {
        matches!(
            record.event.status,
            EventStatus::Scheduled | EventStatus::Live
        ) && (interval.end() > now || record.event.status == EventStatus::Live)
    }) {
        return Ok(record);
    }
    let last = meetings.last().map(|(_, _, record)| *record);
    let called_off = last.is_some_and(|record| record.event.status.is_called_off());
    Err(Box::new(Answer::abstain(
        last,
        if called_off {
            Abstention::CalledOff
        } else {
            Abstention::Finished
        },
    )))
}

/// Rank the lineup for the game that a query names. `records` should hold every
/// league's games around that time, because other games decide what a network
/// or a shared slot is showing.
pub fn find(
    query: &GameQuery<'_>,
    records: &[FixtureRecord],
    evidence: &SportsEvidence,
    viewer: Viewer<'_>,
    now: i64,
) -> Answer {
    let target = match fixture(query, records, now) {
        Ok(record) => record,
        Err(answer) => return *answer,
    };
    let Some(game) = Game::new(target, records, now) else {
        return Answer::abstain(Some(target), Abstention::NoGame);
    };
    game.rank(evidence, viewer)
}

/// A network carrying the game, and how many games it has in the slot.
struct Carrier {
    offer: Offer,
    network: String,
    games: usize,
    /// Teams in the network's other games at that time.
    others: BTreeSet<TeamId>,
}

struct Game<'a> {
    record: &'a FixtureRecord,
    league: &'static League,
    names: Names,
    teams: [TeamId; 2],
    keys: [TeamKey; 2],
    kickoff: i64,
    end: i64,
    now: i64,
    carriers: Vec<Carrier>,
    languages: BTreeSet<&'static str>,
}

/// What the guide says is on at kickoff.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Listing {
    None,
    Game {
        shared: bool,
    },
    OneTeam,
    League,
    /// Sport from this league that can't be tied to a game, such as a studio show.
    Unclear,
    Other,
}

#[derive(Clone, Copy)]
struct Guide {
    listing: Listing,
    stale: bool,
    verified: bool,
    early: bool,
}

/// What a channel's own labels say about this game.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Named {
    No,
    Game { dated: bool, shared: bool },
    Other,
}

struct Scored {
    row: usize,
    tier: Tier,
    /// Kind of evidence, strongest first, for channels in the same tier.
    strength: u8,
    home: bool,
    quality: u8,
    station: String,
    reasons: Vec<Reason>,
}

impl<'a> Game<'a> {
    fn new(record: &'a FixtureRecord, records: &[FixtureRecord], now: i64) -> Option<Self> {
        let league = league(&record.event.league.0)?;
        let interval = record.event.interval?;
        let names = Names::new(league, records);
        let teams = names.pair(record)?;
        let kickoff = interval.start();
        let rivals: Vec<_> = records
            .iter()
            .filter(|other| {
                other.identity != record.identity
                    && !other.event.status.is_called_off()
                    && other
                        .event
                        .interval
                        .is_some_and(|slot| slot.start().abs_diff(kickoff) < SAME_DAY as u64)
            })
            .map(|other| {
                let same_slot = other
                    .event
                    .interval
                    .is_some_and(|slot| slot.start().abs_diff(kickoff) < SAME_SLOT as u64);
                let keys: BTreeSet<_> = other
                    .broadcasts
                    .iter()
                    .flat_map(|offer| Offer::new(offer).keys)
                    .collect();
                (other, keys, same_slot)
            })
            .collect();
        let mut carriers: Vec<Carrier> = Vec::new();
        for announced in &record.broadcasts {
            let mut offer = Offer::new(announced);
            let others: Vec<_> = rivals
                .iter()
                .filter(|(other, keys, same_slot)| {
                    // A cable channel shows each of its games in turn.
                    let splits = *same_slot
                        || other.event.league == record.event.league
                            && offer
                                .keys
                                .iter()
                                .any(|key| LOCAL_NETWORKS.contains(&key.as_str()));
                    splits && offer.keys.iter().any(|key| keys.contains(key))
                })
                .map(|(other, _, same_slot)| (*other, *same_slot))
                .collect();
            for key in offer.keys.clone() {
                offer.keys.extend(names::network_aliases(&key));
            }
            carriers.push(Carrier {
                network: announced.network.clone(),
                games: others.len() + 1,
                others: others
                    .iter()
                    .filter(|(other, same_slot)| {
                        *same_slot && other.event.league == record.event.league
                    })
                    .filter_map(|(other, _)| names.pair(other))
                    .flatten()
                    .collect(),
                offer,
            });
        }
        let mut languages: BTreeSet<_> = carriers
            .iter()
            .filter_map(|carrier| carrier.offer.language)
            .collect();
        languages.insert("en");
        Some(Self {
            keys: teams.map(|team| names.key(team).clone()),
            record,
            league,
            teams,
            kickoff,
            end: interval.end(),
            now,
            carriers,
            languages,
            names,
        })
    }

    fn rank(&self, evidence: &SportsEvidence, viewer: Viewer<'_>) -> Answer {
        let settled = self.kickoff + SETTLED;
        let mut on_air: BTreeMap<&ChannelRef, &SportsAiring> = BTreeMap::new();
        for airing in &evidence.airings {
            if airing.from <= settled && settled < airing.to {
                on_air.entry(&airing.channel).or_insert(airing);
            }
        }
        // A reviewed rule matches labels, so two rows with the same labels are ambiguous.
        let mut reviewed: BTreeMap<(&str, &str), Option<usize>> = BTreeMap::new();
        for (index, row) in evidence.channels.iter().enumerate() {
            if let (Some(group), Some(station)) = (&row.group_name, &row.station_name)
                && viewer
                    .resolver
                    .teams(Some(group), Some(station))
                    .any(|(team, expires)| {
                        self.keys.iter().any(|key| key.0 == team)
                            && expires.is_none_or(|end| self.end <= end)
                    })
            {
                reviewed
                    .entry((group, station))
                    .and_modify(|only| *only = None)
                    .or_insert(Some(index));
            }
        }
        let reviewed: BTreeSet<_> = reviewed.into_values().flatten().collect();

        let mut scored = Vec::new();
        let mut undecided = Vec::new();
        for (index, row) in evidence.channels.iter().enumerate() {
            let bindings = viewer.rules.get(&row.key).map_or(&[][..], Vec::as_slice);
            let guide = self.guide(row, on_air.get(&row.key).copied());
            if let Some(found) = self.score(index, row, guide, bindings, reviewed.contains(&index))
            {
                if matches!(found.reasons.first(), Some(Reason::MarketDecides { .. })) {
                    undecided.push(found);
                } else {
                    scored.push(found);
                }
            }
        }
        if scored.is_empty() && undecided.len() > MAX_UNDECIDED {
            let Some(Reason::MarketDecides { network, games }) =
                undecided.swap_remove(0).reasons.into_iter().next()
            else {
                unreachable!("only undecided stations are kept here");
            };
            return Answer::abstain(
                Some(self.record),
                Abstention::MarketDecides {
                    network,
                    games,
                    channels: undecided.len() + 1,
                },
            );
        }
        if undecided.len() <= MAX_UNDECIDED {
            scored.append(&mut undecided);
        }
        if scored.is_empty() {
            return Answer::abstain(Some(self.record), Abstention::NoEvidence);
        }
        scored.sort_by_cached_key(|found| {
            let row = &evidence.channels[found.row];
            (
                found.tier,
                !found.reasons.contains(&Reason::ViewerChoice),
                found
                    .reasons
                    .iter()
                    .any(|reason| matches!(reason, Reason::OtherLanguage(_))),
                found.strength,
                !found.home,
                std::cmp::Reverse(found.quality),
                row.key.clone(),
            )
        });
        let mut copies = HashMap::new();
        scored.retain(|found| {
            let count = copies.entry(found.station.clone()).or_insert(0);
            *count += 1;
            *count <= MAX_COPIES
        });
        scored.truncate(MAX_CHANNELS);
        Answer {
            game: Some(self.record.event.clone()),
            networks: networks(self.record),
            channels: scored
                .into_iter()
                .map(|found| {
                    let row = &evidence.channels[found.row];
                    RankedChannel {
                        channel: Identity {
                            source: row.key.source.0,
                            incarnation: row.source_incarnation.clone(),
                            channel: row.key.content.as_str().to_owned(),
                        },
                        name: row.name.clone(),
                        tier: found.tier,
                        reasons: found.reasons,
                    }
                })
                .collect(),
            abstained: None,
        }
    }

    fn guide(&self, row: &SportsChannel, airing: Option<&SportsAiring>) -> Guide {
        let Some(airing) = airing else {
            // The store keeps other programmes as busy intervals only.
            let busy = row.occupied.iter().any(|span| {
                span.from <= self.kickoff + SETTLED && self.kickoff + SETTLED < span.to
            });
            return Guide {
                listing: if busy { Listing::Other } else { Listing::None },
                stale: false,
                verified: true,
                early: false,
            };
        };
        let mut listing = self.listing(airing);
        if listing == (Listing::Game { shared: true })
            && row
                .group_name
                .as_deref()
                .and_then(broadcasters::group_league)
                == Some(self.league.key)
        {
            listing = Listing::Game { shared: false };
        }
        Guide {
            listing,
            stale: airing.fresh_until.is_some_and(|until| until <= self.now),
            verified: airing.station_verified,
            early: airing.from < self.kickoff - PREGAME,
        }
    }

    fn listing(&self, airing: &SportsAiring) -> Listing {
        let grammar = matchup_for(self.league.key).grammar;
        let kind = local::fixture_airing_kind(airing, NameEvidence::Title, Some(self.league.key));
        match kind {
            AiringKind::Placeholder => return Listing::None,
            AiringKind::Replay | AiringKind::Studio => return Listing::Other,
            _ => {}
        }
        let title = directory::fold_matchup(&airing.title, grammar);
        let subtitle = airing
            .sub_title
            .as_deref()
            .map(|text| directory::fold_matchup(text, grammar))
            .unwrap_or_default();
        if self.archived(&title) || self.archived(&subtitle) {
            return Listing::Other;
        }
        let cue = self.names.cue(&airing.title, &title, &airing.category);
        if cue == Cue::Other {
            return Listing::Other;
        }
        let mut found = self.names.mentions(&title);
        found.extend(self.names.mentions(&subtitle));
        let shared = |found: &names::Mentions| {
            cue == Cue::None && !self.teams.iter().any(|team| found.distinct.contains(team))
        };
        if found.is_only(self.teams) {
            return Listing::Game {
                shared: shared(&found),
            };
        }
        if found.names_a_pair() || found.teams.len() > 1 {
            return if found.teams.len() > 2 && found.names(self.teams) {
                Listing::Unclear
            } else {
                Listing::Other
            };
        }
        if let Some(team) = found.teams.iter().next() {
            return match (self.teams.contains(team), cue) {
                (true, Cue::League) => Listing::OneTeam,
                (true, _) => Listing::Unclear,
                (false, _) => Listing::Other,
            };
        }
        if cue == Cue::League {
            if let Some(text) = &airing.description {
                let text = directory::fold_matchup(text, grammar);
                let found = self.names.mentions(&text);
                if found.is_only(self.teams) && !self.archived(&text) {
                    return Listing::Game { shared: false };
                }
                if found.names_a_pair() {
                    return Listing::Other;
                }
            }
            if self.names.is_generic_game(&title) {
                return Listing::League;
            }
            return Listing::Unclear;
        }
        if cue == Cue::Sport {
            Listing::Unclear
        } else {
            Listing::Other
        }
    }

    /// A year other than this season's marks an old game.
    fn archived(&self, folded: &str) -> bool {
        let year = names::year(self.kickoff);
        let season = self
            .record
            .season
            .as_deref()
            .and_then(|season| season.parse::<i32>().ok());
        folded.split(' ').any(|word| {
            word.len() == 4
                && word
                    .parse::<i32>()
                    .is_ok_and(|n| (1950..=year + 1).contains(&n) && n != year && Some(n) != season)
        })
    }

    fn named(&self, row: &SportsChannel) -> Named {
        let grammar = matchup_for(self.league.key).grammar;
        let mut result = Named::No;
        let labels = [
            Some(row.name.as_str()),
            row.station_name
                .as_deref()
                .filter(|station| *station != row.name),
        ];
        for label in labels.into_iter().flatten() {
            let folded = directory::fold_matchup(label, grammar);
            let found = self.names.mentions(&folded);
            if found.is_only(self.teams) {
                let cue = self.names.cue(
                    label,
                    &folded,
                    row.group_name.as_deref().unwrap_or_default(),
                );
                let date = names::printed_date(label, self.kickoff);
                if cue == Cue::Other || date == Some(false) || self.archived(&folded) {
                    return Named::Other;
                }
                result = Named::Game {
                    dated: date == Some(true),
                    shared: cue == Cue::None
                        && !self.teams.iter().any(|team| found.distinct.contains(team)),
                };
            } else if found.names_a_pair() {
                return Named::Other;
            }
        }
        result
    }

    /// Networks the channel belongs to, with its market when the slot is split.
    fn carrier(&self, channel: &Channel<'_>) -> Option<&Carrier> {
        if channel.event_slot {
            return None;
        }
        self.carriers
            .iter()
            .filter(|carrier| {
                carrier.offer.accepts(&channel.label.station)
                    && std::iter::once(&channel.label)
                        .chain(&channel.aliases)
                        .any(|label| {
                            carrier.offer.keys.contains(&label.station.name)
                                && carrier.offer.accepts(&label.station)
                        })
            })
            .min_by_key(|carrier| carrier.games)
    }

    fn score(
        &self,
        index: usize,
        row: &SportsChannel,
        guide: Guide,
        bindings: &[Binding],
        reviewed: bool,
    ) -> Option<Scored> {
        let assigned = mapping_priority(bindings, self.league.key, &self.keys);
        if assigned == Some(Priority::Ignore) {
            return None;
        }
        let grammar = matchup_for(self.league.key).grammar;
        let channel = Channel::with_dashed_stations(row);
        if channel.replay
            || local::shifted_edition(&row.name, grammar)
            || row
                .station_name
                .as_deref()
                .is_some_and(|name| local::shifted_edition(name, grammar))
        {
            return None;
        }
        let named = self.named(row);
        let lists_game = matches!(guide.listing, Listing::Game { .. });
        // A current listing for something else outweighs what a station usually shows.
        let busy = guide.listing == Listing::Other && !guide.stale;
        if !lists_game && (named == Named::Other || busy && named == Named::No) {
            return None;
        }
        let supports = matches!(guide.listing, Listing::League | Listing::OneTeam);
        let mut reasons = Vec::new();
        let mut home = false;
        let carrier = self.carrier(&channel);
        let (tier, strength) = if let Listing::Game { shared } = guide.listing {
            reasons.push(Reason::GuideNamesGame);
            if matches!(named, Named::Game { .. }) {
                reasons.push(Reason::NamedForGame);
            }
            let doubts = [
                (named == Named::Other, Reason::NameDisagrees),
                (shared && carrier.is_none(), Reason::SharedNames),
                (guide.stale, Reason::StaleGuide),
                (!guide.verified, Reason::UnverifiedGuide),
                (guide.early, Reason::StartsEarly),
            ];
            let serious = doubts[..3].iter().any(|(applies, _)| *applies);
            let minor = doubts[3..].iter().any(|(applies, _)| *applies);
            reasons.extend(
                doubts
                    .into_iter()
                    .filter_map(|(applies, reason)| applies.then_some(reason)),
            );
            let tier = match (serious, minor) {
                (true, _) => Tier::Possible,
                (_, true) => Tier::Likely,
                _ => Tier::VeryLikely,
            };
            (tier, 0)
        } else if let Named::Game { dated, shared } = named {
            reasons.push(Reason::NamedForGame);
            if dated {
                reasons.push(Reason::NameHasDate);
            }
            let tier = if busy || shared {
                Tier::Possible
            } else if dated || supports {
                Tier::VeryLikely
            } else {
                Tier::Likely
            };
            if shared {
                reasons.push(Reason::SharedNames);
            }
            (tier, 1)
        } else if let Some(carrier) = carrier {
            let network = carrier.network.clone();
            let market = self.names.market(row);
            home = self.teams.iter().any(|team| market.teams.contains(team));
            if carrier.games == 1 {
                reasons.push(Reason::OnlyGameOnNetwork(network));
                let tier = match guide.listing {
                    _ if guide.stale => Tier::Possible,
                    Listing::League | Listing::OneTeam => Tier::VeryLikely,
                    Listing::Unclear => Tier::Possible,
                    _ => Tier::Likely,
                };
                (tier, 2)
            } else if home {
                reasons.push(Reason::HomeMarket {
                    network,
                    city: market.city.unwrap_or_default(),
                });
                let doubtful = guide.stale || guide.listing == Listing::Unclear;
                (
                    if doubtful {
                        Tier::Possible
                    } else {
                        Tier::Likely
                    },
                    3,
                )
            } else if market
                .teams
                .iter()
                .any(|team| carrier.others.contains(team))
            {
                // Its own team has a game on the same network at the same time.
                return None;
            } else if guide.listing == Listing::OneTeam {
                reasons.push(Reason::GuideNamesOneTeam);
                (Tier::Likely, 3)
            } else {
                reasons.push(Reason::MarketDecides {
                    network,
                    games: carrier.games,
                });
                (Tier::Possible, 6)
            }
        } else if !channel.event_slot
            && let Some(team) = self.team_feed(row, bindings)
        {
            reasons.push(Reason::TeamFeed(team));
            let doubtful = guide.stale || guide.listing == Listing::Unclear;
            (
                if doubtful {
                    Tier::Possible
                } else {
                    Tier::Likely
                },
                4,
            )
        } else if reviewed {
            reasons.push(Reason::ReviewedRule);
            (Tier::Possible, 5)
        } else {
            return None;
        };
        let chosen = matches!(assigned, Some(Priority::Preferred | Priority::Fallback))
            && bindings.iter().any(|rule| {
                matches!(rule.subject.item, Item::Channel(_))
                    && matches!(&rule.target, Target::Team(team) if self.keys.contains(team))
            });
        if chosen {
            reasons.push(Reason::ViewerChoice);
        }
        if !lists_game {
            match guide.listing {
                _ if guide.stale => reasons.push(Reason::StaleGuide),
                Listing::League => reasons.push(Reason::GuideShowsLeague),
                Listing::OneTeam if !reasons.contains(&Reason::GuideNamesOneTeam) => {
                    reasons.push(Reason::GuideNamesOneTeam);
                }
                Listing::None => reasons.push(Reason::NoListing),
                Listing::Other => reasons.push(Reason::GuideDisagrees),
                _ => {}
            }
        }
        if let Some(language) = channel
            .label
            .station
            .language
            .filter(|language| !self.languages.contains(language))
        {
            reasons.push(Reason::OtherLanguage(language));
        }
        Some(Scored {
            row: index,
            tier,
            strength,
            home,
            quality: channel.label.quality,
            station: channel.label.station.name,
            reasons,
        })
    }

    fn team_feed(&self, row: &SportsChannel, bindings: &[Binding]) -> Option<String> {
        let assigned = bindings.iter().find_map(|rule| match &rule.target {
            Target::Team(team)
                if matches!(rule.subject.item, Item::Channel(_)) && self.keys.contains(team) =>
            {
                Some(team.clone())
            }
            _ => None,
        });
        let team = assigned.or_else(|| {
            broadcasters::mapped_team_hint(
                row.group_name.as_deref(),
                row.station_name.as_deref(),
                row.epg_id.as_deref(),
                bindings,
            )
        })?;
        let side = self.keys.iter().position(|key| *key == team)?;
        Some(self.names.display(self.teams[side]).to_owned())
    }
}
