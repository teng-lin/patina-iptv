//! Portable league metadata shared by guide classification and fixture adapters.

use super::profile::{MatchupOrder, MatchupProfile, NameDecorations};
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

/// Rollout and automatic overview discovery for the Sports hub.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HubScope {
    /// Outside the current hub, search and follow rollout.
    Disabled,
    /// Available when selected, followed or needed for a focused score.
    OnDemand,
    /// Also included in automatic overview discovery after provider opt-in.
    DefaultOverview,
}

/// Endpoint identity and request budgets for ESPN fixtures.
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
    /// Maximum normalized fixtures per scoreboard date and the query's requested limit.
    pub scoreboard_limit: usize,
    /// Maximum scoreboard response bytes for transport and normalization.
    pub scoreboard_body_bytes: usize,
    /// Team directory query limit and maximum cached normalized teams.
    pub teams_limit: usize,
    /// Maximum retained scoreboard dates for this endpoint.
    pub cached_scoreboard_days: usize,
}

impl EspnLeague {
    /// Standard body budget for scoreboard and team directory responses.
    pub const STANDARD_BODY_BYTES: usize = 1024 * 1024;
}

/// Stable league metadata. Display surfaces translate league names separately.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct League {
    /// Patina's provider-independent league key.
    pub key: &'static str,
    /// Catalog key for the league display name.
    pub name: &'static str,
    /// Canonical team keys, names, initials and folded guide aliases in TSV order.
    pub team_aliases: Option<&'static str>,
    /// ESPN endpoint identity, where the league has one.
    pub espn: Option<EspnLeague>,
    /// Whether the hub admits this league and discovers it in an overview.
    pub hub: HubScope,
    /// Scheduled extent when no more specific extent can be presented.
    pub typical_minutes: i64,
    /// Expected schedule structure.
    pub shape: EventShape,
    /// Matchup display, grammar and timing policy.
    pub matchup: MatchupProfile,
}

impl League {
    /// Leagues whose canonical team directories can establish exact game identity.
    pub fn supports_exact_team_identity(&self) -> bool {
        self.team_aliases.is_some()
    }
}

const fn espn(sport: &'static str, league: &'static str, discovery_enabled: bool) -> EspnLeague {
    EspnLeague {
        sport,
        league,
        discovery_enabled,
        scoreboard_group: None,
        scoreboard_limit: 64,
        scoreboard_body_bytes: EspnLeague::STANDARD_BODY_BYTES,
        teams_limit: 40,
        // An eight-day browsing window needs at most eleven dates after padding.
        cached_scoreboard_days: 12,
    }
}

// Full Division I basketball slates can exceed 2 MiB before normalization.
const COLLEGE_BASKETBALL_BODY_BYTES: usize = 3 * 1024 * 1024;

/// Canonical league key retained while FIFA World Cup discovery is paused.
pub const WORLD_CUP: &str = "world-cup";

