//! Step B0b: what a Sports start does to parental access today, pinned from
//! the viewer's side so that the shared admission pipeline (step B2) flips it
//! on purpose. Observable: a protected channel's game is offered in the
//! Sports hub only while its channel is unlocked, and the window is
//! `until_unblocked_channel` (playing an unblocked live channel locks it again).
//!
//! 3a (owner decision 20): a Sports start locks the protected channel again,
//! on the main surface and on a tile, as Live TV does (B2 flipped the tile
//! test, which pinned the old behaviour). A replay applies no "unblocked
//! channel played", so only the content it leaves retires the unlock.
//! Channels, games and the PIN are synthetic.

use std::time::Duration;

use super::*;
use crate::AppHeadlessExt;

/// The PIN prompt leaves once the store has checked the PIN: a store round trip
/// (the test cost makes the hash itself about 3 ms).
const PIN_WAIT: Duration = Duration::from_secs(10);
const SUMMIT: &str = "id:sports-game >> text:Red Valley – Summit";
const LAKE_CITY: &str = "id:sports-timeline >> role:cell[/^Northport – Lake City/]";

/// Local C is protected; the viewer unlocks it from the guide (C plays on the
/// main surface), so its game is offered.
fn unlocked_c(home: crate::isolated::Home) -> (Server, Fixture) {
    let server = streams();
    let mut fixture = launch(&server, home, true, &["Local C"]);
    let app = &mut fixture.app;
    let before = iptv_app::player_opens(0);
    step(app.press("id:guide-ui >> label:/Local C/"));
    step(app.run_for(DELAY));
    unlock(app);
    step(app.wait_for_gone("id:parental-layer >> text:Enter parental PIN", PIN_WAIT));
    wait_open(app, before);
    (server, fixture)
}

/// Presses the rail's Sports hub, going Back while the rail is covered (the
/// guide folds it away behind the timeline while a channel previews, and full
/// screen or an open play-bar menu covers it). One Back is not always enough:
/// each Back is followed by a look at the rail, and the helper gives up with a
/// message after a few (test-stability category 4: act on the end state).
fn open_hub(app: &mut Headless) {
    // A game started from the hub leaves the hub open under it: Back stops
    // there (#1231).
    if app.screen().matches("id:sports-screen").unwrap() {
        return;
    }
    step(app.back_until_pressed("id:navigation-rail >> label:Sports hub", 4));
}

/// Back out of full screen until the video is the guide's preview.
fn back_to_guide(app: &mut Headless) {
    for _ in 0..4 {
        if app.screen().layout_nodes().iter().any(|node| {
            node.test_id.as_deref() == Some("video-player")
                && !node.hidden
                && (100.0..1900.0).contains(&node.bounds.size.width.0)
        }) {
            return;
        }
        step(app.back());
    }
    panic!("Back did not restore the guide preview");
}

/// Opens the hub and returns once its list is on screen: Local B's game is
/// never hidden, so it is the positive sibling to wait for before any read of
/// Local C's game (test-stability category 1: a mounted container is not a
/// populated one).
fn open_loaded_hub(app: &mut Headless) {
    back_to_guide(app);
    open_hub(app);
    wait_text(app, "sports-focused-event", CURRENT_GAME);
    step(app.wait_for(LAKE_CITY));
}

fn close_hub(app: &mut Headless) {
    crate::sports_ui::leave_the_hub(app);
}

/// Red Valley – Summit is only on the protected Local C. Its menu checks the
/// lock as it opens, so a listing kept from an earlier read cannot answer.
fn assert_summit_offered(app: &mut Headless) {
    open_loaded_hub(app);
    step(app.long_press("id:sports-game >> text:Red Valley – Summit >> nth=0"));
    wait_panel_title(app, "Red Valley – Summit");
    step(app.wait_for("id:menu-panel >> role:menuitem[/^Local C/]"));
    step(app.back());
    step(app.wait_for_gone("id:menu-panel >> role:menuitem[/^Local C/]", WAIT));
    close_hub(app);
}

/// Locked: the game leaves the hub once its listing has been read again.
fn assert_summit_hidden(app: &mut Headless) {
    open_loaded_hub(app);
    step(app.wait_for_gone(SUMMIT, WAIT));
    close_hub(app);
}

#[test]
fn a_sports_start_on_the_main_surface_locks_a_protected_channel_again() {
    let Some(home) = sports_home!() else { return };
    let (_server, mut fixture) = unlocked_c(home);
    let app = &mut fixture.app;
    assert_summit_offered(app); // control: unlocked, so offered

    let before = iptv_app::player_opens(0);
    open_hub(app);
    wait_text(app, "sports-focused-event", CURRENT_GAME);
    select(app);
    wait_open(app, before);
    step(app.press("id:sports-preview"));
    step(app.wait_for_gone("id:sports-screen", WAIT));

    // An unblocked channel started by Sports on the main surface locks Local C.
    assert_summit_hidden(app);
}

