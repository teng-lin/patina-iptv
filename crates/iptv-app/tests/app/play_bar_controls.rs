//! The play bar's controls today: which controls the bar draws, in order, for
//! a live channel on each device shape, at narrow widths and under the
//! display preferences. Characterization (step 1 of the play-bar pilot): it
//! pins the output of the old wiring (`PlayBarCoord::enabled`, `shown_control`
//! and `layout` in `root/play_bar.rs`) before the bar's view model moves to
//! `iptv-presentation`, and must pass unchanged after it.
//!
//! One scenario per case: an isolated app on a generated playlist with one
//! local stream, the first channel played in full screen, the bar shown the
//! way the device shows it (TV: Menu; the others: a tap on the video), then
//! the bar's control ids read from the layout in left-to-right order. The
//! containers (`play-bar-layer`, `-panel`) are not controls and are left out.
//!
//! Test stability (docs/test-stability.md): every wait is on screen state
//! (category 1: the bar is read after its play button mounted and the
//! channel's source opened; category 4/5: nothing recorded by the test), no
//! sleeps and no timeouts widened; layout is read through `layout_nodes`
//! after the viewport change settles (`wait_for` the expected `More`).

use std::time::Duration;

use iptv_settings::{Settings, Value, keys};
use nsh_core::{
    Size,
    platform::{Idiom, Os},
    prelude::px,
};

use crate::{
    AppHeadlessExt,
    personalization::{self, Fixture, step},
    tv_shared_controls::{Players, record_players_into},
};

const WAIT: Duration = Duration::from_secs(5);

/// The bar's controls on screen, left to right.
fn controls(app: &crate::Headless) -> Vec<String> {
    let mut nodes: Vec<_> = app
        .screen()
        .layout_nodes()
        .into_iter()
        .filter(|n| !n.hidden)
        .filter_map(|n| {
            let id = n.test_id.as_deref()?;
            (id.starts_with("play-bar-") && !matches!(id, "play-bar-layer" | "play-bar-panel"))
                .then(|| (n.bounds.origin.x.0, id.to_owned()))
        })
        .collect();
    nodes.sort_by(|a, b| a.0.total_cmp(&b.0));
    nodes.into_iter().map(|(_, id)| id).collect()
}

/// A device shape: what the host reports and how the bar is brought up.
#[derive(Clone, Copy)]
struct Shape {
    idiom: Idiom,
    os: Os,
    size: (f32, f32),
}

const TV: Shape = Shape {
    idiom: Idiom::Tv,
    os: Os::Android,
    size: (960.0, 720.0),
};
const PHONE: Shape = Shape {
    idiom: Idiom::Phone,
    os: Os::Android,
    size: (390.0, 844.0),
};
const PHONE_LANDSCAPE: Shape = Shape {
    idiom: Idiom::Phone,
    os: Os::Android,
    size: (844.0, 390.0),
};
const TABLET: Shape = Shape {
    idiom: Idiom::Pad,
    os: Os::Android,
    size: (1280.0, 800.0),
};
const DESKTOP: Shape = Shape {
    idiom: Idiom::Desktop,
    os: Os::Linux,
    size: (1280.0, 800.0),
};

/// Plays the first channel in full screen on `shape` and shows the bar.
fn with_bar(
    home: crate::isolated::Home,
    shape: Shape,
    settings: Settings,
    check: impl FnOnce(&mut crate::Headless, &Players),
) {
    with_bar_prepared(home, shape, settings, |_, _| {}, check);
}

