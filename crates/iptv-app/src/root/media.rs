//! Root wiring for [`MediaStore`].

use std::rc::Rc;
use std::time::Duration;

use nsh_core::prelude::*;
use nsh_core::time::Instant;

use crate::Ui;
use crate::stores::media::{MediaHooks, MediaPort, MediaStore};
use crate::stores::window::WindowStores;

struct LiveMediaPort {
    epoch: Instant,
}

impl MediaPort for LiveMediaPort {
    fn now_ms(&self) -> u64 {
        nsh_core::time::now()
            .saturating_duration_since(self.epoch)
            .as_millis() as u64
    }

    fn schedule_timeout(&self, duration: Duration, on_fire: Box<dyn FnOnce()>) {
        let _task = set_timeout(duration, on_fire);
    }
}

fn store(owner: Owner) -> Option<MediaStore> {
    WindowStores::of(owner).media
}

/// Creates a window's [`MediaStore`] bound to its surface and audio-ownership hooks.
pub(crate) fn build_media_store(
    ui: Ui,
    surface: usize,
    epoch: nsh_core::time::Instant,
) -> MediaStore {
    let is_main = surface == 0;
    let hooks = MediaHooks {
        cast_volume: Rc::new(move |cmd| crate::root::cast::volume(ui.owner, cmd)),
        other_window_audible: Rc::new(move || {
            is_main && crate::root::player_windows::audible(ui.owner).is_some()
        }),
        listen_to_main: Rc::new(move || {
            if is_main {
                crate::root::player_windows::command(
                    ui.owner,
                    crate::root::player_windows::WindowCommand::ListenToMain,
                );
            }
        }),
        stop_playback: Rc::new(move || {
            crate::playback::player_keys::stop_playback(ui);
        }),
    };
    MediaStore::new(LiveMediaPort { epoch }, hooks)
}

pub(crate) fn volume_level(owner: Owner) -> u8 {
    store(owner).map_or(
        iptv_presentation::sound::Volume::default().level,
        MediaStore::volume_level,
    )
}

pub(crate) fn is_local_muted(owner: Owner) -> bool {
    store(owner).is_some_and(MediaStore::is_local_muted)
}

pub(crate) fn is_muted(owner: Owner) -> bool {
    store(owner).is_some_and(MediaStore::is_muted)
}

pub(crate) fn audible_volume(owner: Owner) -> u8 {
    store(owner).map_or(0, MediaStore::audible_volume)
}

pub(crate) fn delay_ms(owner: Owner) -> i32 {
    store(owner).map_or(0, MediaStore::delay_ms)
}

pub(crate) fn delay_ms_untracked(owner: Owner) -> i32 {
    store(owner).map_or(0, MediaStore::delay_ms_untracked)
}

pub(crate) fn set_delay_ms(owner: Owner, ms: i32) {
    if let Some(s) = store(owner) {
        s.set_delay_ms(ms);
    }
}

pub(crate) fn unmute_if_muted(owner: Owner) {
    if let Some(s) = store(owner) {
        s.unmute_if_muted();
    }
}

pub(crate) fn step_volume(owner: Owner, up: bool) {
    if let Some(s) = store(owner) {
        s.step_volume(up);
    }
}

pub(crate) fn toggle_mute(owner: Owner) {
    if let Some(s) = store(owner) {
        s.toggle_mute();
    }
}

pub(crate) fn set_volume(owner: Owner, level: i32) {
    if let Some(s) = store(owner) {
        s.set_volume(level);
    }
}

pub(crate) fn sleep_minutes_untracked(owner: Owner) -> Option<u32> {
    store(owner).and_then(MediaStore::sleep_minutes_untracked)
}

pub(crate) fn sleep_remaining_minutes(owner: Owner) -> Option<u64> {
    store(owner).and_then(MediaStore::sleep_remaining_minutes)
}

pub(crate) fn set_sleep(owner: Owner, minutes: Option<u32>) {
    if let Some(s) = store(owner) {
        s.set_sleep(minutes);
    }
}
