//! Versioned local guide aliases. Fixture-provider IDs require a separate mapping.
use iptv_core::sports::{
    AiringKind, Interval, LeagueKey, Team, TeamKey,
    leagues::{LEAGUES, League, league},
};
use iptv_epg::Broadcast;

pub(super) const OTHER: &str = "other-sports";
pub(super) const MATCH_SEPARATORS: &[&str] = &[" at ", " versus ", " vs ", " v ", " c "];
const COLLEGE_BASKETBALL_ALIASES: &[&str] = &["ncaab", "ncaa basketball", "college basketball"];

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
    team!("new-harbor", "New Harbor", "NH"),
];

#[cfg(any(test, feature = "test-support"))]
const SYNTHETIC_MLB_TEAMS: &[Entry] = &[
    team!("copper-coast", "Copper Coast", "CC"),
    team!("pine-island", "Pine Island", "PI"),
];

fn teams(key: &str) -> impl Iterator<Item = Entry> {
    let directory = league(key)
        .and_then(|league| league.team_aliases)
        .unwrap_or_default();
    let teams = directory
        .lines()
        .filter(|row| !row.starts_with('#'))
        .filter_map(|row| {
            // Conference and division follow the aliases; the hub lists teams
            // from [`listed_teams`], not by those.
            let mut fields = row.split('\t');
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
            "mlb" => SYNTHETIC_MLB_TEAMS,
            _ => &[],
        }
        .iter()
        .copied(),
    );
    teams
}

// The NHL and MLB fixture keys were already used by saved follows before
// these leagues gained local directories. Use those same identities offline.
fn team_prefix(league: &str) -> String {
    match league {
        "nhl" => "fixture:espn:hockey:nhl:".to_owned(),
        "mlb" => "fixture:espn:baseball:mlb:".to_owned(),
        _ => format!("{league}:"),
    }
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
        key: TeamKey(format!("{}{}", team_prefix(league), value.key)),
        name: value.name.to_owned(),
        initials: value.initials.to_owned(),
    })
}

/// Every team of a league whose hub rows list each one, bye weeks
/// included: the NFL's directory. Test builds list the synthetic teams.
pub fn listed_teams(league: &LeagueKey) -> Vec<Team> {
    if league.0 != "nfl" {
        return Vec::new();
    }
    #[cfg(any(test, feature = "test-support"))]
    let entries = SYNTHETIC_NFL_TEAMS.iter().copied();
    #[cfg(not(any(test, feature = "test-support")))]
    let entries = teams(&league.0);
    entries
        .map(|entry| Team {
            key: TeamKey(format!("{}{}", team_prefix(&league.0), entry.key)),
            name: entry.name.to_owned(),
            initials: entry.initials.to_owned(),
        })
        .collect()
}

pub(super) fn team_from_name(league: &str, name: &str) -> Option<Team> {
    team(league, &iptv_search::fold(name))
}

fn participant_entry(league: &str, participant: &Team) -> Option<Entry> {
    let prefix = team_prefix(league);
    let known = if participant.key.0.starts_with(&prefix) {
        None
    } else {
        team_from_name(league, &participant.name)
    };
    let key = known.as_ref().map_or(&participant.key, |team| &team.key);
    let suffix = key.0.strip_prefix(&prefix)?;
    teams(league).find(|entry| entry.key == suffix)
}

pub(super) fn known_names(league: &str, participant: &Team) -> impl Iterator<Item = &'static str> {
    participant_entry(league, participant)
        .into_iter()
        .flat_map(|entry| {
            [entry.name, entry.initials]
                .into_iter()
                .chain(entry.aliases.split('|').filter(|alias| !alias.is_empty()))
        })
}

