//! Step B0c: what a Sports start does while a Cast request or receiver is in
//! play, pinned from the viewer's side so that the later admission steps
//! (B4a keeps it, B4b flips it on purpose, owner decision 20) change it
//! knowingly. Today Sports refuses a start while a cast request is busy or any
//! cast target is present, and refuses silently: no toast, no player, no reply.
//! Live TV, for the same situations, toasts (busy) or hands the channel to the
//! cast device (live main start), so each scenario names a control on the Live
//! TV side that proves the toast channel is observable in this fixture.
//!
//! Channels, games and the receiver are synthetic.
//!
//! Test stability (docs/test-stability.md): the categories that apply, and how
//! each is avoided.
//!
//! - 1 (a mounted view is not a loaded one) and 5 (a negative read passes
//!   vacuously): every "nothing happened" read follows a positive control in
//!   the same fixture: the same Sports start with no cast target opens the
//!   player (live, replay); the same hub with a free connection publishes the
//!   tile; Live TV in the same busy state shows the busy toast; the hub's
//!   own channel row is awaited before the "no Add to multiview" read. Each
//!   refusal is read after Sports has decided: `iptv_app::sports_rejections`
//!   (a test-support count at `Request::reject`, base read just before the
//!   press) is awaited with `wait_outside`, never a quiet window, which does
//!   not wait for the worker that rechecks the airing (review wK:p2, finding 1).
//! - 3 (the paused app clock): a toast outlives its cause while the clock is
//!   paused, so the handoff's "Connecting to Generated TV…" toast is run out
//!   (`TOAST_LIFE`, once, not in a loop) and shown gone before Sports starts;
//!   a toast read is then Sports'. The fake Cast port installs once per
//!   process, so each scenario runs in its own process (`sports_home!`).
//! - 4 (a base taken before the wait): the player-open base is read after the
//!   hub is loaded and just before the start.
//! - the busy state is held by the fake's own release handle, not by a timer.
//! - 9 (a recording the runner's temporary volume cannot hold): the recorder
//!   refuses a capture whose estimate (1 MB per second of airing) exceeds the
//!   free space under `TMPDIR`, and the shared two-games guide's live airing
//!   has an hour left. The two scenarios that record use a live airing with
//!   [`RECORDED_AIRING`] seconds left, and read the stored job back: it ends
//!   with that airing and asks for no more than [`MAX_RECORDING_BUDGET`]
//!   seconds. A refused capture stores no job: `schedule_recording` checks the
//!   space before any write (`iptv-runtime/src/recordings.rs`), so on a volume
//!   too small the wait sees no job at all, never a failed or missed one.
//!
//! No sleeps, no clock-moving waits in loops, no retries; Back loops are
//! bounded.

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use iptv_core::cast::{Command, Controls, NetworkProtocol, Receiver, RemoteState};
use iptv_runtime::cast::{
    Admitted, Authorization, PairingPrompt, Port, Prepared, Remote, Retirement, Source, Task,
};

use super::*;
use crate::AppHeadlessExt;

/// Longer than any toast stays up.
const TOAST_LIFE: Duration = Duration::from_secs(10);
const TOAST: &str = "id:toast-bubble";
const CAST_BUSY: &str = "Wait for the current cast request to finish.";

/// One synthetic Chromecast. `hold` keeps its handoff in flight (the cast
/// request is busy) until the test releases it; `admitted` flips once the
/// receiver owns the playback.
#[derive(Clone, Default)]
struct GeneratedTv {
    hold: Arc<Mutex<Option<tokio::sync::oneshot::Receiver<()>>>>,
    admitted: Arc<AtomicBool>,
    /// The URL of every source the receiver was asked to prepare, in order.
    prepared: Arc<Mutex<Vec<String>>>,
}

impl GeneratedTv {
    /// The next handoff stays in flight until the returned sender is used or
    /// dropped.
    fn hold_next_handoff(&self) -> tokio::sync::oneshot::Sender<()> {
        let (release, wait) = tokio::sync::oneshot::channel();
        *self.hold.lock().unwrap() = Some(wait);
        release
    }
}

