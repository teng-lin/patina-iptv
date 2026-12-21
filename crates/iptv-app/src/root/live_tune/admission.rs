//! Shared Live TV and Sports tune admission policy: Cast routing/refusal,
//! guide-channel eligibility, and live viewing capacity gating.
//!
//! Each check returns a typed outcome without mutating UI chrome or showing
//! notices, so Live TV and Sports share one policy decision while keeping
//! caller-specific notice presentation, exact-airing evidence, and picker vs.
//! verified distinctions intact.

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
    /// The guide channel is blocked (hidden or unplayable).
    GuideBlocked,
}

/// Evaluates Cast and guide-channel admission policy without side effects.
/// Both Live TV (`live_tune`) and Sports (`sports_tune`) call this single rule
/// so one refusal-policy change exercises both entry points.
pub(crate) fn evaluate_entry(
    ui: Owner,
    owner: &Runtime,
    scope: CastScope,
    playback: Playback,
    channel: usize,
) -> EntryDecision {
    if scope == CastScope::MainSurface {
        if untracked(|| crate::root::cast::is_busy(ui)) {
            return EntryDecision::CastBusy;
        }
        if playback != Playback::Live
            && crate::playback::player::cast_playback(ui)
                .restriction()
                .is_some()
        {
            return EntryDecision::CastBlocksLocal;
        }
        if !crate::playback::player::allow_guide_channel(channel) {
            return EntryDecision::GuideBlocked;
        }
        return if playback == Playback::Live && owner.cast_target().is_some() {
            EntryDecision::HandToCast
        } else {
            EntryDecision::Local
        };
    }
    if !crate::playback::player::allow_guide_channel(channel) {
        return EntryDecision::GuideBlocked;
    }
    EntryDecision::Local
}

/// Presents the standard Cast refusal notice for a refused [`EntryDecision`].
/// Callers remain free to present their own notices or handle `GuideBlocked`.
pub(crate) fn present_entry_refusal(ui: Owner, decision: EntryDecision) {
    match decision {
        EntryDecision::Local | EntryDecision::HandToCast | EntryDecision::GuideBlocked => {}
        EntryDecision::CastBusy => {
            crate::kit::toast::notify(crate::kit::i18n::tr(
                "Wait for the current cast request to finish.",
            ));
        }
        EntryDecision::CastBlocksLocal => {
            let _ = crate::root::cast::refuse_local_playback(ui);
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
