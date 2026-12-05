//! Which player is heard (#135): exactly one at a time, chosen with a
//! visible Listen to this and never moved by focus. The state is the
//! core's: multiview's heard tile (`iptv_core::multiview`) and the
//! desktop's player windows (`iptv_presentation::playback_windows`); this says
//! what a player shows and acts on its Listen to this.
//!
//! While several players play at once ([`choice`]) each shows whether it
//! is heard: multiview's tiles a speaker or a muted badge
//! (`multiview_view.rs`), a player window its title ("· muted") and its
//! play bar, a compact picture-in-picture window (whose title is fixed) a
//! badge in its corner (`desktop/pip_window.rs`). Every one not heard
//! offers Listen to this: a tile's menu and its pointer button, a
//! window's play bar or compact controls, the main player's play bar.

use nsh_core::prelude::*;

/// Several players play at once: which one is heard shows, and the ones
/// not heard offer Listen to this. A detour (one tile full screen) shows
/// one player only.
pub fn choice(owner: Owner) -> bool {
    crate::root::multiview::state(owner)
        .is_some_and(|m| m.detour().is_none() && m.tiles().len() > 1)
        || crate::root::player_windows::any_open(owner)
}

/// Whether `ui`'s own player (the main one, or a window's) is the heard
/// one, its own Mute aside.
pub fn heard(ui: nsh_core::prelude::Owner) -> bool {
    crate::playback::multiview::audible(ui, crate::root::player::surface(ui))
}

/// Whether `ui`'s own player sounds: heard and not muted by its Mute.
pub fn sounding(ui: nsh_core::prelude::Owner) -> bool {
    match crate::root::player::surface(ui) {
        0 => heard(ui) && !crate::root::media::is_muted(ui),
        surface => crate::root::player_windows::is_surface_sounding(ui, surface),
    }
}

/// Listen to this on `ui`'s own player (a window's, or the main one): its
/// sound plays, every other player's is muted.
pub fn listen(ui: nsh_core::prelude::Owner) {
    let surface = crate::root::player::surface(ui);
    log::info!("iptv sound: listening to surface {surface}");
    crate::root::chrome::touched(ui);
    if surface == 0 {
        batch(|| {
            crate::root::player_windows::command(
                ui,
                crate::root::player_windows::WindowCommand::ListenToMain,
            );
            crate::root::media::unmute_if_muted(ui);
        });
        return;
    }
    let id = crate::root::player_windows::on_surface_untracked(ui, surface).map(|s| s.id);
    if let Some(id) = id {
        crate::root::player_windows::command(
            ui,
            crate::root::player_windows::WindowCommand::Listen(id),
        );
    }
}