impl Port for GeneratedTv {
    fn discover(&self) -> Task<'_, Vec<Receiver>> {
        Box::pin(async {
            Ok(vec![Receiver {
                name: "Generated TV".into(),
                id: "googlecast:generated".into(),
                protocol: NetworkProtocol::GoogleCast,
            }])
        })
    }
    fn prepare(
        &self,
        _receiver: Receiver,
        source: Source,
        _configured_provider: bool,
        _pairing: PairingPrompt,
    ) -> Task<'_, Box<dyn Prepared>> {
        self.prepared.lock().unwrap().push(source.media.url.clone());
        Box::pin(async move {
            let held = self.hold.lock().unwrap().take();
            if let Some(held) = held {
                let _ = held.await;
            }
            Ok(Box::new(self.clone()) as Box<dyn Prepared>)
        })
    }
}

impl Prepared for GeneratedTv {
    fn load(&mut self) -> Task<'_, ()> {
        Box::pin(async { Ok(()) })
    }
    fn allow(self: Box<Self>, authorization: &Authorization) -> Task<'_, Admitted> {
        Box::pin(authorization.while_current(async move {
            self.admitted.store(true, Ordering::SeqCst);
            Ok(Admitted {
                paused: false,
                remote: Arc::new(*self),
            })
        }))
    }
}

impl Remote for GeneratedTv {
    fn controls(&self) -> Option<Controls> {
        Some(Controls::ALL)
    }
    fn command(&self, _command: Command) -> Task<'_, ()> {
        Box::pin(async { Ok(()) })
    }
    fn state(&self) -> Task<'_, RemoteState> {
        Box::pin(async { Ok(RemoteState::Playing) })
    }
    fn retire(&self) -> Retirement<'_> {
        Box::pin(async {})
    }
}

/// Waits until Sports has decided "no" to a request made after `before` was
/// read (`iptv_app::sports_rejections`), so a refusal made without a word is
/// read after it happened and not off a quiet window (category 5).
///
/// The count is bumped partway through the engine's turn, so it is only a
/// start signal: the turn's own screen changes (a toast, a published tile) may
/// still be coming. `run_for(ZERO)` goes through the engine's command queue,
/// so it returns only after the turn that is running has ended (review of
/// ce7589143: with a 300 ms pause right after the count, a toast mutation
/// passed without it).
fn wait_rejected(app: &mut Headless, before: u64) {
    step(crate::isolated::wait_outside(
        app,
        "Sports has refused the request",
        WAIT,
        || iptv_app::sports_rejections() > before,
    ));
    step(app.run_for(Duration::ZERO));
}

/// The guide with nothing playing, with the fake receiver installed for the
/// process.
fn launched(
    home: crate::isolated::Home,
    tv: &GeneratedTv,
    connections: Option<i64>,
    archive: bool,
) -> (Server, Fixture) {
    let guide = if archive {
        iptv_app::generated_sports_guide(crate::support::now())
    } else {
        two_live_games(crate::support::now(), true)
    };
    launched_with(home, tv, connections, archive, guide)
}

/// [`launched`] with the guide chosen by the caller.
fn launched_with(
    home: crate::isolated::Home,
    tv: &GeneratedTv,
    connections: Option<i64>,
    archive: bool,
    guide: String,
) -> (Server, Fixture) {
    iptv_app::install_test_cast_port(Arc::new(tv.clone()));
    let server = streams();
    let fixture = launch_prepared(
        home,
        &server,
        archive,
        guide,
        |path, id| {
            if let Some(connections) = connections {
                // A full playlist is an account playlist: an `.m3u` has no limit.
                crate::personalization::as_catalog_playlist(path, id);
                let file = path.parent().unwrap().join("settings.json");
                let (mut settings, _) =
                    iptv_settings::Settings::from_json(&std::fs::read_to_string(&file).unwrap())
                        .unwrap();
                settings
                    .set(
                        "playlists.max_connections",
                        iptv_settings::Value::Int(connections),
                    )
                    .unwrap();
                std::fs::write(file, settings.to_json_string()).unwrap();
            }
        },
        |_| {},
    );
    (server, fixture)
}

