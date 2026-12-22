//! Short / long press detection from key down, auto-repeat and release.
//!
//! A key with no long binding in the current context acts immediately on
//! press (and again on each auto-repeat, so holding a direction scrolls).
//! A key with a long binding defers: it becomes `Long` once held for the
//! threshold — detected on an auto-repeat (Android remotes), by [`poll`]
//! (IR remotes that never repeat), or on release if the timer was delayed —
//! and `Short` on an earlier release, so the
//! short action never fires before or alongside the long one.
//!
//! When the press carries the platform's own timestamps ([`SourceTime`],
//! Android), the hold is decided by the key's first auto-repeat past the
//! threshold, measured on the source clock: a held key auto-repeats, while
//! a tap whose release the platform already saw but delivers late does not.
//! The timer then
//! waits [`NO_REPEAT_HOLD_FALLBACK_MS`] longer, for remotes that never
//! repeat. Without source timestamps the timer fires at the threshold.
//!
//! [`poll`]: PressDetector::poll

use crate::RemoteKey;

/// Android's default long-press timeout (`ViewConfiguration`), in ms.
pub const DEFAULT_LONG_PRESS_MS: u64 = 400;

/// How much longer than the threshold the timer waits before it decides a
/// hold for a press with source timestamps, in ms (#457).
///
/// With source timestamps the first auto-repeat decides a hold, and a
/// release is classified by its own `event_ms - down_ms`, however late it
/// arrives. The app clock cannot tell a key still held from a tap whose
/// release is still on its way: on Android the release can be stalled
/// between the input dispatcher and the app (a busy device), where nothing
/// the app does can drain it before the timer fires. The dispatcher, which
/// makes the repeats, has seen that release and sends no repeat after it;
/// a release stalled before the dispatcher (the remote's link, the input
/// reader) still lets repeats through and reads as a hold. The timer is
/// then only
/// a fallback for remotes that never auto-repeat (some HDMI-CEC and
/// Bluetooth remotes), and it waits this much past the threshold so a tap's
/// late release can still arrive and count as a tap.
///
/// 600 ms puts the fallback at 1 s with the default 400 ms threshold. It is
/// more than the delivery stalls logged in #457 (the release arriving
/// 400-470 ms after the press), while a repeat-less remote held down still
/// acts within about a second; released after the threshold, such a press is
/// a hold at once ([`PressDetector::feed_timed`] measures it on the source
/// clock).
pub const NO_REPEAT_HOLD_FALLBACK_MS: u64 = 600;

/// A key event's phase as the platform reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Down,
    /// An auto-repeat of a held key.
    Repeat,
    Up,
}

/// What a press amounted to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    Short,
    Long,
}

/// Monotonic timestamps supplied by the input source, kept strictly separate
/// from the app clock that drives timers and UI timeouts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SourceTime {
    /// When the physical press began (e.g. Android `KeyEvent.getDownTime()`).
    pub down_ms: u64,
    /// When this transition occurred (e.g. Android `KeyEvent.getEventTime()`).
    pub event_ms: u64,
}

#[derive(Clone, Copy, Debug)]
struct Held {
    key: RemoteKey,
    /// App clock (`now_ms`) when this press was received; drives timer deadlines.
    since_ms: u64,
    /// Source clock (`down_ms`) identifying this physical press, for matching
    /// subsequent repeats and the matching release.
    source_down_ms: Option<u64>,
    /// Source clock timestamp from which hold duration is measured (`down_ms`
    /// on a normal press, or the first repeat's `event_ms` when focus arrives
    /// mid-hold).
    source_start_ms: Option<u64>,
    /// Waiting to tell short from long (the key has a long binding).
    deferred: bool,
    long_fired: bool,
}

#[derive(Debug)]
pub struct PressDetector {
    threshold_ms: u64,
    held: Option<Held>,
}

impl PressDetector {
    pub fn new(threshold_ms: u64) -> Self {
        PressDetector {
            threshold_ms,
            held: None,
        }
    }

    pub fn threshold_ms(&self) -> u64 {
        self.threshold_ms
    }

    /// Feeds one key event at app time `now_ms`, without source timestamps.
    /// `has_long` says whether `key` has a long binding in the current context.
    /// Returns the press to act on, if any.
    pub fn feed(
        &mut self,
        key: RemoteKey,
        phase: Phase,
        now_ms: u64,
        has_long: bool,
    ) -> Option<(RemoteKey, Press)> {
        self.feed_timed(key, phase, now_ms, None, has_long)
    }

