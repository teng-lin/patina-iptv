//! Portable league metadata shared by guide classification and fixture adapters.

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
}

/// Stable league metadata. Display surfaces translate league names separately.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct League {
    /// Patina's provider-independent league key.
    pub key: &'static str,
    /// Default English display name.
    pub name: &'static str,
    /// Folded guide aliases, with specific prefixes before shorter aliases.
    pub aliases: &'static [&'static str],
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
        matches!(self.key, "nba" | "nfl")
    }
}

const fn espn(sport: &'static str, league: &'static str) -> Option<EspnLeague> {
    Some(EspnLeague { sport, league })
}

/// League metadata. Endpoint identities are independent of provider consent and rollout.
pub const LEAGUES: &[League] = &[
    League {
        key: "nba",
        name: "NBA",
        aliases: &["nba basketball", "nba", "national basketball association"],
        espn: espn("basketball", "nba"),
        typical_minutes: 135,
        shape: EventShape::TeamMatch,
    },
    League {
        key: "nfl",
        name: "NFL",
        aliases: &["nfl football", "nfl", "national football league"],
        espn: espn("football", "nfl"),
        typical_minutes: 180,
        shape: EventShape::TeamMatch,
    },
    League {
        key: "mlb",
        name: "MLB",
        aliases: &["mlb", "major league baseball"],
        espn: espn("baseball", "mlb"),
        typical_minutes: 180,
        shape: EventShape::TeamMatch,
    },
    League {
        key: "ncaaf",
        name: "College football",
        aliases: &["ncaaf", "college football"],
        espn: espn("football", "college-football"),
        typical_minutes: 180,
        shape: EventShape::TeamMatch,
    },
    League {
        key: "nhl",
        name: "NHL",
        aliases: &["nhl", "national hockey league"],
        espn: espn("hockey", "nhl"),
        typical_minutes: 150,
        shape: EventShape::TeamMatch,
    },
    League {
        key: "world-cup",
        name: "FIFA World Cup",
        aliases: &["fifa world cup"],
        espn: espn("soccer", "fifa.world"),
        typical_minutes: 120,
        shape: EventShape::TeamMatch,
    },
    League {
        key: "soccer",
        name: "Soccer",
        aliases: &["soccer", "association football"],
        espn: None,
        typical_minutes: 120,
        shape: EventShape::TeamMatch,
    },
    League {
        key: "pga",
        name: "PGA Tour",
        aliases: &["pga tour", "pga golf", "pga"],
        espn: espn("golf", "pga"),
        typical_minutes: 240,
        shape: EventShape::Tournament,
    },
    League {
        key: "f1",
        name: "Formula 1",
        aliases: &["formula 1", "formula one", "f1"],
        espn: espn("racing", "f1"),
        typical_minutes: 120,
        shape: EventShape::Race,
    },
    League {
        key: "atp",
        name: "ATP Tour",
        aliases: &["atp tour", "atp tennis", "atp"],
        espn: espn("tennis", "atp"),
        typical_minutes: 120,
        shape: EventShape::Draw,
    },
    League {
        key: "wta",
        name: "WTA Tour",
        aliases: &["wta tour", "wta tennis", "wta"],
        espn: espn("tennis", "wta"),
        typical_minutes: 120,
        shape: EventShape::Draw,
    },
    League {
        key: "olympics",
        name: "Olympics",
        aliases: &["olympic games", "olympics"],
        espn: None,
        typical_minutes: 120,
        shape: EventShape::Tournament,
    },
];

/// Finds metadata by its stable Patina league key.
pub fn league(key: &str) -> Option<&'static League> {
    LEAGUES.iter().find(|league| league.key == key)
}