fn with_bar_prepared(
    home: crate::isolated::Home,
    shape: Shape,
    settings: Settings,
    prepare: impl FnOnce(&std::path::Path, iptv_store_sqlite::SourceId),
    check: impl FnOnce(&mut crate::Headless, &Players),
) {
    let mut settings = settings;
    settings.set("guide.autoplay", Value::Bool(false)).unwrap();
    settings
        .set(keys::SWITCH_DELAY.as_str(), Value::ms(0))
        .unwrap();
    let (stream, server) = crate::recordings::local_capture();
    let playlist = format!(
        "#EXTM3U\n#EXTINF:-1 tvg-id=\"one\" group-title=\"News\",Local A\n{stream}\n#EXTINF:-1 group-title=\"News\",Zulu\n{stream}\n"
    );
    let players = Players::default();
    let observed = players.clone();
    let mut fixture: Fixture = personalization::launch_playlist(
        home,
        settings,
        &playlist,
        prepare,
        |config| {
            config.environment.idiom = shape.idiom;
            config.environment.os = shape.os;
            config.viewport = Size::new(px(shape.size.0), px(shape.size.1));
        },
        move |app| record_players_into(app, observed),
    );
    let app = &mut fixture.app;
    if shape.idiom == Idiom::Pad
        && shape.os == Os::Android
        && std::env::var_os("IPTV_TEST_DEVICE_SIGNALS").is_some()
    {
        crate::device_settings::report(app, "tablet", false, false);
    }
    let home_row = personalization::experience_home().map(|design| format!("id:{design}-guide-0"));
    if home_row.is_none() {
        step(app.open_guide_groups());
    }
    // The phone's narrow guide cuts the name short, and shorter once the
    // channel plays.
    let (first, second) = if shape.size.0 < 400.0 {
        (
            "id:guide-ui >> text:/^Loca/",
            "id:guide-ui >> text:/^Lo\\.\\.$/",
        )
    } else {
        (
            "id:guide-ui >> text:/Local A$/",
            "id:guide-ui >> text:/Local A$/",
        )
    };
    step(app.press(home_row.as_deref().unwrap_or(first)));
    step(app.wait_outside("the generated channel opens", WAIT, || {
        iptv_app::player_has_source(0)
    }));
    if home_row.is_some() {
        assert!(
            crate::desktop_workflows::video_full_screen(app),
            "Home opens the channel directly"
        );
    } else {
        step(app.press(second));
    }
    if shape.idiom == Idiom::Tv {
        step(app.press_key("m"));
    } else {
        step(app.press("label:Video"));
    }
    step(app.wait_for("id:play-bar-play-pause"));
    check(app, &players);
    drop(fixture);
    server.join().unwrap();
}

#[track_caller]
fn assert_bar(app: &crate::Headless, expected: &[&str], what: &str) {
    assert_eq!(controls(app), expected, "the bar's controls: {what}");
}

macro_rules! bar_test {
    ($name:ident, $shape:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let Some(home) = isolated!() else { return };
            with_bar(home, $shape, Settings::new(), |app, _| {
                assert_bar(app, $expected, stringify!($name));
            });
        }
    };
}

bar_test!(
    a_tv_bar_for_a_live_channel,
    TV,
    &[
        "play-bar-mute",
        "play-bar-picture",
        "play-bar-tracks",
        "play-bar-channels",
        "play-bar-guide",
        "play-bar-play-pause",
        "play-bar-favorite",
        "play-bar-details",
        "play-bar-record",
        "play-bar-multiview",
        "play-bar-pip",
        "play-bar-cast",
    ]
);

