//! Portable contracts for interpreting airings and evaluating source-scoped profile rules.

use serde::{Deserialize, Serialize};

use super::{Access, EventKey, TeamKey};
use crate::live::Identity;

mod grammar;
mod interpret;
mod time;
mod timing;
mod validate;

pub use grammar::{
    COMPATIBILITY_GRAMMAR, GuideGrammar, GuideLeagueScope, MatchSeparator, MatchupOrder,
    MatchupProfile, NameDecorations,
};
pub use interpret::{AiringInput, AliasMatch, BoundProfile, ChannelInput, ChannelProfile};
pub use timing::{COMPATIBILITY_TIMING, KickoffTiming};
pub use validate::{ProfileError, ValidatedProfile};

#[cfg(test)]
mod engine_tests;

/// Profile format accepted by this version of Patina.
pub const PROFILE_SCHEMA_V0: u32 = 0;
/// Maximum encoded profile size in bytes.
pub const MAX_PROFILE_BYTES: usize = 64 * 1024;
/// Maximum rules per profile, including aliases.
pub const MAX_PROFILE_RULES: usize = 128;
/// Maximum bytes in a regular expression.
pub const MAX_PATTERN_BYTES: usize = 512;
/// Maximum bytes in a rule ID, literal, selector, identity or emitted capture.
pub const MAX_FIELD_BYTES: usize = 256;
/// Maximum bytes in a single guide or channel field passed to a regex.
pub const MAX_REGEX_INPUT_BYTES: usize = 4 * 1024;
/// Maximum compiled size and regex cache size in bytes per pattern.
pub const MAX_REGEX_BYTES: usize = 128 * 1024;
/// Maximum absolute correction to an explicitly timed listing, in minutes.
pub const MAX_OFFSET_MINUTES: i16 = 14 * 60;

/// Broad channel role inferred during guide interpretation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChannelClass {
    /// No recognized channel layout.
    #[default]
    Unknown,
    /// Ordinary network or station.
    Network,
    /// Channel dedicated to a single team.
    Team,
    /// Numbered or rotating event feed.
    EventSlot,
    /// Feed assigned to a competition.
    CompetitionSlot,
}

/// Marks observed on an airing. A replay or filler mark blocks first-run authority.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AiringFlags {
    /// The guide or a title marker says the airing is live.
    pub live: bool,
    /// The guide or a title marker says the airing is new.
    pub new: bool,
    /// The guide or a profile indicates a repeat showing.
    pub replay: bool,
    /// The airing is a placeholder or future-event announcement.
    pub filler: bool,
}

/// Interpretation of one listing before fixture resolution and watch classification.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AiringClaim {
    /// Inferred channel role.
    pub channel_class: ChannelClass,
    /// Guide and interpreted airing marks.
    pub flags: AiringFlags,
    /// Raw away and home names in that order, when both were identified.
    pub participants: Option<[String; 2]>,
    /// Claimed kickoff in Unix seconds, when available.
    pub kickoff: Option<i64>,
    /// Raw league text from the listing or channel, when available.
    pub league_hint: Option<String>,
    /// Raw team name associated with a team channel, when available.
    pub channel_team_hint: Option<String>,
    /// Rule IDs that contributed to the interpretation, in profile order without repeats.
    pub rule_ids: Vec<String>,
}

/// Unvalidated JSON document for the local source's adaptation rules.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceProfile {
    /// Profile format version.
    pub schema: u32,
    /// Rules in evaluation order.
    pub rules: Vec<ProfileRule>,
}

/// Declared origin of a proposed rule. The label confers no authority.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleOrigin {
    /// Shipped with Patina.
    Builtin,
    /// Proposed by local induction.
    Induced,
    /// Proposed by the opt-in model assistant.
    Assistant,
    /// Authored by an external coding agent.
    Agent,
    /// Imported by the user.
    Import,
    /// Authored or corrected by the user.
    User,
}

/// Optional exact selectors within a source. All supplied selectors must match.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuleScope {
    /// Match listings belonging to this channel group.
    pub channel_group: Option<String>,
    /// Match listings from this upstream guide identity.
    pub guide_id: Option<String>,
    /// Match listings with this interpreted channel role.
    pub channel_class: Option<ChannelClass>,
}

/// Rule metadata and its declarative operation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileRule {
    /// Unique, stable ID within the source profile.
    pub id: String,
    /// Provenance for review and diagnostics.
    pub origin: RuleOrigin,
    /// Additional restrictions within the profile's source.
    #[serde(default)]
    pub scope: RuleScope,
    /// Operation and its operands.
    pub action: RuleAction,
}

