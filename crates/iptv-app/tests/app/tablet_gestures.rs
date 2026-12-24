//! Gesture intent on a tablet's guide (#88), run headless on an Android
//! tablet: vertical drags scroll the channels, horizontal drags pan the
//! timeline, a diagonal drag goes the way of its larger component, a drag
//! released moving flings on, and a gesture the system cancels comes to
//! rest where it is. None of them plays, opens details or a menu, or
//! schedules a recording, whether it starts on a channel, inside a
//! program, or on the boundary between two short programs. Crossing
//! the drag threshold also cancels a preview `guide.autoplay` was about
//! to start, while a tap's own choice still plays.
//!
//! Synthetic data only: a generated 30-channel playlist and an XMLTV
//! guide around now with long and short programs, picked from files.

use crate::recorded::Recorded;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::headless::Headless;
use iptv_epg::format_xmltv_time;
use iptv_settings::{Settings, Value};
use nsh_core::picker::PickedFile;
use nsh_core::platform::{Idiom, Os};
use nsh_core::{
    EventKind, EventPayload, ImageData, MountItem, NodeId, Point, ROOT_ID, Size, TouchEvent,
    TouchPhase, TouchPoint, element::Root, prelude::*,
};
use nsh_engine::EngineConfig;

const CHANNELS: usize = 30;
/// Program lengths in minutes, by channel: long cells and short ones
/// whose boundaries sit a few dp apart.
const LENGTHS: [i64; 4] = [180, 45, 15, 30];
/// Longer than the switch delay: a preview that was going to start has.
const SETTLE: Duration = Duration::from_millis(3_000);

fn name(n: usize) -> String {
    format!("Tab Channel {n:02}")
}

/// Channel `n`'s programs are "C<n> P<k>", `k` counting from the one on
/// air at `now` (0); channel 1 replays a day back.
fn guide(now: i64) -> String {
    let mut xml = String::from("<?xml version=\"1.0\"?><tv>");
    for n in 1..=CHANNELS {
        xml.push_str(&format!(
            "<channel id=\"c{n}\"><display-name>{}</display-name></channel>",
            name(n)
        ));
    }
    for n in 1..=CHANNELS {
        let len = LENGTHS[(n - 1) % LENGTHS.len()] * 60;
        // Program 0 began a third of its length ago.
        let first = now - len / 3;
        let count = (24 * 3600 / len).max(12);
        for k in -count..count {
            let start = first + k * len;
            xml.push_str(&format!(
                "<programme channel=\"c{n}\" start=\"{}\" stop=\"{}\"><title>C{n} P{k}</title></programme>",
                format_xmltv_time(start),
                format_xmltv_time(start + len),
            ));
        }
    }
    xml + "</tv>"
}

fn playlist(guide: &str) -> String {
    let mut m3u = format!("#EXTM3U url-tvg=\"{guide}\"\n");
    for n in 1..=CHANNELS {
        let catchup = if n == 1 {
            " catchup=\"shift\" catchup-days=\"1\""
        } else {
            ""
        };
        m3u.push_str(&format!(
            "#EXTINF:-1 tvg-id=\"c{n}\" group-title=\"Generated\"{catchup},{}\nhttp://stream.example.test/{n}.m3u8\n",
            name(n)
        ));
    }
    m3u
}

#[track_caller]
fn step(result: Result<(), String>) {
    if let Err(error) = result {
        panic!("{error}");
    }
}

/// The channel names on screen, top to bottom.
fn on_screen(app: &Headless) -> Vec<usize> {
    let mut rows: Vec<(f32, usize)> = app
        .screen()
        .layout_nodes()
        .into_iter()
        .filter(|n| n.test_id.as_deref() == Some("guide-channel-name"))
        .filter_map(|n| {
            let t = n.text.as_ref()?;
            let k: usize = t.text.text.strip_prefix("Tab Channel ")?.parse().ok()?;
            let y = n.bounds.origin.y.0;
            (0.0..800.0).contains(&y).then_some((y, k))
        })
        .collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    rows.into_iter().map(|(_, k)| k).collect()
}

