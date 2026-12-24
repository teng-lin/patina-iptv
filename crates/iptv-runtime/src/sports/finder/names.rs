//! Team names, league words and local markets in provider labels.
use super::directory::{self, NameForm};
use crate::inspection::SportsChannel;
use crate::sports::fixtures::FixtureRecord;
use chrono::{DateTime, Datelike, Days, Utc};
use iptv_core::sports::TeamKey;
use iptv_core::sports::leagues::{LEAGUES, League};
use std::collections::{BTreeSet, HashMap, HashSet};

pub(super) type TeamId = usize;

const LONGEST_NAME: usize = 5;
const SEPARATORS: [&str; 5] = ["at", "versus", "vs", "v", "c"];

/// Words that can surround a league name in a listing for an unnamed game.
const GAME_WORDS: [&str; 29] = [
    "football",
    "game",
    "games",
    "live",
    "new",
    "on",
    "the",
    "week",
    "regional",
    "coverage",
    "sunday",
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "night",
    "afternoon",
    "primetime",
    "playoff",
    "playoffs",
    "wild",
    "card",
    "divisional",
    "hd",
    "season",
    "regular",
    "preseason",
];

/// Labels that providers use for the same network, folded without spaces.
const NETWORKS: [&[&str]; 7] = [
    &[
        "primevideo",
        "amazonprimevideo",
        "amazonprime",
        "amazonprimesports",
        "primevideosports",
        "primesports",
    ],
    &["nflnetwork", "nflnet", "nfln"],
    &["usanetwork", "usanet", "usa"],
    &["fs1", "foxsports1"],
    &["fs2", "foxsports2"],
    &["cbssn", "cbssportsnetwork"],
    &["peacock", "peacocktv"],
];

/// Broadcast markets that differ from the team's own name, and the state codes
/// that providers print beside them.
const NFL_MARKETS: [(&str, &[&str], &[&str]); 32] = [
    ("ari", &["phoenix"], &["AZ"]),
    ("atl", &["atlanta"], &["GA"]),
    ("bal", &["baltimore"], &["MD"]),
    ("buf", &["buffalo"], &["NY"]),
    ("car", &["charlotte"], &["NC"]),
    ("chi", &["chicago"], &["IL"]),
    ("cin", &["cincinnati"], &["OH"]),
    ("cle", &["cleveland"], &["OH"]),
    ("dal", &["dallas", "fort worth"], &["TX"]),
    ("den", &["denver"], &["CO"]),
    ("det", &["detroit"], &["MI"]),
    ("gb", &["green bay", "milwaukee"], &["WI"]),
    ("hou", &["houston"], &["TX"]),
    ("ind", &["indianapolis"], &["IN"]),
    ("jax", &["jacksonville"], &["FL"]),
    ("kc", &["kansas city"], &["MO", "KS"]),
    ("lv", &["las vegas"], &["NV"]),
    ("lac", &["los angeles"], &["CA"]),
    ("lar", &["los angeles"], &["CA"]),
    ("mia", &["miami", "fort lauderdale"], &["FL"]),
    ("min", &["minneapolis", "st paul", "saint paul"], &["MN"]),
    ("ne", &["boston", "providence"], &["MA", "RI"]),
    ("no", &["new orleans"], &["LA"]),
    ("nyg", &["new york"], &["NY", "NJ"]),
    ("nyj", &["new york"], &["NY", "NJ"]),
    ("phi", &["philadelphia"], &["PA"]),
    ("pit", &["pittsburgh"], &["PA"]),
    ("sea", &["seattle", "tacoma"], &["WA"]),
    ("sf", &["san francisco", "oakland", "san jose"], &["CA"]),
    ("tb", &["tampa", "st petersburg"], &["FL"]),
    ("ten", &["nashville"], &["TN"]),
    (
        "was",
        &["washington dc", "dc washington", "washington d c"],
        &["DC"],
    ),
];

const STATES: &str = " AL AK AZ AR CA CO CT DE DC FL GA HI ID IL IN IA KS KY LA ME MD MA MI MN MS \
                      MO MT NE NV NH NJ NM NY NC ND OH OK OR PA RI SC SD TN TX UT VT VA WA WV WI WY ";

/// Does the text identify the league, only its sport, or something else?
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Cue {
    League,
    Sport,
    None,
    Other,
}

struct TeamNames {
    key: TeamKey,
    display: String,
    forms: HashSet<String>,
}

struct Phrase {
    owners: Vec<TeamId>,
    form: NameForm,
    /// Teams in another league use it too.
    shared: bool,
}

struct Market {
    phrase: String,
    team: TeamId,
    states: &'static [&'static str],
}

