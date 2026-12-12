//! Timing policy shared by fixture verification and coverage.

use crate::sports::Interval;

/// Allowed offset between a fixture's kickoff and the advertised guide start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KickoffTiming {
    /// Allowed offset in either direction, in seconds.
    pub tolerance: u32,
    /// A listing on this boundary may start earlier, within the same block.
    pub earlier_rounding: Option<std::num::NonZeroU32>,
    /// Maximum lead, in seconds, when the published programme contains kickoff.
    pub early_allowance: Option<std::num::NonZeroU32>,
}

/// Timing used by all leagues until a different listing policy is verified.
pub const COMPATIBILITY_TIMING: KickoffTiming = KickoffTiming {
    tolerance: 15 * 60,
    earlier_rounding: std::num::NonZeroU32::new(30 * 60),
    early_allowance: None,
};

impl KickoffTiming {
    fn rounding(self) -> Option<i64> {
        self.earlier_rounding
            .map(|interval| i64::from(interval.get()))
    }

    /// Seconds of padding needed before a report window, rounded to a full block.
    pub fn lead_padding(self) -> i64 {
        self.rounding()
            .unwrap_or(0)
            .max(self.early_seconds())
            .max(i64::from(self.tolerance))
    }

    fn early_seconds(self) -> i64 {
        self.early_allowance
            .map_or(0, |seconds| i64::from(seconds.get()))
    }

    fn kickoff_allowance(self, listing: i64) -> i64 {
        let tolerance = i64::from(self.tolerance);
        self.rounding()
            .filter(|interval| listing.rem_euclid(*interval) == 0)
            .map_or(tolerance, |interval| tolerance.max(interval - 1))
    }

    /// Whether the guide start fits the fixture kickoff without interval evidence.
    pub fn aligns(self, kickoff: i64, listing: i64) -> bool {
        self.aligns_airing(kickoff, listing, None)
    }

    /// Whether the guide start fits kickoff, allowing an earlier start when the
    /// original published interval contains kickoff. A profile can correct the
    /// claimed start independently of that interval.
    pub fn aligns_airing(self, kickoff: i64, listing: i64, published: Option<Interval>) -> bool {
        if kickoff < listing {
            return kickoff.abs_diff(listing) <= u64::from(self.tolerance);
        }
        let delay = kickoff.abs_diff(listing);
        delay <= self.kickoff_allowance(listing) as u64
            || delay <= self.early_seconds() as u64
                && published.is_some_and(|interval| interval.contains(kickoff))
    }

    /// Inclusive bounds containing every kickoff that could explain this listing.
    pub fn kickoff_bounds(self, listing: i64, published: Option<Interval>) -> Option<(i64, i64)> {
        let first = listing.checked_sub(i64::from(self.tolerance))?;
        let last = listing.checked_add(self.kickoff_allowance(listing))?;
        let last = published
            .filter(|_| self.early_allowance.is_some())
            .map_or(last, |interval| {
                let end = listing
                    .saturating_add(self.early_seconds())
                    .min(interval.end() - 1);
                if end >= interval.start() {
                    last.max(end)
                } else {
                    last
                }
            });
        Some((first, last))
    }

    /// Inclusive bounds containing every kickoff that could compete for a listing
    /// of this fixture, allowing for a published interval that contains kickoff.
    pub fn attribution_horizon(self, kickoff: i64) -> Option<(i64, i64)> {
        let (first_listing, last_listing) = self.listing_bounds(kickoff)?;
        let first = first_listing.checked_sub(i64::from(self.tolerance))?;
        let last = last_listing.checked_add(
            self.kickoff_allowance(last_listing)
                .max(self.early_seconds()),
        )?;
        // An earlier rounded listing can reach further than the final listing.
        let last = if let Some(rounding) = self.rounding() {
            let rounded = last_listing.checked_sub(last_listing.rem_euclid(rounding))?;
            if rounded >= first_listing {
                last.max(rounded.checked_add(self.kickoff_allowance(rounded))?)
            } else {
                last
            }
        } else {
            last
        };
        Some((first, last))
    }

    /// Inclusive bounds containing every guide start that could list this kickoff.
    pub fn listing_bounds(self, kickoff: i64) -> Option<(i64, i64)> {
        let tolerance = i64::from(self.tolerance);
        let early = kickoff.checked_sub(tolerance.max(self.early_seconds()))?;
        let early = if let Some(interval) = self.rounding() {
            early.min(kickoff.checked_sub(kickoff.rem_euclid(interval))?)
        } else {
            early
        };
        Some((early, kickoff.checked_add(tolerance)?))
    }
}
