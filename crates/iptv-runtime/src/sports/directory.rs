//! Versioned local guide aliases. Fixture-provider IDs require a separate mapping.
use iptv_core::sports::{
    AiringKind, Interval, LeagueKey, Team, TeamKey,
    leagues::{LEAGUES, League, league},
};
use iptv_epg::Broadcast;

pub(super) const OTHER: &str = "other-sports";
const MATCH_SEPARATORS: &[&str] = &[" at ", " versus ", " vs ", " v "];

/// Stable grid extents keep changes to a broadcast's actual finish out of cell geometry.
pub(super) fn nominal_interval(league_key: &LeagueKey, kickoff: i64) -> Option<Interval> {
    let minutes = league(&league_key.0).map_or(120, |league| league.typical_minutes);
    Interval::new(kickoff, kickoff.checked_add(minutes * 60)?)
}

#[derive(Clone, Copy)]
struct Entry {
    key: &'static str,
    name: &'static str,
    initials: &'static str,
    aliases: &'static str,
}

#[cfg(any(test, feature = "test-support"))]
macro_rules! team {
    ($key:literal, $name:literal, $initials:literal) => {
        Entry {
            key: $key,
            name: $name,
            initials: $initials,
            aliases: "",
        }
    };
}

#[cfg(any(test, feature = "test-support"))]
const SYNTHETIC_NBA_TEAMS: &[Entry] = &[
    team!("northport", "Northport", "NP"),
    team!("lake-city", "Lake City", "LC"),
    team!("bayview", "Bayview", "BV"),
    team!("red-valley", "Red Valley", "RV"),
    team!("east-bay", "East Bay", "EB"),
    team!("milltown", "Milltown", "MT"),
    team!("summit", "Summit", "SU"),
];

#[cfg(any(test, feature = "test-support"))]
const SYNTHETIC_NFL_TEAMS: &[Entry] = &[
    team!("ridgefield", "Ridgefield", "RF"),
    team!("high-plains", "High Plains", "HP"),
    team!("northport", "Northport", "NP"),
    team!("lake-city", "Lake City", "LC"),
];

fn teams(key: &str) -> impl Iterator<Item = Entry> {
    let directory = league(key)
        .and_then(|league| league.team_aliases)
        .unwrap_or_default();
    let teams = directory
        .lines()
        .filter(|row| !row.starts_with('#'))
        .filter_map(|row| {
            let mut fields = row.splitn(4, '\t');
            Some(Entry {
                key: fields.next()?,
                name: fields.next()?,
                initials: fields.next()?,
                aliases: fields.next()?,
            })
        });
    #[cfg(any(test, feature = "test-support"))]
    let teams = teams.chain(
        match key {
            "nba" => SYNTHETIC_NBA_TEAMS,
            "nfl" => SYNTHETIC_NFL_TEAMS,
            _ => &[],
        }
        .iter()
        .copied(),
    );
    teams
}

fn team(league: &str, text: &str) -> Option<Team> {
    let mut matches = teams(league).filter(|entry| {
        text == iptv_search::fold(entry.name)
            || text.eq_ignore_ascii_case(entry.initials)
            || entry
                .aliases
                .split('|')
                .any(|alias| !alias.is_empty() && text == alias)
    });
    let value = matches.next()?;
    if matches.next().is_some() {
        return None;
    }
    Some(Team {
        key: TeamKey(format!("{league}:{}", value.key)),
        name: value.name.to_owned(),
        initials: value.initials.to_owned(),
    })
}

pub(super) fn team_from_name(league: &str, name: &str) -> Option<Team> {
    team(league, &iptv_search::fold(name))
}

fn without_slot_number(body: &str) -> &str {
    body.split_once(' ')
        .filter(|(number, _)| {
            !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())
        })
        .map_or(body, |(_, names)| names)
}

/// Exact team names printed on a named event slot, including leagues without local aliases.
pub(super) fn slot_team_names(label: &str) -> Option<[String; 2]> {
    let title = iptv_search::fold(label);
    let body = title_league(&title).map_or(title.as_str(), |(_, body)| without_slot_number(body));
    let (left, right) = MATCH_SEPARATORS
        .iter()
        .find_map(|separator| body.split_once(separator))?;
    let mut names = [left.trim().to_owned(), right.trim().to_owned()];
    if names[0].is_empty() || names[1].is_empty() || names[0] == names[1] {
        return None;
    }
    names.sort_unstable();
    Some(names)
}

pub(super) fn channel_listing(name: &str) -> Option<Listing> {
    let folded = iptv_search::fold(name);
    if !MATCH_SEPARATORS
        .iter()
        .any(|&separator| folded.contains(separator))
    {
        return None;
    }
    let known_pair = |title, league| {
        parse(title, league, Broadcast::Unknown).filter(|listing| {
            listing.teams.len() == 2
                && !matches!(listing.kind, AiringKind::Replay | AiringKind::Studio)
        })
    };
    if let Some((league, body)) = title_league(&folded) {
        if !league.supports_exact_team_identity() {
            return None;
        }
        return known_pair(without_slot_number(body), league.key);
    }
    let mut matches = LEAGUES
        .iter()
        .filter(|league| league.supports_exact_team_identity())
        .filter_map(|league| known_pair(folded.as_str(), league.key));
    let listing = matches.next()?;
    matches.next().is_none().then_some(listing)
}

