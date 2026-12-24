//! A tablet viewer's journey by touch alone (#88), run headless on an
//! Android tablet: visible controls reach and play a channel, a past
//! program, a movie and an episode, and their visible Back and Close
//! return (from a movie or an episode, to its details). Rotating, a narrow split-screen window and the largest system
//! text keep what plays (the same `tv.player`, never detached or
//! re-parented, no stream opened again, the movie's progress), the open
//! details and the selected episode, with the primary controls inside the
//! window. A software keyboard over search, and switching between touch
//! and a keyboard, keep a usable layout, and typing in the field never
//! reaches the player's shortcuts. Android's audio interruptions (a call,
//! another app's media, unplugged headphones) pause and resume by the
//! core's policy and never restart a stream the viewer stopped.
//!
//! Synthetic data only: a generated playlist and XMLTV guide picked from
//! files, and a generated on-demand catalog on a local mock server.

use crate::AppHeadlessExt;
use crate::recorded::Recorded;
use std::collections::HashMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::headless::Headless;
use crate::personalization::step;
use iptv_epg::format_xmltv_time;
use iptv_settings::{Settings, Value};
use nsh_core::picker::PickedFile;
use nsh_core::platform::{Idiom, Os};
use nsh_core::{
    EventKind, EventPayload, ImageData, MountItem, NodeId, Point, Size, element::Root, prelude::*,
};
use nsh_engine::EngineConfig;
use serde_json::{Value as Json, json};

const IMPORT: Duration = Duration::from_secs(30);
const WAIT: Duration = Duration::from_secs(5);
/// The tablet's landscape window (a 2560 × 1600 panel at 2×).
const LANDSCAPE: (f32, f32) = (1280.0, 800.0);
/// Rotated, half a split screen either way, a third of one, and back.
const PRESENTATIONS: [(f32, f32); 6] = [
    (800.0, 1280.0),
    (640.0, 800.0),
    (800.0, 640.0),
    (400.0, 800.0),
    (1280.0, 400.0),
    LANDSCAPE,
];
/// Android's largest system text sizes: 1.3 (before 14) and 2.0.
const TEXT: [f32; 2] = [1.3, 2.0];

/// What the app gave its player, and how the player view lived.
#[derive(Default, Clone, Debug)]
struct Seen {
    players: Vec<NodeId>,
    removed: Vec<NodeId>,
    inserts: HashMap<NodeId, usize>,
    /// Each stream asked for, in order (a retry of the same is not new).
    sources: Vec<String>,
    /// Every source set, with its token: the same stream opened again
    /// counts here.
    opens: Vec<(String, u64)>,
    props: HashMap<String, Json>,
}

type Shared = Recorded<Seen>;

fn observe(app: &mut Headless) -> Shared {
    let seen: Shared = Recorded::default();
    let shared = seen.clone();
    app.observe(move |_, batch| {
        shared.record(|seen| {
            for item in &batch.items {
                match item {
                    MountItem::Component { id, name } if name.as_ref() == "tv.player" => {
                        seen.players.push(*id)
                    }
                    MountItem::ComponentProps { props, .. } => {
                        for (key, value) in props {
                            let value = value.clone().unwrap_or(Json::Null);
                            // Every source the player is given, the same
                            // stream again (a new token) included.
                            if key.as_ref() == "source" && !value.is_null() {
                                seen.opens.push((
                                    crate::support::upstream_source(&value)["url"]
                                        .as_str()
                                        .unwrap_or_default()
                                        .to_owned(),
                                    value["token"].as_u64().unwrap_or_default(),
                                ));
                            }
                            if key.as_ref() == "source"
                                && let Some(url) =
                                    crate::support::upstream_source(&value)["url"].as_str()
                                && seen.sources.last().map(String::as_str) != Some(url)
                            {
                                seen.sources.push(url.to_owned());
                            }
                            seen.props.insert(key.to_string(), value);
                        }
                    }
                    MountItem::Insert { child, .. } => {
                        *seen.inserts.entry(*child).or_default() += 1
                    }
                    MountItem::Remove { id } | MountItem::Delete { id } => seen.removed.push(*id),
                    _ => {}
                }
            }
        })
    });
    seen
}

fn tablet(size: (f32, f32)) -> EngineConfig {
    let mut config = EngineConfig {
        viewport: Size::new(px(size.0), px(size.1)),
        ..EngineConfig::new(Root::of::<iptv_app::App>())
    };
    config.environment.idiom = Idiom::Pad;
    config.environment.os = Os::Android;
    config
}

fn player(app: &Headless) -> NodeId {
    let players: Vec<_> = app
        .screen()
        .layout_nodes()
        .into_iter()
        .filter(|n| n.test_id.as_deref() == Some("video-player"))
        .collect();
    assert_eq!(players.len(), 1, "one persistent player surface");
    players[0].id
}

/// The player view was mounted once and never removed or moved.
#[track_caller]
fn persistent(app: &Headless, seen: &Shared, surface: NodeId) {
    seen.never("player replaced or moved", |state| {
        state.players != [surface]
            || state.removed.contains(&surface)
            || state.inserts.get(&surface) != Some(&1)
    });
    assert!(
        app.screen()
            .layout_nodes()
            .iter()
            .any(|n| n.id == surface && !n.hidden),
        "never hidden"
    );
}

fn sources(seen: &Shared, app: &mut Headless, count: usize) -> Seen {
    seen.wait(app, "expected player sources", WAIT, |state| {
        state.sources.len() >= count
    })
}

fn paused(app: &mut Headless, seen: &Shared, expected: bool) {
    seen.wait(app, "player pause state", WAIT, |state| {
        (state.props.get("paused") == Some(&Json::Bool(true))) == expected
    });
}

/// Engine idle does not include native authorization and source-preparation
/// workers. Retain a bounded observation window at negative playback boundaries,
/// without spending the UI's manual deadlines.
fn observe_native_workers(app: &mut Headless) {
    assert!(app.clock().is_manual());
    let at = app.clock().now();
    let until =
        std::time::Instant::now() + crate::isolated::scaled_duration(Duration::from_millis(300));
    while std::time::Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
        app.catch_up();
    }
    assert_eq!(
        app.clock().now(),
        at,
        "worker observation keeps UI time fixed"
    );
}

fn video_width(app: &Headless) -> f32 {
    let surface = player(app);
    app.screen()
        .layout_nodes()
        .iter()
        .find(|n| n.id == surface)
        .unwrap()
        .bounds
        .size
        .width
        .0
}

