//! Cross-feature root coordinator for Cast, AirPlay, and receiver pairing.

use std::rc::Rc;

use iptv_core::cast::{Command, Receiver};
use iptv_nav::Action;
use nsh_core::prelude::*;

use crate::Ui;
use crate::stores::cast::{CastChooserAction, CastHooks, CastStore, PairingAction};
use crate::stores::window::WindowStores;
use crate::wiring::navigation::ChooserKind;

fn store(owner: Owner) -> Option<CastStore> {
    WindowStores::of(owner).cast
}

pub(crate) fn airplay_ports() -> (u16, u16) {
    crate::shell::ports::cast::airplay_ports()
}

pub(crate) fn is_remote(owner: Owner) -> bool {
    store(owner).is_some_and(|s| s.is_remote())
}

pub(crate) fn is_busy(owner: Owner) -> bool {
    store(owner).is_some_and(|s| s.is_busy())
}

pub(crate) fn paused_intent(owner: Owner) -> Option<bool> {
    store(owner).and_then(|s| s.paused_intent())
}

pub(crate) fn picker_open(owner: Owner) -> bool {
    store(owner).is_some_and(|s| s.picker_open())
}

pub(crate) fn pairing_open(owner: Owner) -> bool {
    store(owner).is_some_and(|s| s.pairing_open())
}

pub(crate) fn available(owner: Owner) -> bool {
    store(owner).is_some_and(|s| s.available())
}

pub(crate) fn airplay_beside_cast(owner: Owner) -> bool {
    store(owner).is_some_and(|s| s.airplay_beside_cast())
}

pub(crate) fn airplay_in_use(owner: Owner) -> bool {
    store(owner).is_some_and(|s| s.airplay_in_use())
}

pub(crate) fn airplay_offered(owner: Owner) -> bool {
    store(owner).is_some_and(|s| s.airplay_offered())
}

pub(crate) fn supports(owner: Owner, command: Command) -> bool {
    store(owner).is_none_or(|s| s.supports(command))
}

pub(crate) fn destination_selected(owner: Owner, value: &str) -> bool {
    store(owner).is_some_and(|s| s.destination_selected(value))
}

pub(crate) fn local_blocked(owner: Owner) -> bool {
    store(owner).is_some_and(|s| s.local_blocked())
}

pub(crate) fn paused(owner: Owner) -> bool {
    paused_intent(owner).unwrap_or_else(|| crate::root::player::paused(owner))
}

pub(crate) fn paused_now(owner: Owner) -> bool {
    untracked(|| paused_intent(owner))
        .unwrap_or_else(|| crate::root::player::paused_untracked(owner))
}

pub(crate) fn hold_paused(owner: Owner, paused: bool) -> bool {
    store(owner).is_some_and(|s| s.hold_paused(paused))
}

pub(crate) fn open(owner: Owner) {
    if let Some(s) = store(owner) {
        s.open();
    }
}

pub(crate) fn play_here(owner: Owner) {
    if let Some(s) = store(owner) {
        s.play_here();
    }
}

pub(crate) fn select(owner: Owner, receiver: Receiver) {
    if let Some(s) = store(owner) {
        s.select(receiver);
    }
}

pub(crate) fn select_airplay(owner: Owner) {
    if let Some(s) = store(owner) {
        s.select_airplay();
    }
}

pub(crate) fn bump_airplay_menu(owner: Owner) {
    if let Some(s) = store(owner) {
        s.bump_airplay_menu();
    }
}

pub(crate) fn change(owner: Owner, channel: usize) -> bool {
    store(owner).is_some_and(|s| s.change(channel))
}

pub(crate) fn set_paused(owner: Owner, paused: bool) {
    if let Some(s) = store(owner) {
        s.set_paused(paused);
    }
}

pub(crate) fn stop(owner: Owner) {
    if let Some(s) = store(owner) {
        s.stop();
    }
}

pub(crate) fn volume(owner: Owner, command: Command) -> bool {
    store(owner).is_some_and(|s| s.volume(command))
}

pub(crate) fn pairing_key(owner: Owner, action: Action) {
    if let Some(s) = store(owner) {
        s.pairing_action(PairingAction::Key(action));
    }
}

pub(crate) fn close_pairing(owner: Owner) {
    if let Some(s) = store(owner) {
        s.pairing_action(PairingAction::Close);
    }
}

pub(crate) fn show_airplay_setup(owner: Owner) {
    if let Some(s) = store(owner) {
        s.pairing_action(PairingAction::ShowAirPlaySetup);
    }
}

pub(crate) fn airplay_overlay(owner: Owner, size: f32) -> View {
    match store(owner) {
        Some(s) => crate::screens::airplay::overlay(s, size),
        None => view(),
    }
}

pub(crate) fn airplay_picker(ui: Ui, touch: crate::kit::facts::TouchHook) -> View {
    let Some(s) = store(ui.owner) else {
        return view();
    };
    let is_main_non_pip =
        crate::root::player::surface(ui.owner) == 0 && !crate::root::pip::in_window(ui.owner);
    crate::screens::airplay::picker(
        s,
        is_main_non_pip,
        move || crate::playback::play_bar::shows(ui),
        touch,
    )
}

pub(crate) fn hooks(ui: Ui) -> CastHooks {
    CastHooks {
        can_cast_playback: Rc::new(move || {
            crate::root::player::facts(ui.owner).is_some_and(|facts| {
                facts.can_cast_live(
                    crate::root::pip::in_window(ui.owner),
                    crate::root::multiview::is_open(ui.owner),
                )
            })
        }),
        playing_channel: Rc::new(move || {
            crate::root::player::facts(ui.owner).and_then(|f| f.playing_channel())
        }),
        main_channel_key: Rc::new(move || {
            crate::root::player::facts(ui.owner).and_then(|f| f.main_stream_key())
        }),
        is_paused: Rc::new(move || {
            crate::root::player::facts(ui.owner).is_some_and(|f| f.is_paused())
        }),
        handoff_stop_local: Rc::new(move |target| {
            crate::root::live_tune::cast_stop_local(ui, target);
        }),
        handoff_remote_active: Rc::new(move |key, channel, paused| {
            crate::root::live_tune::cast_remote_active(ui, key, channel, paused);
        }),
        handoff_set_paused: Rc::new(move |paused, local_player| {
            crate::root::live_tune::cast_set_paused(ui, paused, local_player);
        }),
        handoff_end: Rc::new(move |return_channel, restore_paused| {
            crate::root::live_tune::cast_end(ui, return_channel, restore_paused);
        }),
        live_target: Rc::new(move |channel| crate::root::live_tune::live_target(ui.owner, channel)),
        is_cast_chooser_open: Rc::new(move || {
            crate::root::chooser::open_kind_untracked(ui.owner) == Some(ChooserKind::Cast)
        }),
        chooser: Rc::new(move |action| match action {
            CastChooserAction::ShowReceivers(receivers) => {
                crate::root::chooser::show_receivers(ui.owner, receivers);
            }
            CastChooserAction::OpenAirPlay => {
                crate::root::chooser::open(ui.owner, ChooserKind::AirPlay);
            }
            CastChooserAction::OpenCastEnded => {
                crate::root::chooser::open(ui.owner, ChooserKind::CastEnded);
            }
            CastChooserAction::CloseIfCastOrAirPlay => {
                crate::root::chooser::close_if_cast_or_airplay(ui.owner);
            }
            CastChooserAction::CloseIfCastOrEnded => {
                crate::root::chooser::close_if_cast_or_ended(ui.owner);
            }
            CastChooserAction::Close => crate::root::chooser::close(ui.owner),
        }),
    }
}