/// League metadata. Endpoint identities are independent of provider consent and rollout.
pub const LEAGUES: &[League] = &[
    League {
        key: "nba",
        name: key("NBA"),
        team_aliases: Some(include_str!("nba-teams-v1.tsv")),
        espn: Some(EspnLeague {
            cached_scoreboard_days: 20,
            ..espn("basketball", "nba", true)
        }),
        hub: HubScope::DefaultOverview,
        typical_minutes: 135,
        shape: EventShape::TeamMatch,
        matchup: MatchupProfile::compatibility(&[
            "nba basketball",
            "nba",
            "national basketball association",
        ]),
    },
    League {
        key: "nfl",
        name: key("NFL"),
        team_aliases: Some(include_str!("nfl-teams-v1.tsv")),
        espn: Some(EspnLeague {
            cached_scoreboard_days: 20,
            ..espn("football", "nfl", true)
        }),
        hub: HubScope::DefaultOverview,
        typical_minutes: 180,
        shape: EventShape::TeamMatch,
        matchup: MatchupProfile::compatibility(&[
            "nfl football",
            "nfl",
            "national football league",
        ]),
    },
    League {
        key: "mlb",
        name: key("MLB"),
        team_aliases: Some(include_str!("mlb-teams-v1.tsv")),
        espn: Some(espn("baseball", "mlb", true)),
        hub: HubScope::Disabled,
        typical_minutes: 180,
        shape: EventShape::TeamMatch,
        matchup: MatchupProfile::compatibility(&["mlb", "major league baseball"]),
    },
    League {
        key: "ncaaf",
        name: key("College football"),
        team_aliases: None,
        espn: Some(EspnLeague {
            scoreboard_group: Some(80),
            ..espn("football", "college-football", true)
        }),
        hub: HubScope::OnDemand,
        typical_minutes: 180,
        shape: EventShape::TeamMatch,
        matchup: MatchupProfile {
            names: NameDecorations::COLLEGE,
            ..MatchupProfile::compatibility(&[
                "ncaa college football",
                "ncaa football",
                "ncaaf",
                "college football",
            ])
        },
    },
    League {
        key: "nhl",
        name: key("NHL"),
        team_aliases: Some(include_str!("nhl-teams-v1.tsv")),
        espn: Some(espn("hockey", "nhl", true)),
        hub: HubScope::Disabled,
        typical_minutes: 150,
        shape: EventShape::TeamMatch,
        matchup: MatchupProfile::compatibility(&["nhl", "national hockey league"]),
    },
    League {
        key: "premier-league",
        name: key("Premier League"),
        team_aliases: None,
        espn: Some(espn("soccer", "eng.1", true)),
        hub: HubScope::OnDemand,
        typical_minutes: 120,
        shape: EventShape::TeamMatch,
        matchup: MatchupProfile {
            display_order: MatchupOrder::HomeFirst,
            names: NameDecorations::SOCCER,
            ..MatchupProfile::compatibility(&["english premier league", "premier league", "epl"])
        },
    },
    League {
        key: "champions-league",
        name: key("UEFA Champions League"),
        team_aliases: None,
        espn: Some(espn("soccer", "uefa.champions", true)),
        hub: HubScope::Disabled,
        typical_minutes: 120,
        shape: EventShape::TeamMatch,
        matchup: MatchupProfile {
            names: NameDecorations::SOCCER,
            ..MatchupProfile::compatibility(&["uefa champions league"])
        },
    },
    League {
        key: WORLD_CUP,
        name: key("FIFA World Cup"),
        team_aliases: None,
        espn: Some(espn("soccer", "fifa.world", false)),
        hub: HubScope::Disabled,
        typical_minutes: 120,
        shape: EventShape::TeamMatch,
        matchup: MatchupProfile {
            names: NameDecorations::SOCCER,
            ..MatchupProfile::compatibility(&["fifa world cup"])
        },
    },
    League {
        key: "ncaab",
        name: key("Men's college basketball"),
        team_aliases: None,
        espn: Some(EspnLeague {
            scoreboard_group: Some(50),
            scoreboard_limit: 128,
            scoreboard_body_bytes: COLLEGE_BASKETBALL_BODY_BYTES,
            ..espn("basketball", "mens-college-basketball", true)
        }),
        hub: HubScope::Disabled,
        typical_minutes: 120,
        shape: EventShape::TeamMatch,
        matchup: MatchupProfile {
            names: NameDecorations::COLLEGE,
            ..MatchupProfile::compatibility(&[
                "mens college basketball",
                "men s college basketball",
                "ncaa men s basketball",
                "ncaam",
                "ncaab",
            ])
        },
    },
    League {
        key: "ncaawb",
        name: key("Women's college basketball"),
        team_aliases: None,
        espn: Some(EspnLeague {
            scoreboard_group: Some(50),
            scoreboard_limit: 128,
            scoreboard_body_bytes: COLLEGE_BASKETBALL_BODY_BYTES,
            ..espn("basketball", "womens-college-basketball", true)
        }),
        hub: HubScope::Disabled,
        typical_minutes: 120,
        shape: EventShape::TeamMatch,
        matchup: MatchupProfile {
            names: NameDecorations::COLLEGE,
            ..MatchupProfile::compatibility(&[
                "womens college basketball",
                "women s college basketball",
                "ncaa women s basketball",
                "ncaaw",
                "ncaawb",
            ])
        },
    },
    League {
        key: "europa-league",
        name: key("UEFA Europa League"),
        team_aliases: None,
        espn: Some(espn("soccer", "uefa.europa", true)),
        hub: HubScope::Disabled,
        typical_minutes: 120,
        shape: EventShape::TeamMatch,
        matchup: MatchupProfile {
            names: NameDecorations::SOCCER,
            ..MatchupProfile::compatibility(&["uefa europa league", "europa league"])
        },
    },
    League {
        key: "conference-league",
        name: key("UEFA Conference League"),
        team_aliases: None,
        espn: Some(espn("soccer", "uefa.europa.conf", true)),
        hub: HubScope::Disabled,
        typical_minutes: 120,
        shape: EventShape::TeamMatch,
        matchup: MatchupProfile {
            names: NameDecorations::SOCCER,
            ..MatchupProfile::compatibility(&[
                "uefa europa conference league",
                "uefa conference league",
                "conference league",
            ])
        },
    },
    League {
        key: "ncaah",
        name: key("Men's college hockey"),
        team_aliases: None,
        espn: Some(espn("hockey", "mens-college-hockey", true)),
        hub: HubScope::Disabled,
        typical_minutes: 150,
        shape: EventShape::TeamMatch,
        matchup: MatchupProfile {
            names: NameDecorations::COLLEGE_HOCKEY,
            ..MatchupProfile::compatibility(&[
                "mens college hockey",
                "men s college hockey",
                "ncaa hockey",
                "college hockey",
                "ncaah",
            ])
        },
    },
    League {
        key: "championship",
        name: key("EFL Championship"),
        team_aliases: None,
        espn: Some(espn("soccer", "eng.2", true)),
        hub: HubScope::Disabled,
        typical_minutes: 120,
        shape: EventShape::TeamMatch,
        matchup: MatchupProfile {
            names: NameDecorations::SOCCER,
            ..MatchupProfile::compatibility(&[
                "english league championship",
                "english championship",
                "efl championship",
            ])
        },
    },
    League {
        key: "la-liga",
        name: key("La Liga"),
        team_aliases: None,
        espn: Some(espn("soccer", "esp.1", true)),
        hub: HubScope::Disabled,
        typical_minutes: 120,
        shape: EventShape::TeamMatch,
        matchup: MatchupProfile {
            names: NameDecorations::SOCCER,
            ..MatchupProfile::compatibility(&["spanish la liga", "la liga", "laliga"])
        },
    },
    League {
        key: "ligue-1",
        name: key("Ligue 1"),
        team_aliases: None,
        espn: Some(espn("soccer", "fra.1", true)),
        hub: HubScope::Disabled,
        typical_minutes: 120,
        shape: EventShape::TeamMatch,
        matchup: MatchupProfile {
            names: NameDecorations::SOCCER,
            ..MatchupProfile::compatibility(&["french ligue 1", "ligue 1"])
        },
    },
    League {
        key: "bundesliga",
        name: key("Bundesliga"),
        team_aliases: None,
        espn: Some(espn("soccer", "ger.1", true)),
        hub: HubScope::Disabled,
        typical_minutes: 120,
        shape: EventShape::TeamMatch,
        matchup: MatchupProfile {
            names: NameDecorations::SOCCER,
            ..MatchupProfile::compatibility(&["german bundesliga", "bundesliga"])
        },
    },
    League {
        key: "serie-a",
        name: key("Serie A"),
        team_aliases: None,
        espn: Some(espn("soccer", "ita.1", true)),
        hub: HubScope::Disabled,
        typical_minutes: 120,
        shape: EventShape::TeamMatch,
        matchup: MatchupProfile {
            names: NameDecorations::SOCCER,
            ..MatchupProfile::compatibility(&["italian serie a", "serie a"])
        },
    },
    League {
        key: "soccer",
        name: key("Soccer"),
        team_aliases: None,
        espn: None,
        hub: HubScope::Disabled,
        typical_minutes: 120,
        shape: EventShape::TeamMatch,
        matchup: MatchupProfile::compatibility(&["soccer", "association football"]),
    },
    League {
        key: "pga",
        name: key("PGA Tour"),
        team_aliases: None,
        espn: Some(espn("golf", "pga", false)),
        hub: HubScope::Disabled,
        typical_minutes: 240,
        shape: EventShape::Tournament,
        matchup: MatchupProfile::compatibility(&["pga tour", "pga golf", "pga"]),
    },
    League {
        key: "f1",
        name: key("Formula 1"),
        team_aliases: None,
        espn: Some(espn("racing", "f1", false)),
        hub: HubScope::Disabled,
        typical_minutes: 120,
        shape: EventShape::Race,
        matchup: MatchupProfile::compatibility(&["formula 1", "formula one", "f1"]),
    },
    League {
        key: "atp",
        name: key("ATP Tour"),
        team_aliases: None,
        espn: Some(espn("tennis", "atp", false)),
        hub: HubScope::Disabled,
        typical_minutes: 120,
        shape: EventShape::Draw,
        matchup: MatchupProfile::compatibility(&["atp tour", "atp tennis", "atp"]),
    },
    League {
        key: "wta",
        name: key("WTA Tour"),
        team_aliases: None,
        espn: Some(espn("tennis", "wta", false)),
        hub: HubScope::Disabled,
        typical_minutes: 120,
        shape: EventShape::Draw,
        matchup: MatchupProfile::compatibility(&["wta tour", "wta tennis", "wta"]),
    },
    League {
        key: "olympics",
        name: key("Olympics"),
        team_aliases: None,
        espn: None,
        hub: HubScope::Disabled,
        typical_minutes: 120,
        shape: EventShape::Tournament,
        matchup: MatchupProfile::compatibility(&["olympic games", "olympics"]),
    },
];