pub(super) struct FoundMarket {
    pub teams: BTreeSet<TeamId>,
    pub city: Option<String>,
}

pub(super) struct Names {
    league: &'static League,
    teams: Vec<TeamNames>,
    phrases: HashMap<String, Phrase>,
    /// League labels by first word.
    labels: HashMap<&'static str, Vec<(&'static str, Cue)>>,
    markets: Vec<Market>,
}

/// Teams found in one text.
#[derive(Default, Debug)]
pub(super) struct Mentions {
    /// Teams named without ambiguity.
    pub teams: BTreeSet<TeamId>,
    /// Teams named in a way no other league shares.
    pub distinct: BTreeSet<TeamId>,
    /// Both sides of each printed matchup, with every team a side could mean.
    pairs: Vec<[Vec<TeamId>; 2]>,
}

impl Mentions {
    pub fn extend(&mut self, other: Self) {
        self.teams.extend(other.teams);
        self.distinct.extend(other.distinct);
        self.pairs.extend(other.pairs);
    }

    pub fn names(&self, target: [TeamId; 2]) -> bool {
        target.iter().all(|team| self.teams.contains(team))
    }

    pub fn names_a_pair(&self) -> bool {
        !self.pairs.is_empty()
    }

    /// The text names this matchup and no other team.
    pub fn is_only(&self, [first, second]: [TeamId; 2]) -> bool {
        if !self.teams.iter().all(|team| [first, second].contains(team)) {
            return false;
        }
        if self.pairs.is_empty() {
            return self.names([first, second]);
        }
        self.pairs.iter().all(|[left, right]| {
            left.contains(&first) && right.contains(&second)
                || left.contains(&second) && right.contains(&first)
        })
    }
}

impl Names {
    pub fn new(league: &'static League, records: &[FixtureRecord]) -> Self {
        let mut result = Self {
            league,
            teams: Vec::new(),
            phrases: HashMap::new(),
            labels: HashMap::new(),
            markets: Vec::new(),
        };
        if let Some(roster) = league.roster {
            for entry in directory::teams(league) {
                let team = result.team(&roster.namespace.key(league.key, entry.key), entry.name);
                for (name, form) in directory::name_forms(entry) {
                    if form == NameForm::Place && league.key != "nfl" {
                        result.markets.push(Market {
                            phrase: name.clone(),
                            team,
                            states: &[],
                        });
                    }
                    result.add(name, form, team);
                }
                if league.key == "nfl"
                    && let Some((_, cities, states)) =
                        NFL_MARKETS.iter().find(|(key, _, _)| *key == entry.key)
                {
                    result.markets.extend(cities.iter().map(|city| Market {
                        phrase: (*city).to_owned(),
                        team,
                        states,
                    }));
                }
            }
        }
        for record in records.iter().filter(|r| r.event.league.0 == league.key) {
            for (side, participant) in record.event.participants.iter().enumerate() {
                let key = directory::schedule_team_key(&record.event.league, participant);
                let team = result.team(&key, &participant.name);
                let extra = |names: &[Vec<String>]| names.get(side).cloned().unwrap_or_default();
                let long = std::iter::once(participant.name.clone())
                    .chain(participant.short_name.clone())
                    .chain(extra(&record.matchup_names));
                let short = std::iter::once(participant.initials.clone())
                    .chain(extra(&record.matchup_abbreviations));
                for name in long.chain(short) {
                    let name = iptv_search::fold(&name);
                    let form = if name.len() <= 3 {
                        NameForm::Initials
                    } else {
                        NameForm::Name
                    };
                    if !name.is_empty() {
                        result.add(name, form, team);
                    }
                }
            }
        }
        for other in LEAGUES.iter().filter(|other| other.key != league.key) {
            for entry in directory::teams(other) {
                for (name, _) in directory::name_forms(entry) {
                    if let Some(phrase) = result.phrases.get_mut(&name) {
                        phrase.shared = true;
                    }
                }
            }
        }
        let sport = league.espn.map(|espn| espn.sport);
        for other in LEAGUES {
            let cue = if other.key == league.key {
                Cue::League
            } else if let Some(generic) = other.matchup.guide_scope.generic_sport() {
                if Some(generic) == sport {
                    Cue::Sport
                } else {
                    Cue::Other
                }
            } else {
                Cue::Other
            };
            for label in other.matchup.prefixes {
                let first = label.split(' ').next().unwrap_or(label);
                result.labels.entry(first).or_default().push((label, cue));
            }
        }
        result
    }

    fn team(&mut self, key: &TeamKey, name: &str) -> TeamId {
        if let Some(found) = self.teams.iter().position(|team| team.key == *key) {
            return found;
        }
        self.teams.push(TeamNames {
            key: key.clone(),
            display: name.to_owned(),
            forms: HashSet::new(),
        });
        self.teams.len() - 1
    }