bar_test!(
    a_phone_bar_for_a_live_channel,
    PHONE,
    &[
        "play-bar-back",
        "play-bar-guide",
        "play-bar-previous-channel",
        "play-bar-play-pause",
        "play-bar-next-channel",
        "play-bar-favorite",
        "play-bar-cast",
        "play-bar-more",
    ]
);
bar_test!(
    a_landscape_phone_bar_for_a_live_channel,
    PHONE_LANDSCAPE,
    &[
        "play-bar-back",
        "play-bar-mute",
        "play-bar-picture",
        "play-bar-tracks",
        "play-bar-channels",
        "play-bar-guide",
        "play-bar-previous-channel",
        "play-bar-play-pause",
        "play-bar-next-channel",
        "play-bar-favorite",
        "play-bar-details",
        "play-bar-record",
        "play-bar-multiview",
        "play-bar-pip",
        "play-bar-cast",
    ]
);
const TABLET_CONTROLS: &[&str] = &[
    "play-bar-back",
    "play-bar-mute",
    "play-bar-picture",
    "play-bar-tracks",
    "play-bar-channels",
    "play-bar-guide",
    "play-bar-previous-channel",
    "play-bar-play-pause",
    "play-bar-next-channel",
    "play-bar-favorite",
    "play-bar-details",
    "play-bar-record",
    "play-bar-multiview",
    "play-bar-pip",
    "play-bar-cast",
];
#[test]
fn a_tablet_bar_for_a_live_channel() {
    fn here() {}
    let Some(home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[
            ("IPTV_TEST_PLATFORM", "android"),
            ("IPTV_TEST_DEVICE_SIGNALS", "1"),
        ],
    ) else {
        return;
    };
    with_bar(home, TABLET, Settings::new(), |app, _| {
        assert_bar(app, TABLET_CONTROLS, "Android tablet");
    });
}
bar_test!(
    a_desktop_bar_for_a_live_channel,
    DESKTOP,
    &[
        "play-bar-back",
        "play-bar-mute",
        "play-bar-volume",
        "play-bar-picture",
        "play-bar-tracks",
        "play-bar-channels",
        "play-bar-guide",
        "play-bar-previous-channel",
        "play-bar-play-pause",
        "play-bar-next-channel",
        "play-bar-favorite",
        "play-bar-details",
        "play-bar-record",
        "play-bar-multiview",
        "play-bar-new-window",
        "play-bar-pip",
        "play-bar-cast",
        "play-bar-fullscreen",
    ]
);

/// The desktop's bar after the window narrows to `width`.
fn narrowed(home: crate::isolated::Home, width: f32, expected: &[&str], then: &str) {
    with_bar(home, DESKTOP, Settings::new(), |app, _| {
        step(app.set_viewport(Size::new(px(width), px(800.0))));
        step(app.wait_for("id:play-bar-more"));
        assert_bar(app, expected, then);
    });
}

#[test]
fn a_desktop_bar_at_700_wide() {
    let Some(home) = isolated!() else { return };
    narrowed(
        home,
        700.0,
        &[
            "play-bar-back",
            "play-bar-mute",
            "play-bar-volume",
            "play-bar-tracks",
            "play-bar-channels",
            "play-bar-guide",
            "play-bar-previous-channel",
            "play-bar-play-pause",
            "play-bar-next-channel",
            "play-bar-favorite",
            "play-bar-details",
            "play-bar-multiview",
            "play-bar-pip",
            "play-bar-cast",
            "play-bar-fullscreen",
            "play-bar-more",
        ],
        "700",
    );
}

#[test]
fn a_desktop_bar_at_480_wide() {
    let Some(home) = isolated!() else { return };
    narrowed(
        home,
        480.0,
        &[
            "play-bar-back",
            "play-bar-mute",
            "play-bar-channels",
            "play-bar-guide",
            "play-bar-previous-channel",
            "play-bar-play-pause",
            "play-bar-next-channel",
            "play-bar-favorite",
            "play-bar-pip",
            "play-bar-cast",
            "play-bar-fullscreen",
            "play-bar-more",
        ],
        "480",
    );
}

#[test]
fn a_desktop_bar_at_320_wide() {
    let Some(home) = isolated!() else { return };
    narrowed(
        home,
        320.0,
        &[
            "play-bar-back",
            "play-bar-mute",
            "play-bar-guide",
            "play-bar-previous-channel",
            "play-bar-play-pause",
            "play-bar-next-channel",
            "play-bar-fullscreen",
            "play-bar-more",
        ],
        "320",
    );
}

#[test]
fn a_desktop_bar_with_search_on_and_record_multiview_and_display_off() {
    let Some(home) = isolated!() else { return };
    let mut settings = Settings::new();
    for (key, on) in [
        (keys::PLAY_BAR_DISPLAY, false),
        (keys::PLAY_BAR_SEARCH, true),
        (keys::PLAY_BAR_RECORD, false),
        (keys::PLAY_BAR_MULTIVIEW, false),
    ] {
        settings.set(key.as_str(), Value::Bool(on)).unwrap();
    }
    with_bar(home, DESKTOP, settings, |app, _| {
        assert_bar(
            app,
            &[
                "play-bar-back",
                "play-bar-mute",
                "play-bar-volume",
                "play-bar-tracks",
                "play-bar-channels",
                "play-bar-search",
                "play-bar-guide",
                "play-bar-previous-channel",
                "play-bar-play-pause",
                "play-bar-next-channel",
                "play-bar-favorite",
                "play-bar-details",
                "play-bar-new-window",
                "play-bar-pip",
                "play-bar-cast",
                "play-bar-fullscreen",
            ],
            "preferences",
        );
    });
}

