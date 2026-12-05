//! The question before a desktop quits during a capture (#275): quitting
//! stops the recording, so Patina asks first. On Windows and Linux it asks
//! when the main window is closed, so no recorder runs without a window;
//! on macOS the window closes and the recording goes on with the Dock icon,
//! and it asks on Quit. Stop and quit ends each capture as the viewer's
//! Stop does, keeping what was recorded, then quits; Keep recording leaves
//! everything as it was.

use iptv_nav::Action;
use nsh_core::prelude::*;

/// The question's answers, the focused one in the state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Choice {
    StopAndQuit,
    Keep,
}

/// Asks, the window shown and in front (on macOS it may be hidden).
pub(crate) fn open(owner: Owner) {
    super::show_main();
    crate::root::chrome::apply(
        owner,
        crate::root::chrome::ChromeCommand::SetQuitConfirm(Some(Choice::Keep)),
    );
}

pub(crate) fn is_open(owner: Owner) -> bool {
    crate::root::chrome::quit_confirm(owner).is_some()
}

/// Back keeps recording.
pub(crate) fn back(owner: Owner) -> bool {
    crate::root::chrome::apply(
        owner,
        crate::root::chrome::ChromeCommand::SetQuitConfirm(None),
    );
    true
}

pub(crate) fn choose(ui: nsh_core::prelude::Owner, choice: Choice) {
    crate::root::chrome::apply(ui, crate::root::chrome::ChromeCommand::SetQuitConfirm(None));
    if choice == Choice::StopAndQuit {
        super::stop_recordings_and_quit(ui);
    }
}

pub(crate) fn key(ui: nsh_core::prelude::Owner, action: Action) {
    match action {
        Action::MoveLeft | Action::MoveUp => crate::root::chrome::apply(
            ui,
            crate::root::chrome::ChromeCommand::SetQuitConfirm(Some(Choice::StopAndQuit)),
        ),
        Action::MoveRight | Action::MoveDown => crate::root::chrome::apply(
            ui,
            crate::root::chrome::ChromeCommand::SetQuitConfirm(Some(Choice::Keep)),
        ),
        Action::Select => {
            if let Some(choice) = crate::root::chrome::quit_confirm_untracked(ui) {
                choose(ui, choice);
            }
        }
        Action::Back => {
            back(ui);
        }
        _ => {}
    }
}