/// The bounds of the first shown view `test_id` names.
fn bounds(app: &Headless, test_id: &str) -> Option<[f32; 4]> {
    app.screen()
        .layout_nodes()
        .into_iter()
        .find(|n| !n.hidden && n.test_id.as_deref() == Some(test_id))
        .map(|n| {
            let b = n.bounds;
            [b.origin.x.0, b.origin.y.0, b.size.width.0, b.size.height.0]
        })
}

/// A primary control lies wholly inside the window (`below`: above a
/// keyboard of that height).
#[track_caller]
fn reachable(app: &Headless, test_id: &str, (w, h): (f32, f32), below: f32, what: &str) {
    let b = bounds(app, test_id).unwrap_or_else(|| panic!("{test_id} shown: {what}"));
    assert!(
        b[0] >= -0.5 && b[1] >= -0.5 && b[0] + b[2] <= w + 0.5 && b[1] + b[3] <= h - below + 0.5,
        "{test_id} {b:?} inside {w}x{h} (keyboard {below}): {what}"
    );
    assert!(b[2] > 0.0 && b[3] > 0.0, "{test_id} has a size: {what}");
}

fn present(app: &mut Headless, size: (f32, f32), text: f32) {
    step(app.set_viewport(Size::new(px(size.0), px(size.1))));
    step(app.set_environment("system text size", |e| e.font_scale = text));
    app.settle();
}

/// The bar over full-screen video, shown by a tap on the video when an
/// earlier step left it hidden.
fn show_bar(app: &mut Headless) {
    if bounds(app, "play-bar-back").is_none() {
        step(app.press("id:video"));
    }
    step(app.wait_for("id:play-bar-back"));
}

/// The bar's visible ‹ is labeled `label` (where it returns to).
#[track_caller]
pub(super) fn back_says(app: &Headless, label: &str) {
    let screen = app.screen();
    let back = screen.id("id:play-bar-back").unwrap();
    let labeled = screen.count(&format!("label:{label}")).unwrap();
    assert!(
        (0..labeled).any(|at| screen.id(&format!("label:{label} >> nth={at}")) == Ok(back)),
        "the ‹ reads {label}"
    );
}

/// The video fills the window, with the bar and its visible ‹.
fn full_screen(app: &mut Headless, width: f32) {
    step(app.wait_until("full screen", WAIT, |s| {
        s.layout_nodes()
            .iter()
            .any(|n| n.test_id.as_deref() == Some("video-player") && n.bounds.size.width.0 >= width)
    }));
    show_bar(app);
}

/// Back in the guide: the video in its preview.
fn in_preview(app: &mut Headless) {
    step(app.wait_until("the guide's preview", WAIT, |s| {
        s.layout_nodes().iter().any(|n| {
            n.test_id.as_deref() == Some("video-player") && n.bounds.size.width.0 < LANDSCAPE.0
        })
    }));
}

// --- Live: a channel and a past program -------------------------------

const SLOT: i64 = 3600;

/// "Morning Talk" on now on channel one, "Recital Replay" two hours back
/// (in its archive), "Gala Evening" two hours on; channel two's "Other".
fn guide(now: i64) -> String {
    let mut xml = String::from(
        "<?xml version=\"1.0\"?><tv><channel id=\"one\"><display-name>One</display-name></channel>\
         <channel id=\"two\"><display-name>Two</display-name></channel>",
    );
    for k in -20i64..20 {
        let start = now - 25 * 60 + k * SLOT;
        let one = match k {
            0 => "Morning Talk".to_owned(),
            -2 => "Recital Replay".to_owned(),
            2 => "Gala Evening".to_owned(),
            _ => format!("Show {k}"),
        };
        for (channel, title) in [("one", one), ("two", format!("Other {k}"))] {
            xml.push_str(&format!(
                "<programme channel=\"{channel}\" start=\"{}\" stop=\"{}\"><title>{title}</title></programme>",
                format_xmltv_time(start),
                format_xmltv_time(start + SLOT),
            ));
        }
    }
    xml + "</tv>"
}

fn playlist(guide: &str) -> String {
    format!(
        "#EXTM3U url-tvg=\"{guide}\"\n\
         #EXTINF:-1 tvg-id=\"one\" group-title=\"News\" catchup=\"shift\" catchup-days=\"1\",Test Channel One\nhttp://stream.example.test/one.m3u8\n\
         #EXTINF:-1 tvg-id=\"two\" group-title=\"News\",Test Channel Two\nhttp://stream.example.test/two.m3u8\n"
    )
}

#[cfg(feature = "mixed-pilot")]
#[test]
fn tablet_welcome_rail_and_menu_route_through_the_primary_surface() {
    if std::env::var_os("PATINA_MIXED_BUNDLE").is_none() {
        return;
    }
    let Some(_home) = isolated!() else { return };
    let mut config = tablet(LANDSCAPE);
    crate::headless::configure_mobile_editor(&mut config);
    assert!(crate::headless::mount_mixed_bundle(&mut config));
    let mut app = Headless::start_controlled(config).unwrap();
    let mixed = std::env::var_os("PATINA_LAB_SLOTS").is_some();

    app.on_pick(move |_| {
        vec![PickedFile::new(
            "synthetic.m3u",
            "audio/x-mpegurl",
            ImageData::new(crate::personalization::M3U.as_bytes().to_vec()),
        )]
    });
    step(app.press("id:tsx-wizard >> id:wizard-welcome >> id:wizard-welcome-add"));
    step(app.wait_for_gone("id:wizard-welcome", WAIT));
    step(app.press("id:wizard-form >> id:wizard-source-type"));
    step(app.press("id:tsx-wizard >> text:Playlist file"));
    step(app.press("text:Choose a file…"));
    step(app.wait_for("text:synthetic.m3u"));
    step(app.press("text:Add playlist"));
    step(app.wait_for_import("text:Playlist added"));
    step(app.press("text:Watch"));
    let row = "id:guide-ui >> id:guide-row >> text:Local A";
    step(app.wait_for(row));
    let surface = player(&app);

    step(app.open_guide_groups());
    let rail = if mixed {
        "id:navigation-rail >> id:tsx-navigation-rail"
    } else {
        "id:navigation-rail"
    };
    let search = format!("{rail} >> role:tab[Search]");
    step(app.wait_for(&search));
    if !mixed {
        assert!(!app.screen().matches("id:tsx-navigation-rail").unwrap());
    }
    step(app.press(&search));
    step(app.wait_for("id:search-screen >> id:tsx-search-title"));
    step(app.type_text("id:search-field", "Local A"));
    step(app.run_for(Duration::from_millis(200)));
    step(app.wait_for_within("id:search-screen >> role:button[/Local A/]", IMPORT));
    step(app.press("id:search-screen >> id:tsx-search-close"));
    step(app.wait_for_gone("id:search-screen", WAIT));
    step(app.wait_for(row));

    step(app.long_press(row));
    let menu = if mixed {
        "id:menu-panel >> id:tsx-menu"
    } else {
        "id:menu-panel"
    };
    let favorite = format!("{menu} >> text:Add to favorites");
    step(app.wait_for(&favorite));
    if !mixed {
        assert!(!app.screen().matches("id:tsx-menu").unwrap());
    }
    step(app.press(&favorite));
    step(app.wait_for_gone(&favorite, WAIT));
    step(app.long_press(row));
    let remove_favorite = format!("{menu} >> text:Remove from favorites");
    step(app.wait_for(&remove_favorite));
    step(app.back());
    step(app.wait_for_gone(&remove_favorite, WAIT));

    step(app.open_guide_groups());
    step(app.press(&format!("{rail} >> role:tab[Settings]")));
    step(app.press("id:tsx-settings >> role:tab[Playlists]"));
    step(app.wait_for("id:settings-content >> text:Add a playlist"));
    step(app.close_settings());
    step(app.wait_for(row));
    assert_eq!(player(&app), surface);
}

