//! Fail-closed decisions for a fixture's local broadcast evidence.

use super::{Event, EventKey, EventStatus, LeagueKey, TeamKey, WatchOption, WatchStatus};

#[cfg(test)]
mod authority_tests;

/// Current access to a candidate channel and airing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// Playlist and parental policies permit the channel.
    Eligible,
    /// Hidden, blocked, disabled or dismissed for this exact airing.
    Restricted,
}

/// Authority of the station/edition or explicitly scoped event slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StationTrust {
    /// A unique corroborated binding for the correct feed or slot.
    Verified,
    /// A plausible station without an independently verified binding.
    Uncertain,
    /// Evidence indicates a different station, affiliate or edition.
    Conflicting,
    /// The user explicitly disabled guide mapping.
    NoGuide,
}

/// Airing-to-fixture evidence after directory normalization.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AiringIdentity {
    /// Verified, scoped event identity.
    Explicit(EventKey),
    /// Unique participant and league candidate in the scoped schedule.
    Participants {
        /// League independently established for the airing.
        league: LeagueKey,
        /// Two canonical team keys, order-independent.
        teams: [TeamKey; 2],
    },
    /// A network hint, unclear title or incomplete participant evidence.
    Unknown,
    /// More than one possible fixture or contradictory evidence.
    Conflicting,
}

/// Whether the content is suitable to watch as the original fixture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AiringKind {
    /// A verified first-run listing.
    FirstRun,
    /// A later or timeshifted showing.
    Replay,
    /// Studio, pregame or postgame coverage.
    Studio,
    /// Blank, channel-name filler or another generic placeholder.
    Placeholder,
    /// No useful program-type evidence.
    Unknown,
}

/// How start, end and time zone were established.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimingTrust {
    /// Trustworthy published time interval in UTC.
    Verified,
    /// Guessed date/zone, default duration or other uncertain time.
    Inferred,
}

/// The independently established facts behind a local watch candidate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Evidence {
    /// Candidate identity and interval. Its status is computed by classify.
    pub option: WatchOption,
    /// Current station/edition authority.
    pub station: StationTrust,
    /// Current verified or possible identification of the fixture.
    pub identity: AiringIdentity,
    /// Whether a first-run game occupies the interval.
    pub kind: AiringKind,
    /// Time evidence for the specific viewing window.
    pub timing: TimingTrust,
    /// First Unix second at which this proof stops authorizing Watch.
    pub fresh_until: Option<i64>,
    /// Current local access decision.
    pub access: Access,
}

/// Classifies a candidate without treating broadcaster hints, opens or source names as proof.
///
/// The caller supplies station and timing authority from the same coherent publication and
/// marks participant evidence conflicting if several fixtures can occupy that interval.
pub fn classify(event: &Event, evidence: &Evidence, now: i64) -> WatchStatus {
    classify_aligned(event, evidence, now, 0)
}

/// Largest permitted difference between an exact guide start and fixture kickoff.
pub const FIXTURE_AIRING_TOLERANCE_SECONDS: u64 = 15 * 60;

const HALF_HOUR_SECONDS: i64 = 30 * 60;

/// Whether a guide listing starting at `listing_start` fits a fixture's
/// `kickoff`: within [`FIXTURE_AIRING_TOLERANCE_SECONDS`] either way, or a
/// listing on the half hour before a kickoff that falls inside that half
/// hour (a 1:25 kickoff listed at 1:00, a 4:05 kickoff at 4:00).
///
/// Guides round a broadcast's start down to the half hour; a later
/// listing, or one more than half an hour early, is another program.
pub fn kickoff_aligned(kickoff: i64, listing_start: i64) -> bool {
    let seconds = kickoff.abs_diff(listing_start);
    seconds <= FIXTURE_AIRING_TOLERANCE_SECONDS
        || (listing_start.rem_euclid(HALF_HOUR_SECONDS) == 0
            && listing_start <= kickoff
            && seconds < HALF_HOUR_SECONDS as u64)
}

/// Classifies schedule-backed evidence with a small guide-to-kickoff time allowance.
///
/// Supply a current fixture with independently established, unique participant identity.
/// The option retains the original guide interval for playback and archive checks.
pub fn classify_fixture_airing(event: &Event, evidence: &Evidence, now: i64) -> WatchStatus {
    classify_aligned(event, evidence, now, FIXTURE_AIRING_TOLERANCE_SECONDS)
}

fn classify_aligned(event: &Event, evidence: &Evidence, now: i64, tolerance: u64) -> WatchStatus {
    let option = &evidence.option;
    if evidence.access == Access::Restricted
        || matches!(
            evidence.station,
            StationTrust::Conflicting | StationTrust::NoGuide
        )
        || matches!(event.status, EventStatus::Canceled | EventStatus::Postponed)
        || event.key.0.is_empty()
        || event.league.0.is_empty()
        || option.event != event.key
    {
        return WatchStatus::Restricted;
    }

    let identity_matches = match &evidence.identity {
        AiringIdentity::Explicit(key) if key != &event.key => return WatchStatus::Restricted,
        AiringIdentity::Explicit(_) => true,
        AiringIdentity::Participants { league, teams } => match event.participants.as_slice() {
            [first, second] => {
                league == &event.league
                    && !first.key.0.is_empty()
                    && !second.key.0.is_empty()
                    && first.key != second.key
                    && ((first.key == teams[0] && second.key == teams[1])
                        || (first.key == teams[1] && second.key == teams[0]))
            }
            _ => false,
        },
        AiringIdentity::Unknown | AiringIdentity::Conflicting => false,
    };
    let aligned = event.interval.is_some_and(|scheduled| {
        let starts = if tolerance == 0 {
            scheduled.start() == option.airing.start()
        } else {
            kickoff_aligned(scheduled.start(), option.airing.start())
        };
        starts && scheduled.overlaps(option.airing)
    });
    if !identity_matches
        || !aligned
        || evidence.station != StationTrust::Verified
        || evidence.kind != AiringKind::FirstRun
        || evidence.timing != TimingTrust::Verified
        || option.channel.incarnation.is_empty()
        || option.channel.channel.is_empty()
        || option.revision.is_empty()
    {
        return WatchStatus::Possible;
    }

    match evidence.fresh_until {
        Some(until) if now < until => WatchStatus::Confirmed,
        Some(_) => WatchStatus::Stale,
        None => WatchStatus::Possible,
    }
}

#[cfg(test)]
mod tests;