fn add_local_b_to_multiview(app: &mut Headless) {
    open_hub(app);
    wait_text(app, "sports-focused-event", CURRENT_GAME);
    step(app.long_press("id:sports-timeline >> role:cell[/^Northport – Lake City/] >> nth=0"));
    let add = "id:menu-panel >> role:menuitem[Add Local B live to multiview]";
    step(app.wait_for(add));
    step(app.press(add));
    step(app.run_for(DELAY));
    step(
        app.wait_outside("the game is published on the tile", WAIT, || {
            iptv_app::player_has_source(1)
        }),
    );
    // The tile is mounted (the admitted start commits after its source is
    // published and takes the screen full with both videos): leaving the hub
    // before that races its commit (test-stability category 4).
    step(app.wait_until("both tiles show", WAIT, |screen| {
        screen
            .layout_nodes()
            .iter()
            .filter(|node| node.test_id.as_deref() == Some("video-player") && !node.hidden)
            .count()
            == 2
    }));
}

#[test]
fn a_sports_start_on_a_tile_locks_a_protected_channel_again() {
    let Some(home) = sports_home!() else { return };
    let (_server, mut fixture) = unlocked_c(home);
    let app = &mut fixture.app;
    assert_summit_offered(app); // control: unlocked, so offered
    add_local_b_to_multiview(app);
    crate::sports_ui::leave_the_hub(app);

    // A Sports tile applies "an unblocked channel played" like a Live TV tile
    // and the main surface (owner decision 20, 3a).
    assert_summit_hidden(app);
}

#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_multiview_menu_hands_sound_to_a_sports_tile() {
    if std::env::var_os("PATINA_MULTIVIEW_PROBE").is_none() {
        return;
    }
    let Some(home) = sports_home!() else { return };
    let (_server, mut fixture) = unlocked_c(home);
    let app: &mut Headless = &mut fixture.app;
    add_local_b_to_multiview(app);

    let local_b = "id:multiview-ui >> role:button[/^Local B · muted$/]";
    let listen = "id:tsx-multiview-menu >> role:menuitem[Listen to this]";
    step(app.wait_for(local_b));
    let opens = iptv_app::player_opens(1);
    step(app.press(local_b));
    step(
        app.wait_until("the Sports tile is focused and muted", WAIT, |screen| {
            screen
                .accessibility_state(local_b)
                .is_ok_and(|state| state.selected)
        }),
    );
    step(app.press_key("enter"));
    step(app.wait_for(listen));
    step(app.press(listen));
    step(app.wait_for("role:button[Local B] >> id:multiview-heard"));
    step(app.wait_for("role:button[Local C · muted] >> id:multiview-muted"));
    assert_eq!(iptv_app::player_opens(1), opens);
}

/// Local C is protected and, with `window`, stays unlocked after it is
/// unlocked in the guide (C plays on the main surface).
fn unlocked_c_with(home: crate::isolated::Home, window: &str, archive: bool) -> (Server, Fixture) {
    let server = streams();
    let mut fixture = launch_prepared(
        home,
        &server,
        archive,
        two_live_games(crate::support::now(), true),
        |path, source| {
            lock(&server, path, source, &["Local C".to_owned()]);
            let file = path.parent().unwrap().join("settings.json");
            let (mut settings, _) =
                iptv_settings::Settings::from_json(&std::fs::read_to_string(&file).unwrap())
                    .unwrap();
            settings
                .set(
                    "parental.unlock_window",
                    iptv_settings::Value::choice(window),
                )
                .unwrap();
            std::fs::write(file, settings.to_json_string()).unwrap();
        },
        |_| {},
    );
    let app = &mut fixture.app;
    let before = iptv_app::player_opens(0);
    step(app.press("id:guide-ui >> label:/Local C/"));
    step(app.run_for(DELAY));
    unlock(app);
    step(app.wait_for_gone("id:parental-layer >> text:Enter parental PIN", PIN_WAIT));
    wait_open(app, before);
    (server, fixture)
}

#[test]
fn a_sports_replay_on_the_main_surface_retires_the_protected_channel_it_leaves() {
    let Some(home) = sports_home!() else { return };
    // Every time: the PIN's grant belongs to the channel it opened, and is
    // spent when the viewer leaves that channel's content.
    let (_server, mut fixture) = unlocked_c_with(home, "every_time", true);
    let app = &mut fixture.app;
    assert_summit_offered(app); // control: Local C is playing, unlocked

    let before = iptv_app::player_opens(0);
    open_loaded_hub(app);
    select(app);
    let replay = "id:sports-start-over >> role:button[Start from beginning]";
    step(app.wait_for(replay));
    step(app.press(replay));
    step(app.run_for(DELAY));
    wait_open(app, before);

    // A replay applies no "unblocked channel played"; only the content it
    // leaves (Local C) is retired.
    assert_summit_hidden(app);
}