#[test]
fn touch_alone_plays_a_channel_and_a_past_program_and_returns() {
    let Some(home) = isolated!() else { return };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    // Always exercise an XMLTV start that differs from its guide minute.
    let now = now.div_euclid(60) * 60 + 45;
    let guide_path = home.path().join("guide.xml");
    std::fs::write(&guide_path, guide(now)).unwrap();
    let playlist = playlist(&guide_path.display().to_string());
    let mut settings = Settings::new();
    settings
        .set("general.resume_last_channel", Value::Bool(false))
        .unwrap();
    settings.set("guide.switch_delay", Value::ms(0)).unwrap();
    let data = crate::isolated::data_dir(home.path());
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(data.join("settings.json"), settings.to_json_string()).unwrap();

    let mut config = tablet(LANDSCAPE);
    crate::headless::configure_mobile_editor(&mut config);
    let mut app = Headless::start_controlled(crate::headless::settings_config(config)).unwrap();
    let mixed = cfg!(feature = "mixed-pilot") && std::env::var_os("PATINA_LAB_SLOTS").is_some();
    let seen = observe(&mut app);
    app.on_pick(move |_| {
        vec![PickedFile::new(
            "synthetic.m3u",
            "audio/x-mpegurl",
            ImageData::new(playlist.as_bytes().to_vec()),
        )]
    });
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
    step(app.wait_for_within("text:Morning Talk", IMPORT));
    step(app.wait_for("id:guide-header >> id:guide-preview"));
    step(app.wait_for("id:guide-header >> id:guide-header-channel"));
    step(app.wait_for("id:guide-now-marker"));
    if mixed {
        step(app.wait_for("id:tsx-guide-header-details >> id:guide-header-channel"));
        step(app.wait_for("id:tsx-guide-ruler-label >> id:guide-ruler-datetime"));
    }
    let surface = player(&app);

    // Tapping a channel previews it, then expands it. The visible ‹
    // returns to the guide on the same channel.
    crate::browse_fixture::tap_fullscreen(&mut app, "text:Test Channel Two");
    full_screen(&mut app, LANDSCAPE.0);
    let initial = sources(&seen, &mut app, 1);
    assert_eq!(initial.sources, ["http://stream.example.test/two.m3u8"]);
    assert_eq!(video_width(&app), LANDSCAPE.0, "full screen");
    let live_opened = initial.opens;
    assert_eq!(live_opened.len(), 1);
    step(app.press("id:play-bar-picture"));
    let choice = "id:chooser-items >> role:option[/Stretch to fill/]";
    step(app.wait_for("id:chooser-panel >> text:Picture size"));
    step(app.wait_for(choice));
    if mixed {
        step(app.wait_for("id:tsx-chooser-items >> role:option[/Stretch to fill/]"));
    }
    step(app.press(choice));
    step(app.wait_for_gone("id:chooser-panel >> text:Picture size", WAIT));
    step(app.press("id:play-bar-picture"));
    step(app.wait_until("the selected picture size", WAIT, |screen| {
        screen
            .accessibility_state(choice)
            .is_ok_and(|state| state.selected)
    }));
    step(app.back());
    step(app.wait_for_gone("id:chooser-panel >> text:Picture size", WAIT));
    step(app.press("id:play-bar-back"));
    step(app.wait_for("text:Other 0"));
    assert!(
        video_width(&app) < LANDSCAPE.0,
        "back in the guide's preview"
    );
    observe_native_workers(&mut app);
    seen.never("source count changed", |state| state.sources.len() != 1);
    seen.never("unexpected opens change", |state| {
        state.opens != live_opened
    });

    // A past program in the archive: a timeline drag browses back to it,
    // and a tap replays it full screen.
    step(app.drag_and_hold("id:guide-row >> nth=0", Point::new(px(600.0), px(0.0))));
    step(app.wait_for("text:Recital Replay"));
    step(app.drop_held());
    assert!(app.settle(), "the released guide reaches frame/engine idle");
    step(app.press("text:Recital Replay"));
    full_screen(&mut app, LANDSCAPE.0);
    let opened_source = sources(&seen, &mut app, 2);
    let replay = opened_source.sources;
    assert_eq!(replay.len(), 2, "{replay:?}");
    assert!(
        replay[1].contains("one"),
        "the replay is channel one's: {replay:?}"
    );
    // The replay URL must preserve Recital's exact XMLTV start.
    let recital_utc = (now - 25 * 60 - 2 * SLOT).to_string();
    let requested_utc = replay[1]
        .split_once('?')
        .and_then(|(_, query)| query.split('&').find_map(|pair| pair.strip_prefix("utc=")));
    assert_eq!(
        requested_utc,
        Some(recital_utc.as_str()),
        "Recital Replay start"
    );
    let replay_opened = opened_source.opens;
    assert_eq!(replay_opened.len(), live_opened.len() + 1);
    assert_eq!(&replay_opened[..live_opened.len()], live_opened.as_slice());
    assert_eq!(video_width(&app), LANDSCAPE.0);
    step(app.press("id:play-bar-back"));
    step(app.wait_until("back in the guide", WAIT, |s| {
        s.layout_nodes().iter().any(|n| {
            n.test_id.as_deref() == Some("video-player") && n.bounds.size.width.0 < LANDSCAPE.0
        })
    }));

    observe_native_workers(&mut app);
    seen.never("unexpected opens change", |state| {
        state.opens != replay_opened
    });

    // An upcoming program's details open by a tap and offer, by
    // visible controls, what its menu holds.
    let now_button = if mixed {
        "id:tsx-guide-ruler-label >> id:guide-ruler-now"
    } else {
        "role:button[Now]"
    };
    step(app.press(now_button));
    step(app.wait_for_gone(now_button, WAIT));
    step(app.drag_and_hold("id:guide-row >> nth=0", Point::new(px(-600.0), px(0.0))));
    step(app.wait_for("text:Gala Evening"));
    step(app.drop_held());
    assert!(app.settle(), "the released guide reaches frame/engine idle");
    step(app.press("text:Gala Evening"));
    step(app.wait_for("id:description-layer >> text:Gala Evening"));
    if mixed {
        step(app.wait_for("id:description-layer >> id:tsx-description-card >> text:Gala Evening"));
    }
    step(app.wait_for("id:description-layer >> role:button[Close]"));
    reachable(&app, "description-close", LANDSCAPE, 0.0, "future program");
    step(app.back());
    step(app.wait_for_gone("id:description-close", WAIT));
    step(app.wait_for_gone("id:description-layer >> text:Gala Evening", WAIT));
    crate::personalization::group(&mut app, "Favorites");
    step(app.wait_for_gone("id:guide-row", WAIT));
    if mixed {
        step(app.wait_for("id:tsx-guide-empty-state >> text:/No favorite channels yet/"));
    } else {
        step(app.wait_for("text:/No favorite channels yet/"));
    }
    observe_native_workers(&mut app);
    seen.never("source count changed", |state| state.sources.len() != 2);
    seen.never("unexpected opens change", |state| {
        state.opens != replay_opened
    });
    persistent(&app, &seen, surface);
}

