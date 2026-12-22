//! Which player is heard (#135, `docs/interaction.md`, "Which player is
//! heard"): exactly one, chosen with a visible Listen to this, never moved
//! by focus. In multiview: focus moves (keys, taps, menus, enlarging)
//! leave the sound alone, Listen to this (the tile's menu, the pointer
//! chrome's button) moves it, the heard tile shows a speaker and the
//! others a muted one, removing the heard tile hands it back to the one
//! heard before, and a detour, enlarging, reducing and resizing keep it
//! with no stream opened. On the desktop: the main player and two player
//! windows (one compact), exactly one heard, each showing it, Listen to
//! this in any of them, and closing the heard one handing it back.
//!
//! With the optional "Sound follows the selected tile" on (#179), each
//! focus move in multiview takes the sound instead, while the detour,
//! enlarging, reducing and removing keep the rules above; its settings
//! row works by remote, keyboard, tap and click, and is saved.
//!
//! Synthetic data only: the generated desktop fixture of
//! `desktop_workflows`.

use crate::AppHeadlessExt;
use std::time::Duration;

use crate::desktop_workflows::{Observed, channel, show_controls, start};
use crate::headless::Headless;
use crate::personalization::step;
use nsh_core::{Size, prelude::*};
use serde_json::json;

const PICKER: &str = "id:multiview-picker";
const MENU: &str = "id:multiview-menu";

/// The tile showing `n`'s channel.
pub(crate) fn tile(n: usize) -> String {
    format!("id:multiview-ui >> role:button[/^{}/]", channel(n))
}

/// Every surface's stream opens so far.
fn opens(surfaces: usize) -> Vec<u64> {
    (0..surfaces).map(iptv_app::player_opens).collect()
}

/// Exactly one surface heard, `heard`; the others muted.
fn only_heard(app: &mut Headless, seen: &Observed, surfaces: usize, heard: usize, what: &str) {
    let surfaces: Vec<usize> = (0..surfaces).collect();
    heard_exactly(app, seen, &surfaces, &[heard], what);
}

/// Of `surfaces`, exactly the ones in `heard` unmuted (a player's own sound
/// is on), waited for on the players' published `muted` props.
fn heard_exactly(
    app: &mut Headless,
    seen: &Observed,
    surfaces: &[usize],
    heard: &[usize],
    what: &str,
) {
    seen.wait(app, what, Duration::from_secs(5), |seen| {
        surfaces.iter().all(|surface| {
            seen.player(*surface).is_some()
                && seen.prop(*surface, "muted") == json!(!heard.contains(surface))
        })
    });
}

/// The speakers on the tiles: `heard` with sound on, `muted` without.
///
/// Waits for the screen to show them: the badges are drawn after the players'
/// props change, so a count read at once could be the old one.
fn speakers(app: &mut Headless, heard: usize, muted: usize) {
    step(app.wait_until(
        &format!("{heard} speakers on and {muted} muted on the tiles"),
        Duration::from_secs(5),
        |screen| {
            screen.count("id:multiview-heard").unwrap() == heard
                && screen.count("id:multiview-muted").unwrap() == muted
        },
    ));
}

/// The badges: one speaker (on `n`'s tile), the others muted.
fn badges(app: &Headless, tiles: usize, n: usize) {
    let screen = app.screen();
    assert_eq!(screen.count("id:multiview-heard").unwrap(), 1);
    assert_eq!(screen.count("id:multiview-muted").unwrap(), tiles - 1);
    assert!(
        screen
            .matches(&format!("{} >> id:multiview-heard", tile(n)))
            .unwrap(),
        "the speaker on {}",
        channel(n)
    );
}

/// Picks `n` in the open multiview picker.
pub(crate) fn pick(app: &mut Headless, n: usize) {
    let row = format!("{PICKER} >> text:/  {}$/", channel(n));
    step(app.wait_for(&row));
    step(app.press(&row));
    step(app.wait_for_gone(PICKER, Duration::from_secs(2)));
    step(app.wait_for(&tile(n)));
}

/// Tile `n`'s menu item `item`: a tap focuses the tile, the next opens
/// its menu.
fn menu(app: &mut Headless, n: usize, item: &str) {
    for _ in 0..2 {
        if app.screen().matches(MENU).unwrap() {
            break;
        }
        step(app.press(&tile(n)));
    }
    let item = format!("{MENU} >> text:{item}");
    step(app.wait_for(&item));
    step(app.press(&item));
    step(app.wait_for_gone(MENU, Duration::from_secs(2)));
}

/// Whether tile `n`'s menu offers `item` (the menu closes again).
fn offers(app: &mut Headless, n: usize, item: &str) -> bool {
    for _ in 0..2 {
        if app.screen().matches(MENU).unwrap() {
            break;
        }
        step(app.press(&tile(n)));
    }
    step(app.wait_for(MENU));
    let offered = app
        .screen()
        .matches(&format!("{MENU} >> text:{item}"))
        .unwrap();
    step(app.back());
    step(app.wait_for_gone(MENU, Duration::from_secs(2)));
    offered
}

#[test]
fn multiview_focus_never_moves_the_sound_and_listen_to_this_does() {
    let Some(home) = isolated!() else { return };
    let mut fixture = start(home, |_| {});
    let app = &mut fixture.app;
    let seen = fixture.seen.clone();

    // Desk 03 full screen, then multiview: it is the first tile, Desk 05
    // and Desk 07 are added; the sound stays on Desk 03.
    three_tiles(app, &seen);
    only_heard(app, &seen, 3, 0, "adding tiles takes no sound");
    badges(app, 3, 3);
    assert!(
        app.screen()
            .matches("id:multiview-ui >> role:button[/^Desk 05 · muted$/]")
            .unwrap(),
        "a screen reader hears which tiles are muted"
    );
    let opened = opens(3);

    // Focus moves: the arrows, taps, a menu opened and closed, enlarging.
    for key in ["left", "right", "up", "down", "right"] {
        step(app.press_key(key));
        only_heard(app, &seen, 3, 0, key);
    }
    step(app.press(&tile(7)));
    only_heard(app, &seen, 3, 0, "a tap");
    assert!(
        offers(app, 7, "Listen to this"),
        "a tile not heard offers Listen to this"
    );
    assert!(!offers(app, 3, "Listen to this"), "the heard tile does not");
    menu(app, 7, "Enlarge screen");
    only_heard(app, &seen, 3, 0, "enlarging");
    badges(app, 3, 3);

    // Listen to this on Desk 07 (surface 2): the sound moves there only.
    menu(app, 7, "Listen to this");
    only_heard(app, &seen, 3, 2, "Listen to this");
    badges(app, 3, 7);
    // Working on another tile keeps it there.
    step(app.press(&tile(5)));
    step(app.press_key("left"));
    menu(app, 5, "Enlarge screen");
    only_heard(app, &seen, 3, 2, "another tile enlarged");
    menu(app, 5, "Reduce screen");
    for (w, h) in [(1920.0, 1080.0), (800.0, 600.0), (1280.0, 720.0)] {
        step(app.set_viewport(Size::new(px(w), px(h))));
        only_heard(app, &seen, 3, 2, &format!("{w}x{h}"));
    }
    badges(app, 3, 7);
    assert_eq!(
        opens(3),
        opened,
        "focus, enlarging and resizing open nothing"
    );

    // A detour: Desk 05, its sound off, full screen on surface 0 stays silent
    // meanwhile; back on the grid Desk 07 is heard again and nothing more
    // opened.
    menu(app, 5, "Full screen");
    step(app.wait_for_gone("id:multiview-tile", Duration::from_secs(2)));
    heard_exactly(
        app,
        &seen,
        &[0, 1, 2],
        &[],
        "the detour's full-screen tile has its sound off",
    );
    // Wait for the surface-0/surface-1 trade's asynchronous source preparation
    // to finish before snapshotting `detour`, so returning to the grid only
    // checks that going back itself opens nothing more.
    step(app.wait_outside(
        "detour swap opened traded surfaces",
        Duration::from_secs(10),
        || iptv_app::player_opens(0) > opened[0] && iptv_app::player_opens(1) > opened[1],
    ));
    let detour = opens(3);
    step(app.back());
    step(app.wait_for(&tile(7)));
    only_heard(app, &seen, 3, 2, "back on the grid");
    badges(app, 3, 7);
    assert_eq!(opens(3), detour, "the way back opens nothing");

    // Removing the heard tile (its ✕): the sound goes back to Desk 03,
    // heard before it (now on surface 1, traded for the detour).
    step(app.hover(&tile(7)));
    let remove = format!("label:Remove screen: {}", channel(7));
    if !app.screen().matches(&remove).unwrap() {
        step(app.press(&tile(7)));
    }
    step(app.wait_for(&remove));
    step(app.press(&remove));
    step(app.wait_for_gone(&tile(7), Duration::from_secs(2)));
    only_heard(app, &seen, 2, 1, "the heard tile removed");
    badges(app, 2, 3);

    // The pointer chrome's speaker button on Desk 05 moves it there.
    step(app.hover(&tile(5)));
    let listen = format!("label:Listen to this: {}", channel(5));
    if !app.screen().matches(&listen).unwrap() {
        step(app.press(&tile(5)));
    }
    step(app.wait_for(&listen));
    step(app.press(&listen));
    only_heard(app, &seen, 2, 0, "the pointer's Listen to this");
    badges(app, 2, 5);

    // By keys alone, as a remote: focus Desk 03, OK opens its menu, Down
    // to Listen to this (after Add screen, Search and add, Change channel
    // and Pause), OK.
    step(app.press(&tile(3)));
    step(app.press_key("enter"));
    step(app.wait_for(&format!("{MENU} >> text:Listen to this")));
    for _ in 0..4 {
        step(app.press_key("down"));
    }
    step(app.press_key("enter"));
    step(app.wait_for_gone(MENU, Duration::from_secs(2)));
    only_heard(app, &seen, 2, 1, "the remote's Listen to this");
    badges(app, 2, 3);
}