/// The rail can be covered by more than one layer (here the play bar's menu
/// over a full-screen video): `open_hub` backs out of each until it can press.
#[test]
fn open_hub_backs_out_of_every_layer_that_covers_the_rail() {
    let Some(home) = sports_home!() else { return };
    let (_server, mut fixture) = unlocked_c(home);
    let app = &mut fixture.app;
    crate::browse_fixture::choose_fullscreen(app);
    step(app.press_key("m"));
    assert!(
        app.press_now("id:navigation-rail >> label:Sports hub")
            .is_err(),
        "the rail is covered by the full-screen video and its menu"
    );
    open_hub(app);
    step(app.wait_for("id:sports-screen"));
}

/// With the hub already left, leaving it again fails at once with its own
/// message and goes Back nowhere: a Back there would act on the guide.
#[test]
fn leave_the_hub_without_a_hub_fails_before_any_back() {
    let Some(home) = sports_home!() else { return };
    let (_server, mut fixture) = unlocked_c(home);
    let app = &mut fixture.app;
    open_hub(app);
    step(app.wait_for("id:sports-screen"));
    crate::sports_ui::leave_the_hub(app);
    let texts = |app: &Headless| -> Vec<String> {
        app.screen()
            .texts()
            .into_iter()
            .map(str::to_owned)
            .collect()
    };
    let before = texts(app);
    let error = crate::sports_ui::try_leave_the_hub(app).unwrap_err();
    assert!(
        error.starts_with("leave_the_hub: the Sports hub is not open"),
        "{error}"
    );
    assert_eq!(texts(app), before, "the screen changed: a Back was pressed");
}

/// If parental controls lock while a Sports guide read is in flight (for
/// example, while the Live TV banner keeps `needs_snapshot` true), the read's
/// result was authorized under the old parental revision and must not be
/// cached under the new one. A usable read under the locked revision must
/// publish before the hub can show the re-locked channel's game as hidden.
#[test]
fn a_parental_lock_during_an_in_flight_read_does_not_cache_the_old_snapshot() {
    fn here() {}
    let Some(home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[
            ("PATINA_SPORTS_HUB", "1"),
            ("IPTV_TEST_USE_ENGINE_WALL_CLOCK", "1"),
        ],
    ) else {
        return;
    };
    parental_lock_during_read(home, false);
}

/// A truncated unlocked answer can cause a usable locked retry before the
/// hub opens. The cache may then legitimately serve that new snapshot.
#[test]
fn a_parental_lock_during_a_truncated_read_accepts_the_locked_retry() {
    fn here() {}
    let Some(home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[
            ("PATINA_SPORTS_HUB", "1"),
            ("IPTV_TEST_USE_ENGINE_WALL_CLOCK", "1"),
        ],
    ) else {
        return;
    };
    parental_lock_during_read(home, true);
}

fn parental_lock_during_read(home: crate::isolated::Home, truncate: bool) {
    let (_server, mut fixture) = unlocked_c(home);
    let app = &mut fixture.app;

    // Enter fullscreen on the unlocked Local C so the Live TV banner keeps
    // `needs_snapshot` true across channel zaps.
    crate::browse_fixture::choose_fullscreen(app);
    step(
        app.wait_outside("initial live-banner read published", WAIT, || {
            iptv_app::sports_hub_current_reads() >= 1
        }),
    );

    // Start a fresh read under the unlocked parental revision and park its answer.
    let before_publishes = iptv_app::sports_hub_publishes();
    if truncate {
        iptv_app::truncate_next_sports_reads(1);
    }
    let held = iptv_app::hold_sports_read_after(0);
    step(app.fast_forward(Duration::from_secs(300)));
    step(
        app.wait_outside("in-flight unlocked read is parked", WAIT, || {
            held.wait_entered(Duration::ZERO)
        }),
    );

    // While the read is parked, zap to unblocked Local B in fullscreen: this
    // re-locks Local C (bumping parental_access_revision) without canceling
    // the in-flight live-banner read.
    let before_opens = iptv_app::player_opens(0);
    step(app.remote_tap(nsh_tv::RemoteKey::ChannelDown));
    step(app.run_for(DELAY));
    wait_open(app, before_opens);

    // Release the old unlocked read and wait for it to publish.
    let current_reads_before_release = iptv_app::sports_hub_current_reads();
    drop(held);
    step(app.wait_outside("parked read published", WAIT, || {
        iptv_app::sports_hub_publishes() > before_publishes
    }));

    // A truncated answer schedules its retry immediately, while the complete
    // stale answer requires a fresh read when returning to the hub.
    if truncate {
        step(
            app.wait_outside("locked retry published before opening hub", WAIT, || {
                iptv_app::sports_hub_current_reads() > current_reads_before_release
            }),
        );
    }
    open_loaded_hub(app);
    step(
        app.wait_outside("hub re-read under locked parental revision", WAIT, || {
            iptv_app::sports_hub_current_reads() > current_reads_before_release
        }),
    );
    step(app.wait_for_gone(SUMMIT, WAIT));
    close_hub(app);
}