#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_play_bar_header_shows_current_next_and_pause_without_duplicate_metadata() {
    let Some(home) = isolated!() else { return };
    let guide = home.path().join("play-header.xml");
    let now = crate::support::now();
    let xml = crate::support::guide(now, &[("one", "Local A", "Generated current show")]);
    let start = iptv_epg::format_xmltv_time(now + 1800);
    let stop = iptv_epg::format_xmltv_time(now + 3600);
    std::fs::write(
        &guide,
        xml.replace(
            "</tv>",
            &format!(
                "<programme channel=\"one\" start=\"{start}\" stop=\"{stop}\"><title>Generated next show</title></programme></tv>"
            ),
        ),
    )
    .unwrap();
    with_bar_prepared(
        home,
        DESKTOP,
        Settings::new(),
        |path, source| {
            crate::isolated::open_database(path)
                .unwrap()
                .set_guide_sources(
                    source,
                    &[iptv_store_sqlite::GuideSource {
                        feed: iptv_epg::FeedId(1001),
                        provider_index: None,
                        url: iptv_providers::SecretUrl::new(guide.to_string_lossy()),
                        name: None,
                        enabled: true,
                        shift_minutes: 0,
                    }],
                )
                .unwrap();
        },
        |app, _| {
            let mixed_actions = std::env::var_os("PATINA_LAB_SLOTS").is_some();
            let mixed_header =
                mixed_actions && std::env::var_os("PATINA_PLAY_HEADER_MISSING").is_none();
            let header = if mixed_header {
                "id:play-bar-panel >> id:tsx-play-bar-header"
            } else {
                "id:play-bar-panel"
            };
            let title = format!("{header} >> text:Generated current show");
            let next = format!("{header} >> text:/Generated next show/");
            step(app.wait_for_within(&title, Duration::from_secs(20)));
            step(app.wait_for(&next));
            let screen = app.screen();
            assert_eq!(
                screen
                    .accessibility(Some(&format!("{header} >> id:bar-title")))
                    .unwrap()
                    .unwrap()
                    .label
                    .as_deref(),
                Some("Generated current show")
            );
            assert_eq!(
                screen
                    .layout_nodes()
                    .iter()
                    .filter(|node| { !node.hidden && node.test_id.as_deref() == Some("bar-title") })
                    .count(),
                1,
            );
            assert_eq!(
                screen.matches("id:tsx-play-bar-header").unwrap(),
                mixed_header
            );
            assert!(screen.matches(&format!("{header} >> text:LIVE")).unwrap());
            let toggle = if mixed_actions {
                "id:tsx-play-bar >> id:play-bar-play-pause"
            } else {
                "id:play-bar-panel >> id:play-bar-play-pause"
            };
            step(app.press(toggle));
            step(app.wait_for(&format!("{header} >> text:PAUSED")));
            step(app.set_viewport(Size::new(px(680.0), px(800.0))));
            step(app.wait_for_gone(&next, WAIT));
            step(app.wait_for(&title));
            step(app.set_viewport(Size::new(px(DESKTOP.size.0), px(DESKTOP.size.1))));
            step(app.wait_for(&next));
        },
    );
}