/// Plays Desk 03 full screen and opens multiview with Desk 05 and Desk 07
/// added (surfaces 0, 1 and 2).
fn three_tiles(app: &mut Headless, seen: &Observed) {
    crate::desktop_workflows::play_then_guide(app, seen, 3);
    step(app.press("id:guide-ui >> text:Desk 03"));
    show_controls(app, "id:app-ui >> label:Multiview");
    step(app.press("id:app-ui >> label:Multiview"));
    pick(app, 5);
    menu(app, 5, "Add screen");
    pick(app, 7);
    step(
        app.wait_outside("three tiles play", Duration::from_secs(5), || {
            (0..3).all(iptv_app::player_has_source)
        }),
    );
}

#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_multiview_menu_routes_focus_sound_and_rejects_a_reused_tile_command() {
    if std::env::var_os("PATINA_LAB_SLOTS").is_none() {
        return;
    }
    let Some(home) = isolated!() else { return };
    let mut fixture = start(home, |_| {});
    let app = &mut fixture.app;
    let seen = fixture.seen.clone();
    let probing = std::env::var_os("PATINA_MULTIVIEW_PROBE").is_some();
    let mixed_menu = "id:tsx-multiview-menu";
    let remove = "id:tsx-multiview-menu >> role:menuitem[Remove screen]";
    let listen = "id:tsx-multiview-menu >> role:menuitem[Listen to this]";
    let focus = "id:tsx-multiview-menu >> role:menuitem[Search and add]";

    three_tiles(app, &seen);
    let original_opens = opens(3);
    step(app.press(&tile(5)));
    step(
        app.wait_until("Desk 05 selected", Duration::from_secs(5), |screen| {
            screen
                .accessibility_state(&tile(5))
                .is_ok_and(|state| state.selected)
        }),
    );
    only_heard(app, &seen, 3, 0, "a focus move does not take the sound");
    step(app.press_key("enter"));
    step(app.wait_for(listen));
    step(app.press_key("down"));
    step(app.wait_until(
        "TSX menu shows native keyboard focus",
        Duration::from_secs(5),
        |screen| {
            screen
                .accessibility_state(focus)
                .is_ok_and(|state| state.selected)
        },
    ));
    if probing {
        step(app.press("id:multiview-capture"));
        step(app.wait_for("id:multiview-captured"));
    }
    step(app.press(listen));
    step(app.wait_for_gone(listen, Duration::from_secs(5)));
    only_heard(app, &seen, 3, 1, "the TSX menu takes the sound");
    assert_eq!(
        opens(3),
        original_opens,
        "navigation and sound never reopen streams"
    );

    step(app.press_key("enter"));
    step(app.wait_for(remove));
    step(app.press(remove));
    step(app.wait_for_gone(&tile(5), Duration::from_secs(5)));
    heard_exactly(
        app,
        &seen,
        &[0, 2],
        &[0],
        "removal returns sound to Desk 03",
    );
    menu(app, 7, "Add screen");
    pick(app, 9);
    step(app.wait_outside(
        "the replacement has opened on surface 1",
        Duration::from_secs(5),
        || iptv_app::player_has_source(1) && iptv_app::player_opens(1) > original_opens[1],
    ));
    step(app.press_key("enter"));
    step(app.wait_for(remove));
    if probing {
        step(app.press("id:multiview-replay"));
        step(app.wait_for("id:multiview-rejected"));
        step(app.wait_for(remove));
        only_heard(
            app,
            &seen,
            3,
            0,
            "replaying the old Remove keeps the replacement and sound",
        );
    }
    step(app.press(remove));
    step(app.wait_for_gone(mixed_menu, Duration::from_secs(5)));
    step(app.wait_for_gone(&tile(9), Duration::from_secs(5)));
    step(app.wait_for(&tile(7)));
}

fn show_grid_toolbar(app: &mut Headless, exit: &str) {
    if !app.screen().matches(exit).unwrap() {
        // The video center can be a tile. Use the gap outside all tiles.
        step(app.press_at(
            "label:Video",
            nsh_core::geometry::Point::new(px(1.0), px(1.0)),
        ));
    }
    step(app.wait_for(exit));
}

#[test]
fn multiview_exit_stays_available_beside_an_update_notice() {
    let Some(home) = isolated!() else { return };
    let api = crate::app_updates::Api::start();
    let endpoint = std::env::var("IPTV_TEST_UPDATE_API").unwrap();
    let target = iptv_import::work_ledger::server_target(&endpoint).unwrap();
    let parked = iptv_import::work_ledger::hold_server(target.split_once('/').unwrap().0);
    let mut fixture = start(home, |_| {});
    let app = &mut fixture.app;
    let seen = fixture.seen.clone();
    const WAIT: Duration = Duration::from_secs(10);
    const NOTICE: &str = "id:app-update-notice";
    const EXIT: &str = "id:multiview-ui >> role:button[Exit multiview]";

    crate::desktop_workflows::play_then_guide(app, &seen, 3);
    step(app.press("id:guide-ui >> text:Desk 03"));
    show_controls(app, "id:app-ui >> label:Multiview");
    step(app.press("id:app-ui >> label:Multiview"));
    pick(app, 5);
    step(app.press(&tile(3)));
    step(
        app.wait_until("Desk 03 is the active tile", WAIT, |screen| {
            screen
                .accessibility_state(&tile(3))
                .is_ok_and(|state| state.selected)
        }),
    );
    show_grid_toolbar(app, EXIT);
    step(app.wait_outside("the update request is held", WAIT, || api.requests() > 0));

    let opens = iptv_app::player_opens(0);
    api.serve(200, crate::app_updates::release("9.8.7", true));
    drop(parked);
    step(app.wait_for_within(NOTICE, WAIT));
    step(app.wait_for_within(EXIT, WAIT));
    step(app.press(EXIT));
    step(app.wait_for_gone(&tile(5), WAIT));
    step(app.wait_for(NOTICE));
    assert_eq!(iptv_app::player_opens(0), opens);
}