/// Plays Local A from the guide in full screen, with the fake receiver
/// installed for the process.
fn playing_local_a(
    home: crate::isolated::Home,
    tv: &GeneratedTv,
    connections: Option<i64>,
    archive: bool,
) -> (Server, Fixture) {
    let (server, mut fixture) = launched(home, tv, connections, archive);
    let app = &mut fixture.app;
    let before = iptv_app::player_opens(0);
    step(app.press("id:guide-row >> label:Local A"));
    step(app.run_for(DELAY));
    wait_open(app, before);
    step(app.press_key("enter"));
    step(app.run_for(DELAY));
    (server, fixture)
}

/// The play bar, then its Cast chooser, then the receiver's row.
fn pick_generated_tv(app: &mut Headless) {
    // A bar already up hides on its own after its idle delay, so show it afresh:
    // a press on the video hides a bar that shows, the next one shows it.
    if !app.screen().matches("id:play-bar-layer").unwrap() {
        step(app.press_key("enter"));
    }
    step(app.wait_for("id:play-bar-layer"));
    step(app.play_bar_option("Cast to TV"));
    let row = "id:chooser-items >> text:Generated TV";
    step(app.wait_for_within(row, WAIT));
    step(app.press(row));
}

/// Back out of full screen until the guide preview shows (the rail is then
/// reachable); bounded.
fn back_to_guide(app: &mut Headless) {
    step(app.back_until("the guide preview", 3, |screen| {
        screen.layout_nodes().iter().any(|node| {
            node.test_id.as_deref() == Some("video-player")
                && !node.hidden
                && (100.0..1900.0).contains(&node.bounds.size.width.0)
        })
    }));
}

/// Presses the rail's Sports hub, going Back while the rail is covered (the
/// guide folds it away behind the timeline while a channel previews), and
/// waiting for each Back to land before looking again.
fn open_hub(app: &mut Headless) {
    step(app.back_until_pressed("id:navigation-rail >> label:Sports hub", 5));
}

/// Back until the hub is gone: the first Back can close a panel the refused
/// start left open; bounded.
fn close_hub(app: &mut Headless) {
    crate::sports_ui::leave_the_hub(app);
}

/// Opens the hub and returns once the current game's row is focused.
fn open_loaded_hub(app: &mut Headless) {
    open_hub(app);
    wait_text(app, "sports-focused-event", CURRENT_GAME);
}

#[test]
fn a_sports_live_start_with_a_cast_target_is_handed_to_the_device() {
    let Some(home) = sports_home!() else { return };
    let tv = GeneratedTv::default();
    let (_server, mut fixture) = playing_local_a(home, &tv, None, false);
    let app = &mut fixture.app;

    pick_generated_tv(app);
    step(crate::isolated::wait_outside(
        app,
        "the receiver owns the playback",
        WAIT,
        || tv.admitted.load(Ordering::SeqCst) && !iptv_app::cast_busy(),
    ));

    // The handoff's own toast ("Connecting to Generated TV…") outlives it on
    // the paused app clock: let it expire, so a toast read below is Sports'.
    step(app.run_for(TOAST_LIFE));
    assert!(
        !app.screen().matches(TOAST).unwrap(),
        "control: the handoff's toast has expired before Sports starts"
    );

    back_to_guide(app);
    open_loaded_hub(app);
    let opens = iptv_app::player_opens(0);
    let rejected = iptv_app::sports_rejections();
    let handed = tv.prepared.lock().unwrap().len();
    select(app);
    // The guide's switch delay is a timer on the paused app clock: move it
    // once, then wait for the receiver.
    step(app.run_for(DELAY));
    step(crate::isolated::wait_outside(
        app,
        "the receiver is asked to prepare the game",
        WAIT,
        || tv.prepared.lock().unwrap().len() > handed && !iptv_app::cast_busy(),
    ));

    assert_eq!(
        iptv_app::player_opens(0),
        opens,
        "no local player opens for a Sports start while a cast target is present"
    );
    assert_eq!(
        iptv_app::sports_rejections(),
        rejected,
        "Sports did not refuse the start: it handed it to the device"
    );
    let prepared = tv.prepared.lock().unwrap().clone();
    assert!(
        prepared.last().is_some_and(|url| url.contains("b.m3u8")),
        "the device was handed the game's channel, not the one that played: {prepared:?}"
    );
}

