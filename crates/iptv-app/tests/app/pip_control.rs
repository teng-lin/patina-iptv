//! The control strip's Picture in picture, run headless as a desktop app
//! (keys as on a TV): Menu over full-screen video shows the button; OK on
//! it turns the main window itself into the compact window titled
//! "Picture-in-Picture" (`pip.rs`, `playback/pip_window.rs`): small,
//! frameless and floating, only its video (the same player, no stream
//! opens) and the compact controls. Back (its ⇱, Escape, a double click)
//! brings the window back where it was, the player full screen; its ✕ or
//! the system's close stops playback and the window comes back on its
//! guide. Android's system window is checked on a device.
//!
//! Synthetic data only: a two-channel playlist "picked" from a file.

use std::time::Duration;

use crate::headless::Headless;
use nsh_core::desktop::{DesktopCommand, WindowAttributes, WindowFrameStyle, WindowLevel};
use nsh_core::platform::{Idiom, Os};
use nsh_core::{Command, Size, element::Root, prelude::*};
use nsh_engine::EngineConfig;

const PLAYLIST: &str = "#EXTM3U
#EXTINF:-1 tvg-id=\"one\" group-title=\"News\",Test Channel One
http://stream.example.test/one.m3u8
#EXTINF:-1 tvg-id=\"two\" group-title=\"News\",Test Channel Two
http://stream.example.test/two.m3u8
";

const STRIP: &str = "text:/M or Esc hide/";
const PIP: &str = "text:Picture in picture";
/// The compact window's video, under its controls.
const COMPACT: &str = "id:pip-video";

fn step(r: Result<(), String>) {
    r.unwrap_or_else(|e| panic!("{e}"));
}

/// Whether the main window is the compact picture-in-picture window now:
/// no other window opens for it, and its compact controls show.
fn pip_open(app: &mut Headless) -> bool {
    assert!(
        app.window_state("pip").unwrap().is_none(),
        "no window of its own"
    );
    app.screen().matches(COMPACT).unwrap()
}

/// The main window's size.
fn main_size(app: &mut Headless) -> (f32, f32) {
    let state = app.window_state("main").unwrap().expect("a desktop window");
    (state.bounds.size.width.0, state.bounds.size.height.0)
}

/// The last attributes the app gave a window that set its title.
fn last_titled_attributes(app: &Headless) -> WindowAttributes {
    app.screen()
        .commands()
        .iter()
        .rev()
        .find_map(|(_, c)| match c {
            Command::Desktop(d) => match &**d {
                DesktopCommand::SetAttributes(a) if a.title.is_some() => Some((**a).clone()),
                _ => None,
            },
            _ => None,
        })
        .expect("the window's attributes changed")
}

/// Menu over full-screen video, then OK on the strip's Picture in
/// picture (Search, Channels, Recordings, Multiview, then it).
fn enter(app: &mut Headless) {
    step(app.press_key("m"));
    step(app.wait_for(STRIP));
    step(app.wait_for(PIP));
    for _ in 0..4 {
        step(app.press_key("right"));
    }
    step(app.press_key("enter"));
    step(app.wait_for(COMPACT));
    assert!(pip_open(app), "the main window is the compact window");
}

/// Back in the main window, the player full screen: the strip comes
/// again.
fn back_in_app(app: &mut Headless) {
    step(app.wait_for_gone(COMPACT, Duration::from_secs(5)));
    assert!(!pip_open(app), "the window is itself again");
    let attributes = last_titled_attributes(app);
    assert_eq!(attributes.title.as_deref(), Some("Patina"));
    assert_eq!(attributes.frame, Some(WindowFrameStyle::Default));
    #[cfg(target_os = "linux")]
    assert_eq!(
        (attributes.minimizable, attributes.maximizable),
        (None, None)
    );
    assert!(iptv_app::player_has_source(0), "playing on");
    // Back as it was: the video full screen, not the guide (no Back went
    // on to the window it restored).
    assert!(
        crate::desktop_workflows::video_full_screen(app),
        "full screen again, not the guide"
    );
}