#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_multiview_exit_survives_a_channel_label_refresh() {
    use crate::personalization::{self, M3U};
    use iptv_providers::{
        SecretUrl,
        model::{M3uSourceConfig, SourceConfig},
    };
    use iptv_settings::{Settings, Value};
    use nsh_core::platform::{Idiom, Os};

    if std::env::var_os("PATINA_MULTIVIEW_CONTROLS_PROBE").is_none() {
        return;
    }
    let Some(home) = isolated!() else { return };
    const WAIT: Duration = Duration::from_secs(10);
    const EXIT: &str = "id:tsx-multiview-toolbar >> role:button[Exit multiview]";
    const PICKER_ROW: &str = "id:multiview-picker >> text:/Local B$/";
    let (release, received) = std::sync::mpsc::channel();
    let received = std::sync::Mutex::new(Some(received));
    let requested = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let server_requested = requested.clone();
    let server = crate::support::Server::start_with(&[], move |request| {
        if request == "/playlist.m3u"
            && let Some(received) = received.lock().unwrap().take()
        {
            server_requested.store(true, std::sync::atomic::Ordering::Release);
            let _ = received.recv();
        }
    });
    let url = server.url("/playlist.m3u");
    let playlist = M3U.replace("http://example.test", &server.base);
    // M3U identity normalizes name casing. This changes its display name
    // without replacing the channel the tile already owns.
    server.set("/playlist.m3u", playlist.replace("Local B", "LOCAL B"));
    let parked = iptv_import::work_ledger::hold_server(
        iptv_import::work_ledger::server_target(&url).unwrap(),
    );
    let mut settings = Settings::new();
    settings.set("guide.autoplay", Value::Bool(false)).unwrap();
    settings
        .set("general.app_update_frequency", Value::choice("never"))
        .unwrap();
    let mut fixture = personalization::launch_playlist(
        home,
        settings,
        &playlist,
        |path, source| {
            let mut store = crate::isolated::open_database(path).unwrap();
            let mut stored = store.source(source).unwrap().unwrap().source;
            stored.config = SourceConfig::M3u(M3uSourceConfig {
                location: SecretUrl::new(url),
                user_agent: None,
                referrer: None,
                origin: None,
            });
            store.update_source(source, &stored).unwrap();
            store.set_source_policy(source, Default::default()).unwrap();
        },
        |config| {
            config.environment.os = Os::Linux;
            config.environment.idiom = Idiom::Desktop;
        },
        |_| {},
    );
    let app = &mut fixture.app;
    step(app.press("id:guide-ui >> text:Local A"));
    step(app.run_for(Duration::from_millis(500)));
    step(app.wait_outside("Local A publishes its stream", WAIT, || {
        iptv_app::player_has_source(0)
    }));
    if !crate::desktop_workflows::video_full_screen(app) {
        step(app.press("id:guide-ui >> text:Local A"));
    }
    show_controls(app, "id:app-ui >> label:Multiview");
    step(app.press("id:app-ui >> label:Multiview"));
    step(app.press(PICKER_ROW));
    step(app.wait_for_gone(PICKER, WAIT));
    step(
        app.wait_outside("both tiles publish their streams", WAIT, || {
            iptv_app::player_has_source(0) && iptv_app::player_has_source(1)
        }),
    );
    let first = "id:multiview-ui >> role:button[Local A]";
    step(app.press(first));
    step(
        app.wait_until("Local A is the active Exit target", WAIT, |screen| {
            screen
                .accessibility_state(first)
                .is_ok_and(|state| state.selected)
        }),
    );
    show_grid_toolbar(app, EXIT);
    step(app.wait_for("id:tsx-multiview-tile-actions >> role:button[Remove screen: Local B]"));
    step(app.press("id:capture-multiview-exit"));
    step(app.wait_for("id:captured-exit"));
    let before = opens(2);
    let renamed = app
        .screen()
        .id("id:multiview-ui >> role:button[/^Local B/]")
        .unwrap();
    step(app.wait_outside("the playlist refresh is held", WAIT, || {
        requested.load(std::sync::atomic::Ordering::Acquire)
    }));

    release.send(()).unwrap();
    drop(parked);
    step(app.wait_for_within(
        "id:tsx-multiview-tile-actions >> role:button[Remove screen: LOCAL B]",
        WAIT,
    ));
    assert_eq!(opens(2), before);
    assert_eq!(
        app.screen()
            .id("id:multiview-ui >> role:button[/^LOCAL B/]"),
        Ok(renamed)
    );
    step(app.press("id:replay-multiview-exit"));
    step(app.wait_until(
        "the captured Exit closes the grid or reports rejection",
        WAIT,
        |screen| {
            !screen.matches("id:multiview-tile").unwrap()
                || screen.matches("id:exit-replay-false").unwrap()
        },
    ));
    assert!(
        !app.screen().matches("id:multiview-tile").unwrap(),
        "the label refresh rejected the captured Exit"
    );
    assert_eq!(iptv_app::player_opens(0), before[0]);
}

#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_multiview_controls_reject_rapid_and_retired_actions() {
    if std::env::var_os("PATINA_MULTIVIEW_CONTROLS_PROBE").is_none() {
        return;
    }
    let Some(home) = isolated!() else { return };
    let mut fixture = start(home, |_| {});
    let app = &mut fixture.app;
    let seen = fixture.seen.clone();
    const TOOLBAR: &str = "id:tsx-multiview-toolbar";
    const EXIT: &str = "id:tsx-multiview-toolbar >> role:button[Exit multiview]";
    const HINT: &str = "id:tsx-multiview-hint";
    const WAIT: Duration = Duration::from_secs(5);
    let show_toolbar = |app: &mut Headless| show_grid_toolbar(app, EXIT);

    crate::desktop_workflows::play_then_guide(app, &seen, 3);
    step(app.press("id:guide-ui >> text:Desk 03"));
    show_controls(app, "id:app-ui >> label:Multiview");
    step(app.press("id:app-ui >> label:Multiview"));
    step(app.wait_for(&format!("{PICKER} >> text:/Desk 05/")));
    step(app.press_key("down"));
    step(app.back());
    step(app.wait_for_gone(PICKER, WAIT));
    step(app.wait_for(HINT));
    assert!(!app.screen().matches(TOOLBAR).unwrap());
    step(app.fast_forward(Duration::from_millis(5_001)));
    step(app.wait_for_gone(HINT, WAIT));

    show_toolbar(app);
    assert_eq!(app.screen().count(TOOLBAR).unwrap(), 1);
    step(app.press_now("id:multiview-add-then-exit"));
    step(app.wait_for(&format!("{PICKER} >> text:/Desk 05/")));
    step(app.wait_for_gone(TOOLBAR, WAIT));
    pick(app, 5);
    show_toolbar(app);
    step(app.wait_for("id:add-exit-true-false"));
    assert_eq!(app.screen().count(TOOLBAR).unwrap(), 1);
    step(app.press("id:tsx-multiview-toolbar >> role:button[Add screen]"));
    pick(app, 7);
    step(app.wait_outside("three tile sources published", WAIT, || {
        (0..3).all(iptv_app::player_has_source)
    }));
    let baseline = opens(3);

    step(app.press(&tile(3)));
    step(app.wait_until("Desk 03 is selected", WAIT, |screen| {
        screen
            .accessibility_state(&tile(3))
            .is_ok_and(|state| state.selected)
    }));
    step(app.press_key("right"));
    let selected = tile(5);
    step(
        app.wait_until("Desk 05 is selected by keys", WAIT, |screen| {
            screen
                .accessibility_state(&selected)
                .is_ok_and(|state| state.selected)
        }),
    );
    step(app.wait_for_gone(TOOLBAR, WAIT));
    only_heard(
        app,
        &seen,
        3,
        0,
        "keyboard tile selection keeps the current audio",
    );
    show_toolbar(app);
    step(app.press_now(&format!("{} >> id:double-multiview-size", tile(5))));
    step(app.wait_for("id:size-true-false"));
    step(app.wait_for("id:tsx-multiview-tile-actions >> role:button[Reduce screen: Desk 05]"));
    assert_eq!(opens(3), baseline);
    step(app.press("id:tsx-multiview-tile-actions >> role:button[Reduce screen: Desk 05]"));
    step(app.wait_for("id:tsx-multiview-tile-actions >> role:button[Enlarge screen: Desk 05]"));

    step(app.press("id:tsx-multiview-tile-actions >> role:button[Listen to this: Desk 05]"));
    only_heard(app, &seen, 3, 1, "typed Listen changes only audio");
    assert_eq!(opens(3), baseline);
    step(app.press(&format!("{} >> id:capture-multiview-remove", tile(5))));
    step(app.wait_for("id:captured-remove"));
    step(app.press("id:tsx-multiview-tile-actions >> role:button[Remove screen: Desk 05]"));
    step(app.wait_for_gone(&tile(5), WAIT));
    show_toolbar(app);
    step(app.press("id:tsx-multiview-toolbar >> role:button[Add screen]"));
    pick(app, 9);
    step(
        app.wait_outside("Desk 09 opened on reused surface 1", WAIT, || {
            iptv_app::player_has_source(1) && iptv_app::player_opens(1) == baseline[1] + 1
        }),
    );
    show_toolbar(app);
    let after_reuse = opens(3);
    step(app.press("id:replay-multiview-remove"));
    step(app.wait_for("id:remove-replay-false"));
    step(app.wait_for(&tile(9)));
    assert_eq!(opens(3), after_reuse);
    only_heard(
        app,
        &seen,
        3,
        0,
        "a retired Remove leaves audio with Desk 03",
    );
    step(app.press(&format!("{} >> id:capture-multiview-remove", tile(9))));
    step(app.wait_for("id:captured-remove"));
    menu(app, 9, "Change channel");
    pick(app, 11);
    step(
        app.wait_outside("Desk 11 replaces Desk 09 on surface 1", WAIT, || {
            iptv_app::player_has_source(1) && iptv_app::player_opens(1) == after_reuse[1] + 1
        }),
    );
    show_toolbar(app);
    let after_replace = opens(3);
    step(app.press("id:replay-multiview-remove"));
    step(app.wait_for("id:remove-replay-false"));
    step(app.wait_for(&tile(11)));
    assert_eq!(opens(3), after_replace);
    step(app.press("id:tsx-multiview-tile-actions >> role:button[Remove screen: Desk 11]"));
    step(app.wait_for_gone(&tile(11), WAIT));
    step(app.wait_for(&tile(7)));
}