// --- On demand: a movie and an episode -----------------------------------

#[test]
fn touch_alone_plays_a_movie_and_an_episode_through_rotation_split_screen_and_large_text() {
    let Some(home) = isolated!() else { return };
    let _server = crate::pane_collapse::library(&home);
    let mut app = Headless::start_controlled(tablet(LANDSCAPE)).unwrap();
    let seen = observe(&mut app);
    step(app.wait_for_within("text:Generated group", IMPORT));
    let surface = player(&app);

    // A movie: the rail item, its poster, Play.
    crate::browse_fixture::open_rail_item(&mut app, "Movies");
    step(app.wait_for("id:vod-screen"));
    // The container opens before its native catalog read publishes the poster.
    step(app.wait_for("label:/^Generated Aurora ·/"));
    step(app.press("label:/^Generated Aurora ·/"));
    step(app.wait_for("text:Play"));
    step(app.press("text:Play"));
    step(app.wait_for_gone("id:vod-screen", WAIT));
    // Closing details precedes the runtime's asynchronous source publication.
    // Wait for that result without consuming the chrome's idle deadline.
    let opened_source = sources(&seen, &mut app, 1);
    let movie = opened_source.sources;
    assert_eq!(movie.len(), 1);
    assert!(movie[0].ends_with("/movie/generated-user/generated-pass/10.mp4"));
    let movie_opened = opened_source.opens;
    assert_eq!(movie_opened.len(), 1);
    let token = opened_source.props["source"]["token"].clone();
    // The player reports 37 s of 2 min played.
    app.engine().control().dispatch_event(
        surface,
        EventKind::NativeEvent,
        EventPayload::Native {
            name: "timeline".into(),
            data: json!({"token": token, "seekId": 0, "ms": 37_000, "durationMs": 120_000, "seekable": true}),
        },
    );
    app.settle();
    show_bar(&mut app);
    step(app.wait_for("text:0:37"));

    // Rotation, split screen and the largest text keep the movie, its
    // progress and the bar's controls on screen, on the same player.
    for text in TEXT {
        for size in PRESENTATIONS {
            present(&mut app, size, text);
            show_bar(&mut app);
            let what = format!("movie at {size:?}, text {text}");
            seen.never("unexpected sources change", |state| state.sources != movie);
            seen.never("unexpected opens change", |state| {
                state.opens != movie_opened
            });
            assert_eq!(video_width(&app), size.0, "still full screen: {what}");
            assert!(app.shows("0:37"), "progress kept: {what}");
            for control in ["play-bar-back", "play-bar-play-pause"] {
                reachable(&app, control, size, 0.0, &what);
            }
            persistent(&app, &seen, surface);
        }
    }
    present(&mut app, LANDSCAPE, 1.0);

    // Pause and play by the visible button: the same stream. Exercise real
    // auto-hide first, then a touch just before the next idle deadline.
    let idle = Duration::from_millis(iptv_presentation::play_bar::HIDE_AFTER_MS);
    step(app.run_for(idle));
    assert!(
        bounds(&app, "play-bar-back").is_none(),
        "idle hides the bar"
    );
    let shown_at = app.clock().now();
    show_bar(&mut app);
    let before_deadline = shown_at + idle - Duration::from_millis(1);
    assert!(app.clock().now() < before_deadline);
    let remaining = before_deadline.saturating_duration_since(app.clock().now());
    step(app.run_for(remaining));
    assert!(bounds(&app, "play-bar-back").is_some());
    // Model a delayed host between the visibility check and the normal touch:
    // wall time does not spend the app's explicitly driven idle deadline.
    let checked_at = app.clock().now();
    std::thread::sleep(Duration::from_millis(20));
    assert_eq!(app.clock().now(), checked_at);
    show_bar(&mut app);
    step(app.press("id:play-bar-play-pause"));
    seen.wait(&mut app, "movie paused", WAIT, |state| {
        state.props.get("paused") == Some(&Json::Bool(true))
    });
    step(app.run_for(Duration::from_millis(2)));
    assert!(
        bounds(&app, "play-bar-back").is_some(),
        "the touch resets the old deadline"
    );
    step(app.press("id:play-bar-play-pause"));
    seen.wait(&mut app, "movie resumed", WAIT, |state| {
        state.props.get("paused") == Some(&Json::Bool(false))
    });
    seen.never("unexpected sources change", |state| state.sources != movie);
    seen.never("unexpected opens change", |state| {
        state.opens != movie_opened
    });
    step(app.run_for(idle));
    assert!(
        bounds(&app, "play-bar-back").is_none(),
        "fresh idle still hides the bar"
    );

    // The visible ‹ (Movies) returns to the movie's details over the
    // same player, Resume chosen at its progress (#147); Close then
    // leaves the details for the movies, and the movies for the guide,
    // the movie playing on in its preview.
    let opened = movie_opened.clone();
    show_bar(&mut app);
    back_says(&app, "Movies");
    step(app.press("id:play-bar-back"));
    step(app.wait_for("id:vod-screen"));
    step(app.wait_for("text:Play from beginning"));
    assert!(
        app.screen()
            .accessibility_state("label:Resume")
            .is_ok_and(|s| s.selected),
        "the movie's details, on Resume"
    );
    observe_native_workers(&mut app);
    seen.never("unexpected sources change", |state| state.sources != movie);
    seen.never("unexpected opens change", |state| {
        state.opens != movie_opened
    });
    persistent(&app, &seen, surface);
    step(app.press("id:vod-screen >> label:Close"));
    step(app.wait_for("label:/^Generated Aurora ·/"));
    assert!(
        app.screen()
            .accessibility_state("label:/^Generated Aurora ·/")
            .is_ok_and(|s| s.selected),
        "the movies, on the movie"
    );
    step(app.press("id:vod-screen >> label:Close"));
    step(app.wait_for_gone("id:vod-screen", WAIT));
    in_preview(&mut app);
    observe_native_workers(&mut app);
    seen.never("unexpected sources change", |state| state.sources != movie);
    seen.never("unexpected opens change", |state| state.opens != opened);
    persistent(&app, &seen, surface);

    // An episode: the rail item, the show, the episode.
    crate::browse_fixture::open_rail_item(&mut app, "Shows");
    step(app.wait_for("id:vod-screen"));
    // The container opens before its native catalog read publishes the poster.
    step(app.wait_for("label:/^Generated Voyage ·/"));
    step(app.press("label:/^Generated Voyage ·/"));
    step(app.wait_for("text:/Generated First/"));
    step(app.press("text:/Generated Second/"));
    step(app.wait_for_gone("id:vod-screen", WAIT));
    full_screen(&mut app, LANDSCAPE.0);
    let opened_source = sources(&seen, &mut app, 2);
    let episode = opened_source.sources;
    assert_eq!(episode.len(), 2, "{episode:?}");
    assert!(episode[1].ends_with("/series/generated-user/generated-pass/102.mp4"));
    let episode_opened = opened_source.opens;
    assert_eq!(
        episode_opened.len(),
        movie_opened.len() + 1,
        "one added episode open"
    );
    assert_eq!(
        &episode_opened[..movie_opened.len()],
        movie_opened.as_slice(),
        "the movie open history is unchanged"
    );
    // The player reports 3 min of the episode's 10 played.
    let token = opened_source.props["source"]["token"].clone();
    app.engine().control().dispatch_event(
        surface,
        EventKind::NativeEvent,
        EventPayload::Native {
            name: "timeline".into(),
            data: json!({"token": token, "seekId": 0, "ms": 180_000, "durationMs": 600_000, "seekable": true}),
        },
    );
    app.settle();
    // The visible ‹ (Shows) returns to the show's details, the played
    // episode selected.
    let opened = episode_opened.clone();
    show_bar(&mut app);
    back_says(&app, "Shows");
    step(app.press("id:play-bar-back"));
    step(app.wait_for("id:vod-screen"));
    step(app.wait_for("text:/Generated First/"));
    assert!(
        app.screen()
            .accessibility_state("label:/^2 · Generated Second/")
            .is_ok_and(|s| s.selected),
        "the played episode selected"
    );
    observe_native_workers(&mut app);
    seen.never("unexpected sources change", |state| {
        state.sources != episode
    });
    seen.never("unexpected opens change", |state| state.opens != opened);
    persistent(&app, &seen, surface);

    // The show's details, rotated and split at the largest text: the
    // episode stays selected by identity and Close stays reachable.
    let episodes = |app: &Headless| {
        [
            "label:/^1 · Generated First/",
            "label:/^2 · Generated Second/",
        ]
        .map(|e| {
            app.screen()
                .accessibility_state(e)
                .is_ok_and(|s| s.selected)
        })
    };
    let selected = episodes(&app);
    assert_eq!(
        selected.iter().filter(|s| **s).count(),
        1,
        "one episode selected: {selected:?}"
    );
    for text in TEXT {
        for size in PRESENTATIONS {
            present(&mut app, size, text);
            let what = format!("details at {size:?}, text {text}");
            assert_eq!(episodes(&app), selected, "episode kept: {what}");
            assert!(app.shows("Generated Voyage"), "details open: {what}");
            seen.never("unexpected sources change", |state| {
                state.sources != episode
            });
            seen.never("unexpected opens change", |state| {
                state.opens != episode_opened
            });
            let close = app
                .screen()
                .id("id:vod-screen >> label:Close")
                .ok()
                .and_then(|id| {
                    app.screen()
                        .layout_nodes()
                        .into_iter()
                        .find(|n| n.id == id && !n.hidden)
                })
                .map(|n| n.bounds);
            let close = close.unwrap_or_else(|| panic!("Close shown: {what}"));
            assert!(
                close.origin.x.0 + close.size.width.0 <= size.0 + 0.5
                    && close.origin.y.0 + close.size.height.0 <= size.1 + 0.5,
                "Close {close:?} inside the window: {what}"
            );
            persistent(&app, &seen, surface);
        }
    }
    present(&mut app, LANDSCAPE, 1.0);
    // Close leaves the show for its list, which is not read again: the
    // show's card, still chosen, already resumes the episode (#177).
    step(app.press("id:vod-screen >> label:Close"));
    step(app.wait_for_gone("text:/Generated First/", WAIT));
    let show = "label:/^Generated Voyage · .*Resume at 3 min$/";
    assert!(
        app.screen()
            .accessibility_state(show)
            .is_ok_and(|s| s.selected),
        "the show's card chosen, with its new progress"
    );
    // Close then leaves the shelf for the guide.
    for _ in 0..3 {
        if !app.screen().matches("id:vod-screen").unwrap() {
            break;
        }
        step(app.press("id:vod-screen >> label:Close"));
    }
    step(app.wait_for_gone("id:vod-screen", WAIT));
    observe_native_workers(&mut app);
    seen.never("unexpected sources change", |state| {
        state.sources != episode
    });
    seen.never("unexpected opens change", |state| {
        state.opens != episode_opened
    });
    persistent(&app, &seen, surface);
}