/// The same Sports start with no cast target opens the player: the control
/// that makes "no local player" above a handoff and not a start that never ran.
#[test]
fn a_sports_live_start_without_a_cast_target_opens_the_player() {
    let Some(home) = sports_home!() else { return };
    let tv = GeneratedTv::default();
    let (_server, mut fixture) = playing_local_a(home, &tv, None, false);
    let app = &mut fixture.app;

    back_to_guide(app);
    open_loaded_hub(app);
    let opens = iptv_app::player_opens(0);
    select(app);
    wait_open(app, opens);
}

/// The approved Back helper's own failure (docs/test-stability.md category
/// 4): from the guide preview, where the rail is folded away, a target that
/// never shows fails after the Backs it allows, naming it and the count; the
/// rail's real item, which that Back unfolded, is then pressed with no more.
#[test]
fn back_until_pressed_names_a_target_that_never_shows_and_its_backs() {
    let Some(home) = sports_home!() else { return };
    let tv = GeneratedTv::default();
    let (_server, mut fixture) = playing_local_a(home, &tv, None, false);
    let app = &mut fixture.app;

    back_to_guide(app);
    let missing = "id:navigation-rail >> label:No such item";
    let error = app.back_until_pressed(missing, 1).unwrap_err();
    assert!(
        error.contains(
            "`id:navigation-rail >> label:No such item` is still not pressable on screen after \
             1 Back presses (back_until_pressed allows 1)"
        ),
        "{error}"
    );
    step(app.back_until_pressed("id:navigation-rail >> label:Sports hub", 0));
    wait_text(app, "sports-focused-event", CURRENT_GAME);
}

/// A cast request in flight (the handoff is held open) refuses a Sports start
/// with the notice Live TV shows (B4b, 3b-i).
#[test]
fn a_sports_start_while_a_cast_request_is_busy_says_so() {
    let Some(home) = sports_home!() else { return };
    let tv = GeneratedTv::default();
    let (_server, mut fixture) = playing_local_a(home, &tv, None, false);
    let app = &mut fixture.app;

    let release = tv.hold_next_handoff();
    pick_generated_tv(app);
    step(crate::isolated::wait_outside(
        app,
        "the cast request is in flight",
        WAIT,
        iptv_app::cast_busy,
    ));

    // The handoff's own toast outlives it on the paused clock (the request
    // stays held): let it expire, so no toast is up when Sports decides.
    step(app.run_for(TOAST_LIFE));
    assert!(
        iptv_app::cast_busy() && !app.screen().matches(TOAST).unwrap(),
        "control: the request is still busy and no toast is up before Sports starts"
    );

    back_to_guide(app);
    open_loaded_hub(app);
    let opens = iptv_app::player_opens(0);
    let rejected = iptv_app::sports_rejections();
    select(app);
    wait_rejected(app, rejected);
    assert_eq!(
        iptv_app::player_opens(0),
        opens,
        "no player opens for a Sports start while a cast request is busy"
    );
    // Sports says what Live TV says. Wait on the toast itself: the refusal is
    // counted before the screen shows it (category 1).
    wait_text(app, "toast-bubble", CAST_BUSY);

    // Let that toast expire, so the control below is Live TV's own.
    step(app.run_for(TOAST_LIFE));
    assert!(
        !app.screen().matches(TOAST).unwrap(),
        "control: the Sports toast has expired before the Live TV read"
    );

    // Control: the same moment on Live TV toasts, so the toast would have shown.
    close_hub(app);
    back_to_guide(app);
    step(app.press("id:guide-row >> label:Local C"));
    step(app.run_for(DELAY));
    wait_text(app, "toast-bubble", CAST_BUSY);
    drop(release);
}