#[test]
fn returning_to_multiview_cancels_the_digit_from_the_full_screen_tile() {
    let Some(home) = isolated!() else { return };
    let mut fixture = start(home, |_| {});
    let app = &mut fixture.app;
    let seen = fixture.seen.clone();
    three_tiles(app, &seen);

    menu(app, 3, "Full screen");
    step(app.wait_for_gone(&tile(3), Duration::from_secs(2)));
    let before = iptv_app::main_tune_requests();
    step(app.press_key("4"));
    step(app.wait_for("id:app-notice >> text:4"));

    // The play bar returns to the grid without opening a picker or
    // consuming the digit through Back.
    let return_to_grid = "id:play-bar-layer >> label:Back to multiview";
    show_controls(app, return_to_grid);
    step(app.press(return_to_grid));
    step(app.wait_for(&tile(3)));
    assert!(!app.screen().matches(PICKER).unwrap());

    // Only the grid's internal menu is used for the second detour.
    // By the time the digit timer expires, no grid or picker is open.
    menu(app, 3, "Full screen");
    step(app.wait_for_gone(&tile(3), Duration::from_secs(2)));
    step(app.run_for(Duration::from_millis(1_500)));
    assert_eq!(
        iptv_app::main_tune_requests(),
        before,
        "leaving the grid must not revive the number"
    );
}

/// #1199: a tile's own Sound on/off holds when it is opened full screen: a
/// tile with its sound off stays silent there, one with it on is heard.
#[test]
fn a_tile_with_its_sound_off_stays_silent_full_screen_and_one_with_it_on_is_heard() {
    let Some(home) = isolated!() else { return };
    let mut fixture = start(home, |_| {});
    let app = &mut fixture.app;
    let seen = fixture.seen.clone();
    let all = [0, 1, 2];

    // Desk 03 is heard on surface 0; Desk 05 (surface 1) and Desk 07 are off.
    three_tiles(app, &seen);
    heard_exactly(app, &seen, &all, &[0], "only Desk 03 starts heard");

    // Desk 05, its sound off, full screen: it takes surface 0 and nothing is
    // heard (Desk 03, traded to surface 1, is hidden behind it).
    menu(app, 5, "Full screen");
    step(app.wait_for_gone("id:multiview-tile", Duration::from_secs(2)));
    heard_exactly(
        app,
        &seen,
        &all,
        &[],
        "a tile with its sound off is silent full screen",
    );

    // Back on the grid the sounds are as they were: Desk 03, on surface 1.
    step(app.back());
    step(app.wait_for(&tile(7)));
    heard_exactly(app, &seen, &all, &[1], "back on the grid");

    // Desk 05's sound on (it is on surface 0 now), then full screen: heard.
    menu(app, 5, "Sound on");
    heard_exactly(app, &seen, &all, &[0, 1], "Desk 05's sound on");
    menu(app, 5, "Full screen");
    step(app.wait_for_gone("id:multiview-tile", Duration::from_secs(2)));
    heard_exactly(
        app,
        &seen,
        &all,
        &[0],
        "a tile with its sound on is heard full screen",
    );
    step(app.back());
    step(app.wait_for(&tile(7)));
    heard_exactly(app, &seen, &all, &[0, 1], "back on the grid again");
}

/// #1199: when multiview closes, the tile that carries on as the main player
/// keeps its own sound: Desk 05, silent full screen, stays silent whatever a
/// hidden tile's sound was.
#[test]
fn closing_multiview_keeps_the_surviving_tiles_own_sound_off() {
    let Some(home) = isolated!() else { return };
    let mut fixture = start(home, |_| {});
    let app = &mut fixture.app;
    let seen = fixture.seen.clone();
    let all = [0, 1, 2];

    // Desk 03 (surface 0) is heard; Desk 05 and Desk 07 are off.
    three_tiles(app, &seen);
    heard_exactly(app, &seen, &all, &[0], "only Desk 03 starts heard");

    // Desk 05, its sound off, full screen: silent, with Desk 03 on behind it.
    menu(app, 5, "Full screen");
    step(app.wait_for_gone("id:multiview-tile", Duration::from_secs(2)));
    heard_exactly(app, &seen, &all, &[], "Desk 05 is silent full screen");
    step(app.back());
    step(app.wait_for(&tile(7)));
    heard_exactly(app, &seen, &all, &[1], "Desk 03 is on, behind the grid");

    // Exit multiview: Desk 05 carries on as the main player, still silent.
    show_controls(app, "label:Exit multiview");
    step(app.press("label:Exit multiview"));
    step(app.wait_for_gone("id:multiview-tile", Duration::from_secs(3)));
    step(
        app.wait_outside("the other tiles stop", Duration::from_secs(5), || {
            !iptv_app::player_has_source(1) && !iptv_app::player_has_source(2)
        }),
    );
    heard_exactly(
        app,
        &seen,
        &[0],
        &[],
        "the main player keeps Desk 05's silence",
    );
}

/// #1199: the main player's Mute is the main player's own sound; it never
/// silences a tile whose Sound is on, in the published `muted` prop or the
/// speaker badge.
#[test]
fn the_main_players_mute_does_not_silence_a_tile_with_its_sound_on() {
    let Some(home) = isolated!() else { return };
    let mut fixture = start(home, |_| {});
    let app = &mut fixture.app;
    let seen = fixture.seen.clone();
    let all = [0, 1, 2];

    // Desk 03 full screen, muted by its Mute; then multiview with two more.
    crate::desktop_workflows::play_then_guide(app, &seen, 3);
    step(app.press("id:guide-ui >> text:Desk 03"));
    show_controls(app, "id:app-ui >> label:Mute");
    step(app.press("id:app-ui >> label:Mute"));
    show_controls(app, "id:app-ui >> label:Multiview");
    step(app.press("id:app-ui >> label:Multiview"));
    pick(app, 5);
    menu(app, 5, "Add screen");
    pick(app, 7);
    step(
        app.wait_outside("three tiles play", Duration::from_secs(5), || {
            (0..3).all(iptv_app::player_has_source)
        }),
    );
    heard_exactly(
        app,
        &seen,
        &all,
        &[],
        "the muted main player's tile is silent",
    );

    // Desk 05's Sound on: it is heard, whatever the main window's Mute says.
    menu(app, 5, "Sound on");
    heard_exactly(app, &seen, &all, &[1], "Desk 05 is heard");
    speakers(app, 1, 2);
}

