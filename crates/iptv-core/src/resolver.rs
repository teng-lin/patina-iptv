//! A profile's reviewed, declarative channel resolver. No I/O, stream identifiers,
//! playback rights or learning from the resolver's own suggestions.
use crate::sports::{
    TeamKey, leagues,
    mappings::{Item, Subject},
};
use serde::Deserialize;
use std::collections::BTreeMap;

/// Maximum installed document size. Bound reads before calling `parse`.
pub const MAX_BYTES: usize = 64 * 1024;
/// Most rows one search returns.
pub const MAX_CANDIDATES: usize = 8;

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

/// An exact search. News uses a region and films use a language. Games have no
/// intent: they need fixture, guide and event-slot checks, so Sports reads
/// [`Resolver::teams`] and applies those itself.
#[derive(Clone, Copy)]
pub enum Intent<'a> {
    /// A particular news network.
    News { region: &'a str, network: &'a str },
    /// A movie by title.
    Movie { language: &'a str, title: &'a str },
}

/// One original provider row from the eligible lineup. The host removes hidden
/// and parentally blocked rows first. It carries no stream address.
#[derive(Clone, Copy)]
pub struct Candidate<'a> {
    pub source: i64,
    pub incarnation: &'a str,
    pub channel: &'a str,
    /// Every group the channel belongs to, by the id a viewer exclusion names.
    /// Leave it empty only when the groups are unknown. Any group exclusion in
    /// the same playlist then applies to the row.
    pub groups: &'a [&'a str],
    /// Original provider labels, which rules match exactly.
    pub group_name: Option<&'a str>,
    pub station_name: Option<&'a str>,
}

impl Candidate<'_> {
    fn excluded_by(&self, subject: &Subject) -> bool {
        #[cfg(test)]
        corpus_tests::EXCLUSION_CHECKS.set(corpus_tests::EXCLUSION_CHECKS.get() + 1);
        subject.source == self.source
            && subject.incarnation == self.incarnation
            && match &subject.item {
                Item::Channel(id) => id == self.channel,
                Item::Group(id) => self.groups.is_empty() || self.groups.contains(&id.as_str()),
            }
    }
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

    /// Positions in `rows` that reviewed rules suggest for `intent`, in the
    /// caller's order and at most [`MAX_CANDIDATES`]. A position is a hint:
    /// it proves nothing about what is on air and grants no playback.
    ///
    /// Pass the whole eligible lineup, or duplicate labels can go unnoticed.
    /// Rows the viewer excluded are never returned. A channel choice that
    /// overrides its group is the caller's to resolve before it fills
    /// `excluded`. Two remaining rows with the same provider labels are
    /// ambiguous, so neither is returned. A rule must last through `through`,
    /// the last second of use, including any period of cached display. An
    /// empty result is an abstention.
    pub fn candidates(
        &self,
        intent: Intent<'_>,
        rows: &[Candidate<'_>],
        excluded: &[Subject],
        through: i64,
    ) -> Vec<usize> {
        let mut labels = BTreeMap::<(&str, &str), Option<usize>>::new();
        for (index, row) in rows.iter().enumerate() {
            let (Some(group), Some(station)) = (row.group_name, row.station_name) else {
                continue;
            };
            // Few rows have a rule. Look it up before the work that grows with
            // the lineup. Rows that share labels share the answer.
            let live = self.rules(Some(group), Some(station)).is_some_and(|rules| {
                rules.iter().any(|rule| {
                    rule.expires.is_none_or(|end| through < end) && rule.matches(intent)
                })
            });
            if !live || excluded.iter().any(|subject| row.excluded_by(subject)) {
                continue;
            }
            labels
                .entry((group, station))
                .and_modify(|only| *only = None)
                .or_insert(Some(index));
        }
        let mut found: Vec<_> = labels.into_values().flatten().collect();
        found.sort_unstable();
        found.truncate(MAX_CANDIDATES);
        found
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
mod corpus_tests;

#[cfg(test)]
mod tests {
    use super::*;

    /// A search over a lineup of one row.
    fn suggests(resolver: &Resolver, intent: Intent<'_>, group: &str, channel: &str) -> bool {
        let row = Candidate {
            source: 1,
            incarnation: "first",
            channel: "row",
            groups: &["g1"],
            group_name: Some(group),
            station_name: Some(channel),
        };
        resolver.candidates(intent, &[row], &[], 100) == [0]
    }
    const SPORT: &str = r#"{"version":1,"rules":[{"kind":"sport","scope":"nba","group":"Team feeds","channel":"Local A","target":"nba:atl","expires":200}]}"#;
    #[test]
    fn sport_rules_reach_only_the_team_index() {
        let resolver = Resolver::parse(SPORT.as_bytes()).unwrap();
        let teams = |group| {
            resolver
                .teams(Some(group), Some("Local A"))
                .collect::<Vec<_>>()
        };
        assert_eq!(teams("Team feeds"), [("nba:atl", Some(200))]);
        assert_eq!(teams("Other"), []);
        for intent in [
            Intent::News {
                region: "nba",
                network: "nba:atl",
            },
            Intent::Movie {
                language: "nba",
                title: "nba:atl",
            },
        ] {
            assert!(!suggests(&resolver, intent, "Team feeds", "Local A"));
        }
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
            assert!(suggests(&resolver, intent, "Team feeds", "Local A"));
            assert!(!suggests(&resolver, other, "Team feeds", "Local A"));
            assert_eq!(
                resolver.teams(Some("Team feeds"), Some("Local A")).count(),
                0
            );
        }
    }
}
