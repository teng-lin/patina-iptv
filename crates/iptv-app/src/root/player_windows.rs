//! Root wiring for [`PlayerWindowsStore`].

use iptv_presentation::heard::{Heard, Player};
use iptv_presentation::playback_windows::{Session, SessionId};
use nsh_core::prelude::*;

use crate::stores::player_windows::PlayerWindowsStore;
pub(crate) use crate::stores::player_windows::{WindowCommand, WindowEnd};
use crate::stores::window::WindowSet;

fn store(owner: Owner) -> Option<PlayerWindowsStore> {
    owner.run(WindowSet::lookup).player_windows()
}

/// Creates the shared [`PlayerWindowsStore`] for a main window and its secondary windows.
pub(crate) fn build_player_windows_store() -> PlayerWindowsStore {
    PlayerWindowsStore::new()
}

pub(crate) fn subscribe(owner: Owner) {
    if let Some(s) = store(owner) {
        s.subscribe();
    }
}

pub(crate) fn any_open(owner: Owner) -> bool {
    store(owner).is_some_and(PlayerWindowsStore::any_open)
}

pub(crate) fn session_count(owner: Owner) -> usize {
    store(owner).map_or(0, PlayerWindowsStore::session_count)
}

pub(crate) fn sessions(owner: Owner) -> Vec<Session<String>> {
    store(owner).map_or_else(Vec::new, PlayerWindowsStore::sessions)
}

pub(crate) fn sessions_untracked(owner: Owner) -> Vec<Session<String>> {
    store(owner).map_or_else(Vec::new, PlayerWindowsStore::sessions_untracked)
}

pub(crate) fn on_surface(owner: Owner, surface: usize) -> Option<Session<String>> {
    store(owner).and_then(|s| s.on_surface(surface))
}

pub(crate) fn on_surface_untracked(owner: Owner, surface: usize) -> Option<Session<String>> {
    store(owner).and_then(|s| s.on_surface_untracked(surface))
}

/// Whether `player`'s sound is on (reactive): the sound owner's answer, the
/// only one.
pub(crate) fn is_on(owner: Owner, player: Player) -> bool {
    store(owner).is_some_and(|s| s.heard().is_on(player))
}

/// Whether `player` is the only one with its sound on (reactive).
pub(crate) fn heard_alone(owner: Owner, player: Player) -> bool {
    store(owner).is_some_and(|s| s.heard().alone(player))
}

/// The sound owner's state, for a step to read.
pub(crate) fn heard_untracked(owner: Owner) -> Heard<Player> {
    store(owner).map_or_else(|| Heard::new(Player::Main), |s| untracked(|| s.heard()))
}

/// Takes over the sound owner's state a step changed.
pub(crate) fn set_heard(owner: Owner, heard: Heard<Player>) {
    if let Some(s) = store(owner) {
        s.set_heard(heard);
    }
}

/// Whether the window `id` plays (a stopped one has no sound).
pub(crate) fn window_plays(owner: Owner, id: SessionId) -> bool {
    sessions_untracked(owner)
        .iter()
        .any(|s| s.id == id && s.playing)
}

pub(crate) fn is_playing_channel(owner: Owner, key: &str) -> bool {
    store(owner).is_some_and(|s| s.is_playing_channel(key))
}

pub(crate) fn is_playing_channel_untracked(owner: Owner, key: &str) -> bool {
    store(owner).is_some_and(|s| s.is_playing_channel_untracked(key))
}

pub(crate) fn admit_auxiliary(owner: Owner, key: String, start: impl FnOnce(usize) -> bool) {
    if let Some(s) = store(owner) {
        s.admit_auxiliary(key, start);
    }
}

pub(crate) fn awaiting_pin(owner: Owner, id: SessionId) -> bool {
    store(owner).is_some_and(|s| s.awaiting_pin(id))
}

pub(crate) fn take_rollback(owner: Owner, id: SessionId) -> bool {
    store(owner).is_some_and(|s| s.take_rollback(id))
}

pub(crate) fn command(owner: Owner, cmd: WindowCommand) {
    if let Some(s) = store(owner) {
        s.command(cmd);
    }
}

/// Ends a secondary player window after handing its sound back using the
/// caller's live tile/main facts (`root::media::end_window` owns that handoff).
/// Missing `PlayerWindowsStore` short-circuits before evaluating `fallback` or
/// `present`.
pub(super) fn end_window(
    owner: Owner,
    id: SessionId,
    end: WindowEnd,
    fallback: impl FnOnce() -> Player,
    present: &dyn Fn(Player) -> bool,
) {
    if let Some(s) = store(owner) {
        s.end_window(id, end, fallback(), present);
    }
}