    /// Feeds one key event at app time `now_ms` with optional monotonic
    /// `source` timestamps.
    ///
    /// When both the initial press and a later `Repeat` or `Up` carry source
    /// timestamps, press duration is measured on the source clock
    /// (`event_ms - down_ms`), so delivery delay between `Down` and `Up` does
    /// not turn a short tap into a hold. App time `now_ms` still drives
    /// [`long_deadline_ms`](Self::long_deadline_ms) and serves as the fallback
    /// when `source` is `None`.
    pub fn feed_timed(
        &mut self,
        key: RemoteKey,
        phase: Phase,
        now_ms: u64,
        source: Option<SourceTime>,
        has_long: bool,
    ) -> Option<(RemoteKey, Press)> {
        match phase {
            Phase::Down => {
                // A new key ends whatever was held (a missed release).
                self.held = Some(Held {
                    key,
                    since_ms: now_ms,
                    source_down_ms: source.map(|s| s.down_ms),
                    source_start_ms: source.map(|s| s.down_ms),
                    deferred: has_long,
                    long_fired: false,
                });
                (!has_long).then_some((key, Press::Short))
            }
            Phase::Repeat => {
                let held = match self.held {
                    Some(h) if h.key == key => {
                        match (h.source_down_ms, source.map(|s| s.down_ms)) {
                            (Some(held_down), Some(incoming_down)) if incoming_down < held_down => {
                                return None;
                            }
                            (Some(held_down), Some(incoming_down)) if incoming_down > held_down => {
                                // Previous release was missed and a newer press's
                                // repeat arrived: replace the stale hold while
                                // keeping the newer press's real `down_ms`.
                                self.held = Some(Held {
                                    key,
                                    since_ms: now_ms,
                                    source_down_ms: Some(incoming_down),
                                    source_start_ms: source.map(|s| s.event_ms),
                                    deferred: has_long,
                                    long_fired: false,
                                });
                                return (!has_long).then_some((key, Press::Short));
                            }
                            _ => h,
                        }
                    }
                    // A repeat without its press (focus arrived mid-hold): keep
                    // the real `down_ms` for matching later repeats/release, and
                    // time the hold from this first observed event.
                    _ => {
                        self.held = Some(Held {
                            key,
                            since_ms: now_ms,
                            source_down_ms: source.map(|s| s.down_ms),
                            source_start_ms: source.map(|s| s.event_ms),
                            deferred: has_long,
                            long_fired: false,
                        });
                        return (!has_long).then_some((key, Press::Short));
                    }
                };
                if !held.deferred {
                    return Some((key, Press::Short));
                }
                let elapsed = elapsed_ms(held, now_ms, source);
                self.long_if_elapsed(elapsed)
            }
            Phase::Up => {
                if !self.matches_press(key, source.map(|s| s.down_ms)) {
                    return None;
                }
                let held = self.held.take()?;
                if !held.deferred || held.long_fired {
                    return None;
                }
                // A repeat can precede the threshold by a millisecond and the
                // release can arrive before a busy host runs its timer.
                let elapsed = elapsed_ms(held, now_ms, source);
                let press = if elapsed >= self.threshold_ms {
                    Press::Long
                } else {
                    Press::Short
                };
                Some((key, press))
            }
        }
    }

    /// Whether the currently held press is for `key` (and matches
    /// `source_down_ms` when both sides supply one).
    pub(crate) fn matches_press(&self, key: RemoteKey, source_down_ms: Option<u64>) -> bool {
        self.held
            .is_some_and(|h| h.key == key && down_matches(h.source_down_ms, source_down_ms))
    }

    /// Whether `source_down_ms` belongs to a newer press of the currently held
    /// `key` (indicating the previous press's release was missed).
    pub(crate) fn is_newer_press(&self, key: RemoteKey, source_down_ms: Option<u64>) -> bool {
        self.held.is_some_and(|h| {
            h.key == key
                && matches!(
                    (h.source_down_ms, source_down_ms),
                    (Some(held_down), Some(incoming_down)) if incoming_down > held_down
                )
        })
    }

    /// Cancels the held press if it matches `key` (and `source_down_ms` when
    /// both are present) without synthesizing a tap or hold. Returns whether a
    /// held press was cancelled.
    pub fn cancel_key(&mut self, key: RemoteKey, source_down_ms: Option<u64>) -> bool {
        if self.matches_press(key, source_down_ms) {
            self.held = None;
            true
        } else {
            false
        }
    }

