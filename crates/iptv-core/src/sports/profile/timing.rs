//! Timing policy shared by fixture verification and coverage.

/// Allowed offset between a fixture's kickoff and the advertised guide start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KickoffTiming {
    /// Allowed offset in either direction, in seconds.
    pub tolerance: u32,
    /// A listing on this boundary may start earlier, within the same block.
    pub earlier_rounding: Option<std::num::NonZeroU32>,
}

/// Timing used by all leagues until a different listing policy is verified.
pub const COMPATIBILITY_TIMING: KickoffTiming = KickoffTiming {
    tolerance: 15 * 60,
    earlier_rounding: std::num::NonZeroU32::new(30 * 60),
};

impl KickoffTiming {
    fn rounding(self) -> Option<i64> {
        self.earlier_rounding
            .map(|interval| i64::from(interval.get()))
    }

    /// Seconds of padding needed before a report window, rounded to a full block.
    pub fn lead_padding(self) -> i64 {
        self.rounding().unwrap_or(0).max(i64::from(self.tolerance))
    }

    fn kickoff_allowance(self, listing: i64) -> i64 {
        let tolerance = i64::from(self.tolerance);
        self.rounding()
            .filter(|interval| listing.rem_euclid(*interval) == 0)
            .map_or(tolerance, |interval| tolerance.max(interval - 1))
    }

    /// Whether the guide start fits the fixture kickoff.
    pub fn aligns(self, kickoff: i64, listing: i64) -> bool {
        let allowance = if kickoff >= listing {
            self.kickoff_allowance(listing) as u64
        } else {
            u64::from(self.tolerance)
        };
        kickoff.abs_diff(listing) <= allowance
    }

    /// Inclusive range of kickoffs that could explain this listing.
    pub fn kickoff_bounds(self, listing: i64) -> Option<(i64, i64)> {
        Some((
            listing.checked_sub(i64::from(self.tolerance))?,
            listing.checked_add(self.kickoff_allowance(listing))?,
        ))
    }

    /// Inclusive bounds containing every guide start that could list this kickoff.
    pub fn listing_bounds(self, kickoff: i64) -> Option<(i64, i64)> {
        let tolerance = i64::from(self.tolerance);
        let early = kickoff.checked_sub(tolerance)?;
        let early = if let Some(interval) = self.rounding() {
            early.min(kickoff.checked_sub(kickoff.rem_euclid(interval))?)
        } else {
            early
        };
        Some((early, kickoff.checked_add(tolerance)?))
    }
}
