use crate::Playback;
use crate::guide::home_window;
use nsh_core::prelude::*;
use std::cell::RefCell;
use std::collections::BTreeSet;

#[derive(Default)]
struct Away {
    tokens: BTreeSet<u64>,
    next_token: u64,
}

thread_local! {
    /// The window registrations (by monotonic token) whose guide is away from
    /// now. Older days go only once none is: a player window's guide scrolled
    /// into an older day keeps it while the main window's returns to now (#459).
    static AWAY: RefCell<Away> = Default::default();
}

fn next_away_token() -> u64 {
    AWAY.with(|away| {
        let mut away = away.borrow_mut();
        away.next_token += 1;
        away.next_token
    })
}

/// The main window: keeps the archive playing's day held, and drops the
/// other pages once every window's guide is back at now.
pub fn bind(ui: nsh_core::prelude::Owner) {
    effect(move || {
        crate::root::shared::data_version(ui);
        let play = crate::root::player::surface_channel_mode(ui);
        untracked(|| {
            let schedule = crate::wiring::runtime_owner::schedule();
            iptv_runtime::data::pages::pin_archive(
                &crate::wiring::runtime_owner::runtime(),
                archive_day(play, &*schedule),
            );
        });
    });
    if let Some(surface) = crate::root::player::surface(ui) {
        bind_window(ui, surface);
    }
}

/// The channel and the unix time of the archive program playing on the main
/// window (its listing's own start when it has one), whose guide day stays
/// held; none for live, a movie, a recording or nothing.
fn archive_day(
    play: crate::SurfacePlay,
    schedule: &dyn iptv_core::guide::Schedule,
) -> Option<(usize, i64)> {
    match (play.channel(), play.playback()) {
        (Some(channel), Playback::CatchUp { start, window, .. }) => Some((
            channel,
            window.map_or_else(|| iptv_core::guide::unix_of(schedule, start), |w| w.start),
        )),
        _ => None,
    }
}

/// The guide of the window on `surface` (the main window's, or a player
/// window's own): while it shows another time than now, the older days
/// stay.
pub fn bind_window(owner: Owner, surface: usize) {
    let token = next_away_token();
    effect(move || {
        crate::root::shared::data_version(owner);
        let focus = crate::root::guide::focus(owner);
        let home = focus.window == home_window(focus.now);
        untracked(|| set_away(token, !home));
    });
    // A player window closing while away no longer holds them. The main
    // window goes with the app (and its runtime): it only forgets itself.
    cleanup_away(token, surface);
}

fn cleanup_away(token: u64, surface: usize) {
    cleanup(move || {
        if surface == 0 {
            AWAY.with(|away| {
                away.borrow_mut().tokens.remove(&token);
            });
        } else {
            set_away(token, false);
        }
    });
}

fn set_away(token: u64, away: bool) {
    let evict = AWAY.with(|state| {
        let mut state = state.borrow_mut();
        if away {
            state.tokens.insert(token);
            false
        } else {
            state.tokens.remove(&token) && state.tokens.is_empty()
        }
    });
    if evict {
        iptv_runtime::data::pages::evict(&crate::wiring::runtime_owner::runtime());
    }
}

pub use iptv_runtime::data::pages::{ready, wait_for_page, want};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::root::player::PlayerCommand;
    use crate::stores::fakes::playback_controllers_tests::with_fixture;
    use iptv_guide::playback::Archive;

    /// What stays held is the day of the archive program playing, taken from
    /// the listing's own start when it has one, else from the guide minute;
    /// live, a movie, a recording or nothing hold no day. No clock, timer or
    /// file: the fixture owner is private to the test (`docs/test-stability.md`).
    #[test]
    fn only_a_playing_catch_up_holds_its_day() {
        with_fixture(|fx| {
            let ui = fx.owner;
            let schedule = fx.runtime.schedule();
            let held = || archive_day(crate::root::player::surface_channel_mode(ui), &*schedule);
            let set =
                |playback| crate::root::player::command(ui, PlayerCommand::SetPlayback(playback));
            assert_eq!(held(), None, "nothing plays");

            crate::root::player::command(ui, PlayerCommand::SetPlaying(Some(1)));
            assert_eq!(held(), None, "live");

            set(Playback::CatchUp {
                start: 600,
                offset: 0,
                window: None,
            });
            assert_eq!(
                held(),
                Some((1, iptv_core::guide::unix_of(&*schedule, 600)))
            );

            set(Playback::CatchUp {
                start: 600,
                offset: 0,
                window: Some(Archive {
                    start: 1_234,
                    end: 5_678,
                }),
            });
            assert_eq!(held(), Some((1, 1_234)), "the listing's own start");

            crate::root::player::command(ui, PlayerCommand::SetPlaying(None));
            assert_eq!(held(), None, "a catch-up mode with no channel holds no day");
            fx.dispose();
        });
    }

    #[test]
    fn late_cleanup_on_reused_surface_preserves_replacement_away_pin() {
        with_fixture(|fx| {
            AWAY.with(|away| away.borrow_mut().tokens.clear());

            // Separate owners: late cleanup of owner_a preserves owner_b's pin.
            let (owner_a, ()) = nsh_core::element::create_root(|| {
                let token = next_away_token();
                set_away(token, true);
                cleanup_away(token, 1);
            });
            let (owner_b, token_b) = nsh_core::element::create_root(|| {
                let token = next_away_token();
                set_away(token, true);
                cleanup_away(token, 1);
                token
            });
            owner_a.dispose();
            assert!(AWAY.with(|away| away.borrow().tokens.contains(&token_b)));

            // Same owner: a replacement pin registered under the same Owner
            // survives owner_b's cleanup.
            let token_c = owner_b.run(|| {
                let token = next_away_token();
                set_away(token, true);
                token
            });
            owner_b.dispose();
            assert!(AWAY.with(|away| away.borrow().tokens.contains(&token_c)));
            assert!(AWAY.with(|away| !away.borrow().tokens.contains(&token_b)));

            set_away(token_c, false);
            assert!(AWAY.with(|away| away.borrow().tokens.is_empty()));
            fx.dispose();
        });
    }
}