    fn add(&mut self, name: String, form: NameForm, team: TeamId) {
        self.teams[team].forms.insert(name.clone());
        let phrase = self.phrases.entry(name).or_insert_with(|| Phrase {
            owners: Vec::new(),
            form,
            shared: false,
        });
        if !phrase.owners.contains(&team) {
            phrase.owners.push(team);
        }
    }

    pub fn key(&self, team: TeamId) -> &TeamKey {
        &self.teams[team].key
    }

    pub fn display(&self, team: TeamId) -> &str {
        &self.teams[team].display
    }

    pub fn knows(&self, name: &str) -> bool {
        self.phrases.contains_key(name)
    }

    pub fn is_called(&self, team: TeamId, name: &str) -> bool {
        self.teams[team].forms.contains(name)
    }

    pub fn pair(&self, record: &FixtureRecord) -> Option<[TeamId; 2]> {
        let [first, second] = record.event.participants.as_slice() else {
            return None;
        };
        let find = |team| {
            let key = directory::schedule_team_key(&record.event.league, team);
            self.teams.iter().position(|known| known.key == key)
        };
        let pair = [find(first)?, find(second)?];
        (pair[0] != pair[1]).then_some(pair)
    }

    /// Find teams in text folded by the league's guide grammar.
    pub fn mentions(&self, folded: &str) -> Mentions {
        let words: Vec<_> = folded.split(' ').collect();
        let mut found: Vec<(usize, usize, &Phrase)> = Vec::new();
        let mut at = 0;
        while at < words.len() {
            let longest = LONGEST_NAME.min(words.len() - at);
            let hit = (1..=longest).rev().find_map(|count| {
                self.phrases
                    .get(&words[at..at + count].join(" "))
                    .map(|phrase| (count, phrase))
            });
            if let Some((count, phrase)) = hit {
                found.push((at, at + count, phrase));
                at += count;
            } else {
                at += 1;
            }
        }
        let mut result = Mentions::default();
        let mut accept = |phrase: &Phrase| {
            if let [team] = phrase.owners[..] {
                result.teams.insert(team);
                if phrase.form == NameForm::Name && !phrase.shared {
                    result.distinct.insert(team);
                }
            }
        };
        for (_, _, phrase) in &found {
            if phrase.form != NameForm::Initials {
                accept(phrase);
            }
        }
        for sides in found.windows(2) {
            let [(_, end, left), (start, _, right)] = sides else {
                continue;
            };
            if start - end == 1 && SEPARATORS.contains(&words[*end]) {
                accept(left);
                accept(right);
                result
                    .pairs
                    .push([left.owners.clone(), right.owners.clone()]);
            }
        }
        result
    }

    /// Text names its own competition before the category does.
    pub fn cue(&self, raw_title: &str, folded_title: &str, category: &str) -> Cue {
        let category_text = iptv_search::fold(category);
        for text in [folded_title, category_text.as_str()] {
            let mut seen = [false; 3];
            for (at, _) in std::iter::once((0, ""))
                .chain(text.match_indices(' ').map(|(at, space)| (at + 1, space)))
            {
                let rest = &text[at..];
                let first = rest.split(' ').next().unwrap_or(rest);
                for (label, cue) in self.labels.get(first).into_iter().flatten() {
                    if rest
                        .strip_prefix(label)
                        .is_some_and(|end| end.is_empty() || end.starts_with(' '))
                    {
                        match cue {
                            Cue::League => seen[0] = true,
                            Cue::Other => seen[1] = true,
                            _ => seen[2] = true,
                        }
                    }
                }
            }
            match seen {
                [true, _, _] => return Cue::League,
                [_, true, _] => return Cue::Other,
                _ => {}
            }
        }
        let own = self.league.espn.map(|espn| espn.sport);
        let same = |sport: &str| Some(sport) == own || sport == "football" && own == Some("soccer");
        match directory::listing_sports(raw_title, category) {
            [Some(sport), _] | [None, Some(sport)] => {
                if same(sport) {
                    Cue::Sport
                } else {
                    Cue::Other
                }
            }
            _ => Cue::None,
        }
    }

    /// The title is just the league, a day and a network.
    pub fn is_generic_game(&self, folded: &str) -> bool {
        let Some(prefix) = self
            .league
            .matchup
            .prefixes
            .iter()
            .find(|label| directory::has_phrase(folded, label))
        else {
            return false;
        };
        let networks = [
            "abc", "cbs", "espn", "fox", "nbc", "network", "prime", "video",
        ];
        folded
            .replacen(prefix, "", 1)
            .split_whitespace()
            .all(|word| {
                GAME_WORDS.contains(&word)
                    || networks.contains(&word)
                    || word.bytes().all(|byte| byte.is_ascii_digit())
            })
    }

