//! Order characterization for the Sports cycle (sports-prep lane C). Tests
//! only, no product change: they pin the order in which the Sports watch,
//! `sports_tune` and `live_tune` do their steps today, so that moving the
//! watch state down, merging the sequences into one owner and turning the
//! tune's calls into outcomes can be checked against them. Each test drives
//! a real entry point and taps what the steps leave behind, in order, with
//! an effect on the state they change (the tap runs when the change is
//! delivered, inside the batch, so it sees every other piece of state as it
//! is at that moment). Channels, games and the playlist are synthetic.

use std::rc::Rc;
use std::sync::{Arc, Mutex};

use iptv_presentation::playback::LiveHistoryTiming;

use super::*;
use crate::root::live_tune::LiveTuneEpoch;
use crate::stores::fakes::playback_controllers_tests::{
    FixtureStores, record_effect,
    seeded::{SeedOptions, SeededEnv, run_seeded_async},
};
use crate::stores::player::PlayerCommand;
use crate::stores::shared::SharedCommand;

struct Lane {
    fx: FixtureStores,
    epoch: LiveTuneEpoch,
    watch: Watch,
    ch0_id: Identity,
    ch1_id: Identity,
}

/// The window's stores, the live-tune epoch and the watch state, with
/// channel 0 playing and ready.
fn lane(env: &SeededEnv) -> Lane {
    let fx = FixtureStores::new(Rc::clone(&env.runtime));
    let ui = fx.owner;
    crate::root::shared::apply(ui, SharedCommand::SetLibraryShown(Some(env.source_id)));
    let epoch = ui.run(|| {
        let epoch = LiveTuneEpoch::new(0);
        epoch.provide();
        crate::root::sports_tune::provide(ui);
        provide(ui);
        epoch
    });
    let schedule = env.runtime.schedule();
    let ch0_key = schedule.channel_key(0).expect("seeded channel 0 key");
    let ch0_id = iptv_guide::combined::live_identity(&*schedule, 0).expect("channel 0 identity");
    let ch1_id = iptv_guide::combined::live_identity(&*schedule, 1).expect("channel 1 identity");
    drop(schedule);
    fx.player_store.command(PlayerCommand::SetPlaying(Some(0)));
    fx.player_store
        .command(PlayerCommand::SetPlayback(Playback::Live));
    fx.player.main().key.set(Some(ch0_key));
    fx.player.main().health.update(|h| {
        h.start(true, 1_000);
        h.resolved(1_001);
        h.on_state(iptv_core::playback::PlayerState::Ready, 1_002);
    });
    let watch = state(ui).expect("sports watch state");
    Lane {
        fx,
        epoch,
        watch,
        ch0_id,
        ch1_id,
    }
}

fn game(event_id: &str, channel: Identity, status: WatchStatus) -> Game {
    let t = now();
    let event = EventKey(event_id.into());
    let option = WatchOption {
        event: event.clone(),
        channel,
        name: "Channel".into(),
        status,
        airing: iptv_core::sports::Interval::new(t - 600, t + 3_600).expect("valid interval"),
        revision: "rev-1".into(),
    };
    Game {
        event,
        title: "Team A vs Team B".into(),
        speech: None,
        matchup: None,
        option,
        guide_reason: None,
        fixture_replay: None,
        candidates: Vec::new(),
        from_hub: true,
    }
}

fn selection(game: Game) -> Selection {
    Selection {
        game,
        ask: false,
        overlap: false,
        fullscreen: None,
        replay: false,
    }
}

fn pending_id(watch: Watch) -> Option<TuneId> {
    watch
        .pending
        .with_untracked(|slot| slot.as_ref().map(|p| p.id))
}

/// Starts `selection` on `channel` the way the watch's own paths do: the
/// game is registered with the tune as it is issued, before dispatch.
fn start(ui: Owner, channel: usize, selection: Selection) -> TuneId {
    let register = registration(ui, selection);
    let mut started = None;
    tune_registered(
        ui,
        channel,
        Playback::Live,
        LiveHistoryTiming::OnFirstReady,
        |id| {
            started = Some(id);
            register(id);
        },
    );
    started.expect("the tune issued an id")
}

// ---- 1. watch start and supersede -----------------------------------------