pub(super) fn alias_words(league_key: &LeagueKey, participants: &[Team]) -> Vec<String> {
    let mut words = iptv_search::tokens(&league_key.0);
    if let Some(league) = league(&league_key.0) {
        for alias in league.aliases {
            words.extend(iptv_search::tokens(alias));
        }
    }
    for participant in participants {
        words.extend(iptv_search::tokens(&participant.name));
        words.extend(iptv_search::tokens(&participant.initials));
        if let Some((league, key)) = participant.key.0.split_once(':')
            && league == league_key.0
            && let Some(entry) = teams(league).find(|entry| entry.key == key)
        {
            for alias in entry.aliases.split('|').filter(|alias| !alias.is_empty()) {
                words.extend(iptv_search::tokens(alias));
            }
        }
    }
    words
}

pub(super) struct Listing {
    pub league: LeagueKey,
    pub teams: Vec<Team>,
    pub kind: AiringKind,
}

fn title_league(title: &str) -> Option<(&'static League, &str)> {
    LEAGUES.iter().find_map(|league| {
        league.aliases.iter().find_map(|alias| {
            title.strip_prefix(alias).and_then(|suffix| {
                (suffix.is_empty() || suffix.starts_with(' ')).then(|| (league, suffix.trim()))
            })
        })
    })
}

fn league_and_body<'a>(title: &'a str, category: &str) -> Option<(&'static str, &'a str)> {
    if let Some((league, body)) = title_league(title) {
        // A conflicting, explicitly named league cannot identify a game.
        if LEAGUES
            .iter()
            .any(|other| other.key != league.key && other.aliases.contains(&category))
        {
            return Some((OTHER, title));
        }
        return Some((league.key, body));
    }
    LEAGUES
        .iter()
        .find_map(|league| {
            league
                .aliases
                .contains(&category)
                .then_some((league.key, title))
        })
        .or_else(|| {
            matches!(category, "sports" | "sport" | "sporting event").then_some((OTHER, title))
        })
}

pub(super) fn is_sports_listing(title: &str, category: &str) -> bool {
    league_and_body(&iptv_search::fold(title), &iptv_search::fold(category)).is_some()
}

pub(super) fn parse(title: &str, category: &str, broadcast: Broadcast) -> Option<Listing> {
    let title = iptv_search::fold(title);
    let category = iptv_search::fold(category);
    let (league, body) = league_and_body(&title, &category)?;
    let explicitly_live = body.starts_with("live ") || body.ends_with(" live");
    let kind = if broadcast == Broadcast::PreviouslyShown
        || has_word(
            &title,
            &["replay", "repeat", "encore", "classic", "tape", "delayed"],
        ) {
        AiringKind::Replay
    } else if has_word(
        &title,
        &[
            "highlight",
            "highlights",
            "pregame",
            "postgame",
            "preview",
            "recap",
            "studio",
            "analysis",
            "countdown",
        ],
    ) || title.contains("pre game")
        || title.contains("post game")
    {
        AiringKind::Studio
    } else if broadcast == Broadcast::Live || explicitly_live {
        AiringKind::FirstRun
    } else {
        AiringKind::Unknown
    };
    let body = body.strip_prefix("live ").unwrap_or(body);
    let body = body.strip_suffix(" live").unwrap_or(body);
    let pair = MATCH_SEPARATORS.iter().find_map(|&separator| {
        let (left, right) = body.split_once(separator)?;
        let away = team(league, left)?;
        let home = team(league, right)?;
        (away.key != home.key).then_some([away, home])
    });
    let teams = pair.map_or_else(Vec::new, Vec::from);
    Some(Listing {
        league: LeagueKey(league.to_owned()),
        kind: if teams.len() != 2 && kind == AiringKind::FirstRun {
            AiringKind::Unknown
        } else {
            kind
        },
        teams,
    })
}

fn has_word(title: &str, words: &[&str]) -> bool {
    title.split_whitespace().any(|word| words.contains(&word))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn league_neutral_labels_need_a_unique_team_pair() {
        let listing = channel_listing("Ridgefield at High Plains").unwrap();
        assert_eq!(listing.league.0, "nfl");
        assert_eq!(listing.kind, AiringKind::Unknown);
        assert_eq!(listing.teams[0].key.0, "nfl:ridgefield");
        assert!(channel_listing("Northport vs Lake City").is_none());

        for league in ["nba", "nfl"] {
            let title = format!("{league} 7: Northport vs Lake City");
            let listing = channel_listing(&title).unwrap();
            assert_eq!(listing.league.0, league);
            assert_eq!(listing.teams[0].key.0, format!("{league}:northport"));
        }
        assert!(channel_listing("NBA: Ridgefield at High Plains").is_none());
    }

    #[test]
    fn exact_football_guide_aliases_remain_subject_to_airing_kind() {
        let first = parse(
            "NFL Football: Ridgefield at High Plains",
            "NFL",
            Broadcast::Live,
        )
        .unwrap();
        assert_eq!(first.kind, AiringKind::FirstRun);
        assert_eq!(first.teams[1].key.0, "nfl:high-plains");
        let replay = parse(
            "NFL Football: Ridgefield at High Plains",
            "NFL",
            Broadcast::PreviouslyShown,
        )
        .unwrap();
        assert_eq!(replay.kind, AiringKind::Replay);
        let conflicting = parse(
            "NFL Football: Ridgefield at High Plains",
            "NBA",
            Broadcast::Live,
        )
        .unwrap();
        assert_eq!(conflicting.league.0, OTHER);
        assert!(conflicting.teams.is_empty());
    }
}
