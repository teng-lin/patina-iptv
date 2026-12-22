//! Window-local playback decisions over the main window's cast store.
//! A secondary window has local transport even if its parent is casting.

use crate::stores::cast::{CastStore, PauseDisposition};
use iptv_core::cast::Command;
use iptv_presentation::cast::LocalPlaybackRestriction;
use nsh_core::prelude::untracked;

/// The play bar and transport toggle must agree during interruption.
/// Without a cast override the local player owns the pause state.
pub(crate) fn pause_override(store: &CastStore) -> Option<bool> {
    if store.interrupted() {
        Some(true)
    } else {
        store.paused_intent()
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct CastPlayback(Option<CastStore>);

impl CastPlayback {
    /// Whether this handle reaches a cast store at all.
    #[cfg(test)]
    pub(crate) fn is_bound(&self) -> bool {
        self.0.is_some()
    }

    pub(crate) fn new(store: CastStore) -> Self {
        Self(Some(store))
    }

    // A handoff can outlive its window. Never read a retired store's memos.
    fn live(&self) -> Option<&CastStore> {
        self.0.as_ref().filter(|store| store.owner.is_live())
    }

    #[cfg(feature = "mixed-screens")]
    pub(crate) fn transport_target(&self) -> Option<(u64, bool)> {
        let transport = self.live()?.transport();
        transport
            .admitted_ticket
            .map(|ticket| (ticket, transport.remote))
    }

    /// Delegate restriction inputs and presentation policy to `CastStore`.
    pub(crate) fn restriction(&self) -> Option<LocalPlaybackRestriction> {
        self.live()
            .and_then(|store| store.local_playback_restriction(false))
    }

    pub(crate) fn refuse_local_playback(&self) -> bool {
        self.live()
            .and_then(|store| store.local_playback_restriction(true))
            .is_some()
    }

    /// A pending request blocks admission but leaves the grid offer visible.
    pub(crate) fn blocks_multiview_offer(&self) -> bool {
        self.live().is_some_and(|store| store.transport().remote)
    }

    pub(crate) fn has_pause_intent(&self) -> bool {
        self.live()
            .is_some_and(|store| store.paused_intent().is_some())
    }

    pub(crate) fn paused(&self, local_paused: impl FnOnce() -> bool) -> bool {
        self.live()
            .and_then(pause_override)
            .unwrap_or_else(local_paused)
    }

    /// The button tracks the same override and target as a transport toggle.
    pub(crate) fn can_toggle_pause(&self, local_paused: impl FnOnce() -> bool) -> bool {
        let target = !self.paused(local_paused);
        self.live()
            .is_none_or(|store| store.supports(Command::set_paused(target)))
    }

    /// A pending handoff can retain the intent and still return a local target.
    pub(crate) fn route_pause(
        &self,
        requested: Option<bool>,
        local_paused: impl FnOnce() -> bool,
        can_replay: impl FnOnce() -> bool,
    ) -> Option<bool> {
        let store = self.live();
        let paused = requested.unwrap_or_else(|| {
            if !store
                .is_some_and(|s| s.transport_owner() == Some(LocalPlaybackRestriction::Casting))
                && can_replay()
            {
                return false;
            }
            untracked(|| !self.paused(local_paused))
        });
        match store.map_or(PauseDisposition::Local, |s| s.set_paused(paused)) {
            PauseDisposition::Local | PauseDisposition::HeldAndLocal => Some(paused),
            PauseDisposition::Held | PauseDisposition::Remote => None,
        }
    }

    pub(crate) fn stop_if_casting(&self) -> bool {
        if let Some(store) = self.live()
            && store.transport_owner() == Some(LocalPlaybackRestriction::Casting)
        {
            store.stop();
            return true;
        }
        false
    }

    pub(crate) fn clear_interruption(&self) {
        if let Some(store) = self.live() {
            store.clear_interruption();
        }
    }
}