const NO_CAPACITY: &str =
    "No provider connection available; stop another stream or check Streams at once";
const ADD_LOCAL_B: &str = "id:menu-panel >> role:menuitem[Add Local B live to multiview]";

/// The hub's Add to multiview for Local B's game, from the loaded hub.
fn add_local_b_tile(app: &mut Headless) {
    wait_text(app, "sports-focused-event", CURRENT_GAME);
    step(app.long_press("id:sports-timeline >> role:cell[/^Northport – Lake City/] >> nth=0"));
    step(app.wait_for(ADD_LOCAL_B));
    step(app.press(ADD_LOCAL_B));
    step(app.run_for(DELAY));
}

/// A second connection is free, so the tile publishes: the control for the
/// refusals below.
#[test]
fn a_sports_tile_with_a_free_connection_publishes() {
    let Some(home) = sports_home!() else { return };
    let tv = GeneratedTv::default();
    let (_server, mut fixture) = playing_local_a(home, &tv, Some(2), false);
    let app = &mut fixture.app;
    back_to_guide(app);
    open_hub(app);
    add_local_b_tile(app);
    step(
        app.wait_outside("the game is published on the tile", WAIT, || {
            iptv_app::player_has_source(1)
        }),
    );
}

/// With one connection, in use by the main surface, a Sports tile is refused
/// with Live TV's no-capacity notice (B4b, t-1). The control is the test above:
/// with a second connection the same steps publish the tile.
#[test]
fn a_sports_tile_with_no_capacity_says_so() {
    let Some(home) = sports_home!() else { return };
    let tv = GeneratedTv::default();
    let (_server, mut fixture) = playing_local_a(home, &tv, Some(1), false);
    let app = &mut fixture.app;

    back_to_guide(app);
    open_hub(app);
    let rejected = iptv_app::sports_rejections();
    add_local_b_tile(app);
    wait_rejected(app, rejected);
    wait_text(app, "toast-bubble", NO_CAPACITY);
    assert!(
        !iptv_app::player_has_source(1),
        "no connection is free for a tile"
    );
}

const NO_CAPACITY_RECORDING: &str =
    "No provider connection available while recording; stop a recording or check Streams at once";

/// How long the recorded airing still has to run, from the minute the guide
/// was built. The recorder refuses a capture that the volume under `TMPDIR`
/// cannot hold at its estimated rate (1 MB per second of airing), so this is
/// what the scenario asks of the runner: 600 MB. The fixture's hour-long live
/// airing asked for 3.6 GB, and a busy box whose `/tmp` had less free than
/// that refused the recording, and stored no job (test-stability.md category 9). Ten minutes is
/// still far longer than the scenario, so the recording is running to the end.
const RECORDED_AIRING: i64 = 600;

/// The most capture the stored job may ask the volume for: 600 MB at the
/// estimated rate. It is a fixed budget of its own, not [`RECORDED_AIRING`]:
/// the check on the stored job must not move when that constant does.
const MAX_RECORDING_BUDGET: i64 = 600;

