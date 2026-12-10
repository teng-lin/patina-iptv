//! Portable league metadata shared by guide classification and fixture adapters.

use crate::message::key;

/// The expected shape of a fixture in a league's schedule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventShape {
    /// A game with two opposing teams.
    TeamMatch,
    /// A tournament or session whose field need not contain two teams.
    Tournament,
    /// A race with a field of entrants.
    Race,
    /// A tournament draw containing individual matches.
    Draw,
}

/// The two slugs in an ESPN fixture endpoint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EspnLeague {
    /// Sport path segment.
    pub sport: &'static str,
    /// League path segment.
    pub league: &'static str,
    /// Enables schedule discovery for this endpoint after viewer consent.
    pub discovery_enabled: bool,
    /// Optional competition group in the scoreboard query.
    pub scoreboard_group: Option<u16>,
}

/// Stable league metadata. Display surfaces translate league names separately.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct League {
    /// Patina's provider-independent league key.
    pub key: &'static str,
    /// Catalog key for the league display name.
    pub name: &'static str,
    /// Folded guide aliases, with specific prefixes before shorter aliases.
    pub aliases: &'static [&'static str],
    /// Canonical team keys, names, initials and folded guide aliases in TSV order.
    pub team_aliases: Option<&'static str>,
    /// ESPN endpoint identity, where the league has one.
    pub espn: Option<EspnLeague>,
    /// Scheduled extent when no more specific extent can be presented.
    pub typical_minutes: i64,
    /// Expected schedule structure.
    pub shape: EventShape,
}

impl League {
    /// Leagues whose canonical team directories can establish exact game identity.
    pub fn supports_exact_team_identity(&self) -> bool {
        self.team_aliases.is_some()
    }
}

const fn espn(
    sport: &'static str,
    league: &'static str,
    discovery_enabled: bool,
) -> Option<EspnLeague> {
    Some(EspnLeague {
        sport,
        league,
        discovery_enabled,
        scoreboard_group: None,
    })
}

/// League metadata. Endpoint identities are independent of provider consent and rollout.
pub const LEAGUES: &[League] = &[
    League {
        key: "nba",
        name: key("NBA"),
        aliases: &["nba basketball", "nba", "national basketball association"],
        team_aliases: Some(include_str!("nba-teams-v1.tsv")),
        espn: espn("basketball", "nba", true),
        typical_minutes: 135,
        shape: EventShape::TeamMatch,
    },
    League {
        key: "nfl",
        name: key("NFL"),
        aliases: &["nfl football", "nfl", "national football league"],
        team_aliases: Some(include_str!("nfl-teams-v1.tsv")),
        espn: espn("football", "nfl", true),
        typical_minutes: 180,
        shape: EventShape::TeamMatch,
    },
    League {
        key: "mlb",
        name: key("MLB"),
        aliases: &["mlb", "major league baseball"],
        team_aliases: None,
        espn: espn("baseball", "mlb", true),
        typical_minutes: 180,
        shape: EventShape::TeamMatch,
    },
    League {
        key: "ncaaf",
        name: key("College football"),
        aliases: &[
            "ncaa college football",
            "ncaa football",
            "ncaaf",
            "college football",
        ],
        team_aliases: None,
        espn: Some(EspnLeague {
            sport: "football",
            league: "college-football",
            discovery_enabled: true,
            scoreboard_group: Some(80),
        }),
        typical_minutes: 180,
        shape: EventShape::TeamMatch,
    },
    League {
        key: "nhl",
        name: key("NHL"),
        aliases: &["nhl", "national hockey league"],
        team_aliases: None,
        espn: espn("hockey", "nhl", true),
        typical_minutes: 150,
        shape: EventShape::TeamMatch,
    },
    League {
        key: "premier-league",
        name: key("Premier League"),
        aliases: &["english premier league", "premier league", "epl"],
        team_aliases: None,
        espn: espn("soccer", "eng.1", true),
        typical_minutes: 120,
        shape: EventShape::TeamMatch,
    },
    League {
        key: "champions-league",
        name: key("UEFA Champions League"),
        aliases: &["uefa champions league"],
        team_aliases: None,
        espn: espn("soccer", "uefa.champions", true),
        typical_minutes: 120,
        shape: EventShape::TeamMatch,
    },
    League {
        key: "world-cup",
        name: key("FIFA World Cup"),
        aliases: &["fifa world cup"],
        team_aliases: None,
        espn: espn("soccer", "fifa.world", true),
        typical_minutes: 120,
        shape: EventShape::TeamMatch,
    },
    League {
        key: "soccer",
        name: key("Soccer"),
        aliases: &["soccer", "association football"],
        team_aliases: None,
        espn: None,
        typical_minutes: 120,
        shape: EventShape::TeamMatch,
    },
    League {
        key: "pga",
        name: key("PGA Tour"),
        aliases: &["pga tour", "pga golf", "pga"],
        team_aliases: None,
        espn: espn("golf", "pga", false),
        typical_minutes: 240,
        shape: EventShape::Tournament,
    },
    League {
        key: "f1",
        name: key("Formula 1"),
        aliases: &["formula 1", "formula one", "f1"],
        team_aliases: None,
        espn: espn("racing", "f1", false),
        typical_minutes: 120,
        shape: EventShape::Race,
    },
    League {
        key: "atp",
        name: key("ATP Tour"),
        aliases: &["atp tour", "atp tennis", "atp"],
        team_aliases: None,
        espn: espn("tennis", "atp", false),
        typical_minutes: 120,
        shape: EventShape::Draw,
    },
    League {
        key: "wta",
        name: key("WTA Tour"),
        aliases: &["wta tour", "wta tennis", "wta"],
        team_aliases: None,
        espn: espn("tennis", "wta", false),
        typical_minutes: 120,
        shape: EventShape::Draw,
    },
    League {
        key: "olympics",
        name: key("Olympics"),
        aliases: &["olympic games", "olympics"],
        team_aliases: None,
        espn: None,
        typical_minutes: 120,
        shape: EventShape::Tournament,
    },
];

/// Finds metadata by its stable Patina league key.
pub fn league(key: &str) -> Option<&'static League> {
    LEAGUES.iter().find(|league| league.key == key)
}
