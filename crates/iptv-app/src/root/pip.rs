//! Root wiring for [`PipStore`].

use std::rc::Rc;

use iptv_presentation::capabilities;
use iptv_presentation::pip::{Change, OnLeave};
use iptv_presentation::pip_window::Exit;
use nsh_core::prelude::*;

use crate::stores::pip::{PipHooks, PipStore};
use crate::stores::window::WindowStores;

fn store(owner: Owner) -> Option<PipStore> {
    WindowStores::of(owner).pip
}

/// Creates a window's [`PipStore`].
pub(crate) fn build_pip_store(owner: Owner, is_main_window: bool) -> PipStore {
    PipStore::new(
        is_main_window,
        PipHooks {
            now_ms: Rc::new(move || crate::root::shared::now_ms(owner)),
            paused: Rc::new(move || crate::root::player::paused(owner)),
            video_size: Rc::new(move || {
                crate::root::player::try_player(owner).and_then(|p| p.main().size.get())
            }),
            listen_choice: Rc::new(move || crate::wiring::listen::choice(owner)),
            listen_heard: Rc::new(move || crate::wiring::listen::heard(owner)),
            listen_sounding: Rc::new(move || crate::wiring::listen::sounding(owner)),
            listen_select: Rc::new(move || crate::wiring::listen::listen(owner)),
            toggle_paused: Rc::new(move || {
                crate::root::player::command(
                    owner,
                    crate::root::player::PlayerCommand::TogglePaused,
                );
            }),
            zap: Rc::new(move |delta| crate::playback::player_keys::zap(owner, delta)),
            exit_back_to_app: Rc::new(move || {
                crate::playback::pip::exit(owner, Exit::BackToApp);
            }),
            exit_close: Rc::new(move || {
                crate::playback::pip::exit(owner, Exit::Close);
            }),
        },
    )
}

pub(crate) fn in_window(owner: Owner) -> bool {
    store(owner).is_some_and(PipStore::in_window)
}

pub(crate) fn in_window_untracked(owner: Owner) -> bool {
    store(owner).is_some_and(PipStore::in_window_untracked)
}

pub(crate) fn active(owner: Owner) -> bool {
    store(owner).is_some_and(PipStore::active)
}

pub(crate) fn beside_app(owner: Owner, is_ipad: bool) -> bool {
    store(owner).is_some_and(|s| s.beside_app(is_ipad))
}

pub(crate) fn ui_shown(owner: Owner) -> bool {
    store(owner).is_none_or(PipStore::ui_shown)
}

pub(crate) fn supported(owner: Owner) -> bool {
    store(owner).is_some_and(PipStore::supported)
}

pub(crate) fn offered_in_strip(owner: Owner) -> bool {
    store(owner).is_some_and(PipStore::offered_in_strip)
}

pub(crate) fn can_enter(owner: Owner, playing: bool) -> bool {
    store(owner).is_some_and(|s| s.can_enter(playing))
}

pub(crate) fn disabled_reason(owner: Owner, playing: bool) -> Option<capabilities::Reason> {
    store(owner).and_then(|s| s.disabled_reason(playing))
}

pub(crate) fn disabled_reason_untracked(
    owner: Owner,
    playing: bool,
) -> Option<capabilities::Reason> {
    store(owner).and_then(|s| s.disabled_reason_untracked(playing))
}

pub(crate) fn prop(owner: Owner, on_leave: OnLeave, playing: bool) -> (bool, u64) {
    store(owner).map_or((false, 0), |s| s.prop(on_leave, playing))
}

pub(crate) fn configure_desktop(owner: Owner) {
    if let Some(s) = store(owner) {
        s.configure_desktop();
    }
}

pub(crate) fn configure_unsupported(owner: Owner) {
    if let Some(s) = store(owner) {
        s.configure_unsupported();
    }
}

pub(crate) fn request(owner: Owner, playing: bool) -> bool {
    store(owner).is_some_and(|s| s.request(playing))
}

pub(crate) fn apply_report(
    owner: Owner,
    supported: bool,
    tv: bool,
    active: bool,
) -> Option<(Change, bool)> {
    store(owner).and_then(|s| s.apply_report(supported, tv, active))
}
