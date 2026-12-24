//! A profile's reviewed, declarative channel resolver. No I/O, stream identifiers,
//! playback rights or learning from the resolver's own suggestions.
use crate::sports::{TeamKey, leagues};
use serde::Deserialize;
use std::collections::BTreeMap;

/// Maximum installed document size. Bound reads before calling `parse`.
pub const MAX_BYTES: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Sport,
    News,
    Movie,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    version: u8,
    rules: Vec<Rule>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rule {
    kind: Kind,
    scope: String,
    group: String,
    channel: String,
    target: String,
    // Omission means no expiry. Reject explicit null.
    #[serde(default, deserialize_with = "deadline")]
    expires: Option<i64>,
}

fn deadline<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<i64>, D::Error> {
    i64::deserialize(d).map(Some)
}

/// Exact intent. News uses a region, films use a language, sports use a league.
#[derive(Clone, Copy)]
pub enum Intent<'a> {
    /// A scheduled game with known participants.
    Game {
        league: &'a str,
        teams: &'a [TeamKey],
    },
    /// A particular news network.
    News { region: &'a str, network: &'a str },
    /// A movie by title.
    Movie { language: &'a str, title: &'a str },
}

impl Rule {
    fn valid(&self) -> bool {
        let safe = |s: &str| {
            !s.is_empty()
                && s.trim() == s
                && s.len() <= 128
                && !s.chars().any(char::is_control)
                && !s.contains("://")
                && !s.split_whitespace().any(|word| {
                    let word = word.to_ascii_lowercase();
                    [
                        "//",
                        "www.",
                        "http:",
                        "https:",
                        "file:",
                        "data:",
                        "javascript:",
                        "mailto:",
                        "rtsp:",
                    ]
                    .iter()
                    .any(|prefix| word.starts_with(prefix))
                })
        };
        if !safe(&self.scope)
            || !safe(&self.channel)
            || !safe(&self.group)
            || !safe(&self.target)
            || self.expires.is_some_and(|t| t <= 0)
        {
            return false;
        }
        if self.kind != Kind::Sport {
            return true;
        }
        let Some(roster) = leagues::league(&self.scope).and_then(|league| league.roster) else {
            return false;
        };
        let team = TeamKey(self.target.clone());
        roster
            .entry_for_key(&self.scope, &team)
            .is_some_and(|entry| roster.namespace.key(&self.scope, entry.key) == team)
    }

    fn matches(&self, intent: Intent<'_>) -> bool {
        match intent {
            Intent::Game { league, teams } => {
                self.kind == Kind::Sport
                    && self.scope == league
                    && teams.iter().any(|key| key.0 == self.target)
            }
            Intent::News { region, network } => {
                self.kind == Kind::News && self.scope == region && self.target == network
            }
            Intent::Movie { language, title } => {
                self.kind == Kind::Movie && self.scope == language && self.target == title
            }
        }
    }
}

/// Indexed once per profile load. Unknown fields or ambiguous rules reject the whole package.
#[derive(Default)]
pub struct Resolver {
    groups: BTreeMap<String, BTreeMap<String, Vec<Rule>>>,
}