#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_play_bar_routes_transport_more_and_overlay_close() {
    let mixed = std::env::var_os("PATINA_LAB_SLOTS").is_some();
    let Some(home) = isolated!() else { return };
    with_bar(home, DESKTOP, Settings::new(), |app, _| {
        let prefix = if mixed { "id:tsx-play-bar >> " } else { "" };
        let slider = format!("{prefix}id:play-bar-volume");
        step(app.wait_for(&slider));
        step(app.set_viewport(Size::new(px(480.0), px(800.0))));
        step(app.wait_for_gone(&slider, WAIT));
        step(app.set_viewport(Size::new(px(DESKTOP.size.0), px(DESKTOP.size.1))));
        step(app.wait_for(&slider));
        step(app.set_viewport(Size::new(px(480.0), px(800.0))));
        step(app.wait_for_gone(&slider, WAIT));
        step(app.wait_for("id:play-bar-more"));
        let pause = format!("{prefix}id:play-bar-play-pause");
        if mixed {
            assert!(
                app.screen()
                    .matches(&format!("{prefix}id:play-bar-more"))
                    .unwrap(),
                "ordinary actions must render in TSX"
            );
        }
        let start = std::time::Instant::now();
        let before = app.screen().accessibility_state(&pause).unwrap().pressed;
        let opened = iptv_app::player_opens(0);
        step(app.press(&pause));
        step(
            app.wait_until("transport changes the pressed state", WAIT, |screen| {
                screen
                    .accessibility_state(&pause)
                    .is_ok_and(|state| state.pressed != before)
            }),
        );
        step(app.press(&pause));
        step(
            app.wait_until("transport returns to the initial state", WAIT, |screen| {
                screen
                    .accessibility_state(&pause)
                    .is_ok_and(|state| state.pressed == before)
            }),
        );
        step(app.press(&format!("{prefix}id:play-bar-more")));
        let more_details = "id:chooser-items >> text:/Program details/";
        step(app.wait_for(more_details));
        step(app.press(&format!("{prefix}id:play-bar-more")));
        step(app.wait_for_gone(more_details, WAIT));
        step(app.press(&format!("{prefix}id:play-bar-channels")));
        step(
            app.wait_until("channel-list overlay is exposed", WAIT, |screen| {
                screen
                    .accessibility(Some("id:channel-list"))
                    .is_ok_and(|node| node.is_some())
            }),
        );
        step(app.wait_for_gone(&pause, WAIT));
        eprintln!(
            "PLAYBAR_PROBE renderer={mixed:?}, headless UI workflow {:?}",
            start.elapsed()
        );
        assert_eq!(iptv_app::player_opens(0), opened);
    });
}