/// Opens multiview on Desk 03 (full screen, `muted` or not) with Desk 05 and
/// Desk 07 added: surfaces 0, 1 and 2.
fn three_tiles_after(app: &mut Headless, seen: &Observed, mute: bool) {
    crate::desktop_workflows::play_then_guide(app, seen, 3);
    step(app.press("id:guide-ui >> text:Desk 03"));
    if mute {
        show_controls(app, "id:app-ui >> label:Mute");
        step(app.press("id:app-ui >> label:Mute"));
    }
    show_controls(app, "id:app-ui >> label:Multiview");
    step(app.press("id:app-ui >> label:Multiview"));
    pick(app, 5);
    menu(app, 5, "Add screen");
    pick(app, 7);
    step(
        app.wait_outside("three tiles play", Duration::from_secs(5), || {
            (0..3).all(iptv_app::player_has_source)
        }),
    );
}

/// Exit multiview from the grid: the focused tile carries on full screen.
fn exit_multiview(app: &mut Headless) {
    show_controls(app, "label:Exit multiview");
    step(app.press("label:Exit multiview"));
    step(app.wait_for_gone("id:multiview-tile", Duration::from_secs(3)));
    step(
        app.wait_outside("the other tiles stop", Duration::from_secs(5), || {
            !iptv_app::player_has_source(1) && !iptv_app::player_has_source(2)
        }),
    );
}

/// #1199: the main player's Mute becomes its first tile's sound off when
/// multiview opens, and no hidden Mute is left behind: Desk 03 turned on in
/// the session is still heard once multiview closes on it.
#[test]
fn a_muted_main_player_hands_its_mute_to_the_tile_and_gets_the_tiles_sound_back() {
    let Some(home) = isolated!() else { return };
    let mut fixture = start(home, |_| {});
    let app = &mut fixture.app;
    let seen = fixture.seen.clone();
    let all = [0, 1, 2];

    three_tiles_after(app, &seen, true);
    heard_exactly(app, &seen, &all, &[], "the muted player's tile is silent");
    // Desk 03's Sound on (it is on surface 0): it is heard.
    menu(app, 3, "Sound on");
    heard_exactly(app, &seen, &all, &[0], "Desk 03 is heard in the session");
    exit_multiview(app);
    heard_exactly(app, &seen, &[0], &[0], "Desk 03 is heard on closing it");
}

/// #1199: during a session the mute key acts on the focused tile's sound,
/// never on a hidden Mute: the tile's sound off carries over to the main
/// player when multiview closes on it, and Ctrl+M then unmutes it.
#[test]
fn the_mute_key_in_a_session_toggles_the_focused_tile_and_carries_over() {
    let Some(home) = isolated!() else { return };
    let mut fixture = start(home, |_| {});
    let app = &mut fixture.app;
    let seen = fixture.seen.clone();
    let all = [0, 1, 2];

    three_tiles_after(app, &seen, false);
    heard_exactly(app, &seen, &all, &[0], "only Desk 03 starts heard");
    // Focus Desk 03 (surface 0), then Ctrl+M: its sound goes off.
    step(app.press(&tile(3)));
    step(app.press_key("ctrl+m"));
    heard_exactly(app, &seen, &all, &[], "Ctrl+M turned the focused tile off");
    speakers(app, 0, 3);
    exit_multiview(app);
    heard_exactly(app, &seen, &[0], &[], "the tile's sound off is the Mute");
    // Ctrl+M on the main player unmutes it again.
    step(app.press_key("ctrl+m"));
    heard_exactly(app, &seen, &[0], &[0], "Ctrl+M unmutes the main player");
}

/// #1199: a tile silenced by a window's Listen to this is not muted for good
/// when multiview closes on it: once the window closes, the sound is handed
/// back to the main player and it is heard.
#[test]
fn a_tile_silenced_by_a_windows_listen_is_heard_again_when_the_window_closes() {
    let Some(home) = isolated!() else { return };
    let mut fixture = start(home, |_| {});
    let app = &mut fixture.app;
    let seen = fixture.seen.clone();

    // Desk 05 in a window (surface 1), then multiview on Desk 03 with Desk 07.
    crate::desktop_workflows::play_then_guide(app, &seen, 3);
    step(app.right_click(&format!("id:guide-ui >> text:{}", channel(5))));
    step(app.wait_for("id:menu-panel >> role:menuitem[Open in new window]"));
    step(app.press("id:menu-panel >> role:menuitem[Open in new window]"));
    seen.wait(
        app,
        "the window plays, muted",
        Duration::from_secs(5),
        |seen| seen.has_published_source(1) && seen.title("player-window-1") == "Desk 05 · muted",
    );
    step(app.press("id:guide-ui >> text:Desk 03"));
    show_controls(app, "id:app-ui >> label:Multiview");
    step(app.press("id:app-ui >> label:Multiview"));
    pick(app, 7);
    step(
        app.wait_outside("two tiles play", Duration::from_secs(5), || {
            iptv_app::player_has_source(0) && iptv_app::player_has_source(2)
        }),
    );
    let all = [0, 1, 2];
    heard_exactly(app, &seen, &all, &[0], "Desk 03's tile is heard");

    // The window's Listen to this silences the tile.
    let aux = "id:auxiliary-player-1";
    let listen = format!("{aux} >> label:Listen to this");
    for _ in 0..3 {
        step(app.hover(&format!("{aux} >> label:Video")));
        app.settle();
        if app.screen().matches(&listen).unwrap() {
            break;
        }
        step(app.press(&format!("{aux} >> label:Video")));
        app.settle();
    }
    step(app.wait_for(&listen));
    step(app.press(&listen));
    heard_exactly(app, &seen, &all, &[1], "the window alone is heard");

    // Multiview closes on Desk 03; the window is still heard alone.
    show_controls(app, "label:Exit multiview");
    step(app.press("label:Exit multiview"));
    step(app.wait_for_gone("id:multiview-tile", Duration::from_secs(3)));
    step(
        app.wait_outside("the other tile stops", Duration::from_secs(5), || {
            !iptv_app::player_has_source(2)
        }),
    );
    heard_exactly(app, &seen, &[0, 1], &[1], "the window stays heard alone");

    // The window closes: the sound is handed back and Desk 03 is heard.
    step(app.press_window_close("player-window-1"));
    step(app.wait_for_gone(aux, Duration::from_secs(5)));
    step(
        app.wait_outside("the window's surface freed", Duration::from_secs(5), || {
            !iptv_app::player_has_source(1)
        }),
    );
    heard_exactly(app, &seen, &[0], &[0], "the main player is heard again");
}

/// Tile `n`'s pointer chrome button `what` ("Enlarge screen", …), reached
/// by hovering, which focuses nothing.
fn chrome(app: &mut Headless, n: usize, what: &str) {
    // Desktop pointer movement is throttled to one update per 250 ms.
    step(app.run_for(Duration::from_millis(250)));
    step(app.hover(&tile(n)));
    let button = format!("label:{what}: {}", channel(n));
    step(app.wait_for(&button));
    step(app.press(&button));
}

const FOLLOWS: &str = "Sound follows the selected tile";

/// Whether the settings row reads on.
pub(crate) fn follows_on(app: &Headless) -> bool {
    app.screen()
        .accessibility_state(&format!("role:switch[/^{FOLLOWS}/]"))
        .unwrap()
        .checked
        == Some(nsh_core::Checked::True)
}

/// Waits for the settings file to hold `on`.
pub(crate) fn saved_follows(app: &mut Headless, path: &std::path::Path, on: bool) {
    crate::personalization::saved_settings(app, path, |s| {
        s.get("player.sound_follows_tile") == Ok(iptv_settings::Value::Bool(on))
    });
}

