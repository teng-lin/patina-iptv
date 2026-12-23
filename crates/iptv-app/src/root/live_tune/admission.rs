//! Shared Live TV and Sports tune admission policy: Cast routing/refusal,
//! guide-channel eligibility, and live viewing capacity gating.
//!
//! Each check returns a typed outcome without mutating UI chrome or showing
//! notices, so Live TV and Sports share one policy decision while keeping
//! caller-specific notice presentation, exact-airing evidence, and picker vs.
//! verified distinctions intact.

use iptv_core::guide::{PlaybackBlockReason, PlaybackEligibility};
use iptv_library::SourceId;
use iptv_runtime::{Runtime, model::LiveViewingCapacity};
use nsh_core::prelude::{Owner, untracked};

use crate::Playback;

/// Whether a start is subject to the main cast-owning surface's Cast policy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CastScope {
    /// Main surface 0: a cast request in flight refuses, a non-live start is
    /// refused while a cast target is active, and a live start hands off.
    MainSurface,
    /// Auxiliary tile or secondary desktop window: independent of surface 0's cast.
    Independent,
}

/// Typed Cast + guide-channel pre-check outcome for both Live TV and Sports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EntryDecision {
    /// May proceed locally on the target surface.
    Local,
    /// Live start on main surface 0 while a cast target is active: hand off
    /// to Cast without reserving a local provider stream.
    HandToCast,
    /// A cast request is currently in flight on surface 0.
    CastBusy,
    /// Non-live start refused because a cast target owns surface 0.
    CastBlocksLocal,
    /// The guide channel is blocked (by channel or group) in `owner`'s schedule.
    GuideBlocked(PlaybackBlockReason),
}

/// Live TV must reject Cast conflicts before cancelling pending external
/// playback, but check the guide only after cancellation.
pub(super) fn cast_refusal(ui: Owner, playback: Playback) -> Option<EntryDecision> {
    if untracked(|| crate::root::cast::is_busy(ui)) {
        return Some(EntryDecision::CastBusy);
    }
    if playback != Playback::Live
        && untracked(|| {
            crate::playback::player::cast_playback(ui)
                .restriction()
                .is_some()
        })
    {
        return Some(EntryDecision::CastBlocksLocal);
    }
    None
}

/// Evaluates Cast and guide-channel admission policy without side effects
/// (no toast notices, no reactive tracking, and reading `owner.schedule()`
/// rather than the ambient runtime). Both Live TV (`live_tune`) and Sports
/// (`sports_tune`) call this single rule so one refusal-policy change
/// exercises both entry points.
pub(crate) fn evaluate_entry(
    ui: Owner,
    owner: &Runtime,
    scope: CastScope,
    playback: Playback,
    channel: usize,
) -> EntryDecision {
    if scope == CastScope::MainSurface
        && let Some(refusal) = cast_refusal(ui, playback)
    {
        return refusal;
    }
    if let PlaybackEligibility::Blocked(reason) = owner.schedule().playback_eligibility(channel) {
        return EntryDecision::GuideBlocked(reason);
    }
    if scope == CastScope::MainSurface
        && playback == Playback::Live
        && owner.cast_target().is_some()
    {
        return EntryDecision::HandToCast;
    }
    EntryDecision::Local
}

/// Presents the viewer-facing notice for a refused [`EntryDecision`] (Cast
/// busy, Cast local-playback block, or guide channel/group block).
pub(crate) fn present_entry_refusal(ui: Owner, decision: EntryDecision) {
    match decision {
        EntryDecision::Local | EntryDecision::HandToCast => {}
        EntryDecision::CastBusy => {
            crate::kit::toast::notify(crate::kit::i18n::tr(
                "Wait for the current cast request to finish.",
            ));
        }
        EntryDecision::CastBlocksLocal => {
            let _ = crate::root::cast::refuse_local_playback(ui);
        }
        EntryDecision::GuideBlocked(reason) => {
            crate::playback::player::present_guide_block(reason);
        }
    }
}

/// Re-checks after an async wait whether a prepared local start may still open
/// on its surface (not displaced by a cast request or a newly appeared target).
pub(crate) fn may_open_locally(ui: Owner, owner: &Runtime, scope: CastScope) -> bool {
    scope == CastScope::Independent
        || (!untracked(|| crate::root::cast::is_busy(ui)) && owner.cast_target().is_none())
}

/// Whether the caller may wait once for a closing provider connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CapacityWait {
    AllowOnce,
    Exhausted,
}

/// Typed live-viewing capacity decision shared by Live TV secondary windows
/// and Sports starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CapacityDecision {
    Available,
    WaitClosing,
    Full,
}

/// Evaluates runtime live-viewing capacity for `(surface, source, channel_key)`
/// without presenting notices.
pub(crate) fn evaluate_capacity(
    owner: &Runtime,
    surface: usize,
    source: SourceId,
    channel_key: &str,
    wait: CapacityWait,
) -> CapacityDecision {
    match owner.live_viewing_capacity(Some(surface), source, channel_key) {
        LiveViewingCapacity::Available => CapacityDecision::Available,
        LiveViewingCapacity::Closing if wait == CapacityWait::AllowOnce => {
            CapacityDecision::WaitClosing
        }
        LiveViewingCapacity::Closing | LiveViewingCapacity::Full => CapacityDecision::Full,
    }
}
