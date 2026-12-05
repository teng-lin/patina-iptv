//! Root wiring for [`PanelsStore`].

use std::time::Duration;

use iptv_presentation::panels::{Panels, Pick, Shown};
use iptv_search::ChannelId;
use nsh_core::prelude::*;
use nsh_core::time::Instant;

pub(crate) use crate::stores::panels::{PanelCommand, SwipePreview};
use crate::stores::panels::{PanelsPort, PanelsStore};
use crate::stores::window::WindowStores;

struct LivePanelsPort {
    epoch: Instant,
}

impl PanelsPort for LivePanelsPort {
    fn now_ms(&self) -> u64 {
        nsh_core::time::now()
            .saturating_duration_since(self.epoch)
            .as_millis() as u64
    }

    fn assistive(&self) -> bool {
        crate::wiring::device::assistive()
    }

    fn schedule_at(&self, at_ms: u64, on_fire: Box<dyn FnOnce()>) {
        let target = self.epoch + Duration::from_millis(at_ms);
        drop(spawn(async move {
            timer_until(target).await;
            on_fire();
        }));
    }
}

fn store(owner: Owner) -> Option<PanelsStore> {
    WindowStores::of(owner).panels
}

/// Creates and binds a window's [`PanelsStore`].
pub(crate) fn build_panels_store(epoch: Instant) -> PanelsStore {
    let store = PanelsStore::new(LivePanelsPort { epoch });
    store.bind_auto_hide();
    store
}

pub(crate) fn shown(owner: Owner) -> Shown {
    store(owner).map_or(Shown::Hidden, PanelsStore::shown)
}

pub(crate) fn shown_untracked(owner: Owner) -> Shown {
    store(owner).map_or(Shown::Hidden, PanelsStore::shown_untracked)
}

pub(crate) fn captures_input(owner: Owner) -> bool {
    store(owner).is_some_and(PanelsStore::captures_input)
}

pub(crate) fn snapshot(owner: Owner) -> Panels {
    store(owner).map_or_else(Panels::default, PanelsStore::panels_snapshot)
}

pub(crate) fn snapshot_untracked(owner: Owner) -> Panels {
    store(owner).map_or_else(Panels::default, PanelsStore::panels_snapshot_untracked)
}

pub(crate) fn command(owner: Owner, cmd: PanelCommand) {
    if let Some(s) = store(owner) {
        s.command(cmd);
    }
}

pub(crate) fn select(owner: Owner) -> Pick {
    store(owner).map_or(Pick::Nothing, PanelsStore::select)
}

pub(crate) fn offer_controls(owner: Owner, shown: &[iptv_presentation::panels::Control]) {
    if let Some(s) = store(owner) {
        s.offer_controls(shown);
    }
}

pub(crate) fn swipe_preview(owner: Owner) -> Option<SwipePreview> {
    store(owner).and_then(PanelsStore::swipe_preview)
}

pub(crate) fn set_swipe(owner: Owner, preview: Option<SwipePreview>) {
    if let Some(s) = store(owner) {
        s.set_swipe(preview);
    }
}

pub(crate) fn clear_swipe(owner: Owner) {
    if let Some(s) = store(owner) {
        s.clear_swipe();
    }
}

pub(crate) fn channel_number_active(owner: Owner) -> bool {
    store(owner).is_some_and(PanelsStore::channel_number_active)
}

pub(crate) fn channel_number_digits(owner: Owner) -> String {
    store(owner).map_or_else(String::new, PanelsStore::channel_number_digits)
}

pub(crate) fn push_digit(
    owner: Owner,
    digit: u8,
    timeout_ms: u64,
    resolve: impl FnOnce(u32) -> Option<ChannelId>,
) {
    if let Some(s) = store(owner) {
        s.push_digit(digit, timeout_ms, resolve);
    }
}

pub(crate) fn backspace_digit(
    owner: Owner,
    timeout_ms: u64,
    resolve: impl FnOnce(u32) -> Option<ChannelId>,
) {
    if let Some(s) = store(owner) {
        s.backspace_digit(timeout_ms, resolve);
    }
}

pub(crate) fn expire_channel_number(owner: Owner) -> Option<ChannelId> {
    store(owner).and_then(PanelsStore::expire_channel_number)
}

pub(crate) fn take_channel_number(owner: Owner) -> Option<ChannelId> {
    store(owner).and_then(PanelsStore::take_channel_number)
}

/// What just started playing over full-screen video: the banner for
/// a live channel, the card with its seek bar for a replay.
pub(crate) fn show_playing(owner: Owner) {
    let live = crate::root::player::playback_untracked(owner) == crate::Playback::Live
        && !crate::playback::on_demand::active(owner);
    command(
        owner,
        if live {
            PanelCommand::ShowBanner
        } else {
            PanelCommand::ShowInfo
        },
    );
}