    /// Cancels any held press without synthesizing a tap or hold.
    pub fn cancel(&mut self) {
        self.held = None;
    }

    /// Timer fallback: call periodically (or once at
    /// [`long_deadline_ms`](Self::long_deadline_ms)) while a key is held;
    /// fires `Long` for remotes that never auto-repeat.
    pub fn poll(&mut self, now_ms: u64) -> Option<(RemoteKey, Press)> {
        let held = self.held?;
        let waited = now_ms.saturating_sub(held.since_ms);
        // Compared as `waited - grace >= threshold`, so a threshold near
        // `u64::MAX` cannot overflow.
        let grace = self.timer_grace_ms(held);
        if waited < grace {
            return None;
        }
        self.long_if_elapsed(waited - grace)
    }

    /// When the held key (if deferred and undecided) becomes long by the
    /// timer: the threshold after it was received, or, for a press with
    /// source timestamps, [`NO_REPEAT_HOLD_FALLBACK_MS`] later still.
    /// Returns `None` if that deadline exceeds the `u64` timestamp range.
    pub fn long_deadline_ms(&self) -> Option<u64> {
        self.held
            .filter(|h| h.deferred && !h.long_fired)
            .and_then(|h| {
                h.since_ms
                    .checked_add(self.threshold_ms)?
                    .checked_add(self.timer_grace_ms(h))
            })
    }

    /// How long the timer waits past the threshold for `held`: a press with
    /// source timestamps is decided by its auto-repeats or its release, and
    /// the timer is only the fallback for remotes that never repeat.
    fn timer_grace_ms(&self, held: Held) -> u64 {
        if held.source_start_ms.is_some() {
            NO_REPEAT_HOLD_FALLBACK_MS
        } else {
            0
        }
    }

    fn long_if_elapsed(&mut self, elapsed: u64) -> Option<(RemoteKey, Press)> {
        let held = self.held.as_mut()?;
        if held.deferred && !held.long_fired && elapsed >= self.threshold_ms {
            held.long_fired = true;
            return Some((held.key, Press::Long));
        }
        None
    }
}

fn down_matches(held: Option<u64>, incoming: Option<u64>) -> bool {
    match (held, incoming) {
        (Some(a), Some(b)) => a == b,
        _ => true,
    }
}

fn elapsed_ms(held: Held, now_ms: u64, source: Option<SourceTime>) -> u64 {
    match (held.source_start_ms, source) {
        (Some(start_ms), Some(src)) => src.event_ms.saturating_sub(start_ms),
        _ => now_ms.saturating_sub(held.since_ms),
    }
}

