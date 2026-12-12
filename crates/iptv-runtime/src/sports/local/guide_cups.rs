//! Finds first-run cup programmes for followed clubs in the accepted guide.

use super::{SportsAiring, directory, is_placeholder, shifted_edition};
use crate::sports::SportsFollows;
use iptv_core::live::Identity;
use iptv_core::sports::{
    AiringKind, Interval, TeamKey,
    leagues::{LEAGUES, League},
    looks_scored,
    profile::COMPATIBILITY_GRAMMAR,
};
use iptv_epg::Broadcast;
use std::collections::{BTreeMap, BTreeSet};

/// An unverified local guide listing outside the club's league schedule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuideCupAiring {
    /// The cup competition named by the guide.
    pub competition: &'static str,
    /// The guide's own title.
    pub title: String,
    /// The source-scoped channel, including its current lineup incarnation.
    pub channel: Identity,
    /// The channel's display name.
    pub channel_name: String,
    /// The guide programme's interval.
    pub airing: Interval,
}

pub(in crate::sports) struct Competition {
    pub(super) league: &'static League,
    name: &'static str,
}

impl Competition {
    pub(in crate::sports) fn find(title: &str, category: &str) -> Option<Self> {
        let grammar = &COMPATIBILITY_GRAMMAR;
        let title = directory::fold_matchup(title, grammar);
        let category = iptv_search::fold(category);
        let unmarked = directory::strip_title_markers(&title, grammar);
        let unmarked = directory::strip_leading_word(unmarked, grammar.new).unwrap_or(unmarked);
        #[cfg(feature = "test-support")]
        if directory::has_phrase(&title, "county shield") && category == "county shield" {
            let league = LEAGUES
                .iter()
                .find(|league| !league.matchup.guide_cup_competitions.is_empty())?;
            return Some(Self {
                league,
                name: "County Shield",
            });
        }
        LEAGUES
            .iter()
            .filter(|league| !league.matchup.guide_cup_competitions.is_empty())
            .filter(|league| {
                directory::excludes_competition(league.key, &title, &category, grammar)
            })
            .find_map(|league| {
                let name = league
                    .matchup
                    .guide_cup_competitions
                    .iter()
                    .copied()
                    .find(|name| {
                        let label = iptv_search::fold(name);
                        let prefix = |text: &str| {
                            text.strip_prefix(&label)
                                .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
                        };
                        prefix(unmarked)
                            || unmarked.split_once(' ').is_some_and(|(head, body)| {
                                grammar.football_sports.contains(&head) && prefix(body)
                            })
                            || (directory::title_league(unmarked).is_none()
                                && directory::has_phrase(&category, &label))
                    })?;
                Some(Self { league, name })
            })
    }

    pub(in crate::sports) fn first_run(
        &self,
        title: &str,
        category: &str,
        broadcast: Broadcast,
    ) -> bool {
        let grammar = self.league.matchup.grammar;
        let title = directory::fold_matchup(title, grammar);
        let category = iptv_search::fold(category);
        match directory::listing_kind(&title, &category, broadcast, grammar) {
            AiringKind::FirstRun => true,
            AiringKind::Unknown => broadcast == Broadcast::New,
            _ => false,
        }
    }

    pub(super) fn collect(
        &self,
        listing: &SportsAiring,
        airing: Interval,
        follows: &SportsFollows,
        output: &mut BTreeMap<TeamKey, Vec<GuideCupAiring>>,
    ) {
        let grammar = self.league.matchup.grammar;
        let subtitle = listing.sub_title.as_deref();
        if !follows
            .teams
            .iter()
            .any(|team| team.league() == Some(self.league.key))
            || !self.first_run(&listing.title, &listing.category, listing.broadcast)
            || is_placeholder(listing)
            || subtitle.is_some_and(|text| directory::subtitle_exclusion(text, grammar).is_some())
            || shifted_edition(&listing.channel_name, grammar)
            || listing
                .station_name
                .as_deref()
                .is_some_and(|text| shifted_edition(text, grammar))
            || directory::lists_multiple_games(&listing.title, subtitle)
            || std::iter::once(listing.title.as_str())
                .chain(subtitle)
                .chain(listing.description.as_deref())
                .any(has_result_words)
        {
            return;
        }

        let title = iptv_search::fold(&listing.title);
        let subtitle = subtitle.map(iptv_search::fold);
        let followed: BTreeSet<_> = directory::teams(self.league)
            .flat_map(directory::exact_names)
            .filter(|name| {
                let name = iptv_search::fold(name);
                directory::has_phrase(&title, &name)
                    || subtitle
                        .as_ref()
                        .is_some_and(|text| directory::has_phrase(text, &name))
            })
            .filter_map(|name| directory::team_from_name(self.league.key, name))
            .map(|team| team.key)
            .filter(|key| follows.teams.contains(key))
            .collect();
        for team in followed {
            output.entry(team).or_default().push(GuideCupAiring {
                competition: self.name,
                title: listing.title.clone(),
                channel: Identity {
                    source: listing.channel.source.0,
                    incarnation: listing.source_incarnation.clone(),
                    channel: listing.channel.content.to_string(),
                },
                channel_name: listing.channel_name.clone(),
                airing,
            });
        }
    }
}

// The club row can name a first-run cup and its channel before PIN admission.
// Keep this exception out of the normal guide, Search and match evidence.
pub(in crate::sports) fn include_locked(
    store: &iptv_store_sqlite::Store,
    window: Interval,
    now: i64,
    snapshot: &mut crate::sports::SportsSnapshot,
) -> iptv_store_sqlite::Result<()> {
    if !snapshot.follows.teams.iter().any(|team| {
        team.league()
            .and_then(iptv_core::sports::leagues::league)
            .is_some_and(|league| !league.matchup.guide_cup_competitions.is_empty())
    }) {
        return Ok(());
    }

    store.inspection_with_access(
        iptv_store_sqlite::InspectionAccess {
            unrestricted: true,
            grants: Vec::new(),
        },
        |store| {
            let Ok(evidence) = store.sports_evidence_with_descriptions(
                &crate::sports::source_query(),
                iptv_library::inspection::TimeWindow {
                    from: window.start(),
                    to: window.end(),
                },
                now,
                None,
                |listing| {
                    Competition::find(listing.title, listing.category).is_some_and(|cup| {
                        cup.first_run(listing.title, listing.category, listing.broadcast)
                    })
                },
                |title, _, category, _, _| Competition::find(title, category).is_some(),
            )?
            else {
                return Ok(());
            };
            for airing in evidence.airings {
                if let Some(cup) = Competition::find(&airing.title, &airing.category)
                    && crate::sports::league_enabled(cup.league.key)
                    && let Some(interval) = Interval::new(airing.from, airing.to)
                {
                    cup.collect(
                        &airing,
                        interval,
                        &snapshot.follows,
                        &mut snapshot.guide_cups,
                    );
                }
            }
            for cups in snapshot.guide_cups.values_mut() {
                cups.sort_by(|a, b| {
                    (a.airing, a.channel.source, &a.channel.channel, &a.title).cmp(&(
                        b.airing,
                        b.channel.source,
                        &b.channel.channel,
                        &b.title,
                    ))
                });
                cups.dedup();
            }
            Ok(())
        },
    )
}

fn has_result_words(text: &str) -> bool {
    if looks_scored(text) {
        return true;
    }
    let text = iptv_search::fold(text);
    ["ft", "full time", "result", "results", "final score"]
        .iter()
        .any(|word| directory::has_phrase(&text, word))
}