/// Where the channel list is scrolled to: the top of channel `row`'s
/// name (the list mounts a few rows beyond the screen too).
fn row_y(app: &Headless, row: usize) -> f32 {
    let name = name(row);
    app.screen()
        .layout_nodes()
        .into_iter()
        .find(|n| {
            n.test_id.as_deref() == Some("guide-channel-name")
                && n.text.as_ref().is_some_and(|t| t.text.text == name)
        })
        .map(|n| n.bounds.origin.y.0)
        .unwrap_or_else(|| panic!("{name} is mounted"))
}

/// Channel one's program numbers on screen: the timeline's place.
fn shown(app: &Headless) -> Vec<i64> {
    let mut found: Vec<i64> = app
        .screen()
        .texts()
        .into_iter()
        .filter_map(|t| t.strip_prefix("C1 P")?.parse().ok())
        .collect();
    found.sort_unstable();
    found.dedup();
    found
}

/// The focused program on the short-program row, which follows the cursor
/// once a pan commits its window.
fn focused_short_program(screen: &nsh_testing::Screen) -> Option<i64> {
    let title = screen
        .layout_nodes()
        .into_iter()
        .find(|n| !n.hidden && n.test_id.as_deref() == Some("guide-header-program"))?
        .text?;
    title.text.text.strip_prefix("C3 P")?.parse().ok()
}

/// The channels the player was given, in order (a retry of the same
/// stream is not a new one).
type Tuned = Recorded<Vec<String>>;

fn watch_tunes(app: &mut Headless) -> Tuned {
    let tuned = Tuned::default();
    let seen = tuned.clone();
    app.observe(move |_, batch| {
        for item in &batch.items {
            if let MountItem::ComponentProps { props, .. } = item {
                for (key, value) in props {
                    if key.as_ref() == "source"
                        && let Some(source) = value.as_ref().map(crate::support::upstream_source)
                        && let Some(url) = source["url"].as_str()
                    {
                        seen.record(|seen| {
                            if seen.last().map(String::as_str) != Some(url) {
                                seen.push(url.to_owned());
                            }
                        });
                    }
                }
            }
        }
    });
    tuned
}

/// The persistent player's width: the window's when full screen.
fn video_width_of(screen: &nsh_testing::Screen) -> f32 {
    screen
        .layout_nodes()
        .iter()
        .find(|n| n.test_id.as_deref() == Some("video-player"))
        .expect("the player")
        .bounds
        .size
        .width
        .0
}

/// Nothing a scroll may cause: no channel tuned but the first one's
/// autoplay preview, the guide still on screen (not full screen), no
/// details, menu or recording.
#[track_caller]
fn nothing_activated(app: &Headless, tuned: &Tuned, db: &std::path::Path, what: &str) {
    tuned.never(&format!("{what}: nothing tuned"), |seen| {
        seen != &["http://stream.example.test/1.m3u8"]
    });
    assert!(
        video_width_of(app.screen()) < 1280.0,
        "{what}: the video stays in the preview, not full screen"
    );
    assert!(
        !app.screen()
            .matches("id:menu-panel >> text:Details")
            .unwrap(),
        "{what}: no menu"
    );
    assert!(
        !app.screen()
            .matches("id:description-layer >> text:/^C[0-9]+ P/")
            .unwrap(),
        "{what}: no details"
    );
    let jobs = crate::isolated::open_database(db)
        .unwrap()
        .recording_jobs()
        .unwrap();
    assert!(jobs.is_empty(), "{what}: no recording");
}