// --- The keyboard: software, hardware, and the player's shortcuts -------

#[test]
fn a_keyboard_over_search_edits_text_without_reaching_the_player() {
    let Some(home) = isolated!() else { return };
    let mut settings = Settings::new();
    settings
        .set("general.resume_last_channel", Value::Bool(false))
        .unwrap();
    settings.set("guide.switch_delay", Value::ms(0)).unwrap();
    let mut fixture = crate::personalization::start_with_setup(home, settings, |_| {});
    let app = &mut fixture.app;
    step(app.set_environment("Android tablet", |e| {
        e.idiom = Idiom::Pad;
        e.os = Os::Android;
    }));
    step(app.set_viewport(Size::new(px(LANDSCAPE.0), px(LANDSCAPE.1))));
    let seen = observe(app);
    let surface = player(app);

    // Play a channel full screen by touch.
    crate::browse_fixture::tap_fullscreen(app, "id:guide-ui >> text:/Local A$/");
    full_screen(app, LANDSCAPE.0);
    let initial = sources(&seen, app, 1);
    let playing = initial.sources;
    assert_eq!(playing.len(), 1, "{playing:?}");
    let paused = initial.props.get("paused").cloned();
    let muted = initial.props.get("muted").cloned();

    // Search from the guide's rail, by touch, over the playing preview.
    step(app.press("id:play-bar-back"));
    step(app.wait_until("in the guide", WAIT, |s| {
        s.layout_nodes().iter().any(|n| {
            n.test_id.as_deref() == Some("video-player") && n.bounds.size.width.0 < LANDSCAPE.0
        })
    }));
    step(app.open_guide_groups());
    step(app.press("text:Search"));
    step(app.wait_for("id:search-field"));
    // The software keyboard comes up over the lower part of the window.
    for (size, keyboard) in [
        (LANDSCAPE, 340.0),
        ((800.0, 1280.0), 420.0),
        ((640.0, 800.0), 340.0),
    ] {
        step(app.set_viewport(Size::new(px(size.0), px(size.1))));
        step(app.set_environment("software keyboard", |e| e.keyboard_height = px(keyboard)));
        app.settle();
        reachable(
            app,
            "search-field",
            size,
            keyboard,
            &format!("{size:?} with the keyboard up"),
        );
    }
    step(app.set_viewport(Size::new(px(LANDSCAPE.0), px(LANDSCAPE.1))));
    // Letters, space and digits that are player shortcuts elsewhere only
    // type: nothing pauses, mutes, zaps or leaves the screen.
    step(app.type_text("id:search-field", "Local k m f 2 "));
    assert_eq!(
        app.screen().input_text("id:search-field").unwrap(),
        Some("Local k m f 2 ")
    );
    step(app.press_key("space"));
    step(app.press_key("k"));
    step(app.press_key("m"));
    assert!(app.screen().matches("id:search-field").unwrap());
    seen.never("typing paused or muted", |state| {
        state.props.get("paused") != paused.as_ref() || state.props.get("muted") != muted.as_ref()
    });
    seen.never("unexpected sources change", |state| {
        state.sources != playing
    });

    // The keyboard goes down: the field and the results stay usable, by
    // touch and by a hardware keyboard alike.
    step(app.set_environment("keyboard down", |e| e.keyboard_height = px(0.0)));
    app.settle();
    step(app.clear("id:search-field"));
    step(app.type_text("id:search-field", "Local"));
    step(app.run_for(Duration::from_millis(250)));
    step(app.wait_for("text:/Channels · 3/"));
    step(app.press_key("down"));
    step(app.press("text:/Channels · 3/"));
    reachable(app, "search-field", LANDSCAPE, 0.0, "keyboard down");
    seen.never("unexpected sources change", |state| {
        state.sources != playing
    });
    assert_eq!(player(app), surface);
}