pub(super) fn known_abbreviation(league: &str, participant: &Team) -> Option<&'static str> {
    participant_entry(league, participant).map(|entry| entry.initials)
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
    let title = fold_matchup(label);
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
    let folded = fold_matchup(name);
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
    if let Some((label, body)) = title_league(&folded) {
        let GuideLeague::Competition(league) = label else {
            return None;
        };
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
        if let Some(entry) = participant_entry(&league_key.0, participant) {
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum GuideLeague {
    CollegeBasketball,
    Competition(&'static League),
}

impl GuideLeague {
    pub(super) fn accepts(self, key: &str) -> bool {
        match self {
            Self::CollegeBasketball => matches!(key, "ncaab" | "ncaawb"),
            Self::Competition(league) => league.key == key,
        }
    }

    fn compatible(self, other: Self) -> bool {
        match (self, other) {
            (Self::Competition(league), label) | (label, Self::Competition(league)) => {
                label.accepts(league.key)
            }
            (Self::CollegeBasketball, Self::CollegeBasketball) => true,
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::CollegeBasketball => OTHER,
            Self::Competition(league) => league.key,
        }
    }
}

pub(super) fn title_league(title: &str) -> Option<(GuideLeague, &str)> {
    let body = |alias: &str| {
        title.strip_prefix(alias).and_then(|suffix| {
            (suffix.is_empty() || suffix.starts_with(' ')).then(|| suffix.trim())
        })
    };
    // NCAAB is the men's schedule key internally. In a guide it may also
    // label women's games, so the title alone cannot pick a competition.
    COLLEGE_BASKETBALL_ALIASES
        .iter()
        .find_map(|alias| body(alias).map(|body| (GuideLeague::CollegeBasketball, body)))
        .or_else(|| {
            LEAGUES.iter().find_map(|league| {
                league.aliases.iter().find_map(|alias| {
                    body(alias).map(|body| (GuideLeague::Competition(league), body))
                })
            })
        })
}

pub(super) fn strip_new_league_prefix(title: &str) -> &str {
    title
        .strip_prefix("new ")
        .filter(|candidate| title_league(candidate).is_some())
        .unwrap_or(title)
}

pub(super) fn college_basketball_station(station: &str) -> bool {
    COLLEGE_BASKETBALL_ALIASES
        .iter()
        .any(|alias| has_phrase(station, alias))
}

pub(super) fn category_league(category: &str) -> Option<GuideLeague> {
    if COLLEGE_BASKETBALL_ALIASES.contains(&category) {
        return Some(GuideLeague::CollegeBasketball);
    }
    LEAGUES
        .iter()
        .find(|league| league.aliases.contains(&category))
        .map(GuideLeague::Competition)
}

pub(super) fn has_paused_competition(
    title: &str,
    sub_title: Option<&str>,
    category: &str,
    league_enabled: impl Fn(&str) -> bool,
) -> bool {
    let paused = |label| match label {
        GuideLeague::CollegeBasketball => !league_enabled("ncaab") && !league_enabled("ncaawb"),
        // A generic soccer label can accompany a specific competition.
        GuideLeague::Competition(league) => league.key != "soccer" && !league_enabled(league.key),
    };
    let paused_title = |text: &str| {
        let folded = fold_matchup(text);
        let title = strip_new_league_prefix(strip_title_markers(&folded));
        title_league(title).is_some_and(|(label, _)| paused(label))
    };
    paused_title(title)
        || sub_title.is_some_and(paused_title)
        || category_league(&iptv_search::fold(category)).is_some_and(paused)
}

fn league_and_body<'a>(title: &'a str, category: &str) -> Option<(&'static str, &'a str)> {
    let category_league = category_league(category);
    if let Some((title_league, body)) = title_league(title) {
        // Guide feeds may use Soccer on either field alongside a specific league.
        let soccer_competition =
            |entry: &League| entry.espn.is_some_and(|espn| espn.sport == "soccer");
        match (title_league, category_league) {
            (GuideLeague::Competition(title), Some(GuideLeague::Competition(category)))
                if title.key == "soccer" && soccer_competition(category) =>
            {
                return Some((category.key, body));
            }
            (GuideLeague::Competition(title), Some(GuideLeague::Competition(category)))
                if category.key == "soccer" && soccer_competition(title) =>
            {
                return Some((title.key, body));
            }
            _ => {}
        }
        if category_league.is_some_and(|category| !title_league.compatible(category)) {
            return Some((OTHER, title));
        }
        return Some((
            match title_league {
                GuideLeague::CollegeBasketball => category_league.map_or(OTHER, GuideLeague::key),
                GuideLeague::Competition(league) => league.key,
            },
            body,
        ));
    }
    category_league
        .map(|league| (league.key(), title))
        .or_else(|| {
            matches!(category, "sports" | "sport" | "sporting event").then_some((OTHER, title))
        })
}

pub(super) fn is_sports_listing(title: &str, category: &str) -> bool {
    let title = iptv_search::fold(title);
    let title = strip_title_markers(&title);
    league_and_body(title, &iptv_search::fold(category)).is_some()
        || title
            .strip_prefix("new ")
            .is_some_and(|candidate| title_league(candidate).is_some())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Gender {
    Women,
    Men,
    Conflict,
}

pub(super) fn gender(raw: &str, folded: &str) -> Option<Gender> {
    let mut women = false;
    let mut men = false;
    for (open, close) in [('(', ')'), ('[', ']')] {
        for (at, _) in raw.match_indices(open) {
            if let Some((contents, _)) = raw[at + 1..].split_once(close) {
                let marker = contents.trim();
                women |= marker.eq_ignore_ascii_case("w") || marker.eq_ignore_ascii_case("f");
                men |= marker.eq_ignore_ascii_case("m");
            }
        }
    }
    for word in folded.split_whitespace() {
        women |= matches!(
            word,
            "women"
                | "womens"
                | "ncaaw"
                | "ncaawb"
                | "wbb"
                | "lady"
                | "ladies"
                | "femenino"
                | "femenina"
                | "feminino"
                | "feminina"
        );
        men |= matches!(
            word,
            "men" | "mens" | "ncaam" | "mbb" | "masculino" | "masculina"
        );
    }
    match (women, men) {
        (true, false) => Some(Gender::Women),
        (false, true) => Some(Gender::Men),
        (true, true) => Some(Gender::Conflict),
        (false, false) => None,
    }
}

impl Gender {
    pub(super) fn allows_league(self, key: &str) -> bool {
        match self {
            Self::Women => key == "ncaawb",
            Self::Men => key != "ncaawb",
            Self::Conflict => false,
        }
    }
}

pub(super) fn parse(raw_title: &str, raw_category: &str, broadcast: Broadcast) -> Option<Listing> {
    let title = fold_matchup(raw_title);
    let category = iptv_search::fold(raw_category);
    let unmarked = strip_title_markers(&title);
    let scoped_title = if broadcast == Broadcast::New {
        strip_new_league_prefix(unmarked)
    } else {
        unmarked
    };
    let (league, body) = league_and_body(scoped_title, &category)?;
    let genders = [gender(raw_title, &title), gender(raw_category, &category)];
    let title_label = title_league(scoped_title).map(|(label, _)| label);
    let category_label = category_league(&category);
    let college = Some(GuideLeague::CollegeBasketball);
    let college_listing = (title_label == college || category_label == college)
        && [title_label, category_label]
            .into_iter()
            .flatten()
            .all(|label| Some(label) == college);
    let league = if league == OTHER && college_listing {
        let mut cues = genders.into_iter().flatten();
        match cues.next().filter(|first| cues.all(|cue| cue == *first)) {
            Some(Gender::Women) => "ncaawb",
            Some(Gender::Men) => "ncaab",
            _ => OTHER,
        }
    } else {
        league
    };
    let kind = listing_kind(&title, &category, broadcast);
    let body = strip_title_markers(body);
    let identify_pair = |body: &str| {
        MATCH_SEPARATORS.iter().find_map(|&separator| {
            let (left, right) = body.split_once(separator)?;
            let away = team(league, left)?;
            let home = team(league, right)?;
            (away.key != home.key).then_some([away, home])
        })
    };
    let gender_conflict = genders
        .into_iter()
        .flatten()
        .any(|hint| !hint.allows_league(league));
    let pair = if gender_conflict {
        None
    } else {
        identify_pair(body).or_else(|| {
            if broadcast != Broadcast::New {
                return None;
            }
            body.strip_prefix("new ")
                .and_then(identify_pair)
                .or_else(|| body.strip_suffix(" new").and_then(identify_pair))
        })
    };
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

pub(super) fn fold_matchup(text: &str) -> String {
    let fold_body = |body: &str| {
        iptv_search::fold(
            &body
                .replace('@', " at ")
                .replace(" - ", " vs ")
                .replace(['–', '—'], " vs "),
        )
    };
    for delimiter in [":", " - ", "–", "—"] {
        if let Some((prefix, body)) = text.split_once(delimiter) {
            let prefix = iptv_search::fold(prefix);
            let unmarked = strip_title_markers(&prefix);
            let candidate = unmarked.strip_prefix("new ").unwrap_or(unmarked);
            if title_league(candidate).is_some_and(|(_, rest)| rest.is_empty()) {
                let marker = if prefix == unmarked { "" } else { "live " };
                return format!("{marker}{candidate} {}", fold_body(body));
            }
        }
    }
    fold_body(text)
}

pub(super) fn strip_title_markers(mut title: &str) -> &str {
    while let Some(next) = title
        .strip_prefix("live ")
        .or_else(|| title.strip_suffix(" live"))
    {
        title = next;
    }
    title
}

pub(super) fn listing_kind(title: &str, category: &str, broadcast: Broadcast) -> AiringKind {
    match airing_kind(category, Broadcast::Unknown) {
        kind @ (AiringKind::Replay | AiringKind::Studio | AiringKind::Placeholder) => kind,
        _ => airing_kind(title, broadcast),
    }
}

pub(super) fn subtitle_exclusion(raw: &str) -> Option<AiringKind> {
    let title = fold_matchup(raw);
    // Subtitle text often names a tournament such as a classic. Treat
    // only explicit broadcast markers as evidence of non-live coverage.
    if has_word(&title, &["replay", "encore", "rebroadcast", "rerun"]) {
        Some(AiringKind::Replay)
    } else if has_word(
        &title,
        &["highlight", "highlights", "pregame", "postgame", "recap"],
    ) {
        Some(AiringKind::Studio)
    } else if airing_kind(&title, Broadcast::Unknown) == AiringKind::Placeholder {
        Some(AiringKind::Placeholder)
    } else {
        None
    }
}

fn has_phrase(title: &str, phrase: &str) -> bool {
    title.match_indices(phrase).any(|(start, _)| {
        let end = start + phrase.len();
        (start == 0 || title.as_bytes()[start - 1] == b' ')
            && (end == title.len() || title.as_bytes()[end] == b' ')
    })
}

fn airing_kind(title: &str, broadcast: Broadcast) -> AiringKind {
    if broadcast == Broadcast::PreviouslyShown
        || has_word(
            title,
            &[
                "replay",
                "repeat",
                "encore",
                "classic",
                "tape",
                "delayed",
                "rebroadcast",
                "rerun",
            ],
        )
    {
        AiringKind::Replay
    } else if has_word(
        title,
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
            "magazine",
            "roundtable",
            "roundup",
            "discussion",
            "review",
            "interview",
            "gameday",
            "news",
            "watchalong",
            "warmup",
        ],
    ) || [
        "pre game",
        "post game",
        "pre match",
        "post match",
        "in game",
        "goals show",
        "press conference",
        "watch along",
        "warm up",
    ]
    .iter()
    .any(|phrase| has_phrase(title, phrase))
    {
        AiringKind::Studio
    } else if [
        "no game",
        "no event",
        "next game",
        "next event",
        "todays event has ended",
        "today s event has ended",
        "signing off",
        "off air",
        "to be announced",
        "no information",
        "no program",
    ]
    .iter()
    .any(|phrase| has_phrase(title, phrase))
        || title == "tba"
    {
        AiringKind::Placeholder
    } else if broadcast == Broadcast::Live || title.starts_with("live ") || title.ends_with(" live")
    {
        AiringKind::FirstRun
    } else {
        AiringKind::Unknown
    }
}

fn has_word(title: &str, words: &[&str]) -> bool {
    title.split_whitespace().any(|word| words.contains(&word))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nfl_directory_lists_32_teams_in_eight_divisions_of_four() {
        let directory = league("nfl")
            .and_then(|league| league.team_aliases)
            .unwrap();
        let mut divisions = std::collections::BTreeMap::<_, Vec<&str>>::new();
        for row in directory.lines().filter(|row| !row.starts_with('#')) {
            let fields: Vec<_> = row.split('\t').collect();
            assert_eq!(fields.len(), 6, "{row}");
            assert!(matches!(fields[4], "AFC" | "NFC"), "{row}");
            assert!(
                matches!(fields[5], "East" | "North" | "South" | "West"),
                "{row}"
            );
            divisions
                .entry((fields[4], fields[5]))
                .or_default()
                .push(fields[0]);
        }
        assert_eq!(divisions.len(), 8);
        assert!(divisions.values().all(|teams| teams.len() == 4));
        let nfl = teams("nfl")
            .filter(|entry| !entry.aliases.is_empty())
            .count();
        assert_eq!(nfl, 32, "every directory team parses");
        assert!(
            teams("nfl").all(|entry| !entry.aliases.contains('\t')
                && !entry.aliases.contains("AFC")
                && !entry.aliases.contains("NFC")),
            "conference and division stay out of the guide aliases"
        );
        let listed = listed_teams(&LeagueKey("nfl".into()));
        assert!(listed.iter().all(|team| team.key.0.starts_with("nfl:")));
        assert!(listed_teams(&LeagueKey("nba".into())).is_empty());
    }

    #[test]
    fn college_basketball_guide_display_uses_explicit_gender() {
        for (title, key) in [
            ("NCAAB: Northport at Lake City", OTHER),
            ("NCAAB: Northport at Lake City (W)", "ncaawb"),
            ("NCAAB: Northport at Lake City (M)", "ncaab"),
            ("NCAAB: Northport (W) at Lake City (M)", OTHER),
        ] {
            let listing = parse(title, "", Broadcast::Live).unwrap();
            assert_eq!(listing.league.0, key);
            for category in ["", "Sports"] {
                let marked_new = parse(&format!("New: {title}"), category, Broadcast::New).unwrap();
                assert_eq!(marked_new.league.0, key);
            }
        }
    }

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
    fn league_wrappers_and_new_place_names_preserve_guide_identity() {
        let title = "NFL – New Harbor at High Plains";
        for broadcast in [Broadcast::Live, Broadcast::New] {
            let listing = parse(title, "NFL", broadcast).unwrap();
            assert_eq!(listing.teams[0].key.0, "nfl:new-harbor");
            assert_eq!(listing.teams[1].key.0, "nfl:high-plains");
        }
        let listing = parse("NFL: New Ridgefield at High Plains", "", Broadcast::New).unwrap();
        assert_eq!(listing.teams[0].key.0, "nfl:ridgefield");

        for category in ["NHL", "WBB"] {
            let listing = parse(title, category, Broadcast::Live).unwrap();
            assert!(listing.teams.is_empty());
            assert_ne!(listing.kind, AiringKind::FirstRun);
        }
    }

    #[test]
    fn a_live_league_prefix_marks_the_guide_airing_live() {
        for title in [
            "Live NBA: Northport at Lake City",
            "Live NBA - Northport at Lake City",
        ] {
            let listing = parse(title, "", Broadcast::Unknown).unwrap();
            assert_eq!(listing.league.0, "nba");
            assert_eq!(listing.teams.len(), 2);
            assert_eq!(listing.kind, AiringKind::FirstRun);
        }
    }

    #[test]
    fn a_new_suffix_does_not_strip_the_start_of_a_team_name() {
        let listing = parse("NFL: New Harbor at High Plains New", "", Broadcast::New).unwrap();
        let [away, home] = listing.teams.as_slice() else {
            panic!("expected an exact matchup");
        };
        assert_eq!(away.key.0, "nfl:new-harbor");
        assert_eq!(home.key.0, "nfl:high-plains");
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