impl Default for PressDetector {
    fn default() -> Self {
        PressDetector::new(DEFAULT_LONG_PRESS_MS)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use RemoteKey::{Down, Left, Ok};

    #[test]
    fn keys_without_long_bindings_act_on_press_and_repeat() {
        let mut d = PressDetector::default();
        assert_eq!(
            d.feed(Down, Phase::Down, 0, false),
            Some((Down, Press::Short))
        );
        assert_eq!(
            d.feed(Down, Phase::Repeat, 450, false),
            Some((Down, Press::Short))
        );
        assert_eq!(
            d.feed(Down, Phase::Repeat, 500, false),
            Some((Down, Press::Short))
        );
        assert_eq!(d.feed(Down, Phase::Up, 520, false), None);
    }

    #[test]
    fn a_quick_tap_of_a_key_with_a_long_binding_is_short_on_release() {
        let mut d = PressDetector::default();
        assert_eq!(d.feed(Ok, Phase::Down, 0, true), None);
        assert_eq!(d.feed(Ok, Phase::Up, 120, true), Some((Ok, Press::Short)));
    }

    #[test]
    fn auto_repeat_past_the_threshold_is_long_once_and_never_short() {
        let mut d = PressDetector::default();
        assert_eq!(d.feed(Ok, Phase::Down, 0, true), None);
        assert_eq!(
            d.feed(Ok, Phase::Repeat, 300, true),
            None,
            "before the threshold"
        );
        assert_eq!(
            d.feed(Ok, Phase::Repeat, 420, true),
            Some((Ok, Press::Long))
        );
        assert_eq!(d.feed(Ok, Phase::Repeat, 470, true), None);
        assert_eq!(d.feed(Ok, Phase::Up, 900, true), None);
    }

    #[test]
    fn ir_remotes_without_repeats_go_long_by_poll() {
        let mut d = PressDetector::default();
        d.feed(Left, Phase::Down, 1_000, true);
        assert_eq!(d.long_deadline_ms(), Some(1_400));
        assert_eq!(d.poll(1_399), None);
        assert_eq!(d.poll(1_400), Some((Left, Press::Long)));
        assert_eq!(d.long_deadline_ms(), None);
        assert_eq!(d.feed(Left, Phase::Up, 2_000, true), None);
    }

    #[test]
    fn a_new_key_replaces_a_held_one_and_stray_releases_are_ignored() {
        let mut d = PressDetector::default();
        d.feed(Ok, Phase::Down, 0, true);
        assert_eq!(
            d.feed(Down, Phase::Down, 50, false),
            Some((Down, Press::Short))
        );
        assert_eq!(d.feed(Ok, Phase::Up, 60, true), None);
        assert_eq!(d.feed(Left, Phase::Up, 70, false), None);
    }

    #[test]
    fn an_overlapping_release_preserves_the_new_keys_short_press() {
        let mut d = PressDetector::default();
        assert_eq!(d.feed(Ok, Phase::Down, 0, true), None);
        assert_eq!(d.feed(Left, Phase::Down, 50, true), None);
        assert_eq!(d.feed(Ok, Phase::Up, 60, true), None);
        assert_eq!(d.feed(Down, Phase::Up, 70, false), None);
        assert_eq!(d.long_deadline_ms(), Some(450));
        assert_eq!(
            d.feed(Left, Phase::Up, 120, true),
            Some((Left, Press::Short))
        );
        assert_eq!(d.poll(450), None);
        assert_eq!(d.feed(Left, Phase::Up, 460, true), None);
    }

    #[test]
    fn an_overlapping_release_preserves_long_press_detection() {
        for phase in [None, Some(Phase::Repeat), Some(Phase::Up)] {
            let mut d = PressDetector::default();
            d.feed(Ok, Phase::Down, 0, true);
            d.feed(Left, Phase::Down, 50, true);
            assert_eq!(d.feed(Ok, Phase::Up, 60, true), None);
            assert_eq!(d.poll(449), None);
            let press = match phase {
                None => d.poll(450),
                Some(phase) => d.feed(Left, phase, 450, true),
            };
            assert_eq!(press, Some((Left, Press::Long)), "{phase:?}");
            assert_eq!(d.long_deadline_ms(), None);
            assert_eq!(d.poll(460), None);
            assert_eq!(d.feed(Left, Phase::Up, 470, true), None);
        }
    }

    #[test]
    fn long_deadlines_handle_the_timestamp_limit() {
        for (threshold, since, deadline) in [
            (u64::MAX, 1, None),
            (400, u64::MAX - 399, None),
            (u64::MAX, 0, Some(u64::MAX)),
            (400, u64::MAX - 400, Some(u64::MAX)),
            (0, u64::MAX, Some(u64::MAX)),
        ] {
            let mut d = PressDetector::new(threshold);
            assert_eq!(d.long_deadline_ms(), None);
            assert_eq!(d.feed(Ok, Phase::Down, since, true), None);
            assert_eq!(d.long_deadline_ms(), deadline);
            if deadline.is_some() {
                assert_eq!(d.poll(u64::MAX), Some((Ok, Press::Long)));
                assert_eq!(d.feed(Ok, Phase::Up, u64::MAX, true), None);
            } else {
                assert_eq!(d.poll(u64::MAX), None);
                assert_eq!(
                    d.feed(Ok, Phase::Up, u64::MAX, true),
                    Some((Ok, Press::Short))
                );
            }
            assert_eq!(d.long_deadline_ms(), None);
        }
    }

    #[test]
    fn a_repeat_without_its_press_starts_a_hold() {
        let mut d = PressDetector::default();
        assert_eq!(
            d.feed(Down, Phase::Repeat, 10, false),
            Some((Down, Press::Short))
        );
        assert_eq!(d.feed(Ok, Phase::Repeat, 20, true), None);
        assert_eq!(d.poll(420), Some((Ok, Press::Long)));
    }

    #[test]
    fn source_timestamps_classify_a_late_1ms_tap_as_short() {
        let mut d = PressDetector::new(400);
        // Down arrives at app t=1000, source down=500, event=500.
        assert_eq!(
            d.feed_timed(
                Ok,
                Phase::Down,
                1_000,
                Some(SourceTime {
                    down_ms: 500,
                    event_ms: 500,
                }),
                true,
            ),
            None
        );
        // App clock drives the timer deadline, separate from source clock;
        // with source timestamps the timer is the repeat-less fallback.
        assert_eq!(
            d.long_deadline_ms(),
            Some(1_400 + NO_REPEAT_HOLD_FALLBACK_MS)
        );
        // Up arrives 406 ms late on the app clock, but source timestamps are 1 ms apart.
        assert_eq!(
            d.feed_timed(
                Ok,
                Phase::Up,
                1_406,
                Some(SourceTime {
                    down_ms: 500,
                    event_ms: 501,
                }),
                true,
            ),
            Some((Ok, Press::Short))
        );
        assert_eq!(d.long_deadline_ms(), None);
        assert_eq!(d.poll(2_000), None);
    }

    #[test]
    fn repeat_uses_source_timestamps_near_non_default_threshold() {
        let mut d = PressDetector::new(600);
        assert_eq!(
            d.feed_timed(
                Ok,
                Phase::Down,
                1_000,
                Some(SourceTime {
                    down_ms: 500,
                    event_ms: 500,
                }),
                true,
            ),
            None
        );
        // App clock is past 600 ms (1650), but source repeat is at 599 ms -> not long yet.
        assert_eq!(
            d.feed_timed(
                Ok,
                Phase::Repeat,
                1_650,
                Some(SourceTime {
                    down_ms: 500,
                    event_ms: 1_099,
                }),
                true,
            ),
            None
        );
        // Source repeat at 600 ms -> Long!
        assert_eq!(
            d.feed_timed(
                Ok,
                Phase::Repeat,
                1_660,
                Some(SourceTime {
                    down_ms: 500,
                    event_ms: 1_100,
                }),
                true,
            ),
            Some((Ok, Press::Long))
        );
        // Release afterwards does nothing.
        assert_eq!(
            d.feed_timed(
                Ok,
                Phase::Up,
                1_700,
                Some(SourceTime {
                    down_ms: 500,
                    event_ms: 1_150,
                }),
                true,
            ),
            None
        );
    }

    #[test]
    fn cancelled_release_invalidates_hold_and_allows_a_new_press() {
        let mut d = PressDetector::new(400);
        assert_eq!(
            d.feed_timed(
                Ok,
                Phase::Down,
                1_000,
                Some(SourceTime {
                    down_ms: 500,
                    event_ms: 500,
                }),
                true,
            ),
            None
        );
        // Cancelled release clears the hold without synthesizing a tap.
        assert!(d.cancel_key(Ok, Some(500)));
        assert_eq!(d.long_deadline_ms(), None);
        assert_eq!(d.poll(1_500), None);
        // A new press of the same key works normally.
        assert_eq!(
            d.feed_timed(
                Ok,
                Phase::Down,
                1_600,
                Some(SourceTime {
                    down_ms: 1_100,
                    event_ms: 1_100,
                }),
                true,
            ),
            None
        );
        // A stale cancel or stale release from the earlier press does not affect the new press.
        assert!(!d.cancel_key(Ok, Some(500)));
        assert_eq!(
            d.feed_timed(
                Ok,
                Phase::Up,
                1_650,
                Some(SourceTime {
                    down_ms: 500,
                    event_ms: 501,
                }),
                true,
            ),
            None
        );
        assert_eq!(
            d.feed_timed(
                Ok,
                Phase::Up,
                1_700,
                Some(SourceTime {
                    down_ms: 1_100,
                    event_ms: 1_150,
                }),
                true,
            ),
            Some((Ok, Press::Short))
        );
    }

    #[test]
    fn mid_hold_repeat_keeps_real_down_time_for_matching_and_release() {
        let mut d = PressDetector::default();
        // Focus arrived mid-hold: physical down was at 1000 ms, first repeat seen at 1500 ms.
        assert_eq!(
            d.feed_timed(
                Ok,
                Phase::Repeat,
                100,
                Some(SourceTime {
                    down_ms: 1_000,
                    event_ms: 1_500,
                }),
                true,
            ),
            None
        );
        // Subsequent repeat 450 ms after first observed event carries the real down_ms=1000
        // and commits Long once.
        assert_eq!(
            d.feed_timed(
                Ok,
                Phase::Repeat,
                550,
                Some(SourceTime {
                    down_ms: 1_000,
                    event_ms: 1_950,
                }),
                true,
            ),
            Some((Ok, Press::Long))
        );
        // Release with down_ms=1000 must match and clear the held state (not stay stuck).
        assert_eq!(
            d.feed_timed(
                Ok,
                Phase::Up,
                600,
                Some(SourceTime {
                    down_ms: 1_000,
                    event_ms: 2_000,
                }),
                true,
            ),
            None
        );
        assert_eq!(d.long_deadline_ms(), None);

        // Early release 100 ms after a mid-hold repeat must fire Short (timed from first seen
        // event, not physical down) and clear the held state.
        assert_eq!(
            d.feed_timed(
                Ok,
                Phase::Repeat,
                1_000,
                Some(SourceTime {
                    down_ms: 3_000,
                    event_ms: 3_500,
                }),
                true,
            ),
            None
        );
        assert_eq!(
            d.feed_timed(
                Ok,
                Phase::Up,
                1_100,
                Some(SourceTime {
                    down_ms: 3_000,
                    event_ms: 3_600,
                }),
                true,
            ),
            Some((Ok, Press::Short))
        );
        assert_eq!(d.long_deadline_ms(), None);

        // If a previous release was missed and a newer press arrives only as a
        // repeat, the newer press replaces the stale hold; an older repeat is
        // still ignored.
        assert_eq!(
            d.feed_timed(
                Ok,
                Phase::Down,
                2_000,
                Some(SourceTime {
                    down_ms: 5_000,
                    event_ms: 5_000,
                }),
                true,
            ),
            None
        );
        assert_eq!(
            d.feed_timed(
                Ok,
                Phase::Repeat,
                2_100,
                Some(SourceTime {
                    down_ms: 6_000,
                    event_ms: 6_500,
                }),
                true,
            ),
            None
        );
        // Stale repeat from down_ms=5000 is ignored.
        assert_eq!(
            d.feed_timed(
                Ok,
                Phase::Repeat,
                2_150,
                Some(SourceTime {
                    down_ms: 5_000,
                    event_ms: 6_600,
                }),
                true,
            ),
            None
        );
        // Release for down_ms=6000 matches and clears the held state.
        assert_eq!(
            d.feed_timed(
                Ok,
                Phase::Up,
                2_200,
                Some(SourceTime {
                    down_ms: 6_000,
                    event_ms: 6_600,
                }),
                true,
            ),
            Some((Ok, Press::Short))
        );
        assert_eq!(d.long_deadline_ms(), None);
    }

    fn src(down_ms: u64, event_ms: u64) -> Option<SourceTime> {
        Some(SourceTime { down_ms, event_ms })
    }

    /// #457: the timer is due on the app clock before a 1 ms tap's release
    /// arrives, and no repeat came: the release still decides, as a tap.
    #[test]
    fn a_timed_tap_whose_release_arrives_after_the_threshold_without_a_repeat_is_short() {
        for threshold in [DEFAULT_LONG_PRESS_MS, 600] {
            let mut d = PressDetector::new(threshold);
            assert_eq!(
                d.feed_timed(Ok, Phase::Down, 1_000, src(500, 500), true),
                None
            );
            // The app's clock passes the threshold with the release still upstream.
            assert_eq!(d.poll(1_000 + threshold), None, "{threshold}");
            assert_eq!(d.poll(1_000 + threshold + 100), None, "{threshold}");
            assert_eq!(
                d.feed_timed(Ok, Phase::Up, 1_000 + threshold + 100, src(500, 501), true),
                Some((Ok, Press::Short)),
                "{threshold}"
            );
            assert_eq!(d.long_deadline_ms(), None);
            assert_eq!(d.poll(10_000), None);
        }
    }

    /// #457: with source timestamps the first auto-repeat at the threshold
    /// decides the hold, once, well before the fallback timer.
    #[test]
    fn a_timed_hold_is_long_on_its_first_repeat_at_the_threshold_once() {
        for threshold in [DEFAULT_LONG_PRESS_MS, 600] {
            let mut d = PressDetector::new(threshold);
            assert_eq!(
                d.feed_timed(Ok, Phase::Down, 1_000, src(500, 500), true),
                None
            );
            assert_eq!(d.poll(1_000 + threshold), None, "{threshold}");
            // Delivered 30 ms late on the app clock; on time on the source's.
            assert_eq!(
                d.feed_timed(
                    Ok,
                    Phase::Repeat,
                    1_030 + threshold,
                    src(500, 500 + threshold),
                    true
                ),
                Some((Ok, Press::Long)),
                "{threshold}"
            );
            assert_eq!(d.long_deadline_ms(), None);
            for (at, event) in [(1_080, 550), (1_130, 600)] {
                assert_eq!(
                    d.feed_timed(
                        Ok,
                        Phase::Repeat,
                        at + threshold,
                        src(500, event + threshold),
                        true
                    ),
                    None
                );
            }
            assert_eq!(d.poll(1_000 + threshold + NO_REPEAT_HOLD_FALLBACK_MS), None);
            assert_eq!(
                d.feed_timed(Ok, Phase::Up, 3_000, src(500, 2_000), true),
                None
            );
        }
    }

    /// #457: a timed press from a remote that never repeats is long by the
    /// fallback timer while held, or on a release after the threshold.
    #[test]
    fn a_timed_hold_without_repeats_is_long_by_the_fallback_or_on_release() {
        for threshold in [DEFAULT_LONG_PRESS_MS, 600] {
            let fallback = 1_000 + threshold + NO_REPEAT_HOLD_FALLBACK_MS;
            let mut d = PressDetector::new(threshold);
            assert_eq!(
                d.feed_timed(Ok, Phase::Down, 1_000, src(500, 500), true),
                None
            );
            assert_eq!(d.long_deadline_ms(), Some(fallback));
            assert_eq!(d.poll(fallback - 1), None, "{threshold}");
            assert_eq!(d.poll(fallback), Some((Ok, Press::Long)), "{threshold}");
            assert_eq!(d.poll(fallback + 100), None);
            assert_eq!(
                d.feed_timed(Ok, Phase::Up, fallback + 200, src(500, 2_500), true),
                None
            );

            // Released past the threshold, before the fallback: long on release.
            assert_eq!(
                d.feed_timed(Ok, Phase::Down, 5_000, src(4_000, 4_000), true),
                None
            );
            assert_eq!(
                d.feed_timed(
                    Ok,
                    Phase::Up,
                    5_000 + threshold + 50,
                    src(4_000, 4_000 + threshold + 50),
                    true
                ),
                Some((Ok, Press::Long)),
                "{threshold}"
            );
            assert_eq!(d.poll(10_000), None);
        }
    }

    /// Without source timestamps (desktop, web, iOS) the timer fires at the
    /// threshold, as before #457.
    #[test]
    fn an_untimed_press_keeps_the_timer_at_the_threshold() {
        for threshold in [DEFAULT_LONG_PRESS_MS, 600] {
            let mut d = PressDetector::new(threshold);
            assert_eq!(d.feed(Ok, Phase::Down, 1_000, true), None);
            assert_eq!(d.long_deadline_ms(), Some(1_000 + threshold));
            assert_eq!(d.poll(999 + threshold), None);
            assert_eq!(d.poll(1_000 + threshold), Some((Ok, Press::Long)));
            assert_eq!(d.feed(Ok, Phase::Up, 1_001 + threshold, true), None);
            // A late release without timestamps is long on the app clock.
            assert_eq!(d.feed(Ok, Phase::Down, 5_000, true), None);
            assert_eq!(
                d.feed(Ok, Phase::Up, 5_000 + threshold, true),
                Some((Ok, Press::Long))
            );
        }
    }

    #[test]
    fn a_timed_fallback_deadline_handles_the_timestamp_limit() {
        let mut d = PressDetector::new(u64::MAX - NO_REPEAT_HOLD_FALLBACK_MS + 1);
        assert_eq!(d.feed_timed(Ok, Phase::Down, 0, src(0, 0), true), None);
        assert_eq!(d.long_deadline_ms(), None);
        assert_eq!(d.poll(u64::MAX), None);
        let mut d = PressDetector::new(u64::MAX - NO_REPEAT_HOLD_FALLBACK_MS);
        assert_eq!(d.feed_timed(Ok, Phase::Down, 0, src(0, 0), true), None);
        assert_eq!(d.long_deadline_ms(), Some(u64::MAX));
        assert_eq!(d.poll(u64::MAX - 1), None);
        assert_eq!(d.poll(u64::MAX), Some((Ok, Press::Long)));
    }
}