/// The system takes the finger's touches (a notification shade pulled,
/// a call): NSH's responder hears the cancel.
fn cancel_touches(app: &mut Headless) {
    let event = TouchEvent {
        phase: TouchPhase::Cancel,
        timestamp: 0.0,
        points: vec![TouchPoint {
            id: 1,
            target: ROOT_ID,
            path: Vec::new(),
            page: Point::default(),
            location: Point::default(),
            changed: true,
            pointer_type: nsh_core::PointerType::Touch,
            pressure: TouchPoint::default_pressure(TouchPhase::Cancel, true),
            tilt_x: 0.0,
            tilt_y: 0.0,
            barrel: false,
            eraser: false,
            coalesced: Vec::new(),
        }],
        modifiers: Default::default(),
        activated: None,
    };
    app.engine().control().dispatch_event(
        ROOT_ID,
        EventKind::Touch,
        EventPayload::Touch(Box::new(event)),
    );
    app.settle();
}

/// The tablet's guide with the generated playlist and guide imported,
/// `guide.autoplay` on: the app, the channels it tuned, and its database.
fn start(home: &crate::isolated::Home) -> (Headless, Tuned, std::path::PathBuf) {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let guide_path = home.path().join("guide.xml");
    std::fs::write(&guide_path, guide(now)).unwrap();
    let playlist = playlist(&guide_path.display().to_string());
    let data = crate::isolated::data_dir(home.path());
    std::fs::create_dir_all(&data).unwrap();
    let mut settings = Settings::new();
    settings.set("guide.autoplay", Value::Bool(true)).unwrap();
    // Longer than a drag: a tap's choice still waits when a pan settles.
    settings
        .set("guide.switch_delay", Value::ms(2_000))
        .unwrap();
    settings
        .set("general.resume_last_channel", Value::Bool(false))
        .unwrap();
    std::fs::write(data.join("settings.json"), settings.to_json_string()).unwrap();
    let db = data.join("iptv.sqlite");

    let mut config = EngineConfig {
        viewport: Size::new(px(1280.0), px(800.0)),
        ..EngineConfig::new(Root::of::<iptv_app::App>())
    };
    config.environment.idiom = Idiom::Pad;
    config.environment.os = Os::Android;
    let mut app = Headless::start_controlled(config).unwrap();
    let tuned = watch_tunes(&mut app);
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
    step(app.wait_for_import("text:C1 P0"));
    (app, tuned, db)
}