/// What the registration callback sees at the moment it runs.
#[derive(Clone, Debug, PartialEq, Eq)]
struct AtRegistration {
    pending_before: bool,
    tune_continues: bool,
    starting_before: bool,
}

/// `tune_registered` (the one path a game takes to the tune): the tune issues
/// its id first, the watch registers the game second and the player's
/// selection starts third. The game is therefore pending, and its tune
/// current, before anything of it plays.
#[test]
fn a_game_is_registered_after_its_tune_is_issued_and_before_the_selection_starts() {
    run_seeded_async(SeedOptions::default(), |env| {
        Box::pin(async move {
            let lane = lane(&env);
            let ui = lane.fx.owner;
            let seen = Arc::new(Mutex::new(None));
            let out = Arc::clone(&seen);
            let (epoch, watch, player) = (lane.epoch, lane.watch, lane.fx.player);
            let register = registration(
                ui,
                selection(game("e1", lane.ch1_id.clone(), WatchStatus::Confirmed)),
            );
            tune_registered(
                ui,
                1,
                Playback::Live,
                LiveHistoryTiming::OnFirstReady,
                |id| {
                    *out.lock().unwrap() = Some(AtRegistration {
                        pending_before: pending_id(watch).is_some(),
                        tune_continues: untracked(|| epoch.continues(id)),
                        starting_before: untracked(|| player.starting_selection().is_some()),
                    });
                    register(id);
                },
            );
            assert_eq!(
                seen.lock().unwrap().clone(),
                Some(AtRegistration {
                    pending_before: false,
                    tune_continues: true,
                    starting_before: false,
                }),
            );
            let id = pending_id(watch).expect("registered");
            assert_eq!(
                untracked(|| player.starting_selection()),
                Some(id),
                "afterwards the selection is starting the game"
            );
            lane.fx.dispose();
        })
    });
}

/// What the tap sees each time `Watch.pending` changes while a second game
/// supersedes a first: the pending id, and whether the first and the second
/// tune are current at that moment.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Handover {
    pending: Option<TuneId>,
    first_current: bool,
    second_current: bool,
}

/// A second game starting over a first (still starting) does not take the
/// pending slot in one change: `begin` retires the first tune, its `Ended`
/// outcome empties the slot (`take`), and only then does the registration
/// callback put the second game in. The watch shows three states: the first
/// game, nothing (neither tune current), the second game (its tune current).
/// An owner that swapped the slot in one step would drop the middle state,
/// and anything listening to `pending` would notice.
#[test]
fn a_second_game_passes_through_no_pending_game_between_the_first_ending_and_its_own_registration()
{
    run_seeded_async(SeedOptions::default(), |env| {
        Box::pin(async move {
            let lane = lane(&env);
            let ui = lane.fx.owner;
            let first = start(
                ui,
                1,
                selection(game("e-first", lane.ch1_id.clone(), WatchStatus::Confirmed)),
            );
            let (epoch, watch) = (lane.epoch, lane.watch);
            let second_id = Rc::new(std::cell::Cell::new(None::<TuneId>));
            let reading = Rc::clone(&second_id);
            let tap = record_effect(ui, move || Handover {
                pending: watch.pending.with(|slot| slot.as_ref().map(|p| p.id)),
                first_current: untracked(|| epoch.continues(first)),
                second_current: reading
                    .get()
                    .is_some_and(|second| untracked(|| epoch.continues(second))),
            });
            assert_eq!(tap.borrow().len(), 1, "the tap's first run");

            let second = {
                let register = registration(
                    ui,
                    selection(game(
                        "e-second",
                        lane.ch0_id.clone(),
                        WatchStatus::Confirmed,
                    )),
                );
                let mut id = None;
                tune_registered(
                    ui,
                    0,
                    Playback::Live,
                    LiveHistoryTiming::OnFirstReady,
                    |new| {
                        id = Some(new);
                        second_id.set(Some(new));
                        register(new);
                    },
                );
                id.expect("second id")
            };
            let changes = tap.borrow().clone();
            assert_eq!(
                changes,
                [
                    Handover {
                        pending: Some(first),
                        first_current: true,
                        second_current: false,
                    },
                    Handover {
                        pending: None,
                        first_current: false,
                        second_current: false,
                    },
                    Handover {
                        pending: Some(second),
                        first_current: false,
                        second_current: true,
                    },
                ]
            );
            lane.fx.dispose();
        })
    });
}
