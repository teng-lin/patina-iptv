//! Multiview by pointer (desktop mouse, tablet touch): taps on tiles and
//! on the menu's items, a tap beside the menu, a long press, and the
//! pointer chrome's toolbar and tile buttons (`multiview_view/chrome.rs`).

use super::apply_step;
use crate::root::multiview::MultiviewStep;
use crate::{Ui, ViewMode};

/// A tap (or click) on tile `index`; it also shows the pointer chrome.
pub fn tap(ui: Ui, index: usize) {
    ui.touched();
    show_chrome(ui);
    apply_step(ui, MultiviewStep::Tap(index));
}

/// A long press on tile `index`: enlarges or reduces it.
pub fn long_press(ui: Ui, index: usize) {
    ui.touched();
    apply_step(ui, MultiviewStep::ToggleEnlarge(index));
}

/// A tap on item `index` of the open dialog.
pub fn choose(ui: Ui, index: usize) {
    ui.touched();
    apply_step(ui, MultiviewStep::Choose(index));
}

/// The toolbar's Add screen.
pub fn add(ui: Ui) {
    ui.touched();
    apply_step(ui, MultiviewStep::Add);
}

/// The toolbar's Exit multiview: the active tile full screen.
pub fn exit(ui: Ui) {
    ui.touched();
    apply_step(ui, MultiviewStep::Exit);
}

/// A tile's remove button.
pub fn remove(ui: Ui, index: usize) {
    ui.touched();
    used_chrome(ui);
    apply_step(ui, MultiviewStep::RemoveTile(index));
}

/// A tile's Listen to this button: its sound plays, the others' not.
pub fn listen(ui: Ui, index: usize) {
    ui.touched();
    used_chrome(ui);
    apply_step(ui, MultiviewStep::Listen(index));
}

/// A tile's enlarge (or reduce) button.
pub fn toggle_enlarge(ui: Ui, index: usize) {
    used_chrome(ui);
    long_press(ui, index);
}

/// Whether the pointer chrome (toolbar, tile buttons) shows: the grid
/// with nothing over it, a pointer that moved or tapped lately.
pub fn chrome_shows(ui: Ui) -> bool {
    crate::root::chrome::mode(ui.owner) == ViewMode::Fullscreen
        && !ui.keys_shown()
        && crate::root::play_bar::shown(ui.owner)
        && crate::playback::play_bar::pointer_available()
        && crate::root::multiview::state(ui.owner)
            .is_some_and(|m| m.detour().is_none() && m.dialog().is_none() && m.pick().is_none())
}

/// A tap on a tile shows the chrome (a tablet has no moving pointer).
fn show_chrome(ui: Ui) {
    if crate::playback::play_bar::pointer_available() {
        crate::playback::play_bar::pointer_moved(ui);
    }
}

/// A button of the chrome acted: it stays a while longer.
fn used_chrome(ui: Ui) {
    crate::playback::play_bar::used(ui);
}

/// A tap beside the tiles while the menu (or the warning) is open: it
/// closes; `false` with nothing open.
pub fn dismiss(ui: Ui) -> bool {
    let open =
        crate::root::multiview::state_untracked(ui.owner).is_some_and(|m| m.dialog().is_some());
    if open {
        ui.touched();
        apply_step(ui, MultiviewStep::Tap(usize::MAX));
    }
    open
}
