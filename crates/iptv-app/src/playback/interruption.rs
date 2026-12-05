//! The host's audio interruptions (#88): Android's `audio` player event
//! (the audio focus lost or back, the headphones' route gone) applied by
//! the core's policy (`iptv_core::interruption`) to the player that is
//! heard: the full-screen one, or multiview's heard tile (the others are
//! muted; focus never moves the sound, #135). Desktop player windows get
//! no such event. It only pauses and resumes: a stream the viewer stopped stays
//! stopped, and resuming opens no stream.

use iptv_player_mpv::AudioChange;
use iptv_presentation::interruption::Response;
use nsh_core::prelude::*;

/// The heard player: its surface, and multiview's tile on it while the
/// grid shows (its pause is the tile's own; otherwise `ui.playback.paused`).
#[derive(Clone, Copy, PartialEq)]
struct Heard {
    surface: usize,
    tile: Option<usize>,
}

fn heard(ui: nsh_core::prelude::Owner) -> Heard {
    let surface = (0..crate::playback::player::SURFACES)
        .find(|&s| crate::playback::multiview::audible(ui, s))
        .unwrap_or(0);
    let tile = if crate::root::multiview::is_open(ui) {
        crate::root::multiview::tile_on(ui, surface)
    } else {
        None
    };
    Heard { surface, tile }
}

fn paused(ui: nsh_core::prelude::Owner, heard: Heard) -> bool {
    match heard.tile {
        Some(_) => crate::playback::multiview::paused(ui, heard.surface),
        None => crate::root::player::paused(ui),
    }
}

fn set_paused(owner: Owner, heard: Heard, paused: bool) {
    match heard.tile {
        Some(index) => crate::root::multiview::command(
            owner,
            crate::root::multiview::MultiviewCommand::SetTilePaused { index, paused },
        ),
        None => crate::root::player::command(
            owner,
            crate::root::player::PlayerCommand::SetPaused(paused),
        ),
    }
}

/// The policy's identity for what `heard` plays: its surface and its
/// stream's token (0: nothing open).
fn stream(owner: Owner, heard: Heard) -> u64 {
    let s = crate::root::player::player(owner).stream(heard.surface);
    if s.source.with(Option::is_none) {
        return 0;
    }
    ((heard.surface as u64) << 56) | (s.token.get() & ((1 << 56) - 1))
}

/// The host reported `change` on `surface`'s player. Every mounted player
/// reports the one host-wide change: surface 0's report is applied.
pub fn on_change(ui: nsh_core::prelude::Owner, surface: usize, change: AudioChange) {
    if surface != 0 {
        return;
    }
    untracked(|| {
        let heard = heard(ui);
        let id = stream(ui, heard);
        let playing = id != 0 && !paused(ui, heard);
        let response =
            crate::root::player::report_interruption(ui, change.interruption(), id, playing);
        log::info!(
            "iptv audio: {} on surface {} -> {response:?}",
            change.wire(),
            heard.surface
        );
        match response {
            Some(Response::Pause) => set_paused(ui, heard, true),
            Some(Response::Resume) => set_paused(ui, heard, false),
            None => {}
        }
    });
}

/// The viewer acted on playback (played, paused, sought, zapped, chose
/// something, stopped): a call's pause is theirs now, and the audio focus
/// coming back leaves playback as it is. Called as each explicit action is
/// accepted, before any delayed work it starts.
pub fn viewer_acted(owner: Owner) {
    crate::root::player::command(owner, crate::root::player::PlayerCommand::ViewerActed);
}

/// Changes nobody reported (a tile's own pause, another stream, the heard
/// tile changing) hand playback back to the viewer too.
pub fn bind(ui: nsh_core::prelude::Owner) {
    // Only a change of what is heard or its pause: not every grid move.
    let now = computed(move || {
        let heard = heard(ui);
        (paused(ui, heard), stream(ui, heard))
    });
    effect(move || {
        let (paused, id) = now.get();
        crate::root::player::command(
            ui,
            crate::root::player::PlayerCommand::ObservedInterruption {
                paused,
                stream_id: id,
            },
        );
    });
}