#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_mobile_playback_controls_keep_the_native_player_and_overlays() {
    let platform = match std::env::var("IPTV_TEST_PLATFORM") {
        Ok(platform) if platform == "android" => "android",
        Ok(platform) if platform == "ipad" => "ipad",
        Err(std::env::VarError::NotPresent) => "android",
        Ok(other) => panic!("unsupported IPTV_TEST_PLATFORM={other:?}"),
        Err(err) => panic!("invalid IPTV_TEST_PLATFORM: {err:?}"),
    };
    let shape = if platform == "ipad" {
        Shape {
            os: Os::Ios,
            ..TABLET
        }
    } else {
        TABLET
    };
    let mixed = std::env::var_os("PATINA_LAB_SLOTS").is_some();
    fn here() {}
    let Some(home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[
            ("IPTV_TEST_PLATFORM", platform),
            ("IPTV_TEST_DEVICE_SIGNALS", "1"),
        ],
    ) else {
        return;
    };
    let mut settings = Settings::new();
    crate::browse_fixture::bind_ok_to_info_card(&mut settings);
    with_bar(home, shape, settings, |app, players| {
        let prefix = if mixed { "id:tsx-play-bar >> " } else { "" };
        let pause = format!("{prefix}id:play-bar-play-pause");
        step(app.wait_for(&pause));
        if !mixed {
            assert!(
                !app.screen().matches("id:tsx-play-bar").unwrap(),
                "native fallback must not mount TSX play bar"
            );
        }
        // The iPad cannot record live streams; Android tablets can.
        let expected: Vec<_> = TABLET_CONTROLS
            .iter()
            .copied()
            .filter(|id| platform != "ipad" || *id != "play-bar-record")
            .collect();
        assert_bar(app, &expected, platform);
        let player = players.first_player(app);
        players.wait(app, "native player starts playing", WAIT, |state| {
            state.paused.get(&player) == Some(&false)
        });
        let video_node = crate::device_signals::node(app, "video-player");
        let opened = iptv_app::player_opens(0);
        let before = app.screen().accessibility_state(&pause).unwrap().pressed;
        assert_eq!(
            before,
            Some(nsh_core::Checked::True),
            "playing channel starts with Pause pressed state"
        );
        step(app.press(&pause));
        step(app.wait_until("pause reached the player", WAIT, |screen| {
            screen
                .accessibility_state(&pause)
                .is_ok_and(|state| state.pressed == Some(nsh_core::Checked::False))
        }));
        players.wait(app, "native player receives pause", WAIT, |state| {
            state.paused.get(&player) == Some(&true)
        });
        step(app.press(&pause));
        step(app.wait_until("resume reached the player", WAIT, |screen| {
            screen
                .accessibility_state(&pause)
                .is_ok_and(|state| state.pressed == Some(nsh_core::Checked::True))
        }));
        players.wait(app, "native player receives resume", WAIT, |state| {
            state.paused.get(&player) == Some(&false)
        });
        step(app.press(&format!("{prefix}id:play-bar-channels")));
        step(app.wait_for("id:channel-list >> text:/^1  Local A/"));
        step(app.wait_for_gone(&pause, WAIT));
        // The native list's backdrop is the existing mobile dismissal route.
        step(app.press("id:channel-list-beside"));
        step(app.press_key("enter"));
        let more = if mixed {
            "id:tsx-player-panel >> role:button[More controls]"
        } else {
            "id:player-actions >> text:More controls"
        };
        step(app.wait_for(more));
        let mixed_body = mixed && std::env::var_os("PATINA_NATIVE_PLAYER_INFO").is_none();
        let header = if mixed_body {
            "id:tsx-player-info-header"
        } else {
            "id:player-card"
        };
        step(app.wait_for(header));
        if !mixed_body {
            assert!(!app.screen().matches("id:tsx-player-info-header").unwrap());
        }
        step(app.wait_for(&format!("{header} >> text:/Local A$/")));
        let timeline = "id:player-card >> id:player-time-line";
        step(app.wait_for(timeline));
        let timeline_node = app.screen().id(timeline).unwrap();
        crate::rate_match::send(
            app,
            "video-player",
            "format",
            serde_json::json!({ "fps": 50.0, "channels": 6 }),
        );
        step(app.wait_for(&format!("{header} >> text:50 fps")));
        crate::rate_match::send(
            app,
            "video-player",
            "format",
            serde_json::json!({ "fps": 25.0, "channels": 2 }),
        );
        step(app.wait_for(&format!("{header} >> text:25 fps")));
        step(app.wait_for_gone(&format!("{header} >> text:50 fps"), WAIT));
        assert_eq!(app.screen().id(timeline), Ok(timeline_node));
        if !mixed {
            assert!(
                !app.screen().matches("id:tsx-player-panel").unwrap(),
                "native fallback must not mount TSX player panel"
            );
        }
        step(app.press(more));
        step(app.wait_for("id:player-controls >> text:Picture size · Normal"));
        step(app.press_key("m"));
        step(app.wait_for_gone("id:player-controls >> text:Picture size · Normal", WAIT));
        let notice = if mixed {
            "id:tsx-toast-host >> id:tsx-toast"
        } else {
            "id:app-notice"
        };
        step(app.press_key("9"));
        step(app.wait_for(&format!("{notice} >> text:9")));
        let bubble = format!("{notice} >> id:toast-bubble");
        step(app.wait_for(&bubble));
        let screen = app.screen();
        let alert = screen
            .accessibility(Some("id:app-notice"))
            .unwrap()
            .unwrap();
        assert_eq!(alert.role, Some(nsh_core::AccessibilityRole::Alert));
        assert_eq!(alert.name, "9");
        assert_eq!(screen.count("id:app-notice >> id:toast-bubble").unwrap(), 1);
        assert!(screen.press_target(&bubble).unwrap().is_none());
        assert!(!screen.matches("id:exit-confirmation").unwrap());
        if !mixed {
            assert!(
                !app.screen().matches("id:tsx-toast").unwrap(),
                "native fallback must not mount TSX toast"
            );
        }
        crate::tv_shared_controls::persistent(app, players, player);
        assert_eq!(crate::device_signals::node(app, "video-player"), video_node);
        assert_eq!(iptv_app::player_opens(0), opened);
    });
}