/// The two-games guide whose live airing on Local A (the program the guide
/// shows first, which `record_from_the_guide` records) ends
/// [`RECORDED_AIRING`] seconds after the minute `now` falls in, and the stop
/// time it was given.
fn guide_with_a_short_live_airing(now: i64) -> (String, i64) {
    let now = now.div_euclid(60) * 60;
    let guide = two_live_games(now, true);
    let start = iptv_epg::format_xmltv_time(now - 1_800);
    let long = format!(
        "channel=\"a\" start=\"{start}\" stop=\"{}\"",
        iptv_epg::format_xmltv_time(now + 3_600)
    );
    let end = now + RECORDED_AIRING;
    let short = format!(
        "channel=\"a\" start=\"{start}\" stop=\"{}\"",
        iptv_epg::format_xmltv_time(end)
    );
    assert!(guide.contains(&long), "Local A's live airing changed");
    (guide.replace(&long, &short), end)
}

/// [`launched`] for the scenarios that record: a short live airing, so that
/// the recording asks the volume for [`RECORDED_AIRING`] seconds, not an hour.
/// Returns the airing's end, which the stored job must carry.
fn launched_recording(
    home: crate::isolated::Home,
    tv: &GeneratedTv,
    connections: i64,
) -> (Server, Fixture, i64) {
    let (guide, end) = guide_with_a_short_live_airing(crate::support::now());
    let (server, fixture) = launched_with(home, tv, Some(connections), false, guide);
    (server, fixture, end)
}

/// Records the guide's current program from its menu, with nothing playing,
/// and waits until the store holds a running job: the recording then holds a
/// provider connection of its own. The job ends with the airing: `end` is the
/// stop [`launched_recording`] gave it, so the space check ran on the short
/// airing and not on an hour.
fn record_from_the_guide(fixture: &mut Fixture, end: i64) {
    let app = &mut fixture.app;
    step(app.wait_for("id:guide-header-program"));
    crate::personalization::open_program_menu(app);
    step(app.press("id:menu-panel >> label:Record"));
    let path = fixture.path.clone();
    step(crate::isolated::wait_outside(
        &mut fixture.app,
        "the recording is running",
        WAIT,
        || {
            crate::isolated::open_database(&path).is_ok_and(|store| {
                store.recording_jobs().is_ok_and(|jobs| {
                    jobs.iter()
                        .any(|job| job.status == iptv_core::recording::Status::Recording)
                })
            })
        },
    ));
    let jobs = crate::isolated::open_database(&fixture.path)
        .unwrap()
        .recording_jobs()
        .unwrap();
    let running: Vec<_> = jobs
        .iter()
        .filter(|job| job.status == iptv_core::recording::Status::Recording)
        .collect();
    assert_eq!(running.len(), 1, "one running recording: {jobs:?}");
    let request = &running[0].request;
    assert_eq!(request.end, end, "the job ends with the short airing");
    // What the recorder's space check was asked for: no more than the budget.
    assert!(
        request.end - request.start <= MAX_RECORDING_BUDGET,
        "the recording asks the volume for {} s of capture, more than {MAX_RECORDING_BUDGET} s \
         (test-stability.md category 9)",
        request.end - request.start
    );
}

/// A recording holds the account's one connection while nothing plays, so a
/// Sports start finds none free and says so with the main surface's line
/// (B4b, t-1; the tile pin above shares the branch).
#[test]
fn a_sports_main_start_while_a_recording_holds_the_account_says_so() {
    let Some(home) = sports_home!() else { return };
    let tv = GeneratedTv::default();
    let (_server, mut fixture, end) = launched_recording(home, &tv, 1);
    record_from_the_guide(&mut fixture, end);
    let app = &mut fixture.app;

    open_loaded_hub(app);
    let opens = iptv_app::player_opens(0);
    let rejected = iptv_app::sports_rejections();
    select(app);
    wait_rejected(app, rejected);
    wait_text(app, "toast-bubble", NO_CAPACITY_RECORDING);
    assert_eq!(
        iptv_app::player_opens(0),
        opens,
        "no player opens for a refused Sports start"
    );
}