/// With the settings screen on its Playback page: into its rows, then
/// Down until the row's description (the focused row's) shows; `key`
/// presses "right" or "down" by the input under test.
pub(crate) fn to_follows_row(app: &mut Headless, key: impl Fn(&mut Headless, &str)) {
    key(app, "right");
    step(app.wait_for("text:Show info on a channel change"));
    let help = "text:In multiview, hear the tile you select instead of choosing Listen to this.";
    for _ in 0..40 {
        if app.screen().matches(help).unwrap() {
            break;
        }
        key(app, "down");
    }
    step(app.wait_for(help));
    step(app.wait_for(&format!("text:{FOLLOWS}")));
}

/// "Sound follows the selected tile" (#179): the settings row, off by
/// default, is changed by the keyboard's Enter and a click or tap, and
/// each change is saved (a remote's OK: `tv_remote_journey`). Once on, the
/// multiview opened next moves the sound with a tap.
#[test]
fn the_sound_follows_the_selected_tile_row_works_by_keyboard_and_pointer_and_persists() {
    let Some(home) = isolated!() else { return };
    let path = home.data_dir().join("settings.json");
    let mut fixture = start(home, |_| {});
    let app = &mut fixture.app;
    let seen = fixture.seen.clone();

    // The navigation rail's Settings.
    step(app.open_guide_groups());
    step(app.press_key("left"));
    step(app.press("label:Settings"));
    step(app.wait_for("id:settings-screen"));
    step(app.press("text:Playback >> nth=0"));
    // Down to the row by keys; Enter and a click or tap change it.
    to_follows_row(app, |app, key| step(app.press_key(key)));
    assert!(!follows_on(app), "off by default");
    step(app.press_key("enter"));
    saved_follows(app, &path, true);
    assert!(follows_on(app), "the keyboard's Enter turns it on");
    step(app.press(&format!("text:{FOLLOWS}")));
    saved_follows(app, &path, false);
    assert!(!follows_on(app), "a click or tap turns it off");
    step(app.press(&format!("text:{FOLLOWS}")));
    saved_follows(app, &path, true);
    assert!(follows_on(app), "and on again");
    for _ in 0..4 {
        if !app.screen().matches("id:settings-screen").unwrap() {
            break;
        }
        step(app.back());
    }
    step(app.wait_for_gone("id:settings-screen", Duration::from_secs(2)));

    // The next multiview follows it: adding a tile focuses it, so it is
    // heard, and a tap moves the sound.
    three_tiles(app, &seen);
    only_heard(app, &seen, 3, 2, "the tile added last");
    badges(app, 3, 7);
    step(app.press(&tile(3)));
    only_heard(app, &seen, 3, 0, "a tap on Desk 03");
    badges(app, 3, 3);
}

/// With "Sound follows the selected tile" on (#179): each focus move (a
/// tap or click, the arrows, a tile added) takes the sound and the
/// badges; a menu opened moves nothing; enlarging and reducing (also of
/// another tile, which takes the focus), a full-screen detour and removing
/// the heard tile keep the #135 rules, and none of it opens a stream. The
/// same steps with it off are in
/// `multiview_focus_never_moves_the_sound_and_listen_to_this_does`.
#[test]
fn with_the_sound_following_the_selected_tile_focus_moves_it_and_hand_back_holds() {
    let Some(home) = isolated!() else { return };
    let mut fixture = start(home, |s| {
        s.set(
            "player.sound_follows_tile",
            iptv_settings::Value::Bool(true),
        )
        .unwrap();
    });
    let app = &mut fixture.app;
    let seen = fixture.seen.clone();

    three_tiles(app, &seen);
    only_heard(app, &seen, 3, 2, "the tile added last is heard");
    badges(app, 3, 7);
    assert!(
        app.screen()
            .matches("id:multiview-ui >> role:button[/^Desk 03 · muted$/]")
            .unwrap(),
        "a screen reader hears which tiles are muted"
    );
    let opened = opens(3);

    // Taps and the arrows (the grid: Desk 03 Desk 05 / Desk 07).
    step(app.press(&tile(3)));
    only_heard(app, &seen, 3, 0, "a tap on Desk 03");
    badges(app, 3, 3);
    step(app.press(&tile(5)));
    only_heard(app, &seen, 3, 1, "a tap on Desk 05");
    badges(app, 3, 5);
    for (key, surface, n) in [("left", 0, 3), ("right", 1, 5), ("down", 2, 7)] {
        step(app.press_key(key));
        only_heard(app, &seen, 3, surface, key);
        badges(app, 3, n);
    }
    // Opening the focused tile's menu moves nothing; being heard, it
    // offers no Listen to this.
    assert!(!offers(app, 7, "Listen to this"));
    only_heard(app, &seen, 3, 2, "a menu opened and closed");

    // Enlarging and reducing Desk 03 by its pointer buttons focuses it
    // but keeps the sound on Desk 07.
    chrome(app, 3, "Enlarge screen");
    only_heard(app, &seen, 3, 2, "another tile enlarged");
    chrome(app, 3, "Reduce screen");
    only_heard(app, &seen, 3, 2, "and reduced");
    badges(app, 3, 7);

    // A detour of the focused Desk 03 (OK, Full screen), its sound off:
    // silent meanwhile; back on the grid Desk 07 is heard again.
    step(app.press_key("enter"));
    step(app.wait_for(&format!("{MENU} >> text:Full screen")));
    step(app.press(&format!("{MENU} >> text:Full screen")));
    step(app.wait_for_gone("id:multiview-tile", Duration::from_secs(2)));
    heard_exactly(
        app,
        &seen,
        &[0, 1, 2],
        &[],
        "the detour's full-screen tile has its sound off",
    );
    step(app.back());
    step(app.wait_for(&tile(7)));
    only_heard(app, &seen, 3, 2, "back on the grid");
    badges(app, 3, 7);
    assert_eq!(opens(3), opened, "none of it opened a stream");

    // Removing the heard Desk 07 (its ✕) hands the sound back to Desk 05,
    // heard before it, though the focus is on Desk 03.
    chrome(app, 7, "Remove screen");
    step(app.wait_for_gone(&tile(7), Duration::from_secs(2)));
    only_heard(app, &seen, 2, 1, "the heard tile removed");
    badges(app, 2, 5);
    // The next focus move takes it again.
    step(app.press_key("right"));
    step(app.press_key("left"));
    only_heard(app, &seen, 2, 0, "back to Desk 03");
    badges(app, 2, 3);
}

