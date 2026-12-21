//! Root wiring for [`MediaStore`].

use std::rc::Rc;

use iptv_presentation::heard::Player;
use iptv_presentation::playback_windows::SessionId;
use nsh_core::prelude::*;

use crate::shell::ports::media::LiveMediaPort;
use crate::stores::media::{MediaHooks, MediaStore};
pub(crate) use crate::stores::player_windows::WindowEnd;
use crate::stores::window::WindowSet;

fn store(owner: Owner) -> Option<MediaStore> {
    owner.run(WindowSet::lookup).media()
}

/// Creates a window's [`MediaStore`] bound to its surface and audio-ownership hooks.
pub(crate) fn build_media_store(
    ui: nsh_core::prelude::Owner,
    surface: usize,
    epoch: nsh_core::time::Instant,
) -> MediaStore {
    let is_main = surface == 0;
    let hooks = MediaHooks {
        cast_volume: Rc::new(move |cmd| crate::root::cast::volume(ui, cmd)),
        // The main player is silenced while the sound owner has its
        // sound off (another player has it).
        silenced: Rc::new(move || is_main && !crate::playback::multiview::audible(ui, 0)),
        // Unmuting the main player or changing its volume turns its sound
        // on, the others' unchanged.
        main_sound_on: Rc::new(move || {
            if is_main && let Some(player) = untracked(|| player_on(ui, 0)) {
                crate::root::player_windows::command(
                    ui,
                    crate::root::player_windows::WindowCommand::SetSound(player, true),
                );
            }
        }),
        stop_playback: Rc::new(move || {
            crate::playback::player_keys::stop_playback(ui);
        }),
    };
    MediaStore::new(LiveMediaPort::new(epoch), hooks)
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

#[cfg(test)]
pub(crate) fn delay_ms_untracked(owner: Owner) -> i32 {
    store(owner).map_or(0, MediaStore::delay_ms_untracked)
}

#[cfg(test)]
pub(crate) fn set_delay_ms(owner: Owner, ms: i32) {
    if let Some(s) = store(owner) {
        s.set_delay_ms(ms);
    }
}

pub(crate) fn set_local_muted(owner: Owner, muted: bool) {
    if let Some(s) = store(owner) {
        s.set_local_muted(muted);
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

/// Mute: the main player's own sound on/off. During a multiview session it
/// acts on the focused tile's sound instead, as that tile's speaker does,
/// never on a hidden Mute.
pub(crate) fn toggle_mute(owner: Owner) {
    if let Some(focused) = crate::root::multiview::state_untracked(owner).map(|m| m.active_index())
    {
        crate::playback::multiview::toggle_sound(owner, focused);
        return;
    }
    if let Some(s) = store(owner) {
        s.toggle_mute();
    }
}

pub(crate) fn set_volume(owner: Owner, level: i32) {
    if let Some(s) = store(owner) {
        s.set_volume(level);
    }
}

/// The player on `surface` (reactive), as the sound owner keys it: a
/// window's session, a multiview tile, or the main player on surface 0.
pub(crate) fn player_on(owner: Owner, surface: usize) -> Option<Player> {
    if let Some(session) = crate::root::player_windows::on_surface(owner, surface) {
        return Some(Player::Window(session.id));
    }
    if let Some(id) = crate::root::multiview::tile_id_on(owner, surface) {
        return Some(Player::Tile(id));
    }
    (surface == 0).then_some(Player::Main)
}

/// Ends a secondary player window (`Stop` or `Close`) after handing its sound
/// back to the player heard before it that is still there: a multiview tile,
/// else the tile on surface 0 (or the main player without a session). Missing
/// `PlayerWindowsStore` short-circuits before any multiview lookups, and all
/// liveness reads are untracked.
pub(crate) fn end_window(owner: Owner, id: SessionId, end: WindowEnd) {
    crate::root::player_windows::end_window(
        owner,
        id,
        end,
        || {
            crate::root::multiview::fallback_tile_untracked(owner)
                .map_or(Player::Main, Player::Tile)
        },
        &|p| match p {
            Player::Tile(tile) => crate::root::multiview::has_tile_untracked(owner, tile),
            Player::Main => untracked(|| !crate::root::multiview::session(owner)),
            Player::Window(other) => crate::root::player_windows::window_plays(owner, other),
        },
    );
}

pub(crate) fn sleep_remaining_minutes(owner: Owner) -> Option<u64> {
    store(owner).and_then(MediaStore::sleep_remaining_minutes)
}

#[cfg(test)]
pub(crate) fn set_sleep(owner: Owner, minutes: Option<u32>) {
    if let Some(s) = store(owner) {
        s.set_sleep(minutes);
    }
}

#[cfg(test)]
mod sound_handoff_tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use iptv_presentation::heard::Player;
    use iptv_presentation::multiview::{Limits, Multiview};
    use iptv_presentation::playback_windows::SessionId;

    use super::*;
    use crate::root::multiview::MultiviewCommand;
    use crate::root::player_windows::WindowCommand;
    use crate::stores::fakes::playback_controllers_tests::with_fixture;
    use crate::stores::window::FixtureStores;

    fn install_grid(owner: Owner, tiles: &[usize]) -> Multiview<usize> {
        let mut grid = Multiview::open(tiles[0], Limits { decoders: 4 });
        for &channel in &tiles[1..] {
            grid.add();
            grid.picked(channel);
        }
        crate::root::multiview::command(owner, MultiviewCommand::Install(grid.clone()));
        grid
    }

    fn open_window(owner: Owner, key: &str) -> (SessionId, usize) {
        let mut surface = None;
        crate::root::player_windows::admit_auxiliary(owner, key.to_owned(), |s| {
            surface = Some(s);
            true
        });
        let surface = surface.expect("auxiliary surface allocated");
        let id = crate::root::player_windows::on_surface_untracked(owner, surface)
            .expect("session exists")
            .id;
        (id, surface)
    }

    #[test]
    fn player_on_follows_window_tile_main_order_and_handles_missing_stores() {
        let rt = nsh_core::element::Runtime::default();
        let _entered = rt.enter();

        // Missing stores: surface 0 still resolves to Main, non-zero to None;
        // end_window is a safe no-op.
        let (empty, ()) = nsh_core::element::create_root(|| {
            FixtureStores::default().provide();
        });
        assert_eq!(player_on(empty, 0), Some(Player::Main));
        assert_eq!(player_on(empty, 1), None);
        end_window(empty, SessionId(99), WindowEnd::Close);
        end_window(empty, SessionId(99), WindowEnd::Stop);
        empty.dispose();

        with_fixture(|fx| {
            let ui = fx.owner;
            let surface0 = ui.run(move || computed(move || player_on(ui, 0)));
            let surface1 = ui.run(move || computed(move || player_on(ui, 1)));
            assert_eq!(surface0.get(), Some(Player::Main));
            assert_eq!(surface1.get(), None);

            // Tile on surface 0 and surface 1 overrides Main on 0 and None on 1.
            let grid = install_grid(ui, &[10, 20]);
            let t0 = grid.tiles()[0].id();
            let t1 = grid.tiles()[1].id();
            assert_eq!(surface0.get(), Some(Player::Tile(t0)));
            assert_eq!(surface1.get(), Some(Player::Tile(t1)));

            // Window on surface 1 takes precedence over Tile on surface 1.
            let (win_id, win_surface) = open_window(ui, "ch-win");
            assert_eq!(win_surface, 1);
            assert_eq!(surface1.get(), Some(Player::Window(win_id)));

            // Closing window falls back to Tile on surface 1.
            end_window(ui, win_id, WindowEnd::Close);
            assert_eq!(surface1.get(), Some(Player::Tile(t1)));
        });
    }

    #[test]
    fn end_window_reads_untracked_and_handles_stop_close_tile_removal_and_id_replacement() {
        with_fixture(|fx| {
            let ui = fx.owner;
            let grid = install_grid(ui, &[10, 20]);
            let tile0 = grid.tiles()[0].id();
            let tile1 = grid.tiles()[1].id();

            // Window on surface 2 (keep tile1 on surface 1).
            let (win1, s1) = open_window(ui, "ch-w1");
            assert_eq!(s1, 1);
            let (win2, s2) = open_window(ui, "ch-w2");
            assert_eq!(s2, 2);

            // Listen to tile1, then window 2 takes sound alone.
            crate::root::player_windows::command(
                ui,
                WindowCommand::ListenOnly(Player::Tile(tile1)),
            );
            crate::root::player_windows::command(
                ui,
                WindowCommand::ListenOnly(Player::Window(win2)),
            );
            assert!(crate::root::player_windows::heard_alone(
                ui,
                Player::Window(win2)
            ));

            // Calling end_window inside an effect must not subscribe to multiview/window signals.
            let effect_runs = Rc::new(Cell::new(0usize));
            let runs_clone = Rc::clone(&effect_runs);
            ui.run(move || {
                effect(move || {
                    runs_clone.set(runs_clone.get() + 1);
                    if runs_clone.get() == 1 {
                        end_window(ui, win2, WindowEnd::Stop);
                    }
                });
            });
            assert_eq!(effect_runs.get(), 1);
            assert!(
                crate::root::player_windows::heard_alone(ui, Player::Tile(tile1)),
                "stopping window 2 hands sound back to live tile1"
            );
            assert!(
                !crate::root::player_windows::window_plays(ui, win2),
                "stopped window stays open playing nothing"
            );
            // Stopped window cannot reclaim sound.
            crate::root::player_windows::command(
                ui,
                WindowCommand::ListenOnly(Player::Window(win2)),
            );
            assert!(crate::root::player_windows::heard_alone(
                ui,
                Player::Tile(tile1)
            ));

            // Close stopped window 2; mutating multiview afterwards must not re-run the effect.
            end_window(ui, win2, WindowEnd::Close);
            assert_eq!(effect_runs.get(), 1);

            // Tile ID replacement on surface 1: remove tile1 and add a new tile (new ID) on surface 1.
            let mut next_grid = grid.clone();
            assert!(next_grid.remove_tile(1));
            next_grid.add();
            next_grid.picked(30);
            let tile1_new = next_grid.tiles()[1].id();
            assert_ne!(tile1_new, tile1);
            assert_eq!(next_grid.tiles()[1].surface, 1);

            // Listen to old tile1, then window 1 takes sound, then install replacement grid.
            crate::root::player_windows::command(
                ui,
                WindowCommand::ListenOnly(Player::Tile(tile1)),
            );
            crate::root::player_windows::command(
                ui,
                WindowCommand::ListenOnly(Player::Window(win1)),
            );
            crate::root::multiview::command(ui, MultiviewCommand::Install(next_grid));

            // Negative control: raw fallback to Main with empty `present` would drop tile handback.
            // Using `root::media::end_window` skips stale removed `tile1` (despite surface 1 reuse)
            // and falls back to surface 0's live `tile0` rather than `Player::Main` or stale `tile1`.
            end_window(ui, win1, WindowEnd::Close);
            assert!(
                crate::root::player_windows::heard_alone(ui, Player::Tile(tile0)),
                "stale removed tile ID is skipped; fallback goes to live tile0 on surface 0"
            );
            assert!(!crate::root::player_windows::is_on(ui, Player::Tile(tile1)));
            assert!(!crate::root::player_windows::is_on(
                ui,
                Player::Tile(tile1_new)
            ));
            assert!(!crate::root::player_windows::is_on(ui, Player::Main));

            // Mutating grid again confirms effect never subscribed during end_window.
            assert_eq!(effect_runs.get(), 1);
        });
    }

    #[test]
    fn muted_detour_keeps_detour_tile_sound_and_mutes_hidden_tiles() {
        with_fixture(|fx| {
            let ui = fx.owner;
            let mut grid = install_grid(ui, &[10, 20]);
            let tile0 = grid.tiles()[0].id();
            let tile1 = grid.tiles()[1].id();

            // Local mute on main does not silence multiview tiles.
            set_local_muted(ui, true);
            crate::root::player_windows::command(
                ui,
                WindowCommand::ListenOnly(Player::Tile(tile1)),
            );
            assert!(crate::playback::multiview::audible(ui, 1));
            assert!(!crate::playback::multiview::audible(ui, 0));

            // Focus tile 0 (whose sound is off) and enter detour on surface 0:
            // tile 1 is hidden behind detour so silent, and tile 0 stays muted
            // because its own sound is off.
            grid.key(iptv_presentation::multiview::Key::Left, |_| false);
            grid.key(iptv_presentation::multiview::Key::Menu, |_| false);
            let fs_idx = match grid.dialog() {
                Some(iptv_presentation::multiview::Dialog::Options { items, .. }) => items
                    .iter()
                    .position(|&i| i == iptv_presentation::multiview::TileAction::FullScreen)
                    .unwrap(),
                other => panic!("expected options dialog, got {other:?}"),
            };
            grid.choose(fs_idx);
            crate::root::multiview::command(ui, MultiviewCommand::Install(grid));

            assert_eq!(player_on(ui, 0), Some(Player::Tile(tile0)));
            assert!(!crate::playback::multiview::audible(ui, 0));
            assert!(!crate::playback::multiview::audible(ui, 1));
        });
    }

    #[test]
    fn end_window_with_absent_multiview_store_falls_back_to_main() {
        let rt = nsh_core::element::Runtime::default();
        let _entered = rt.enter();
        let (owner, ()) = nsh_core::element::create_root(|| {
            FixtureStores::default()
                .with(crate::root::player_windows::build_player_windows_store())
                .provide();
        });
        let (win, _) = open_window(owner, "ch-solo");
        crate::root::player_windows::command(owner, WindowCommand::ListenOnly(Player::Window(win)));
        assert!(crate::root::player_windows::heard_alone(
            owner,
            Player::Window(win)
        ));
        end_window(owner, win, WindowEnd::Close);
        assert!(crate::root::player_windows::heard_alone(
            owner,
            Player::Main
        ));
        owner.dispose();
        // Disposed owner: safe no-op.
        end_window(owner, win, WindowEnd::Close);
    }

    #[test]
    fn removed_prior_tile_skipped_to_fallback() {
        with_fixture(|fx| {
            let ui = fx.owner;
            let grid = install_grid(ui, &[10, 20]);
            let tile0 = grid.tiles()[0].id();
            let tile1 = grid.tiles()[1].id();
            let (win, _) = open_window(ui, "ch-w");

            // Prior heard player is tile1; window takes sound alone; tile1 is removed.
            crate::root::player_windows::command(
                ui,
                WindowCommand::ListenOnly(Player::Tile(tile1)),
            );
            crate::root::player_windows::command(
                ui,
                WindowCommand::ListenOnly(Player::Window(win)),
            );
            let mut shrunk = grid.clone();
            assert!(shrunk.remove_tile(1));
            crate::root::multiview::command(ui, MultiviewCommand::Install(shrunk));

            // Closing window skips dead tile1 and falls back to live tile0.
            end_window(ui, win, WindowEnd::Close);
            assert!(crate::root::player_windows::heard_alone(
                ui,
                Player::Tile(tile0)
            ));
            assert!(!crate::root::player_windows::is_on(ui, Player::Tile(tile1)));
        });
    }

    #[test]
    fn stale_close_and_stop_on_reused_surface_preserve_replacement_window() {
        with_fixture(|fx| {
            let ui = fx.owner;
            let (win1, s1) = open_window(ui, "ch-first");
            assert_eq!(s1, 1);
            crate::root::player_windows::command(
                ui,
                WindowCommand::ListenOnly(Player::Window(win1)),
            );
            end_window(ui, win1, WindowEnd::Close);
            assert!(crate::root::player_windows::heard_alone(ui, Player::Main));

            // New window reuses surface 1 with a distinct SessionId.
            let (win2, s2) = open_window(ui, "ch-second");
            assert_eq!(s2, 1);
            assert_ne!(win2, win1);
            crate::root::player_windows::command(
                ui,
                WindowCommand::ListenOnly(Player::Window(win2)),
            );
            assert!(crate::root::player_windows::heard_alone(
                ui,
                Player::Window(win2)
            ));

            // Stale Stop and Close for retired SessionId must leave replacement window untouched.
            end_window(ui, win1, WindowEnd::Stop);
            assert!(crate::root::player_windows::window_plays(ui, win2));
            assert!(crate::root::player_windows::heard_alone(
                ui,
                Player::Window(win2)
            ));
            end_window(ui, win1, WindowEnd::Close);
            assert!(crate::root::player_windows::window_plays(ui, win2));
            assert_eq!(
                crate::root::player_windows::on_surface_untracked(ui, 1).map(|s| s.id),
                Some(win2)
            );
            assert!(crate::root::player_windows::heard_alone(
                ui,
                Player::Window(win2)
            ));
        });
    }

    #[test]
    fn muted_fallback_stays_silent_when_prior_gone() {
        with_fixture(|fx| {
            let ui = fx.owner;
            let grid = install_grid(ui, &[10, 20]);
            let tile0 = grid.tiles()[0].id();
            let tile1 = grid.tiles()[1].id();
            let (win, _) = open_window(ui, "ch-w");

            // Viewer explicitly turns fallback tile0 off (records tile0 in Heard::off),
            // listens to tile1, then window takes sound alone, then tile1 is removed.
            crate::root::player_windows::command(
                ui,
                WindowCommand::SetSound(Player::Tile(tile0), false),
            );
            crate::root::player_windows::command(
                ui,
                WindowCommand::ListenOnly(Player::Tile(tile1)),
            );
            crate::root::player_windows::command(
                ui,
                WindowCommand::ListenOnly(Player::Window(win)),
            );
            let mut shrunk = grid.clone();
            assert!(shrunk.remove_tile(1));
            crate::root::multiview::command(ui, MultiviewCommand::Install(shrunk));

            end_window(ui, win, WindowEnd::Stop);
            assert!(
                crate::root::player_windows::heard_untracked(ui)
                    .on()
                    .is_empty(),
                "muted fallback tile0 stays silent when prior tile1 is gone"
            );
            assert!(!crate::root::player_windows::is_on(ui, Player::Tile(tile0)));
        });
    }

    #[test]
    fn muted_prior_stays_scrubbed_on_repeated_window_and_unmuted_fallback_still_receives_sound() {
        // 1. Presentation-level `Heard::set_on(p, false)` matches `SoundHandoff.antt`'s
        //    `evMute`: scrubbing `p` from `before` and recording `p` in `off` even when
        //    another window is currently sounding.
        let mut direct = iptv_presentation::heard::Heard::new(Player::Tile(0));
        direct.listen_only(Player::Window(SessionId(1)));
        direct.gone(Player::Window(SessionId(1)), Player::Tile(1), |p| {
            p == Player::Tile(1)
        });
        assert!(direct.alone(Player::Tile(1)));
        direct.listen_only(Player::Window(SessionId(2)));
        direct.set_on(Player::Tile(1), false);
        assert!(direct.alone(Player::Window(SessionId(2))));
        direct.gone(Player::Window(SessionId(2)), Player::Tile(1), |p| {
            p == Player::Tile(1)
        });
        assert_eq!(
            direct.on(),
            &[],
            "Heard::set_on(tile1, false) scrubs prior and suppresses muted fallback"
        );

        // 2. Store-level `PlayerWindowsStore::set_sound` + `root::media::end_window`:
        //    `set_sound(p, false)` only runs when `is_on(p)` is true.
        with_fixture(|fx| {
            let ui = fx.owner;
            let grid = install_grid(ui, &[10, 20]);
            let tile0 = grid.tiles()[0].id();
            let tile1 = grid.tiles()[1].id();

            // Repeated-window trace: tile1 sounds -> win1 listens -> tile1 removed ->
            // win1 closes (tile0 fallback regains sound) -> viewer mutes tile0 while on ->
            // win2 opens & listens -> win2 closes -> silent.
            crate::root::player_windows::command(
                ui,
                WindowCommand::ListenOnly(Player::Tile(tile1)),
            );
            let (win1, _) = open_window(ui, "ch-w1");
            crate::root::player_windows::command(
                ui,
                WindowCommand::ListenOnly(Player::Window(win1)),
            );
            let mut shrunk = grid.clone();
            assert!(shrunk.remove_tile(1));
            crate::root::multiview::command(ui, MultiviewCommand::Install(shrunk));
            end_window(ui, win1, WindowEnd::Close);
            assert!(crate::root::player_windows::heard_alone(
                ui,
                Player::Tile(tile0)
            ));

            // Muting tile0 while it is sounding clears `on` and records `tile0` in `off`.
            crate::root::player_windows::command(
                ui,
                WindowCommand::SetSound(Player::Tile(tile0), false),
            );
            let (win2, _) = open_window(ui, "ch-w2");
            crate::root::player_windows::command(
                ui,
                WindowCommand::ListenOnly(Player::Window(win2)),
            );
            assert!(crate::root::player_windows::heard_alone(
                ui,
                Player::Window(win2)
            ));
            end_window(ui, win2, WindowEnd::Close);
            assert_eq!(
                crate::root::player_windows::heard_untracked(ui).on(),
                &[],
                "muted fallback tile0 stays silent after repeated window closes"
            );

            // Contrast control: muting prior tile1 (while on) with unmuted fallback tile0
            // hands sound to tile0 rather than staying silent or restoring muted tile1.
            crate::root::multiview::command(ui, MultiviewCommand::Install(grid));
            crate::root::player_windows::command(
                ui,
                WindowCommand::SetSound(Player::Tile(tile0), true),
            );
            crate::root::player_windows::command(
                ui,
                WindowCommand::ListenOnly(Player::Tile(tile1)),
            );
            let (win3, _) = open_window(ui, "ch-w3");
            crate::root::player_windows::command(
                ui,
                WindowCommand::ListenOnly(Player::Window(win3)),
            );
            // Toggle tile1 on then off while win3 sounds: scrubs tile1 and records it off.
            crate::root::player_windows::command(
                ui,
                WindowCommand::SetSound(Player::Tile(tile1), true),
            );
            crate::root::player_windows::command(
                ui,
                WindowCommand::SetSound(Player::Tile(tile1), false),
            );
            end_window(ui, win3, WindowEnd::Close);
            assert!(crate::root::player_windows::heard_alone(
                ui,
                Player::Tile(tile0)
            ));
            assert!(!crate::root::player_windows::is_on(ui, Player::Tile(tile1)));
        });
    }

    #[test]
    fn multi_sound_closing_one_window_preserves_other_sounding_player() {
        with_fixture(|fx| {
            let ui = fx.owner;
            let grid = install_grid(ui, &[10, 20]);
            let tile0 = grid.tiles()[0].id();
            let tile1 = grid.tiles()[1].id();
            let (win_a, _) = open_window(ui, "ch-a");
            let (win_b, _) = open_window(ui, "ch-b");

            // Prior tile1 was heard, then both win_a and win_b sound simultaneously.
            crate::root::player_windows::command(
                ui,
                WindowCommand::ListenOnly(Player::Tile(tile1)),
            );
            crate::root::player_windows::command(
                ui,
                WindowCommand::ListenOnly(Player::Window(win_a)),
            );
            crate::root::player_windows::command(
                ui,
                WindowCommand::SetSound(Player::Window(win_b), true),
            );
            assert!(crate::root::player_windows::is_on(
                ui,
                Player::Window(win_a)
            ));
            assert!(crate::root::player_windows::is_on(
                ui,
                Player::Window(win_b)
            ));

            // Closing win_a leaves win_b sounding alone without handing back to tile1 or tile0.
            end_window(ui, win_a, WindowEnd::Close);
            assert!(crate::root::player_windows::heard_alone(
                ui,
                Player::Window(win_b)
            ));
            assert!(!crate::root::player_windows::is_on(ui, Player::Tile(tile1)));
            assert!(!crate::root::player_windows::is_on(ui, Player::Tile(tile0)));
        });
    }
}
