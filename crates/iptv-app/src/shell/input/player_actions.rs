//! Transport, auxiliary windows, player controls, and the guide preview.
use nsh_core::prelude::Owner;

use super::{Action, Move, Pane, Press, RemoteKey, ViewMode};

pub(super) fn transport(ui: Owner, key: RemoteKey, press: Press, action: Action) -> bool {
    // Transport keys control the owned receiver even while its destination
    // picker or another overlay has focus.
    if crate::root::player::surface(ui) == 0
        && nsh_core::prelude::untracked(|| crate::root::cast::is_remote(ui))
        && action == Action::PlayPause
    {
        crate::playback::player_keys::play_pause(ui, key, press);
        return true;
    }
    if action == Action::Stop
        && crate::root::player::surface(ui) == 0
        && nsh_core::prelude::untracked(|| {
            crate::root::cast::is_remote(ui) || crate::root::cast::is_busy(ui)
        })
    {
        crate::playback::player_keys::stop_playback(ui);
        return true;
    }
    if action == Action::Stop
        && crate::root::player::surface(ui) == 0
        && crate::playback::external_player::is_playing(ui)
    {
        crate::playback::player_keys::stop_playback(ui);
        return true;
    }
    false
}

pub(super) fn auxiliary(ui: Owner, action: Action) -> bool {
    // A player window's guide is its own (Stop, the guide and search work
    // as in the main window; search plays live TV only there). Recording
    // is the main window's.
    crate::root::player::surface(ui) != 0 && action == Action::Record
}

pub(super) fn preview(
    ui: Owner,
    key: RemoteKey,
    press: Press,
    action: Action,
    repeat: bool,
) -> bool {
    let mv = |m: Move| crate::guide::lists::navigate(ui, m);
    // The preview owns focus, not the guide row left underneath it. Keep
    // program/list commands from acting on a different channel.
    if crate::root::chrome::mode(ui) == ViewMode::Guide
        && crate::root::guide::focus_pane(ui) == Pane::Preview
    {
        match action {
            Action::MoveUp => mv(Move::Up),
            Action::MoveDown => mv(Move::Down),
            Action::MoveLeft => mv(Move::Left),
            Action::MoveRight => mv(Move::Right),
            Action::Select | Action::ReturnToPlayer => crate::guide::lists::ok(ui),
            Action::ShowMenu | Action::ShowControls
                if crate::root::player::playing(ui).is_some()
                    || crate::playback::on_demand::active(ui) =>
            {
                crate::root::chrome::apply(
                    ui,
                    crate::root::chrome::ChromeCommand::ApplyMode(
                        crate::kit::mode::Action::EnterFullscreen,
                    ),
                );
                crate::playback::play_bar::remote(ui);
            }
            Action::Back => {
                crate::shell::back::go_back(ui);
            }
            Action::PlayPause | Action::Stop => {
                crate::playback::player_keys::apply(ui, key, press, action, repeat);
            }
            _ => {}
        }
        return true;
    }
    false
}

pub(super) fn controls(
    ui: Owner,
    key: RemoteKey,
    press: Press,
    action: Action,
    repeat: bool,
) -> bool {
    crate::playback::play_bar::key(ui, key, action, repeat)
        || crate::playback::player_keys::apply(ui, key, press, action, repeat)
}