/// The control: with a second connection the same recording and the same
/// Sports start open the game, so the refusal above is the account's.
#[test]
fn a_sports_main_start_with_a_recording_and_a_connection_to_spare_opens_the_player() {
    let Some(home) = sports_home!() else { return };
    let tv = GeneratedTv::default();
    let (_server, mut fixture, end) = launched_recording(home, &tv, 2);
    record_from_the_guide(&mut fixture, end);
    let app = &mut fixture.app;

    open_loaded_hub(app);
    let opens = iptv_app::player_opens(0);
    select(app);
    wait_open(app, opens);
}

/// Casting, a Sports game cannot be added as a tile: the hub's menu offers no
/// Add to multiview (the control is the free-connection test above, whose
/// menu does). B4b leaves `multiview.rs`'s refusal alone, so it is kept.
#[test]
fn a_sports_tile_is_not_offered_while_a_cast_target_is_present() {
    let Some(home) = sports_home!() else { return };
    let tv = GeneratedTv::default();
    let (_server, mut fixture) = playing_local_a(home, &tv, Some(2), false);
    let app = &mut fixture.app;

    pick_generated_tv(app);
    step(crate::isolated::wait_outside(
        app,
        "the receiver owns the playback",
        WAIT,
        || tv.admitted.load(Ordering::SeqCst) && !iptv_app::cast_busy(),
    ));
    step(app.run_for(TOAST_LIFE));

    back_to_guide(app);
    open_hub(app);
    wait_text(app, "sports-focused-event", CURRENT_GAME);
    step(app.long_press("id:sports-timeline >> role:cell[/^Northport – Lake City/] >> nth=0"));
    // The game's own channel row is the positive sibling: the menu is loaded.
    step(app.wait_for("id:menu-panel >> role:menuitem[/^Local B/]"));
    assert!(
        !app.screen().matches(ADD_LOCAL_B).unwrap(),
        "no Add to multiview is offered while a cast target is present"
    );
    assert!(!iptv_app::player_has_source(1));
}

const START_OVER: &str = "id:sports-start-over >> role:button[Start from beginning]";

/// Casting, a Sports replay (Start from beginning) is refused locally, as Live
/// TV refuses catch-up: through `refuse_local_playback`, whose notice shows
/// (B4b, 3b-ii). Without a cast target the same press opens the player.
#[test]
fn a_sports_replay_with_a_cast_target_is_refused_with_the_notice() {
    let Some(home) = sports_home!() else { return };
    let tv = GeneratedTv::default();
    let (_server, mut fixture) = playing_local_a(home, &tv, None, true);
    let app = &mut fixture.app;

    pick_generated_tv(app);
    step(crate::isolated::wait_outside(
        app,
        "the receiver owns the playback",
        WAIT,
        || tv.admitted.load(Ordering::SeqCst) && !iptv_app::cast_busy(),
    ));
    step(app.run_for(TOAST_LIFE));

    back_to_guide(app);
    open_loaded_hub(app);
    let opens = iptv_app::player_opens(0);
    step(app.press_key("enter"));
    step(app.wait_for(START_OVER));
    let rejected = iptv_app::sports_rejections();
    step(app.press(START_OVER));
    // The guide's switch delay is a timer on the paused app clock: move it
    // once, then wait for Sports' answer.
    step(app.run_for(DELAY));
    wait_rejected(app, rejected);
    assert_eq!(
        iptv_app::player_opens(0),
        opens,
        "no local player opens for a replay while a cast target is present"
    );
    wait_text(
        app,
        "toast-bubble",
        "Stop casting before starting local playback.",
    );
}

/// The control: the same replay with no cast target opens the player.
#[test]
fn a_sports_replay_without_a_cast_target_opens_the_player() {
    let Some(home) = sports_home!() else { return };
    let tv = GeneratedTv::default();
    let (_server, mut fixture) = playing_local_a(home, &tv, None, true);
    let app = &mut fixture.app;

    back_to_guide(app);
    open_loaded_hub(app);
    let opens = iptv_app::player_opens(0);
    step(app.press_key("enter"));
    step(app.wait_for(START_OVER));
    step(app.press(START_OVER));
    step(app.run_for(DELAY));
    wait_open(app, opens);
}