#[test]
fn native_pip_reports_remove_and_restore_the_control_without_reopening_playback() {
    use crate::recorded::Recorded;
    use nsh_core::{EventKind, EventPayload, MountItem};

    let Some(home) = isolated!() else { return };
    let native = Recorded::default();
    let observed = native.clone();
    let mut config = EngineConfig {
        viewport: Size::new(px(960.0), px(540.0)),
        ..EngineConfig::new(Root::of::<iptv_app::App>())
    };
    config.environment.os = Os::Linux;
    let mut app = Headless::start_controlled(config).unwrap();
    app.observe(move |_, batch| {
        for item in &batch.items {
            if let MountItem::Component { id, name } = item
                && name.as_ref() == "tv.player"
            {
                observed.record(|node| *node = Some(*id));
            }
        }
    });
    crate::browse_fixture::pick_playlist(&mut app, home.path(), PLAYLIST);
    step(app.wait_for("id:wizard-welcome"));
    step(app.press("id:wizard-welcome-add"));
    step(app.press("id:wizard-source-type"));
    step(app.press("text:Playlist file"));
    step(app.press("text:Choose a file…"));
    step(app.wait_for("text:synthetic.m3u"));
    step(app.press("text:Add playlist"));
    step(app.wait_for_import("text:Playlist added"));
    step(app.press("text:Watch"));
    step(app.wait_for("text:Test Channel One"));
    step(app.set_environment("TV input", |environment| environment.idiom = Idiom::Tv));
    let app = &mut app;
    crate::browse_fixture::choose_fullscreen(app);
    step(app.wait_for("id:player-banner"));
    step(app.press_key("m"));
    step(app.wait_for(STRIP));
    step(app.wait_for(PIP));
    let node = native
        .wait(
            app,
            "persistent player mounted",
            Duration::from_secs(5),
            Option::is_some,
        )
        .expect("the persistent player was observed");
    let opens = iptv_app::player_opens(0);
    // A host without the window, or a TV whatever it says: the strip has
    // no such control at all, not a disabled one.
    for (supported, tv) in [(false, false), (true, false), (true, true), (true, false)] {
        app.engine().control().dispatch_event(
            node,
            EventKind::NativeEvent,
            EventPayload::Native {
                name: "pip".into(),
                data: serde_json::json!({"supported":supported,"tv":tv,"active":false}),
            },
        );
        if supported && !tv {
            step(app.wait_for(PIP));
        } else {
            // A host that cannot offer it, or a TV, gets no permanently
            // disabled control: the strip leaves it out.
            step(app.wait_for_gone(PIP, Duration::from_secs(3)));
            assert!(
                !app.screen()
                    .shows("Picture in picture is unavailable on this device"),
                "no placeholder"
            );
            assert!(
                !pip_open(app),
                "unsupported native reports revoke action admission"
            );
        }
        assert_eq!(
            iptv_app::player_opens(0),
            opens,
            "capability reports must not open a stream"
        );
    }
    step(app.press(PIP));
    step(app.wait_for(COMPACT));
    assert!(
        pip_open(app),
        "a fresh supported report restores action admission"
    );
    assert_eq!(iptv_app::player_opens(0), opens);
}

