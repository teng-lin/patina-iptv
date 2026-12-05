//! Root wiring for [`PlayBarStore`].

use iptv_presentation::play_bar::Control;
use nsh_core::prelude::*;
use nsh_core::time::Instant;

use crate::shell::ports::play_bar::LivePlayBarPort;
pub(crate) use crate::stores::play_bar::PlayBarCommand;
use crate::stores::play_bar::PlayBarStore;
use crate::stores::window::WindowStores;

fn store(owner: Owner) -> Option<PlayBarStore> {
    WindowStores::of(owner).play_bar
}

/// Creates a window's [`PlayBarStore`].
pub(crate) fn build_play_bar_store(owner: Owner, epoch: Instant) -> PlayBarStore {
    owner.run(|| PlayBarStore::new(LivePlayBarPort::new(epoch)))
}

pub(crate) fn shown(owner: Owner) -> bool {
    store(owner).is_some_and(PlayBarStore::shown)
}

pub(crate) fn shown_untracked(owner: Owner) -> bool {
    store(owner).is_some_and(PlayBarStore::shown_untracked)
}

pub(crate) fn holding_untracked(owner: Owner) -> bool {
    store(owner).is_some_and(PlayBarStore::holding_untracked)
}

pub(crate) fn focus(owner: Owner) -> Option<Control> {
    store(owner).and_then(PlayBarStore::focus)
}

pub(crate) fn focus_untracked(owner: Owner) -> Option<Control> {
    store(owner).and_then(PlayBarStore::focus_untracked)
}

pub(crate) fn size(owner: Owner) -> Option<Size<Points>> {
    store(owner).and_then(PlayBarStore::size)
}

pub(crate) fn set_size(owner: Owner, size: Option<Size<Points>>) {
    if let Some(s) = store(owner) {
        s.set_size(size);
    }
}

pub(crate) fn clear_size_if_live(owner: Owner) {
    if let Some(s) = store(owner) {
        s.clear_size_if_live();
    }
}

pub(crate) fn hide(owner: Owner) {
    if let Some(s) = store(owner) {
        s.hide();
    }
}

pub(crate) fn command(owner: Owner, cmd: PlayBarCommand) {
    if let Some(s) = store(owner) {
        s.command(cmd);
    }
}
