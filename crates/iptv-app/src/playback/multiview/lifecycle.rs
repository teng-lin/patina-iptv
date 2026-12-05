//! Multiview's session against the rest of the app: the data changing
//! under its tiles, full screen being left, a detour going elsewhere, the
//! window no longer holding the tiles ([`collapse`]), and the key hint's
//! time.

use std::time::Duration;

use nsh_core::prelude::*;

use super::{HINT_MS, end, leave, session};
use crate::root::multiview::MultiviewCommand;
use crate::{Playback, ViewMode};

/// The data changed: each tile finds its channel again by key; a tile
/// whose channel went is removed, and with none left nothing plays.
/// `false` without a session.
pub fn follow(ui: nsh_core::prelude::Owner) -> bool {
    if !session(ui) {
        return false;
    }
    let schedule = crate::wiring::runtime_owner::schedule();
    let resolved = std::array::from_fn(|surface| {
        let key = crate::root::player::player(ui)
            .stream(surface)
            .key
            .get_untracked()?;
        let row = schedule.find_channel(&key)?;
        (schedule.channel_block(row) == iptv_core::organization::Block::None).then_some(row)
    });
    let retained = crate::root::multiview::retain_surfaces(ui, resolved);
    for (surface, row) in retained.moved {
        if surface == 0 {
            crate::root::player::command(
                ui,
                crate::root::player::PlayerCommand::SetPlaying(Some(row)),
            );
        } else {
            crate::root::player::set_surface_channel(ui, surface, Some(row));
        }
    }
    for surface in retained.gone {
        log::info!("iptv multiview: surface {surface}'s channel left the guide");
        crate::playback::player::stop_surface(ui, surface);
    }
    if !retained.any {
        crate::root::chrome::apply(
            ui,
            crate::root::chrome::ChromeCommand::ApplyMode(crate::kit::mode::Action::ReturnToBrowse),
        );
    }
    true
}

/// Multiview belongs to full-screen playback: leaving it (the guide's
/// keys) from the grid keeps the active tile playing; on a detour, leaving
/// full screen or another channel (or catch-up) on surface 0 ends the
/// session with that channel playing on. The key hint goes after a while.
pub fn bind(ui: nsh_core::prelude::Owner) {
    effect(move || {
        let mode = crate::root::chrome::mode(ui);
        let playing = crate::root::player::playing(ui);
        let live = crate::root::player::playback(ui) == Playback::Live;
        untracked(|| {
            let state = crate::root::multiview::state(ui).map(|m| {
                let watched = m.detour().and_then(|d| m.tiles().get(d)).map(|t| t.channel);
                (m.detour().is_some(), watched, m.active().clone())
            });
            match state {
                Some((true, watched, _)) => {
                    if mode != ViewMode::Fullscreen || !live || playing != watched {
                        log::info!("iptv multiview: the detour went elsewhere; session ends");
                        end(ui);
                    }
                }
                Some((false, _, active)) if mode != ViewMode::Fullscreen => {
                    leave(ui, active.channel, active.surface);
                }
                _ => {}
            }
        });
    });
    // A tablet's window going to split screen, a phone turned upright or
    // switching to a metered network: the
    // device no longer offers multiview here (#279), so the session
    // collapses to the tile being heard.
    let omitted = computed(move || !crate::playback::multiview::offer(ui).shown());
    // A smaller decoder/form-factor budget can still offer multiview. An
    // existing session must discard its old admission limit before adding
    // another tile. Account limits do not revoke already admitted streams;
    // the actual offer above separately handles metered-network gating.
    let capacity = computed(move || {
        let device = crate::wiring::device::current();
        let bounds = crate::kit::viewport::size();
        match iptv_presentation::capabilities::multiview_offer(
            device,
            bounds.width.0 > bounds.height.0,
            None,
            None,
        ) {
            iptv_presentation::capabilities::MultiviewOffer::Tiles(tiles) => tiles,
            _ => 1,
        }
    });
    effect(move || {
        let omitted = omitted.get();
        let capacity = capacity.get();
        let reduced = crate::root::multiview::state_untracked(ui)
            .is_some_and(|m| m.limits().decoders > capacity);
        if omitted || reduced {
            untracked(|| collapse(ui));
        }
    });
    let hint = computed(move || {
        crate::root::chrome::keys_shown(ui)
            && crate::root::multiview::state(ui).is_some_and(|m| {
                m.hint() && m.detour().is_none() && m.dialog().is_none() && m.pick().is_none()
            })
    });
    effect(move || {
        if hint.get() {
            let _task = set_timeout(Duration::from_millis(HINT_MS), move || {
                crate::root::multiview::command(ui, MultiviewCommand::DismissHint);
            });
        }
    });
}

/// Multiview is no longer offered while a session is open: the session
/// ends, and the tile being heard plays on full screen. On a detour that
/// is the tile already full screen (surface 0), which plays on untouched.
/// From the grid, the heard tile's stream is kept when it plays on surface
/// 0, the full-screen player (the channel multiview opened with, unless
/// Listen to this moved the sound); a tile heard on another surface plays
/// on in surface 0 instead, as Exit multiview does, since only surface 0
/// is shown full screen and no player view moves. The other surfaces stop,
/// and a list picking a tile closes.
pub fn collapse(ui: nsh_core::prelude::Owner) {
    let heard = crate::root::multiview::state_untracked(ui).map(|m| {
        let tile = &m.tiles()[m.heard_index()];
        (m.detour().is_some(), tile.channel, tile.surface)
    });
    if heard.is_none() {
        return;
    }
    // A list picking a tile (Search and add, the channel picker) goes
    // with the session: a pick would find none.
    if untracked(|| crate::root::search::picking(ui)) {
        crate::root::search::close(ui);
    }
    if untracked(|| crate::root::multiview::picker_is_open(ui)) {
        crate::root::multiview::picker_command(ui, crate::root::multiview::PickerCommand::Close);
    }
    match heard {
        None => {}
        Some((true, _, _)) => {
            log::info!("iptv multiview: no longer offered here; the detour plays on");
            end(ui);
        }
        Some((false, channel, surface)) => {
            log::info!("iptv multiview: no longer offered here; surface {surface} heard plays on");
            leave(ui, channel, surface);
        }
    }
}
