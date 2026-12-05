//! Per-window external-player handoff state store.
//!
//! Owns the active external-player transport session, pending parental handoff
//! target, and monotonic request ticket. Installed on the main window only;
//! secondary desktop player windows never hand off to external players.

use iptv_core::parental::Target;
use iptv_guide::playback::ResolutionAuthority;
use iptv_presentation::external_player::{Handoff, State};
use nsh_core::prelude::{Memo, Signal, Stored, computed, signal, stored, untracked};

use crate::host;

/// Active external-player transport handle paired with its authorization context.
#[derive(Clone)]
pub(crate) struct ExternalTransport {
    pub(crate) authority: ResolutionAuthority,
    pub(crate) group: String,
    pub(crate) session: host::ExternalSession,
}

/// Active external-player handoff paired with its live transport session.
#[derive(Clone)]
pub(crate) struct ActiveExternal {
    pub(crate) handoff: Handoff,
    pub(crate) transport: ExternalTransport,
}

/// Main-window external-player handoff state.
#[derive(Clone, Copy)]
pub(crate) struct ExternalPlayerStore {
    state: Signal<State>,
    request: Memo<u64>,
    session: Stored<Option<ExternalTransport>>,
}

impl ExternalPlayerStore {
    pub(crate) fn new() -> Self {
        let state = signal(State::default());
        Self {
            state,
            request: computed(move || state.with(State::request)),
            session: stored(None),
        }
    }

    #[cfg(test)]
    pub(crate) fn request(&self) -> u64 {
        self.request.get()
    }

    pub(crate) fn request_untracked(&self) -> u64 {
        self.request.get_untracked()
    }

    pub(crate) fn active(&self) -> Option<ActiveExternal> {
        let handoff = self.state.with_untracked(|state| state.active().cloned())?;
        let transport = self.session.get()?;
        Some(ActiveExternal { handoff, transport })
    }

    pub(crate) fn activate(&self, handoff: Handoff, transport: ExternalTransport) -> bool {
        if self.request.get_untracked() != handoff.ticket {
            return false;
        }
        self.session.replace(Some(transport));
        self.state.update(|state| state.activate(handoff));
        true
    }

    pub(crate) fn is_active(&self, ticket: u64) -> bool {
        self.state.with_untracked(|state| state.is_active(ticket))
    }

    pub(crate) fn clear_active(&self, ticket: u64) -> bool {
        if !self.is_active(ticket) {
            return false;
        }
        self.session.replace(None);
        self.state.update(|state| state.clear_active(ticket));
        true
    }

    pub(crate) fn pending_target(&self) -> Option<Target> {
        self.state
            .with_untracked(|state| state.pending_target().cloned())
    }

    pub(crate) fn mark_pending(&self, ticket: u64, target: Target) {
        self.state
            .update(|state| state.mark_pending(ticket, target));
    }

    /// Clears a pending handoff target if present. Safe to call during `Drop`
    /// after the owning NSH scope has been disposed.
    pub(crate) fn clear_pending(&self, ticket: Option<u64>) -> Option<Target> {
        let mut state = untracked(|| self.state.try_get())?;
        let target = state.clear_pending(ticket)?;
        self.state.set(state);
        Some(target)
    }

    pub(crate) fn supersede(&self) {
        self.state.update(State::supersede);
    }

    pub(crate) fn is_playing(&self) -> bool {
        self.session.with(|transport| {
            transport
                .as_ref()
                .is_some_and(|transport| transport.session.is_open())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_core::element::create_root;

    #[test]
    fn supersede_bumps_request_and_clear_pending_is_safe_after_disposal() {
        let rt = nsh_core::element::Runtime::default();
        let _entered = rt.enter();
        let (owner, store) = create_root(|| {
            let store = ExternalPlayerStore::new();
            let initial = store.request_untracked();
            store.supersede();
            let ticket = store.request_untracked();
            assert_eq!(ticket, initial + 1);
            let target = Target::live(1, "ch-1");
            store.mark_pending(ticket, target.clone());
            assert_eq!(store.pending_target(), Some(target.clone()));
            assert_eq!(store.clear_pending(Some(ticket)), Some(target));
            assert_eq!(store.pending_target(), None);
            store
        });
        owner.dispose();
        assert_eq!(store.clear_pending(None), None);
    }
}