/// Finds metadata by its stable Patina league key.
pub fn league(key: &str) -> Option<&'static League> {
    LEAGUES.iter().find(|league| league.key == key)
}

/// Matchup policy, including the compatibility policy for unregistered leagues.
pub fn matchup_for(key: &str) -> &'static MatchupProfile {
    const FALLBACK: MatchupProfile = MatchupProfile::compatibility(&[]);
    league(key).map_or(&FALLBACK, |league| &league.matchup)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn league_keys_are_unique_and_lookup_is_exact() {
        for (index, entry) in LEAGUES.iter().enumerate() {
            assert_eq!(league(entry.key), Some(entry), "{} resolves", entry.key);
            assert!(
                LEAGUES[index + 1..]
                    .iter()
                    .all(|later| later.key != entry.key),
                "{} is listed once",
                entry.key
            );
            assert!(!entry.matchup.prefixes.is_empty() && entry.typical_minutes > 0);
        }
        assert_eq!(league("NBA"), None, "keys are case sensitive");
        assert_eq!(league("generated-league"), None);
        assert_eq!(league(""), None);
    }

    #[test]
    fn hub_rollout_and_espn_endpoint_budgets_are_independent() {
        use HubScope::{DefaultOverview, Disabled, OnDemand};

        let expected = [
            ("nba", DefaultOverview, "basketball", "nba", true, None),
            ("nfl", DefaultOverview, "football", "nfl", true, None),
            ("mlb", Disabled, "baseball", "mlb", true, None),
            (
                "ncaaf",
                OnDemand,
                "football",
                "college-football",
                true,
                Some(80),
            ),
            ("nhl", Disabled, "hockey", "nhl", true, None),
            ("premier-league", OnDemand, "soccer", "eng.1", true, None),
            (
                "champions-league",
                Disabled,
                "soccer",
                "uefa.champions",
                true,
                None,
            ),
            (WORLD_CUP, Disabled, "soccer", "fifa.world", false, None),
            (
                "ncaab",
                Disabled,
                "basketball",
                "mens-college-basketball",
                true,
                Some(50),
            ),
            (
                "ncaawb",
                Disabled,
                "basketball",
                "womens-college-basketball",
                true,
                Some(50),
            ),
            (
                "europa-league",
                Disabled,
                "soccer",
                "uefa.europa",
                true,
                None,
            ),
            (
                "conference-league",
                Disabled,
                "soccer",
                "uefa.europa.conf",
                true,
                None,
            ),
            (
                "ncaah",
                Disabled,
                "hockey",
                "mens-college-hockey",
                true,
                None,
            ),
            ("championship", Disabled, "soccer", "eng.2", true, None),
            ("la-liga", Disabled, "soccer", "esp.1", true, None),
            ("ligue-1", Disabled, "soccer", "fra.1", true, None),
            ("bundesliga", Disabled, "soccer", "ger.1", true, None),
            ("serie-a", Disabled, "soccer", "ita.1", true, None),
            ("pga", Disabled, "golf", "pga", false, None),
            ("f1", Disabled, "racing", "f1", false, None),
            ("atp", Disabled, "tennis", "atp", false, None),
            ("wta", Disabled, "tennis", "wta", false, None),
        ];
        for (key, hub, sport, slug, discovery_enabled, scoreboard_group) in expected {
            let entry = league(key).unwrap();
            let (scoreboard_limit, scoreboard_body_bytes) = match key {
                "ncaab" | "ncaawb" => (128, 3 << 20),
                _ => (64, 1 << 20),
            };
            assert_eq!(entry.hub, hub, "{key}");
            assert_eq!(
                entry.espn,
                Some(EspnLeague {
                    sport,
                    league: slug,
                    discovery_enabled,
                    scoreboard_group,
                    scoreboard_limit,
                    scoreboard_body_bytes,
                    teams_limit: 40,
                    cached_scoreboard_days: if matches!(key, "nba" | "nfl") { 20 } else { 12 },
                }),
                "{key}"
            );
        }
        for key in ["soccer", "olympics"] {
            let entry = league(key).unwrap();
            assert_eq!(entry.hub, Disabled, "{key}");
            assert_eq!(entry.espn, None, "{key}");
        }
    }

    #[test]
    fn matchup_defaults_keep_the_shipped_grammar_and_timing() {
        use crate::sports::profile::{COMPATIBILITY_GRAMMAR, COMPATIBILITY_TIMING};

        for entry in LEAGUES {
            assert_eq!(
                *entry.matchup.grammar, COMPATIBILITY_GRAMMAR,
                "{}",
                entry.key
            );
            assert_eq!(entry.matchup.timing, COMPATIBILITY_TIMING, "{}", entry.key);
            let display = if entry.key == "premier-league" {
                MatchupOrder::HomeFirst
            } else {
                MatchupOrder::AwayFirst
            };
            assert_eq!(entry.matchup.display_order, display, "{}", entry.key);
        }
    }

    #[test]
    fn only_leagues_with_team_directories_support_exact_team_identity() {
        let exact: Vec<_> = LEAGUES
            .iter()
            .filter(|entry| entry.supports_exact_team_identity())
            .map(|entry| entry.key)
            .collect();
        assert_eq!(exact, ["nba", "nfl", "mlb", "nhl"]);
        for key in exact {
            let directory = league(key).and_then(|entry| entry.team_aliases);
            let teams = directory
                .expect("team directory")
                .lines()
                .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
                .count();
            assert!(teams >= 30, "{key} lists every team, got {teams}");
        }
        let premier = league("premier-league").expect("premier league");
        assert!(!premier.supports_exact_team_identity());
        assert_eq!(premier.shape, EventShape::TeamMatch);
    }

    #[test]
    fn espn_endpoints_carry_a_scoreboard_group_only_when_declared() {
        assert_eq!(
            Some(espn("hockey", "nhl", false)),
            Some(EspnLeague {
                sport: "hockey",
                league: "nhl",
                discovery_enabled: false,
                scoreboard_group: None,
                scoreboard_limit: 64,
                scoreboard_body_bytes: 1024 * 1024,
                teams_limit: 40,
                cached_scoreboard_days: 12,
            })
        );
        let nfl = league("nfl").and_then(|entry| entry.espn).expect("nfl");
        assert_eq!((nfl.sport, nfl.league), ("football", "nfl"));
        assert!(nfl.discovery_enabled && nfl.scoreboard_group.is_none());
        let college = league("ncaaf").and_then(|entry| entry.espn).expect("ncaaf");
        assert_eq!(college.scoreboard_group, Some(80));
        assert_eq!(league("soccer").and_then(|entry| entry.espn), None);
        for key in ["pga", "f1", "atp", "wta"] {
            let entry = league(key).expect(key);
            assert!(
                !entry.espn.expect(key).discovery_enabled,
                "{key} waits for rollout"
            );
            assert_ne!(entry.shape, EventShape::TeamMatch);
        }
    }
}