#[test]
fn picture_in_picture_turns_the_main_window_into_the_compact_window_on_the_same_player() {
    let Some(home) = isolated!() else { return };
    let mut config = EngineConfig {
        viewport: Size::new(px(960.0), px(540.0)),
        ..EngineConfig::new(Root::of::<iptv_app::App>())
    };
    // A desktop app: it has windows of its own.
    config.environment.os = Os::Linux;
    let mut app = Headless::start_controlled(config).unwrap();
    let players = crate::tv_shared_controls::record_players(&mut app);
    crate::browse_fixture::pick_playlist(&mut app, home.path(), PLAYLIST);

    step(app.wait_for("id:wizard-welcome"));
    step(app.press("id:wizard-welcome-add"));
    step(app.press("id:wizard-source-type"));
    step(app.wait_for("text:Playlist file"));
    step(app.press("text:Playlist file"));
    step(app.wait_for("text:Choose a file…"));
    step(app.press("text:Choose a file…"));
    step(app.wait_for("text:synthetic.m3u"));
    step(app.press("text:Add playlist"));
    step(app.wait_for_import("text:Playlist added"));
    step(app.press("text:Watch"));
    step(app.wait_for("text:Test Channel One"));
    step(app.set_environment("a TV", |e| e.idiom = Idiom::Tv));

    // Tune the channel in the preview, then go full screen.
    crate::browse_fixture::choose_fullscreen(&mut app);
    step(app.wait_for("id:player-banner"));
    let original = players.first_player(&mut app);
    let initial_compact = pip_open(&mut app);
    let before = main_size(&mut app);
    let opens = iptv_app::player_opens(0);

    // Stopping and reopening a stream must also preserve the mounted surface.
    let enter_compact = |app: &mut Headless| {
        enter(app);
        crate::tv_shared_controls::persistent(app, &players, original);
    };

    // The main window itself turns compact: titled as browsers title
    // theirs, frameless and floating, 600 wide in 16:9; only its video and
    // the compact controls; no other window, and no stream opened for it.
    enter_compact(&mut app);
    let compact = pip_open(&mut app);
    let current = app
        .screen()
        .layout_nodes()
        .iter()
        .find(|node| node.test_id.as_deref() == Some("video-player") && !node.hidden)
        .expect("visible player after the compact controls mounted")
        .id;
    const TRACES: &str = include_str!("../../../../contracts/stability/teardown-traces.tsv");
    assert_eq!(TRACES.lines().count(), 3);
    for line in TRACES.lines() {
        let (trace, expected) = line.split_once('\t').unwrap();
        let (player, ready) = match trace {
            "-" => (original, initial_compact),
            "S" => (current, compact),
            // Inject a different identity while keeping the real compact
            // controls. This is a negative control, not another app launch.
            "R" => (original ^ 1, compact),
            _ => panic!("unknown teardown trace {trace}"),
        };
        let identity = if player == original { 1 } else { 2 };
        let accepted = ready && player == original;
        let actual = format!("{identity}\t{}\t{}", u8::from(ready), u8::from(accepted));
        assert_eq!(actual, expected, "teardown after {trace}");
    }
    let attributes = last_titled_attributes(&app);
    assert_eq!(attributes.title.as_deref(), Some("Picture-in-Picture"));
    assert_eq!(attributes.frame, Some(WindowFrameStyle::None));
    assert_eq!(attributes.level, Some(WindowLevel::Floating));
    assert_eq!(attributes.taskbar, Some(false));
    // A change to these flags swaps GTK's title bar and destroys the video context.
    #[cfg(target_os = "linux")]
    assert_eq!(
        (attributes.minimizable, attributes.maximizable),
        (None, None)
    );
    assert_eq!(main_size(&mut app), (600.0, 338.0));
    assert_eq!(iptv_app::player_opens(0), opens, "no second stream");

    // Its previous and next channel change the channel it shows (each the
    // new channel's stream only), as the play bar's do.
    step(app.hover(COMPACT));
    step(app.wait_for("id:pip-next"));
    step(app.press("id:pip-next"));
    step(app.run_for(Duration::from_millis(500)));
    step(
        app.wait_outside("pip next channel opened", Duration::from_secs(5), || {
            iptv_app::player_opens(0) > opens
        }),
    );
    assert_eq!(
        iptv_app::player_opens(0),
        opens + 1,
        "the next channel only"
    );
    assert!(pip_open(&mut app), "still compact");
    step(app.hover(COMPACT));
    step(app.wait_for("id:pip-previous"));
    step(app.press("id:pip-previous"));
    step(app.run_for(Duration::from_millis(500)));
    step(app.wait_outside(
        "pip previous channel opened",
        Duration::from_secs(5),
        || iptv_app::player_opens(0) > opens + 1,
    ));
    assert_eq!(iptv_app::player_opens(0), opens + 2);
    let opens = opens + 2;

    // Back (the remote's, Escape on a keyboard): the window as it was, the
    // player full screen, the same stream.
    step(app.back());
    back_in_app(&mut app);
    crate::tv_shared_controls::persistent(&app, &players, original);
    assert_eq!(main_size(&mut app), before);
    assert_eq!(iptv_app::player_opens(0), opens, "the same stream");

    // The window's own controls show while the pointer moves over it.
    enter_compact(&mut app);
    assert!(
        !app.screen().matches("id:pip-back").unwrap(),
        "hidden at rest"
    );
    step(app.hover("id:pip-video"));
    step(app.wait_for("id:pip-back"));
    step(app.press("id:pip-play"));
    step(app.wait_for("label:Play"));
    step(app.press("id:pip-play"));
    step(app.wait_for("label:Pause"));
    step(app.press("id:pip-back"));
    back_in_app(&mut app);
    crate::tv_shared_controls::persistent(&app, &players, original);

    // Escape in the window.
    enter_compact(&mut app);
    step(app.press_key("escape"));
    back_in_app(&mut app);
    crate::tv_shared_controls::persistent(&app, &players, original);

    // A double click on it.
    enter_compact(&mut app);
    step(app.press("id:pip-video"));
    step(app.press("id:pip-video"));
    back_in_app(&mut app);
    crate::tv_shared_controls::persistent(&app, &players, original);
    assert_eq!(main_size(&mut app), before);
    assert_eq!(iptv_app::player_opens(0), opens, "never reopened");

    // Its ✕: playback stops and the window comes back on its guide, as it
    // was; Patina goes on.
    enter_compact(&mut app);
    step(app.hover("id:pip-video"));
    step(app.press("id:pip-close"));
    step(app.wait_outside(
        "compact main playback stopped on close",
        Duration::from_secs(5),
        || !iptv_app::player_has_source(0),
    ));
    step(app.wait_for_gone(COMPACT, Duration::from_secs(5)));
    step(app.wait_for("id:guide-ui >> text:Test Channel One"));
    assert!(!pip_open(&mut app));
    assert!(!iptv_app::player_has_source(0), "playback stopped");
    assert_eq!(main_size(&mut app), before);
    assert!(
        app.window_state("main").unwrap().is_some(),
        "Patina goes on"
    );

    // The system closing it (Super+W) does the same, and never quits.
    crate::browse_fixture::choose_fullscreen(&mut app);
    step(app.wait_for("id:player-banner"));
    enter_compact(&mut app);
    step(app.press_window_close("main"));
    step(app.wait_outside(
        "compact main playback stopped on close",
        Duration::from_secs(5),
        || !iptv_app::player_has_source(0),
    ));
    step(app.wait_for_gone(COMPACT, Duration::from_secs(5)));
    step(app.wait_for("id:guide-ui >> text:Test Channel One"));
    assert!(!pip_open(&mut app));
    assert!(!iptv_app::player_has_source(0), "playback stopped");
    assert!(
        app.window_state("main").unwrap().is_some(),
        "Patina goes on"
    );
}