// --- Interruptions: the audio focus and route -----------------------------

fn audio(app: &mut Headless, surface: NodeId, change: &str) {
    app.engine().control().dispatch_event(
        surface,
        EventKind::NativeEvent,
        EventPayload::Native {
            name: "audio".into(),
            data: json!({ "change": change }),
        },
    );
    app.settle();
}

#[test]
fn calls_and_unplugged_headphones_pause_by_policy_and_never_restart_a_stop() {
    let Some(home) = isolated!() else { return };
    let mut settings = Settings::new();
    settings
        .set("general.resume_last_channel", Value::Bool(false))
        .unwrap();
    settings.set("guide.switch_delay", Value::ms(0)).unwrap();
    let mut fixture = crate::personalization::start_with_setup(home, settings, |_| {});
    let app = &mut fixture.app;
    step(app.set_environment("Android tablet", |e| {
        e.idiom = Idiom::Pad;
        e.os = Os::Android;
    }));
    step(app.set_viewport(Size::new(px(LANDSCAPE.0), px(LANDSCAPE.1))));
    let seen = observe(app);
    let surface = player(app);
    crate::browse_fixture::tap_fullscreen(app, "id:guide-ui >> text:/Local A$/");
    full_screen(app, LANDSCAPE.0);
    let initial = sources(&seen, app, 1);
    let playing = initial.sources;
    assert_eq!(playing.len(), 1);
    paused(app, &seen, false);

    // A call: paused, and resumed when it ends. Keys that are no playback
    // action meanwhile (Info, moving a highlight) leave it the call's.
    audio(app, surface, "focusLossTransient");
    paused(app, &seen, true);
    // Over the play bar the tap left, Info opens the program's details
    // (#770); Back closes them.
    step(app.press_remote(nsh_tv::RemoteKey::Info));
    step(app.wait_for("id:description-scroll >> text:/\\S/"));
    step(app.back());
    step(app.wait_for_gone("id:description-scroll >> text:/\\S/", WAIT));
    audio(app, surface, "focusGain");
    paused(app, &seen, false);

    // During a call the viewer picks a channel a guard refuses (blocked):
    // nothing started, so the pause is still the call's.
    audio(app, surface, "focusLossTransient");
    paused(app, &seen, true);
    show_bar(app);
    step(app.press("id:play-bar-back"));
    step(app.wait_until("the guide", WAIT, |s| {
        s.layout_nodes().iter().any(|n| {
            n.test_id.as_deref() == Some("video-player") && n.bounds.size.width.0 < LANDSCAPE.0
        })
    }));
    crate::personalization::menu(app, "Manage blocked channels…");
    step(app.wait_for("id:organization-row-1 >> text:Unblocked"));
    // The editor can show Blocked before the guide installs the new playback policy.
    let installed = iptv_runtime::boundary_delay::hold_next("organization", "installed");
    step(app.press("id:organization-row-1"));
    step(app.wait_for("id:organization-row-1 >> text:Blocked"));
    step(
        app.wait_outside("channel block applied to the guide", WAIT, || {
            installed.is_entered()
        }),
    );
    installed.release();
    step(app.back());
    step(app.press("id:guide-ui >> text:/Local B$/"));
    step(app.wait_for("text:Unblock this channel to play it."));
    audio(app, surface, "focusGain");
    paused(app, &seen, false);
    step(app.press("id:guide-ui >> text:/Local A$/"));
    full_screen(app, LANDSCAPE.0);

    // Headphones unplugged: paused for good.
    audio(app, surface, "noisy");
    paused(app, &seen, true);
    audio(app, surface, "focusGain");
    paused(app, &seen, true);
    // The viewer resumes by the visible button.
    show_bar(app);
    step(app.press("id:play-bar-play-pause"));
    paused(app, &seen, false);

    // Another app takes the audio for good: paused, not resumed.
    audio(app, surface, "focusLoss");
    paused(app, &seen, true);
    audio(app, surface, "focusGain");
    paused(app, &seen, true);
    step(app.press("id:play-bar-play-pause"));
    paused(app, &seen, false);

    // During a call the viewer plays, then pauses again: their pause.
    audio(app, surface, "focusLossTransient");
    paused(app, &seen, true);
    step(app.press("id:play-bar-play-pause"));
    step(app.press("id:play-bar-play-pause"));
    paused(app, &seen, true);
    audio(app, surface, "focusGain");
    paused(app, &seen, true);
    step(app.press("id:play-bar-play-pause"));
    paused(app, &seen, false);
    seen.never("unexpected sources change", |state| {
        state.sources != playing
    });

    // A call, then the viewer stops: the call's end restarts nothing.
    let opens = iptv_app::player_opens(0);
    let requests = iptv_app::main_tune_requests();
    audio(app, surface, "focusLossTransient");
    paused(app, &seen, true);
    step(app.press_remote(nsh_tv::RemoteKey::Stop));
    step(app.wait_outside("stopped", WAIT, || !iptv_app::player_has_source(0)));
    audio(app, surface, "focusGain");
    step(app.run_for(Duration::from_secs(1)));
    // Audio events reach the engine directly. Drain work they started
    // before checking for reauthorization paths that bypass tune dispatch.
    step(app.wait_for_clock_work());
    assert!(!iptv_app::player_has_source(0), "a stop stays stopped");
    assert_eq!(
        iptv_app::main_tune_requests(),
        requests,
        "focus requested a tune"
    );
    assert_eq!(
        iptv_app::player_opens(0),
        opens,
        "focus reopened the same source"
    );
    seen.never("unexpected sources change", |state| {
        state.sources != playing
    });
    // Observed from after the player mounted: never removed or moved since.
    seen.never("surface removed or reinserted", |state| {
        state.removed.contains(&surface) || state.inserts.contains_key(&surface)
    });
    assert_eq!(player(app), surface);
}