#[test]
fn tablet_drags_scroll_and_pan_without_playing_or_recording() {
    let Some(home) = isolated!() else { return };
    let (mut app, tuned, db) = start(&home);
    // Autoplay previews the first channel: the baseline. (The generated
    // stream never plays headless, so the player retries it meanwhile:
    // what counts is which channels were tuned.)
    step(app.run_for(SETTLE));
    tuned.wait(
        &mut app,
        "baseline autoplay preview",
        Duration::from_secs(60),
        |seen| !seen.is_empty(),
    );
    let tune_requests = iptv_app::main_tune_requests();
    nothing_activated(&app, &tuned, &db, "start");
    // Row 10's place measures the channels' scroll.
    const ANCHOR: usize = 10;
    let top = row_y(&app, ANCHOR);
    let at_now = shown(&app);
    assert_eq!(on_screen(&app).first(), Some(&1));
    assert!(!app.screen().matches("text:Now").unwrap(), "at now");

    // A preview waiting to start (a key moved the focus) is canceled by
    // a horizontal drag: it pans to later programs and nothing plays.
    step(app.press_key("down"));
    step(app.drag(
        &format!("id:guide-row >> text:{}", name(2)),
        Point::new(px(-420.0), px(8.0)),
    ));
    step(app.run_for(SETTLE));
    assert_eq!(
        iptv_app::main_tune_requests(),
        tune_requests,
        "horizontal drag dispatched no tune"
    );
    nothing_activated(&app, &tuned, &db, "horizontal drag");
    step(app.wait_for("text:Now"));
    let at_now_max = at_now.iter().copied().max();
    step(
        app.wait_until("panned later programs", Duration::from_secs(5), |screen| {
            screen
                .texts()
                .into_iter()
                .filter_map(|t| t.strip_prefix("C1 P")?.parse::<i64>().ok())
                .max()
                > at_now_max
        }),
    );
    let later = shown(&app);
    assert!(
        later.iter().max() > at_now.iter().max(),
        "panned later: {at_now:?} -> {later:?}"
    );
    assert_eq!(
        row_y(&app, ANCHOR),
        top,
        "a horizontal drag scrolls no channels"
    );

    // Back at now on the same channel: the canceled preview stays
    // canceled (the pan never left the channel).
    step(app.press("role:button[Now]"));
    step(app.wait_for_gone("role:button[Now]", Duration::from_secs(3)));
    step(app.run_for(SETTLE));
    assert_eq!(
        iptv_app::main_tune_requests(),
        tune_requests,
        "the Now button dispatched no tune after the first pan"
    );
    nothing_activated(&app, &tuned, &db, "panned back to now");

    // At the list's top a drag down scrolls nothing (a platform's scroll
    // view may report no drag then), yet it crosses the threshold: the
    // preview a key started waiting for is canceled.
    step(app.press_key("down"));
    step(app.drag(
        &format!("id:guide-row >> text:{}", name(2)),
        Point::new(px(4.0), px(300.0)),
    ));
    step(app.run_for(SETTLE));
    nothing_activated(&app, &tuned, &db, "a drag down at the top");
    assert_eq!(row_y(&app, ANCHOR), top, "nothing to scroll above the top");
    step(app.press_key("up"));

    // Vertically: the channels scroll, the timeline stays, and the preview
    // the key started waiting for is canceled too.
    step(app.press_key("down"));
    step(app.drag(
        &format!("id:guide-row >> text:{}", name(3)),
        Point::new(px(6.0), px(-300.0)),
    ));
    step(app.run_for(SETTLE));
    nothing_activated(&app, &tuned, &db, "vertical drag");
    let scrolled = row_y(&app, ANCHOR);
    assert!(
        scrolled < top - 100.0,
        "the channels scrolled: {top} -> {scrolled}"
    );
    assert!(!app.screen().matches("text:Now").unwrap(), "no pan");

    // Diagonals go the way of their larger component. The first pans into
    // listings not read yet: the rows the finger scrolled stay where they
    // are when that day arrives (it once scrolled them back to the
    // focused channel).
    let rows = on_screen(&app);
    let before = row_y(&app, ANCHOR);
    step(app.drag(
        &format!("id:guide-row >> text:{}", name(rows[2])),
        Point::new(px(-260.0), px(120.0)),
    ));
    step(app.run_for(SETTLE));
    nothing_activated(&app, &tuned, &db, "mostly horizontal diagonal");
    step(app.wait_for("text:Now"));
    assert_eq!(
        row_y(&app, ANCHOR),
        before,
        "a mostly horizontal drag scrolls nothing"
    );
    step(app.press("text:Now"));
    step(app.wait_for_gone("text:Now", Duration::from_secs(3)));
    // A steeper one, 1.5:1, still pans. (The harness models no native
    // scroll view's own slop, so this passes whatever the pan's activation
    // offset: the iPad simulator's list taking such diagonals is not
    // reproduced here.)
    step(app.drag(
        &format!("id:guide-row >> text:{}", name(rows[3])),
        Point::new(px(-300.0), px(200.0)),
    ));
    step(app.run_for(SETTLE));
    nothing_activated(&app, &tuned, &db, "1.5:1 diagonal");
    step(app.wait_for("text:Now"));
    assert_eq!(row_y(&app, ANCHOR), before, "a 1.5:1 drag scrolls nothing");
    step(app.press("text:Now"));
    step(app.wait_for_gone("text:Now", Duration::from_secs(3)));
    step(app.drag(
        &format!("id:guide-row >> text:{}", name(rows[4])),
        Point::new(px(90.0), px(-200.0)),
    ));
    step(app.run_for(SETTLE));
    nothing_activated(&app, &tuned, &db, "mostly vertical diagonal");
    assert!(
        row_y(&app, ANCHOR) < before - 100.0,
        "a mostly vertical drag scrolls"
    );
    assert!(
        !app.screen().matches("text:Now").unwrap(),
        "and pans nothing"
    );

    // Back to the top, by drags only.
    for _ in 0..4 {
        let row = on_screen(&app)[1];
        step(app.drag(
            &format!("id:guide-row >> text:{}", name(row)),
            Point::new(px(4.0), px(400.0)),
        ));
    }
    step(app.run_for(SETTLE));
    nothing_activated(&app, &tuned, &db, "scrolling back");
    assert_eq!(on_screen(&app).first(), Some(&1), "back at the top");

    // Drags that start on programs: a long one, the boundary between
    // two adjacent fifteen-minute ones, and a past one.
    for cell in ["text:C1 P0", "text:C3 P1", "text:C3 P2", "text:C2 P-1"] {
        step(app.drag(cell, Point::new(px(-150.0), px(4.0))));
        step(app.run_for(SETTLE));
        nothing_activated(&app, &tuned, &db, cell);
        step(app.press("text:Now"));
        step(app.wait_for_gone("text:Now", Duration::from_secs(3)));
    }
    step(app.drag("text:C1 P0", Point::new(px(600.0), px(0.0))));
    step(app.run_for(SETTLE));
    nothing_activated(&app, &tuned, &db, "drag onto replayable listings");
    step(app.wait_until(
        "panned back to past programs",
        Duration::from_secs(5),
        |screen| {
            screen
                .texts()
                .into_iter()
                .filter_map(|t| t.strip_prefix("C1 P")?.parse::<i64>().ok())
                .any(|k| k < 0)
        },
    ));
    assert!(
        shown(&app).iter().any(|&k| k < 0),
        "dragged back to the past: {:?}",
        shown(&app)
    );
    let recenter = |app: &mut Headless| {
        step(app.press("role:button[Now]"));
        step(app.wait_for_gone("role:button[Now]", Duration::from_secs(3)));
        step(app.wait_until(
            "live program focused after Now",
            Duration::from_secs(5),
            |screen| focused_short_program(screen) == Some(0),
        ));
    };
    recenter(&mut app);

    // Compare identical drags from Now. On cancel the cursor settles at
    // the finger; on a moving release it settles in a later program.
    let cell = "id:guide-timeline >> text:C3 P0";
    let delta = Point::new(px(-600.0), px(0.0));
    step(app.drag_and_hold(cell, delta));
    cancel_touches(&mut app);
    step(app.wait_until(
        "canceled drag committed a later program",
        Duration::from_secs(5),
        |screen| focused_short_program(screen).is_some_and(|n| n > 0),
    ));
    let canceled = focused_short_program(app.screen()).unwrap();
    step(app.drop_held());
    step(app.run_for(SETTLE));
    nothing_activated(&app, &tuned, &db, "canceled drag");
    assert_eq!(
        focused_short_program(app.screen()),
        Some(canceled),
        "a canceled drag does not fling"
    );

    recenter(&mut app);
    step(app.drag(cell, delta));
    assert_eq!(
        focused_short_program(app.screen()),
        Some(0),
        "the moving release has yet to commit its window"
    );
    step(app.run_for(SETTLE));
    step(app.wait_until(
        "fling committed a program beyond the canceled drag",
        Duration::from_secs(5),
        |screen| focused_short_program(screen).is_some_and(|n| n > canceled),
    ));
    nothing_activated(&app, &tuned, &db, "fling");
    recenter(&mut app);

    // Keys move the focus off where a pan left it and back: the pan's
    // hold on the channel ended, so coming back to that later program
    // starts nothing (only a focus on a program on air would).
    step(app.press_key("down"));
    step(app.drag(
        &format!("id:guide-row >> text:{}", name(2)),
        Point::new(px(-420.0), px(8.0)),
    ));
    step(app.run_for(SETTLE));
    step(app.press_key("right"));
    step(app.press_key("left"));
    step(app.run_for(SETTLE));
    nothing_activated(&app, &tuned, &db, "keys after a pan");
    step(app.press("role:button[Now]"));
    step(app.wait_for_gone("role:button[Now]", Duration::from_secs(3)));
    step(app.run_for(SETTLE));
    assert_eq!(
        iptv_app::main_tune_requests(),
        tune_requests,
        "the Now button dispatched no tune after keys released the pan anchor"
    );
    nothing_activated(&app, &tuned, &db, "back to now after keys");

    // Under the threshold a drag is still a tap, an 8 dp sideways wobble
    // included: it chooses the live program. A pan right after it,
    // before the switch delay, keeps that choice in the preview.
    step(app.drag(
        &format!("id:guide-row >> text:{}", name(5)),
        Point::new(px(8.0), px(1.0)),
    ));
    step(app.drag(
        "id:guide-timeline >> text:C5 P0",
        Point::new(px(-420.0), px(4.0)),
    ));
    step(app.run_for(SETTLE));
    let chosen = tuned.wait(&mut app, "the tap tuned", Duration::from_secs(5), |urls| {
        urls.last().map(String::as_str) == Some("http://stream.example.test/5.m3u8")
    });
    assert!(video_width_of(app.screen()) < 1280.0);
    step(app.press("id:guide-preview"));
    step(app.wait_until("full screen", Duration::from_secs(3), |s| {
        video_width_of(s) >= 1280.0
    }));
    let tune_requests = iptv_app::main_tune_requests();

    // The player's channel list: a key starts a preview of the next
    // channel, and a drag on the list cancels it.
    if bounds_of(&app, "play-bar-channels").is_none() {
        step(app.press("label:Video"));
    }
    step(app.press("id:play-bar-channels"));
    step(app.wait_for("id:channel-list >> text:/Tab Channel 07$/"));
    step(app.press_key("down"));
    step(app.drag(
        "id:channel-list >> text:/Tab Channel 07$/",
        Point::new(px(4.0), px(-300.0)),
    ));
    step(app.run_for(SETTLE));
    assert_eq!(
        iptv_app::main_tune_requests(),
        tune_requests,
        "the channel-list drag dispatched no tune"
    );
    tuned.never("a drag on the channel list tunes nothing", |urls| {
        urls != &chosen
    });
    let jobs = crate::isolated::open_database(&db)
        .unwrap()
        .recording_jobs()
        .unwrap();
    assert!(jobs.is_empty());
}