#[test]
fn one_of_the_main_player_and_its_windows_is_heard_and_each_shows_it() {
    let Some(home) = isolated!() else { return };
    let mut fixture = start(home, |_| {});
    let app = &mut fixture.app;
    let seen = fixture.seen.clone();
    crate::desktop_workflows::play_then_guide(app, &seen, 3);

    // Two player windows: neither takes the sound.
    for n in [5, 6] {
        step(app.right_click(&format!("id:guide-ui >> text:{}", channel(n))));
        step(app.wait_for("id:menu-panel >> text:Open in new window"));
        step(app.press("id:menu-panel >> text:Open in new window"));
    }
    seen.wait(app, "both windows play", Duration::from_secs(5), |seen| {
        seen.has_published_source(1)
            && seen.has_published_source(2)
            && seen.title("player-window-1") == "Desk 05 · muted"
            && seen.title("player-window-2") == "Desk 06 · muted"
    });
    only_heard(app, &seen, 3, 0, "opening windows takes no sound");
    seen.wait(app, "Desk 05 · muted", Duration::from_secs(5), |s| {
        s.title("player-window-1") == "Desk 05 · muted"
    });
    seen.wait(app, "Desk 06 · muted", Duration::from_secs(5), |s| {
        s.title("player-window-2") == "Desk 06 · muted"
    });
    let opened = opens(3);

    // The second window compact, the main player in picture in picture:
    // their titles are fixed, so each shows a badge in its corner.
    let aux = |n: u64| format!("id:auxiliary-player-{n}");
    step(app.hover(&format!("{} >> label:Video", aux(2))));
    let pip = format!("{} >> label:Picture in picture", aux(2));
    if !app.screen().matches(&pip).unwrap() {
        step(app.press(&format!("{} >> label:Video", aux(2))));
    }
    step(app.wait_for(&pip));
    step(app.press(&pip));
    step(app.wait_for(&format!("{} >> id:pip-muted", aux(2))));
    step(app.press(&format!("id:guide-ui >> text:{}", channel(3))));
    show_controls(app, "id:app-ui >> label:Picture in picture");
    step(app.press("id:app-ui >> label:Picture in picture"));
    step(app.wait_for("id:main-pip >> id:pip-heard"));
    only_heard(
        app,
        &seen,
        3,
        0,
        "compact and picture in picture move nothing",
    );

    // Listen to this in the first (normal) window's play bar.
    step(app.hover(&format!("{} >> label:Video", aux(1))));
    let listen = format!("{} >> label:Listen to this", aux(1));
    if !app.screen().matches(&listen).unwrap() {
        step(app.press(&format!("{} >> label:Video", aux(1))));
    }
    step(app.wait_for(&listen));
    step(app.press(&listen));
    only_heard(app, &seen, 3, 1, "the window's Listen to this");
    seen.wait(app, "Desk 05", Duration::from_secs(5), |s| {
        s.title("player-window-1") == "Desk 05"
    });
    step(app.wait_for("id:main-pip >> id:pip-muted"));
    let mixed_pip = std::env::var_os("PATINA_LAB_SLOTS").is_some();
    if mixed_pip {
        use iptv_presentation::pip_window::HIDE_AFTER_MS;

        let root = "id:main-pip >> id:tsx-pip-controls";
        let badge = format!("{root} >> id:pip-muted");
        let back = format!("{root} >> id:pip-back");
        let peer_badge = format!("{} >> id:tsx-pip-controls >> id:pip-muted", aux(2));
        step(app.wait_for(&badge));
        step(app.wait_for(&peer_badge));
        let accessible = app.screen().accessibility(Some(&badge)).unwrap().unwrap();
        assert_eq!(accessible.label.as_deref(), Some("Muted"));
        assert!(accessible.role.is_none(), "the badge is not a control");
        let badge_id = app.screen().id(&badge).unwrap();
        let painted = seen.wait(
            app,
            "the badge's mounted pointer props",
            Duration::from_secs(5),
            |s| s.pip_pointer.contains_key(&badge_id),
        );
        assert_eq!(
            painted.pip_pointer[&badge_id].0,
            nsh_core::PointerEvents::None,
            "PiP sound badge must be pointer-transparent"
        );
        assert_eq!(
            app.screen().count("id:main-pip >> id:pip-muted").unwrap(),
            1
        );
        assert!(!app.screen().matches(&back).unwrap());

        // Hover at the badge reaches the existing video hover handler.
        step(app.hover(&badge));
        step(app.wait_for(&back));
        step(app.run_for(Duration::from_millis(HIDE_AFTER_MS - 1)));
        assert!(app.screen().matches(&back).unwrap());
        step(app.run_until(
            "the PiP buttons hide while the sound badge remains",
            Duration::from_millis(100),
            |screen| !screen.matches(&back).unwrap(),
        ));
        assert!(app.screen().matches(&badge).unwrap());
        assert!(app.screen().matches(&peer_badge).unwrap());
    }
    assert!(
        app.screen()
            .matches(&format!("{} >> id:pip-muted", aux(2)))
            .unwrap()
    );
    assert!(
        !app.screen().matches(&listen).unwrap(),
        "the heard window offers no Listen to this"
    );
    // That window to the operating system's full screen and back: the sound stays.
    use nsh_core::desktop::WindowMode;
    let mode = |app: &mut Headless| app.window_state("player-window-1").unwrap().unwrap().mode;
    let fullscreen = format!("{} >> id:play-bar-fullscreen", aux(1));
    step(app.hover(&format!("{} >> label:Video", aux(1))));
    if !app.screen().matches(&fullscreen).unwrap() {
        step(app.press(&format!("{} >> label:Video", aux(1))));
    }
    step(app.wait_for(&fullscreen));
    step(app.press(&fullscreen));
    app.settle();
    assert_eq!(mode(app), WindowMode::FullScreen);
    only_heard(app, &seen, 3, 1, "a window's full screen");
    // Escape (its panels first, if a press opened them) leaves it.
    for _ in 0..3 {
        if mode(app) == WindowMode::Normal {
            break;
        }
        step(app.press_key("escape"));
        app.settle();
    }
    assert_eq!(mode(app), WindowMode::Normal);
    only_heard(app, &seen, 3, 1, "back from a window's full screen");

    // Listen to this among the compact window's controls.
    step(app.hover(&format!("{} >> id:pip-video", aux(2))));
    step(app.wait_for(&format!("{} >> id:pip-listen", aux(2))));
    step(app.press(&format!("{} >> id:pip-listen", aux(2))));
    only_heard(app, &seen, 3, 2, "the compact window's Listen to this");
    step(app.wait_for(&format!("{} >> id:pip-heard", aux(2))));
    seen.wait(app, "Desk 05 · muted", Duration::from_secs(5), |s| {
        s.title("player-window-1") == "Desk 05 · muted"
    });

    // Closing the heard window: back to the one heard before it.
    step(app.press_window_close("player-window-2"));
    step(app.wait_for_gone("id:auxiliary-player-2", Duration::from_secs(5)));
    step(app.wait_outside(
        "player-window-2 surface freed",
        Duration::from_secs(5),
        || !iptv_app::player_has_source(2),
    ));
    assert!(app.window_state("player-window-2").unwrap().is_none());
    only_heard(app, &seen, 2, 1, "the heard window closed");
    seen.wait(app, "Desk 05", Duration::from_secs(5), |s| {
        s.title("player-window-1") == "Desk 05"
    });

    // Listen to this on the main player's picture-in-picture window.
    step(app.hover("id:main-pip >> id:pip-video"));
    step(app.wait_for("id:main-pip >> id:pip-listen"));
    step(app.press("id:main-pip >> id:pip-listen"));
    only_heard(app, &seen, 2, 0, "the main player's Listen to this");
    step(app.wait_for("id:main-pip >> id:pip-heard"));
    seen.wait(app, "Desk 05 · muted", Duration::from_secs(5), |s| {
        s.title("player-window-1") == "Desk 05 · muted"
    });

    // Back in the app, the main play bar's Listen to this, while the
    // window has the sound. (A press on the video also opens or closes
    // the window's panels, over its play bar.)
    for _ in 0..3 {
        step(app.hover(&format!("{} >> label:Video", aux(1))));
        app.settle();
        if app.screen().matches(&listen).unwrap() {
            break;
        }
        step(app.press(&format!("{} >> label:Video", aux(1))));
        app.settle();
    }
    step(app.wait_for(&listen));
    step(app.press(&listen));
    only_heard(app, &seen, 2, 1, "the window again");
    if mixed_pip {
        use iptv_presentation::pip_window::DOUBLE_CLICK_MS;

        let video = "id:main-pip >> id:pip-video";
        let badge = "id:main-pip >> id:tsx-pip-controls >> id:pip-muted";
        step(app.wait_for(badge));
        let node = app.screen().id(video).unwrap();
        let layout =
            |app: &Headless, selector| app.screen().layout(selector).unwrap().unwrap().bounds;
        let badge_center = layout(app, badge).center();
        let video_bounds = layout(app, video);
        assert!(
            video_bounds.contains(&badge_center),
            "the badge sits over video"
        );
        let at = badge_center - video_bounds.origin;
        let drag = |app: &mut Headless, enabled| {
            seen.wait(app, "video drag prop", Duration::from_secs(5), |s| {
                s.pip_pointer.get(&node).and_then(|(_, drag)| *drag) == Some(enabled)
            });
        };
        // The mounted badge is pointer-transparent. Exercise the video at that
        // coordinate, where NSH would deliver a press through the badge.
        drag(app, true);
        step(app.press_at(video, at));
        drag(app, false);
        step(app.run_for(Duration::from_millis(DOUBLE_CLICK_MS + 1)));
        drag(app, true);
        step(app.press_at(video, at));
        step(app.press_at(video, at));
        step(app.wait_for_gone(video, Duration::from_secs(5)));
    } else {
        step(app.hover("id:main-pip >> id:pip-video"));
        step(app.wait_for("id:main-pip >> id:pip-back"));
        step(app.press("id:main-pip >> id:pip-back"));
    }
    app.settle();
    let main_listen = "id:app-ui >> id:play-bar-listen";
    show_controls(app, main_listen);
    step(app.press(main_listen));
    only_heard(app, &seen, 2, 0, "the main play bar's Listen to this");
    seen.wait(app, "Desk 05 · muted", Duration::from_secs(5), |s| {
        s.title("player-window-1") == "Desk 05 · muted"
    });
    assert_eq!(opens(2), opened[..2], "moving the sound opens nothing");
}