const TILE: &str = "id:multiview-tile";
const TILE_MENU: &str = "id:multiview-menu";
const TILE_PAUSED: &str = "id:multiview-paused";

fn paused_tiles(app: &Headless) -> usize {
    app.screen()
        .count(&format!("{TILE} >> {TILE_PAUSED}"))
        .unwrap()
}

/// Multiview: the heard tile (the one chosen with Listen to this, not
/// the focused one; the others are muted, #135) is what a call or
/// unplugged headphones pause, and what a call's end resumes.
#[test]
fn interruptions_pause_and_resume_the_heard_multiview_tile() {
    let Some(home) = isolated!() else { return };
    let mut settings = Settings::new();
    settings
        .set("general.resume_last_channel", Value::Bool(false))
        .unwrap();
    settings.set("guide.switch_delay", Value::ms(0)).unwrap();
    let mut fixture = crate::personalization::start_with_setup(home, settings, |_| {});
    let app = &mut fixture.app;
    step(app.set_environment("Android tablet", |e| {
        e.idiom = Idiom::Pad;
        e.os = Os::Android;
    }));
    step(app.set_viewport(Size::new(px(LANDSCAPE.0), px(LANDSCAPE.1))));
    let surface = player(app);
    crate::browse_fixture::tap_fullscreen(app, "id:guide-ui >> text:/Local A$/");
    full_screen(app, LANDSCAPE.0);
    let seen = observe(app);
    step(app.press("label:Multiview"));
    step(app.wait_for(TILE));
    step(app.press("id:multiview-picker >> text:/Local B$/"));
    step(app.wait_until("two tiles", WAIT, |s| s.count(TILE) == Ok(2)));
    assert_eq!(paused_tiles(app), 0);
    // The first tile (its stream open; the fixture's account allows one)
    // is the heard one: opening keeps the sound on it. A tap focuses it.
    step(app.press(&format!("{TILE} >> text:/Local A$/")));
    if app.screen().matches(TILE_MENU).unwrap() {
        step(app.press(&format!("{TILE} >> text:/Local A$/")));
    }

    // Headphones unplugged: the heard tile pauses, and stays paused.
    audio(app, surface, "noisy");
    assert_eq!(paused_tiles(app), 1, "the heard tile pauses");
    audio(app, surface, "focusGain");
    assert_eq!(paused_tiles(app), 1, "nothing resumes it");

    // The viewer plays it again from its menu.
    assert!(
        app.screen()
            .matches(&format!("{TILE} >> text:/Local A$/"))
            .unwrap()
    );
    step(app.press(&format!("{TILE} >> text:/Local A$/")));
    step(app.wait_for(TILE_MENU));
    step(app.press(&format!("{TILE_MENU} >> text:Play")));
    step(app.wait_for_gone(TILE_MENU, WAIT));
    assert_eq!(paused_tiles(app), 0);

    // A call pauses the heard tile; its end resumes it, also after the
    // highlight moved in the tile's menu meanwhile.
    audio(app, surface, "focusLossTransient");
    assert_eq!(paused_tiles(app), 1, "a call pauses the heard tile");
    step(app.press(&format!("{TILE} >> text:/Local A$/")));
    step(app.wait_for(TILE_MENU));
    step(app.press_key("down"));
    step(app.press_key("up"));
    step(app.back());
    step(app.wait_for_gone(TILE_MENU, WAIT));
    audio(app, surface, "focusGain");
    assert_eq!(paused_tiles(app), 0, "its end resumes it");

    // During a call the viewer focuses another tile: that moves no sound,
    // so the call's end still resumes the heard one.
    audio(app, surface, "focusLossTransient");
    assert_eq!(paused_tiles(app), 1);
    step(app.press(&format!("{TILE} >> text:/Local B$/")));
    assert_eq!(paused_tiles(app), 1, "focusing a tile pauses nothing more");
    audio(app, surface, "focusGain");
    assert_eq!(
        paused_tiles(app),
        0,
        "focus moved no sound: the end resumes"
    );

    // During a call the viewer chooses Listen to this on another tile: the
    // app pauses nothing more (the host keeps every player silent until the
    // focus returns, `AudioFocusState.silenced`), and the call's end
    // resumes nothing, the heard tile being the viewer's choice now.
    audio(app, surface, "focusLossTransient");
    assert_eq!(paused_tiles(app), 1);
    step(app.press(&format!("{TILE} >> text:/Local B$/")));
    step(app.wait_for(TILE_MENU));
    step(app.press(&format!("{TILE_MENU} >> text:Listen to this")));
    step(app.wait_for_gone(TILE_MENU, WAIT));
    assert_eq!(paused_tiles(app), 1, "choosing a tile pauses nothing more");
    audio(app, surface, "focusGain");
    assert_eq!(paused_tiles(app), 1, "nor does the call's end resume");
    // Back to the first tile, played again and heard again by its menu.
    step(app.press(&format!("{TILE} >> text:/Local A$/")));
    step(app.press(&format!("{TILE} >> text:/Local A$/")));
    step(app.wait_for(TILE_MENU));
    step(app.press(&format!("{TILE_MENU} >> text:Play")));
    step(app.wait_for_gone(TILE_MENU, WAIT));
    assert_eq!(paused_tiles(app), 0);
    step(app.press(&format!("{TILE} >> text:/Local A$/")));
    step(app.wait_for(TILE_MENU));
    step(app.press(&format!("{TILE_MENU} >> text:Listen to this")));
    step(app.wait_for_gone(TILE_MENU, WAIT));

    // A call pauses it again, then multiview ends: the stream surface 0
    // keeps stays paused full screen, and the pause is still the call's
    // (its end resumes it there).
    audio(app, surface, "focusLossTransient");
    assert_eq!(paused_tiles(app), 1);
    // Back with no dialog open leaves to the active tile, full screen.
    step(app.back());
    step(app.wait_for_gone(TILE, WAIT));
    paused(app, &seen, true);
    audio(app, surface, "focusGain");
    paused(app, &seen, false);
}