/// The cell `test_id` around `text`, the view Android presses.
fn cell_around(app: &Headless, text: &str, test_id: &str) -> NodeId {
    let nodes = app.screen().layout_nodes();
    let mut at = app.screen().id(text).unwrap();
    loop {
        let node = nodes.iter().find(|n| n.id == at).expect("a laid-out view");
        if node.test_id.as_deref() == Some(test_id) {
            return at;
        }
        assert_ne!(node.parent, at, "{text} is in no {test_id}");
        at = node.parent;
    }
}

/// A press event as the platform reports it: one click for a finger's,
/// none for a keyboard's or a screen reader's.
pub(crate) fn send_press(app: &mut Headless, cell: NodeId, kind: EventKind, clicks: u32) {
    app.engine().control().dispatch_event(
        cell,
        kind,
        EventPayload::Press(nsh_core::PressEvent {
            clicks,
            ..Default::default()
        }),
    );
    app.settle();
}

/// The header's minutes left of the focused program.
fn minutes_left(app: &Headless) -> String {
    let texts = app.screen().texts();
    let left = texts.iter().find(|t| t.ends_with(" min left"));
    left.expect("a program on air").to_string()
}

/// Android keeps the press of a cell whose finger pans the timeline inside
/// it: it reports the long press while the finger moves and the press after
/// the lift. The harness cancels that press itself, so both are sent here.
#[test]
fn a_pan_android_ends_with_a_press_neither_tunes_nor_opens_a_menu() {
    fn here() {}
    // The guide reads the manual clock, so the minute turns when told to.
    let Some(home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[("IPTV_TEST_USE_ENGINE_WALL_CLOCK", "1")],
    ) else {
        return;
    };
    let (mut app, tuned, db) = start(&home);
    step(app.run_for(SETTLE));
    tuned.wait(
        &mut app,
        "baseline autoplay preview",
        Duration::from_secs(60),
        |seen| !seen.is_empty(),
    );
    nothing_activated(&app, &tuned, &db, "start");
    // Five past the half hour, where a pan puts now near the window's start.
    let minute = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
        / 60;
    step(app.fast_forward(Duration::from_secs((35 - minute % 30) * 60)));
    step(app.run_for(SETTLE));
    let requests = iptv_app::main_tune_requests();
    let channel = format!("id:guide-row >> text:{}", name(4));
    let program = "text:C5 P0".to_owned();
    // About 25 minutes: enough for the Now button, with now still on screen.
    let pan = Point::new(px(-150.0), px(2.0));
    // The panel stays mounted: an entry of it shows only while it is open.
    let menu = "id:menu-panel >> text:Channel options…";

    for (text, test_id) in [(&channel, "guide-channel"), (&program, "guide-program")] {
        let cell = cell_around(&app, text, test_id);
        step(app.drag_and_hold(text, pan));
        send_press(&mut app, cell, EventKind::PressDown, 1);
        send_press(&mut app, cell, EventKind::LongPress, 1);
        assert!(
            !app.screen().matches(menu).unwrap(),
            "{test_id}: a pan past the long-press delay opens no menu"
        );
        step(app.drop_held());
        send_press(&mut app, cell, EventKind::Press, 1);
        step(app.run_for(SETTLE));
        assert_eq!(
            iptv_app::main_tune_requests(),
            requests,
            "{test_id}: a pan's lift tunes nothing"
        );
        nothing_activated(&app, &tuned, &db, "a pan ending in a press");
        // The next minute leaves the panned guide where it is.
        let before = minutes_left(&app);
        step(app.fast_forward(Duration::from_secs(61)));
        assert_ne!(minutes_left(&app), before, "a minute turned");
        step(app.press("role:button[Now]"));
        step(app.wait_for_gone("role:button[Now]", Duration::from_secs(3)));
    }

    // With a pan the last touch, a screen reader's press still chooses the channel,
    // and so does the next finger's tap.
    let plays = |app: &mut Headless, n: usize, what: &str| {
        let url = format!("http://stream.example.test/{n}.m3u8");
        tuned.wait(app, what, Duration::from_secs(5), |seen| {
            seen.last() == Some(&url)
        });
    };
    let cell = cell_around(&app, &channel, "guide-channel");
    step(app.drag(&channel, pan));
    step(app.run_for(SETTLE));
    send_press(&mut app, cell, EventKind::Press, 0);
    step(app.run_for(SETTLE));
    plays(&mut app, 4, "a screen reader's press after a pan");
    step(app.drag(&channel, pan));
    step(app.run_for(SETTLE));
    step(app.press(&format!("id:guide-row >> text:{}", name(6))));
    step(app.run_for(SETTLE));
    plays(&mut app, 6, "a tap after a pan");
}

