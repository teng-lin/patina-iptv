//! Root coordinator for [`ExternalPlayerStore`].

use iptv_core::parental::Target;
use iptv_presentation::external_player::Handoff;
use nsh_core::prelude::Owner;

pub(crate) use crate::stores::external_player::{
    ActiveExternal, ExternalPlayerStore, ExternalTransport,
};
use crate::stores::window::WindowSet;

pub(crate) fn build_external_player_store() -> ExternalPlayerStore {
    ExternalPlayerStore::new()
}

fn store(owner: Owner) -> Option<ExternalPlayerStore> {
    owner
        .run(WindowSet::lookup)
        .regular(|main| main.external_player)
}

#[cfg(test)]
pub(crate) fn request(owner: Owner) -> u64 {
    store(owner).map_or(0, |s| s.request())
}

pub(crate) fn request_untracked(owner: Owner) -> u64 {
    store(owner).map_or(0, |s| s.request_untracked())
}

pub(crate) fn active(owner: Owner) -> Option<ActiveExternal> {
    store(owner).and_then(|s| s.active())
}

pub(crate) fn activate(owner: Owner, handoff: Handoff, transport: ExternalTransport) -> bool {
    store(owner).is_some_and(|s| s.activate(handoff, transport))
}

pub(crate) fn is_active(owner: Owner, ticket: u64) -> bool {
    store(owner).is_some_and(|s| s.is_active(ticket))
}

pub(crate) fn clear_active(owner: Owner, ticket: u64) -> bool {
    store(owner).is_some_and(|s| s.clear_active(ticket))
}

pub(crate) fn pending_target(owner: Owner) -> Option<Target> {
    store(owner).and_then(|s| s.pending_target())
}

pub(crate) fn mark_pending(owner: Owner, ticket: u64, target: Target) {
    if let Some(store) = store(owner) {
        store.mark_pending(ticket, target);
    }
}

pub(crate) fn clear_pending(owner: Owner, ticket: Option<u64>) -> Option<Target> {
    store(owner).and_then(|s| s.clear_pending(ticket))
}

pub(crate) fn supersede(owner: Owner) {
    if let Some(store) = store(owner) {
        store.supersede();
    }
}

pub(crate) fn is_playing(owner: Owner) -> bool {
    store(owner).is_some_and(|s| s.is_playing())
}