// --- An Android tablet's split screen at its default text (#163) ----------

/// A Galaxy Tab A9+ (800 × 1280 dp) half of a split screen either way, at
/// the 1.15 font scale such tablets default to: the full-screen play bar
/// keeps every visible button inside the window and offers overflow in More.
#[test]
fn a_split_screen_tablet_keeps_every_play_bar_button_inside_the_window() {
    let Some(home) = isolated!() else { return };
    let _server = crate::pane_collapse::library(&home);
    let mut app = Headless::start_controlled(tablet(LANDSCAPE)).unwrap();
    let seen = observe(&mut app);
    step(app.wait_for_within("text:Generated group", IMPORT));
    let surface = player(&app);
    crate::browse_fixture::open_rail_item(&mut app, "Movies");
    step(app.wait_for("id:vod-screen"));
    step(app.wait_for("label:/^Generated Aurora ·/"));
    step(app.press("label:/^Generated Aurora ·/"));
    step(app.wait_for("text:Play"));
    step(app.press("text:Play"));
    step(app.wait_for_gone("id:vod-screen", WAIT));
    let opened_source = sources(&seen, &mut app, 1);
    let movie = opened_source.sources;
    assert_eq!(movie.len(), 1, "{movie:?}");
    for size in [(400.0, 1280.0), (800.0, 640.0), (640.0, 800.0)] {
        present(&mut app, size, 1.15);
        show_bar(&mut app);
        let what = format!("full screen at {size:?}, font scale 1.15");
        let buttons: Vec<_> = app
            .screen()
            .layout_nodes()
            .into_iter()
            .filter(|n| {
                !n.hidden
                    && n.test_id.as_deref().is_some_and(|id| {
                        id.starts_with("play-bar-")
                            && id != "play-bar-seek"
                            && id != "play-bar-layer"
                    })
            })
            .filter_map(|n| n.test_id.clone())
            .collect();
        for id in ["play-bar-play-pause", "play-bar-guide"] {
            assert!(buttons.iter().any(|b| &**b == id), "{id} shown: {what}");
        }
        for id in &buttons {
            reachable(&app, id, size, 0.0, &what);
        }
        seen.never("unexpected sources change", |state| state.sources != movie);
        persistent(&app, &seen, surface);
    }
}

#[test]
fn a_tile_watched_full_screen_offers_the_way_back_to_multiview() {
    let Some(home) = isolated!() else { return };
    let mut settings = Settings::new();
    settings
        .set("general.resume_last_channel", Value::Bool(false))
        .unwrap();
    settings.set("guide.switch_delay", Value::ms(0)).unwrap();
    let mut fixture = crate::personalization::start_with_setup(home, settings, |_| {});
    let app = &mut fixture.app;
    step(app.set_environment("Android tablet", |e| {
        e.idiom = Idiom::Pad;
        e.os = Os::Android;
    }));
    step(app.set_viewport(Size::new(px(LANDSCAPE.0), px(LANDSCAPE.1))));
    crate::browse_fixture::tap_fullscreen(app, "id:guide-ui >> text:/Local A$/");
    full_screen(app, LANDSCAPE.0);
    step(app.press("label:Multiview"));
    step(app.wait_for(TILE));
    step(app.press("id:multiview-picker >> text:/Local B$/"));
    step(app.wait_until("two tiles", WAIT, |s| s.count(TILE) == Ok(2)));

    step(app.press(&format!("{TILE} >> text:/Local B$/")));
    if !app.screen().matches(TILE_MENU).unwrap() {
        step(app.press(&format!("{TILE} >> text:/Local B$/")));
    }
    step(app.press(&format!("{TILE_MENU} >> text:Full screen")));
    step(app.wait_for_gone(TILE, WAIT));
    full_screen(app, LANDSCAPE.0);
    back_says(app, "Multiview");
    step(app.press("id:play-bar-back"));
    step(app.wait_until("back on the grid", WAIT, |s| s.count(TILE) == Ok(2)));
}