fn bounds_of(app: &Headless, test_id: &str) -> Option<f32> {
    app.screen()
        .layout_nodes()
        .into_iter()
        .find(|n| !n.hidden && n.test_id.as_deref() == Some(test_id))
        .map(|n| n.bounds.size.width.0)
}

/// #156: a channel or timeline long press opens the channel menu without
/// tuning. Program details also leave playback alone. Moving the focus
/// resumes autoplay, and choosing replay opens the selected program.
#[test]
fn tablet_long_press_menus_tune_nothing_until_the_focus_moves() {
    let Some(home) = isolated!() else { return };
    let (mut app, tuned, db) = start(&home);
    step(app.run_for(SETTLE));
    tuned.wait(
        &mut app,
        "baseline autoplay preview",
        Duration::from_secs(60),
        |seen| !seen.is_empty(),
    );
    nothing_activated(&app, &tuned, &db, "start");

    // A future listing without a synopsis still needs a visible exit.
    let future = "id:description-layer >> text:C3 P1";
    let close = "id:description-layer >> role:button[Close]";
    step(app.press("text:C3 P1"));
    step(app.wait_for(future));
    step(app.press(close));
    step(app.wait_for_gone(future, Duration::from_secs(3)));
    step(app.wait_for_gone(close, Duration::from_secs(3)));
    step(app.run_for(SETTLE));
    nothing_activated(&app, &tuned, &db, "future details dismissed by touch");

    let channel_menu = "id:menu-panel >> text:Channel options…";
    step(app.long_press(&format!("id:guide-ui >> label:{}", name(4))));
    step(app.wait_for(channel_menu));
    assert!(
        !app.screen()
            .matches("id:menu-panel >> text:Details")
            .unwrap()
    );
    step(app.back());
    step(app.wait_for_gone(channel_menu, Duration::from_secs(3)));
    step(app.run_for(SETTLE));
    nothing_activated(&app, &tuned, &db, "a channel's menu dismissed");

    step(app.long_press("text:C5 P0"));
    step(app.wait_for(channel_menu));
    assert!(
        !app.screen()
            .matches("id:menu-panel >> text:Details")
            .unwrap()
    );
    step(app.back());
    step(app.wait_for_gone(channel_menu, Duration::from_secs(3)));
    step(app.run_for(SETTLE));
    nothing_activated(&app, &tuned, &db, "the timeline's channel menu dismissed");

    let open_program_menu = |app: &mut Headless, title: &str| {
        step(app.long_press(title));
        step(app.wait_for(channel_menu));
        step(app.back());
        step(app.wait_for_gone(channel_menu, Duration::from_secs(3)));
        step(app.long_press("id:guide-header-program"));
    };
    let menu = "id:menu-panel >> text:Details";
    open_program_menu(&mut app, "text:C7 P0");
    step(app.wait_for(menu));
    step(app.press(menu));
    let details = "id:description-layer >> text:C7 P0";
    step(app.wait_for(details));
    step(app.back());
    step(app.wait_for_gone(details, Duration::from_secs(3)));
    step(app.run_for(SETTLE));
    nothing_activated(&app, &tuned, &db, "a program's details closed");

    // A key moves the focus on: autoplay previews that channel.
    step(app.press_key("down"));
    step(app.run_for(SETTLE));
    let before = tuned
        .wait(
            &mut app,
            "autoplay resumes",
            Duration::from_secs(5),
            |urls| urls.last().map(String::as_str) == Some("http://stream.example.test/8.m3u8"),
        )
        .len();

    // Channel 1 replays: its menu's Play from the beginning plays.
    open_program_menu(&mut app, "text:C1 P0");
    step(app.wait_for("id:menu-panel >> text:Play from the beginning"));
    step(app.press("id:menu-panel >> text:Play from the beginning"));
    tuned.wait(
        &mut app,
        "the replay plays",
        Duration::from_secs(5),
        |seen| {
            seen.len() > before
                && seen
                    .last()
                    .is_some_and(|url| url.starts_with("http://stream.example.test/1.m3u8"))
        },
    );
}