#[test]
fn each_tile_has_its_own_sound_on_or_off_and_several_are_heard_together() {
    let Some(home) = isolated!() else { return };
    let mut fixture = start(home, |_| {});
    let app = &mut fixture.app;
    let seen = fixture.seen.clone();
    let all = [0, 1, 2];

    // Desk 03 stays heard as today; the tiles added start with sound off.
    three_tiles(app, &seen);
    heard_exactly(
        app,
        &seen,
        &all,
        &[0],
        "a new tile starts with its sound off",
    );
    speakers(app, 1, 2);
    let opened = opens(3);

    // Each menu offers the one that applies.
    assert!(offers(app, 5, "Sound on"), "Desk 05's sound is off");
    assert!(!offers(app, 5, "Sound off"));
    assert!(offers(app, 3, "Sound off"), "Desk 03's sound is on");
    assert!(!offers(app, 3, "Sound on"));
    heard_exactly(app, &seen, &all, &[0], "menus opened and closed");

    // Sound on in Desk 05's menu: it is heard too, Desk 03 unchanged.
    menu(app, 5, "Sound on");
    heard_exactly(app, &seen, &all, &[0, 1], "Desk 05's sound on");
    speakers(app, 2, 1);
    assert!(
        app.screen()
            .matches("id:multiview-ui >> role:button[/^Desk 07 · muted$/]")
            .unwrap()
            && !app
                .screen()
                .matches("id:multiview-ui >> role:button[/^Desk 05 · muted$/]")
                .unwrap(),
        "a screen reader hears which tiles are muted"
    );
    // Both heard: each offers Listen to this and Sound off.
    assert!(offers(app, 3, "Listen to this") && offers(app, 5, "Listen to this"));

    // The speaker on Desk 07 turns its sound on with a press: no limit.
    step(app.press(&format!("{} >> id:multiview-muted", tile(7))));
    heard_exactly(app, &seen, &all, &[0, 1, 2], "Desk 07's speaker");
    speakers(app, 3, 0);
    // And the speaker on Desk 03 turns its sound off.
    step(app.press(&format!("{} >> id:multiview-heard", tile(3))));
    heard_exactly(app, &seen, &all, &[1, 2], "Desk 03's speaker");
    speakers(app, 2, 1);

    // Listen to this on Desk 03: it alone, the others' off.
    menu(app, 3, "Listen to this");
    heard_exactly(app, &seen, &all, &[0], "Listen to this");
    speakers(app, 1, 2);
    assert!(
        !offers(app, 3, "Listen to this"),
        "heard alone: nothing to listen to"
    );

    // Sound on in two tiles, then removing one that is heard leaves the
    // other where it is: the sound goes back only when the last one goes.
    menu(app, 5, "Sound on");
    menu(app, 7, "Sound on");
    heard_exactly(app, &seen, &all, &all, "all three heard");
    step(app.hover(&tile(5)));
    let remove = format!("label:Remove screen: {}", channel(5));
    if !app.screen().matches(&remove).unwrap() {
        step(app.press(&tile(5)));
    }
    step(app.wait_for(&remove));
    step(app.press(&remove));
    step(app.wait_for_gone(&tile(5), Duration::from_secs(2)));
    // Two tiles are left, both with their sound on: a change from three.
    speakers(app, 2, 0);
    heard_exactly(
        app,
        &seen,
        &[0, 2],
        &[0, 2],
        "Desk 05 removed, the others still heard",
    );

    // Turning every sound off leaves silence: nothing takes it over.
    menu(app, 3, "Sound off");
    menu(app, 7, "Sound off");
    heard_exactly(app, &seen, &[0, 2], &[], "every sound off");
    speakers(app, 0, 2);
    assert_eq!(opens(3)[0], opened[0], "sound on and off open no stream");

    // By keys alone, as a remote: focus Desk 07, OK opens its menu, Down
    // to Sound on (after Add screen, Search and add, Change channel,
    // Pause and Listen to this), OK.
    step(app.press(&tile(3)));
    step(app.press(&tile(7)));
    step(app.press_key("enter"));
    step(app.wait_for(&format!("{MENU} >> text:Sound on")));
    for _ in 0..5 {
        step(app.press_key("down"));
    }
    step(app.press_key("enter"));
    step(app.wait_for_gone(MENU, Duration::from_secs(2)));
    heard_exactly(app, &seen, &[0, 2], &[2], "the remote's Sound on");
}

#[test]
fn a_player_window_and_the_main_player_are_heard_together_and_listen_to_this_takes_one() {
    let Some(home) = isolated!() else { return };
    let mut fixture = start(home, |_| {});
    let app = &mut fixture.app;
    let seen = fixture.seen.clone();
    crate::desktop_workflows::play_then_guide(app, &seen, 3);
    step(app.right_click(&format!("id:guide-ui >> text:{}", channel(5))));
    step(app.wait_for("id:menu-panel >> role:menuitem[Open in new window]"));
    step(app.press("id:menu-panel >> role:menuitem[Open in new window]"));
    seen.wait(
        app,
        "the window plays, muted",
        Duration::from_secs(5),
        |seen| seen.has_published_source(1) && seen.title("player-window-1") == "Desk 05 · muted",
    );
    heard_exactly(
        app,
        &seen,
        &[0, 1],
        &[0],
        "a new window starts with its sound off",
    );
    let opened = opens(2);

    // The window's own Mute is its Sound on / Sound off: unmuting it
    // turns its sound on and leaves the main player heard.
    let aux = "id:auxiliary-player-1";
    let mute = format!("{aux} >> id:play-bar-mute");
    for _ in 0..3 {
        step(app.hover(&format!("{aux} >> label:Video")));
        app.settle();
        if app.screen().matches(&mute).unwrap() {
            break;
        }
        step(app.press(&format!("{aux} >> label:Video")));
        app.settle();
    }
    step(app.wait_for(&mute));
    step(app.press(&mute));
    heard_exactly(
        app,
        &seen,
        &[0, 1],
        &[0, 1],
        "the window's sound on, the main player's too",
    );
    seen.wait(
        app,
        "its title drops muted",
        Duration::from_secs(5),
        |seen| seen.title("player-window-1") == "Desk 05",
    );
    // Muting it again turns only its sound off.
    step(app.press(&mute));
    heard_exactly(app, &seen, &[0, 1], &[0], "the window's sound off again");
    seen.wait(
        app,
        "its title says muted",
        Duration::from_secs(5),
        |seen| seen.title("player-window-1") == "Desk 05 · muted",
    );

    // Listen to this in the window: it alone.
    step(app.press(&mute));
    heard_exactly(app, &seen, &[0, 1], &[0, 1], "both heard again");
    let listen = format!("{aux} >> label:Listen to this");
    step(app.wait_for(&listen));
    step(app.press(&listen));
    heard_exactly(app, &seen, &[0, 1], &[1], "the window's Listen to this");

    // Closing the window that is heard alone hands the sound back to the
    // main player, heard before it.
    step(app.press_window_close("player-window-1"));
    step(app.wait_for_gone(aux, Duration::from_secs(5)));
    step(
        app.wait_outside("the window's surface freed", Duration::from_secs(5), || {
            !iptv_app::player_has_source(1)
        }),
    );
    heard_exactly(app, &seen, &[0], &[0], "the window closed");
    assert_eq!(
        opens(1)[0],
        opened[0],
        "none of it reopened the main stream"
    );
}