#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_mobile_player_status_mounts_fences_and_falls_back() {
    let platform = match std::env::var("IPTV_TEST_PLATFORM") {
        Ok(platform) if platform == "android" => "android",
        Ok(platform) if platform == "ipad" => "ipad",
        Err(std::env::VarError::NotPresent) => "android",
        Ok(other) => panic!("unsupported IPTV_TEST_PLATFORM={other:?}"),
        Err(err) => panic!("invalid IPTV_TEST_PLATFORM: {err:?}"),
    };
    let shape = if platform == "ipad" {
        Shape {
            os: Os::Ios,
            ..TABLET
        }
    } else {
        TABLET
    };
    let mixed = std::env::var_os("PATINA_LAB_SLOTS").is_some();
    fn here() {}
    let Some(home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[
            ("IPTV_TEST_PLATFORM", platform),
            ("IPTV_TEST_DEVICE_SIGNALS", "1"),
        ],
    ) else {
        return;
    };
    with_bar(home, shape, Settings::new(), |app, players| {
        let player = players.first_player(app);
        players.wait(app, "native player starts playing", WAIT, |state| {
            state.paused.get(&player) == Some(&false)
        });
        let video_node = crate::device_signals::node(app, "video-player");
        let node_bounds = |app: &crate::Headless, id: &str| {
            app.screen()
                .layout_nodes()
                .into_iter()
                .find(|n| !n.hidden && n.test_id.as_deref() == Some(id))
                .map(|n| n.bounds)
                .unwrap_or_else(|| panic!("missing visible layout node {id}"))
        };
        let video_bounds = node_bounds(app, "video-player");
        step(app.back());
        step(app.wait_for_gone("id:play-bar-layer", WAIT));

        let opens_before = iptv_app::player_opens(0);
        app.engine().control().dispatch_event(
            player,
            nsh_core::EventKind::NativeEvent,
            nsh_core::EventPayload::Native {
                name: "error".into(),
                data: serde_json::json!({"code": "ERROR_CODE_HTTPS_DOWNGRADE"}),
            },
        );
        app.settle();

        let retry = if mixed {
            "id:tsx-player-status >> id:player-retry"
        } else {
            "id:player-retry"
        };
        step(app.wait_for(retry));
        if mixed {
            assert_eq!(
                node_bounds(app, "tsx-player-status"),
                video_bounds,
                "mounted mobile PlayerStatus must stay attached to the native video rectangle"
            );
        } else {
            assert!(
                !app.screen().matches("id:tsx-player-status").unwrap(),
                "native fallback must not mount TSX player status"
            );
        }
        assert!(
            !app.screen().accessibility_state(retry).unwrap().disabled,
            "uncovered retry control must be enabled"
        );

        // Opening the player controls sheet covers and disables the status retry control.
        step(app.press_key("m"));
        step(app.wait_for("id:player-controls"));
        if mixed {
            step(app.wait_until(
                "controls sheet disables covered retry control",
                WAIT,
                |screen| {
                    screen
                        .accessibility_state(retry)
                        .is_ok_and(|state| state.disabled)
                },
            ));
        }
        assert_eq!(iptv_app::player_opens(0), opens_before);

        // Dismissing the controls sheet uncovers and re-enables retry, which reopens playback.
        step(app.back());
        step(app.wait_for_gone("id:player-controls", WAIT));
        if mixed {
            step(
                app.wait_until("uncovered retry control re-enabled", WAIT, |screen| {
                    screen
                        .accessibility_state(retry)
                        .is_ok_and(|state| !state.disabled)
                }),
            );
        }
        step(app.press(retry));
        step(app.wait_for_gone(retry, WAIT));
        step(app.wait_outside("retry reopens playback", WAIT, || {
            iptv_app::player_opens(0) > opens_before
        }));
        assert_eq!(crate::device_signals::node(app, "video-player"), video_node);
    });
}