/// One guide marker set by a literal title token.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MarkerFlag {
    /// Live airing.
    Live,
    /// New airing.
    New,
    /// Repeat showing.
    Replay,
}

/// Supported operations for the v0 profile interpreter.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum RuleAction {
    /// Recognize and remove a literal title marker.
    Marker {
        /// Standalone token at the beginning or end of a title.
        token: String,
        /// Mark set when the token is present.
        flag: MarkerFlag,
    },
    /// Mark an airing as a replay when neither live nor new is present.
    UnmarkedReplay {},
    /// Mark a title as filler when it matches a Rust regular expression.
    Filler {
        /// Pattern applied to the marker-stripped title.
        pattern: String,
    },
    /// Classify a channel by its display name.
    ChannelClass {
        /// Pattern applied to the channel name. May capture `league` and `team`.
        pattern: String,
        /// Class assigned to the channel on match.
        class: ChannelClass,
    },
    /// Extract a matchup from the marker-stripped title.
    Title {
        /// Pattern with `away`, `home` and optional `league` captures.
        pattern: String,
    },
    /// Recognize a future-game announcement in the description. Its date has
    /// year, month and day, and its time must include an explicit UTC offset,
    /// UTC/GMT/Z, EST or EDT in the zone capture to produce a kickoff.
    NextGame {
        /// Pattern with `away`, `home`, `date`, `time` and `tz` captures.
        pattern: String,
    },
    /// Correct time evidence by a bounded offset.
    TimeOffset {
        /// Signed minutes added to the interpretation's kickoff.
        minutes: i16,
    },
    /// Associate an exact provider spelling with a canonical team.
    Alias {
        /// Provider spelling for participant resolution.
        spelling: String,
        /// Canonical team identity.
        team: TeamKey,
    },
}

/// An explicit fixture correction kept in device-local storage.
#[derive(Clone, PartialEq, Eq)]
pub struct LocalPin {
    event: EventKey,
    channel: Identity,
}

impl LocalPin {
    /// Record the exact fixture and channel selected by the local user.
    pub fn from_user_correction(event: EventKey, channel: Identity) -> Option<Self> {
        (valid_field(&event.0)
            && valid_field(&channel.channel)
            && valid_field(&channel.incarnation))
        .then_some(Self { event, channel })
    }

    /// Check the local identity, access and freshness before using the correction.
    /// The ordinary Watch evidence gates still apply.
    pub fn applies(
        &self,
        event: &EventKey,
        channel: &Identity,
        access: Access,
        fresh_until: Option<i64>,
        now: i64,
    ) -> bool {
        &self.event == event
            && &self.channel == channel
            && access == Access::Eligible
            && fresh_until.is_some_and(|until| now < until)
    }
}

fn valid_field(value: &str) -> bool {
    value.len() <= MAX_FIELD_BYTES && !value.trim().is_empty()
}

/// Locally measured results for one evaluation of a single source profile.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BacktestReport {
    /// Counts by stable rule ID. Reports never grant watch authority on their own.
    pub rules: Vec<RuleBacktest>,
}

/// Outcome counts for the claims attributed to one source profile rule.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleBacktest {
    /// Profile-local ID of the rule under evaluation.
    pub rule_id: String,
    /// Comparable claims supported by one aligned fixture.
    pub explained: u32,
    /// Comparable claims contradicted by complete fixture or station evidence.
    pub contradicted: u32,
    /// Claims that fit multiple fixtures and require abstention.
    pub ambiguous: u32,
    /// Distinct fixtures covered within the evaluable schedule window.
    pub coverage: FixtureCoverage,
}

/// Coverage numerator and denominator for distinct fixtures.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FixtureCoverage {
    /// Fixtures in the evaluable population that an explained claim covers.
    pub explained: u32,
    /// Fresh fixtures in covered leagues within the evaluation window.
    pub eligible: u32,
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod contract_tests {
    use super::RuleAction;
    use serde::{
        Deserialize,
        de::value::{Error, MapDeserializer},
    };

    #[test]
    fn correction_is_an_unknown_profile_operation() {
        let action = MapDeserializer::<_, Error>::new([("kind", "pin")].into_iter());
        let error = RuleAction::deserialize(action).unwrap_err();
        assert!(error.to_string().contains("unknown variant `pin`"));
    }
}