    /// Teams whose home market appears in a station's labels.
    pub fn market(&self, row: &SportsChannel) -> FoundMarket {
        let labels: Vec<_> = [
            Some(row.name.as_str()),
            row.station_name.as_deref(),
            row.epg_name.as_deref(),
            row.epg_id.as_deref(),
        ]
        .into_iter()
        .flatten()
        .collect();
        let folded: Vec<_> = labels
            .iter()
            .map(|label| iptv_search::fold(label))
            .collect();
        let states: Vec<_> = labels
            .iter()
            .flat_map(|label| label.split(|c: char| !c.is_ascii_alphanumeric()))
            .filter(|word| word.len() == 2 && STATES.contains(&format!(" {word} ")))
            .collect();
        let mut result = FoundMarket {
            teams: BTreeSet::new(),
            city: None,
        };
        for market in &self.markets {
            if folded
                .iter()
                .any(|label| directory::has_phrase(label, &market.phrase))
                && (states.is_empty()
                    || market.states.is_empty()
                    || states.iter().any(|state| market.states.contains(state)))
            {
                result.teams.insert(market.team);
                result
                    .city
                    .get_or_insert_with(|| title_case(&market.phrase));
            }
        }
        result
    }
}

fn title_case(words: &str) -> String {
    let mut out = String::with_capacity(words.len());
    for word in words.split(' ') {
        if !out.is_empty() {
            out.push(' ');
        }
        let mut letters = word.chars();
        out.extend(letters.next().into_iter().flat_map(char::to_uppercase));
        out.push_str(letters.as_str());
    }
    out
}

pub(super) fn network_aliases(name: &str) -> impl Iterator<Item = String> + use<> {
    let group = NETWORKS
        .iter()
        .find(|group| group.contains(&name))
        .copied()
        .unwrap_or_default();
    let name = name.to_owned();
    group
        .iter()
        .filter(move |alias| **alias != name)
        .map(|alias| (*alias).to_owned())
}

pub(super) fn year(time: i64) -> i32 {
    DateTime::<Utc>::from_timestamp(time, 0).map_or(1970, |time| time.year())
}

/// Whether a month and day printed in a label fit the kickoff. `None` without one.
/// The label's time zone is unknown, so the neighboring local days also fit.
pub(super) fn printed_date(label: &str, kickoff: i64) -> Option<bool> {
    const MONTHS: [&str; 12] = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ];
    let day = DateTime::<Utc>::from_timestamp(kickoff, 0)?.date_naive();
    let fits = |month: u32, date: u32| {
        [
            day.checked_sub_days(Days::new(1)),
            Some(day),
            day.checked_add_days(Days::new(1)),
        ]
        .into_iter()
        .flatten()
        .any(|day| (day.month(), day.day()) == (month, date))
    };
    let lower = label.to_ascii_lowercase();
    let month = |word: &str| {
        MONTHS
            .iter()
            .position(|month| {
                word.strip_prefix(month).is_some_and(|rest| {
                    rest.len() <= 6 && rest.bytes().all(|byte| byte.is_ascii_lowercase())
                })
            })
            .and_then(|index| u32::try_from(index + 1).ok())
    };
    let number = |word: &str| {
        let digits = ["st", "nd", "rd", "th"]
            .iter()
            .find_map(|end| word.strip_suffix(end))
            .unwrap_or(word);
        digits
            .parse::<u32>()
            .ok()
            .filter(|n| (1..=31).contains(n) && digits.len() <= 2)
    };
    let words: Vec<_> = lower
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '/' && c != '.')
        .filter(|word| !word.is_empty())
        .collect();
    let mut printed = None;
    for (at, word) in words
        .iter()
        .enumerate()
        .filter(|(_, word)| **word != "24/7")
    {
        let parts: Vec<_> = word.split(['/', '.']).map(number).collect();
        let hit = if let [Some(first), Some(second), ..] = parts[..] {
            // Either order: a label can come from any country.
            (first <= 12 || second <= 12).then(|| fits(first, second) || fits(second, first))
        } else if let Some(month) = month(word) {
            let beside = [at.checked_sub(1), Some(at + 1)]
                .into_iter()
                .flatten()
                .filter_map(|at| number(words.get(at)?))
                .collect::<Vec<_>>();
            (!beside.is_empty()).then(|| beside.iter().any(|date| fits(month, *date)))
        } else {
            None
        };
        printed = match (printed, hit) {
            (Some(true), _) | (_, Some(true)) => Some(true),
            (known, hit) => known.or(hit),
        };
    }
    printed
}