impl Resolver {
    /// Decode the public v1 format, including canonical directory membership.
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        if bytes.len() > MAX_BYTES {
            return None;
        }
        let doc: Document = serde_json::from_slice(bytes).ok()?;
        if doc.version != 1 || !(1..=128).contains(&doc.rules.len()) {
            return None;
        }
        // Serde also decodes structs from positional arrays. Require the same
        // object shape as the SDK, retaining duplicate-key checks above.
        let shape: serde_json::Value = serde_json::from_slice(bytes).ok()?;
        if !shape
            .get("rules")?
            .as_array()?
            .iter()
            .all(serde_json::Value::is_object)
        {
            return None;
        }
        let mut result = Self::default();
        for rule in doc.rules {
            if !rule.valid() {
                return None;
            }
            let bucket = result
                .groups
                .entry(rule.group.clone())
                .or_default()
                .entry(rule.channel.clone())
                .or_default();
            if bucket
                .iter()
                .any(|old| old.kind == rule.kind && old.scope == rule.scope)
            {
                return None;
            }
            bucket.push(rule);
        }
        Some(result)
    }

    fn rules(&self, group: Option<&str>, channel: Option<&str>) -> Option<&[Rule]> {
        Some(self.groups.get(group?)?.get(channel?)?)
    }

    /// Check one already eligible, original provider row. Valid through the
    /// last second of use, including any period of cached display.
    pub fn suggests(&self, intent: Intent<'_>, group: &str, channel: &str, through: i64) -> bool {
        self.rules(Some(group), Some(channel)).is_some_and(|rules| {
            rules
                .iter()
                .any(|rule| rule.expires.is_none_or(|end| through < end) && rule.matches(intent))
        })
    }

    /// Pre-index potential team matches without walking the lineup per event.
    /// The consumer must still validate expiry against the whole event interval.
    pub fn teams<'a>(
        &'a self,
        group: Option<&str>,
        channel: Option<&str>,
    ) -> impl Iterator<Item = (&'a str, Option<i64>)> {
        self.rules(group, channel)
            .into_iter()
            .flatten()
            .filter(|rule| rule.kind == Kind::Sport)
            .map(|rule| (rule.target.as_str(), rule.expires))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const SPORT: &str = r#"{"version":1,"rules":[{"kind":"sport","scope":"nba","group":"Team feeds","channel":"Local A","target":"nba:atl","expires":200}]}"#;
    #[test]
    fn hints_are_scoped_and_expire_exclusively() {
        let resolver = Resolver::parse(SPORT.as_bytes()).unwrap();
        let teams = [TeamKey("nba:atl".into())];
        let game = Intent::Game {
            league: "nba",
            teams: &teams,
        };
        assert!(resolver.suggests(game, "Team feeds", "Local A", 199));
        assert!(!resolver.suggests(game, "Team feeds", "Local A", 200));
        assert!(!resolver.suggests(game, "Other", "Local A", 199));
        assert!(!resolver.suggests(
            Intent::Game {
                league: "nba",
                teams: &[]
            },
            "Team feeds",
            "Local A",
            199
        ));
    }

    #[test]
    fn reject_bad_packages_in_full() {
        let row = SPORT.split_once('[').unwrap().1.trim_end_matches("]}");
        for invalid in [
            format!("[1,[{row}]]"),
            SPORT.replace(
                row,
                r#"["sport","nba","Team feeds","Local A","nba:atl",200]"#,
            ),
            SPORT.replace("nba:atl", "nba:unknown"),
            SPORT.replace("nba:atl", "nfl:atl"),
            SPORT.replace("200", "null"),
            SPORT.replace("200", "0"),
            SPORT.replace("200", "200,\"tune\":true"),
            SPORT.replace("200", "200,\"expires\":300"),
            SPORT.replace("Local A", "http://invalid"),
            SPORT.replace(row, &format!("{row},{row}")),
            SPORT.replace("1,", "2,"),
        ] {
            assert!(Resolver::parse(invalid.as_bytes()).is_none());
        }
        assert!(Resolver::parse(&vec![b' '; MAX_BYTES + 1]).is_none());
    }

    #[test]
    fn network_and_title_are_distinct_intents() {
        for (kind, intent, other) in [
            (
                "news",
                Intent::News {
                    region: "north",
                    network: "Feature",
                },
                Intent::Movie {
                    language: "north",
                    title: "Feature",
                },
            ),
            (
                "movie",
                Intent::Movie {
                    language: "north",
                    title: "Feature",
                },
                Intent::News {
                    region: "north",
                    network: "Feature",
                },
            ),
        ] {
            let bytes = SPORT
                .replace("sport", kind)
                .replace("nba:atl", "Feature")
                .replace("nba", "north");
            let resolver = Resolver::parse(bytes.as_bytes()).unwrap();
            assert!(resolver.suggests(intent, "Team feeds", "Local A", 100));
            assert!(!resolver.suggests(other, "Team feeds", "Local A", 100));
            assert_eq!(
                resolver.teams(Some("Team feeds"), Some("Local A")).count(),
                0
            );
        }
    }
}
