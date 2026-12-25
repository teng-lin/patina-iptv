//! Generated on-demand catalog drives browsing, episodes and persistent playback.
use crate::AppHeadlessExt;
use crate::{headless::Headless, personalization::step, support::Server};
use iptv_providers::{
    HttpResponse, Secret,
    model::{ContentKind, Source, SourceConfig, XtreamCredentials},
};
use nsh_core::{
    EventKind, EventPayload, MountItem, NodeId, Size, ViewKind, element::Root, prelude::*,
};
use nsh_engine::EngineConfig;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, atomic::Ordering},
    time::Duration,
};
pub(crate) fn player(app: &Headless) -> NodeId {
    let nodes: Vec<_> = app
        .screen()
        .layout_nodes()
        .into_iter()
        .filter(|n| n.test_id.as_deref() == Some("video-player"))
        .collect();
    assert_eq!(nodes.len(), 1, "persistent player surface");
    nodes[0].id
}

/// Back from a title playing full screen, by the idiom's own input: a
/// remote's Back (the platform's, as `app.back()` sends it); Backspace on
/// a desktop keyboard (Escape is the platform's Back, `app.back()`); on a
/// tablet the play bar's visible ‹ (labeled Movies or Shows), else the
/// system Back.
fn back_from_player(app: &mut Headless, idiom: nsh_core::platform::Idiom) {
    match idiom {
        nsh_core::platform::Idiom::Tv => step(app.back()),
        nsh_core::platform::Idiom::Desktop => step(app.press_key("backspace")),
        _ => {
            // Async source preparation and progress saves can outlast the bar's
            // idle deadline. Keep the visible Back alive from lookup to press,
            // as replay_ended_movie does for its transport controls.
            let mut reader = false;
            step(app.set_environment("Hold player Back", |env| {
                reader = env.screen_reader;
                env.screen_reader = true;
            }));
            if app.screen().matches("id:play-bar-back").unwrap() {
                let back = app.screen().id("id:play-bar-back").unwrap();
                let labeled = |label: &str| {
                    let screen = app.screen();
                    (0..screen.count(&format!("label:{label}")).unwrap())
                        .any(|at| screen.id(&format!("label:{label} >> nth={at}")) == Ok(back))
                };
                assert!(
                    labeled("Movies") || labeled("Shows"),
                    "the ‹ reads Movies or Shows"
                );
                step(app.press("id:play-bar-back"));
            } else {
                step(app.back());
            }
            step(app.set_environment("Release player Back", |env| env.screen_reader = reader));
        }
    }
}

#[track_caller]
pub(crate) fn is_selected(app: &Headless, selector: &str) -> bool {
    app.screen()
        .accessibility_state(selector)
        .is_ok_and(|state| state.selected)
}

use crate::recorded::Recorded;
type Drawings = Recorded<HashMap<NodeId, Arc<nsh_core::canvas::Drawing>>>;
type PlayerProps = Recorded<HashMap<String, Value>>;
// A later clear or a new episode can overwrite the current seek prop.
type Seeks = Recorded<Vec<Value>>;

fn center_icon(
    app: &mut Headless,
    drawings: &Drawings,
    matches: impl Fn(&Arc<nsh_core::canvas::Drawing>) -> bool,
) -> Arc<nsh_core::canvas::Drawing> {
    let button = app.screen().id("id:play-bar-play-pause").unwrap();
    let icon = app
        .screen()
        .layout_nodes()
        .into_iter()
        .find(|node| node.parent == button && node.kind == ViewKind::Canvas)
        .expect("the center action's drawn icon");
    drawings.wait(app, "center action icon", Duration::from_secs(5), |icons| {
        icons.get(&icon.id).is_some_and(&matches)
    })[&icon.id]
        .clone()
}

/// The native host reaches EOF, then the viewer replays through the ordinary
/// bar button. Observe the mounted icon as well as its accessible action.
fn replay_ended_movie(
    app: &mut Headless,
    props: &PlayerProps,
    drawings: &Drawings,
    idiom: nsh_core::platform::Idiom,
) {
    // Keep controls visible through async replay work without racing the real
    // clock's idle timer or changing the TV remote's selected action.
    step(app.set_environment("Hold replay controls", |env| env.screen_reader = true));
    let surface = player(app);
    let opened = props.wait(app, "playing movie token", Duration::from_secs(5), |p| {
        p.get("source").is_some_and(|s| !s["token"].is_null())
    })["source"]
        .clone();
    // Native URLs include a fresh local inspection proxy on every open.
    let upstream = crate::support::upstream_source(&opened);
    let send = |app: &mut Headless, name: &str, data: Value| {
        app.engine().control().dispatch_event(
            surface,
            EventKind::NativeEvent,
            EventPayload::Native {
                name: name.into(),
                data,
            },
        );
        app.settle();
    };
    let activate_center = |app: &mut Headless| {
        if idiom == nsh_core::platform::Idiom::Tv {
            assert!(is_selected(app, "id:play-bar-play-pause"));
            step(app.press_key("enter"));
        } else {
            step(app.press("id:play-bar-play-pause"));
        }
    };
    send(app, "state", json!({"state":"ready"}));
    if idiom == nsh_core::platform::Idiom::Tv {
        step(app.press_key("m"));
    } else if !app.screen().matches("id:play-bar-layer").unwrap() {
        step(app.press("id:video"));
    }
    step(app.wait_for("id:play-bar-layer >> label:Play or pause"));
    let pause_icon = center_icon(app, drawings, |_| true);
    activate_center(app);
    props.wait(app, "pause command", Duration::from_secs(5), |p| {
        p.get("paused").is_some_and(|v| v == true)
    });
    let play_icon = center_icon(app, drawings, |icon| icon != &pause_icon);
    assert_ne!(play_icon, pause_icon, "pausing changes Pause to Play");
    activate_center(app);
    props.wait(app, "resume command", Duration::from_secs(5), |p| {
        p.get("paused").is_some_and(|v| v == false)
    });
    assert_eq!(
        center_icon(app, drawings, |icon| icon == &pause_icon),
        pause_icon
    );

    send(
        app,
        "timeline",
        json!({"token":opened["token"],"seekId":0,"ms":120000,"durationMs":120000,"seekable":true}),
    );
    send(app, "state", json!({"state":"ended"}));
    step(app.wait_for("id:play-bar-layer >> label:Play again"));
    assert_eq!(
        app.screen().id("id:play-bar-layer >> label:Play again"),
        app.screen().id("id:play-bar-play-pause"),
        "the center button exposes Play again"
    );
    props.never("natural EOF is not pause", |p| p["paused"] != false);
    assert_eq!(
        center_icon(app, drawings, |icon| icon == &play_icon),
        play_icon,
        "EOF draws Play"
    );
    let opens = iptv_app::player_opens(0);
    activate_center(app);
    let replay = props.wait(
        app,
        "the movie reopens from the bar",
        Duration::from_secs(5),
        |props| {
            props.get("source").is_some_and(|source| {
                crate::support::upstream_source(source)["url"] == upstream["url"]
                    && source["token"] != opened["token"]
            })
        },
    );
    assert_eq!(player(app), surface, "replay retains the player surface");
    assert_eq!(iptv_app::player_opens(0), opens + 1, "one replay open");
    assert_eq!(replay["paused"], false);
    step(app.wait_for("id:play-bar-layer >> label:Play or pause"));
    assert_eq!(
        center_icon(app, drawings, |icon| icon == &pause_icon),
        pause_icon,
        "replay draws Pause again"
    );
    let token = replay["source"]["token"].clone();
    send(app, "state", json!({"state":"ready"}));
    for ms in [0, 2000, 37000] {
        send(
            app,
            "timeline",
            json!({"token":token,"seekId":0,"ms":ms,"durationMs":120000,"seekable":true}),
        );
        step(app.wait_for(&format!("id:play-bar-time-line >> text:0:{:02}", ms / 1000)));
        props.never(
            "replay does not resume at EOF after a native timeline tick",
            |p| p.get("seek").is_some_and(|v| !v.is_null()),
        );
    }
    // Continue the browsing/resume journey at its original 37-second point.
    step(app.set_environment("Release replay controls", |env| env.screen_reader = false));
    step(app.back());
    step(app.wait_for_gone("id:play-bar-layer", Duration::from_secs(1)));
}

#[test]
fn movies_and_series_reach_playback_and_resume_by_identity() {
    let Some(home) = isolated!() else { return };
    exercise(home, nsh_core::platform::Idiom::Pad, ResumeCase::Seekable);
}

#[test]
fn tv_remote_selects_movies_seasons_and_episodes() {
    let Some(home) = isolated!() else { return };
    exercise(home, nsh_core::platform::Idiom::Tv, ResumeCase::Seekable);
}

#[test]
fn an_unseekable_resumed_episode_still_completes_and_advances() {
    let Some(home) = isolated!() else { return };
    exercise(home, nsh_core::platform::Idiom::Pad, ResumeCase::Unseekable);
}

#[test]
fn a_resumed_episode_ending_before_its_first_timeline_still_advances() {
    let Some(home) = isolated!() else { return };
    exercise(
        home,
        nsh_core::platform::Idiom::Pad,
        ResumeCase::EndedBeforeTimeline,
    );
}

#[test]
fn old_native_events_cannot_consume_resume_while_the_next_source_is_preparing() {
    let Some(home) = isolated!() else { return };
    exercise_preparing(
        home,
        nsh_core::platform::Idiom::Pad,
        ResumeCase::Unseekable,
        true,
    );
}

#[test]
fn prior_eof_play_pause_during_preparation_preserves_the_next_titles_resume() {
    let Some(home) = isolated!() else { return };
    exercise_preparing(
        home,
        nsh_core::platform::Idiom::Pad,
        ResumeCase::PriorEndedDuringPreparation,
        true,
    );
}

#[test]
fn disabling_a_vod_source_during_preparation_rejects_its_resolved_url() {
    let Some(home) = isolated!() else { return };
    exercise_admission(
        home,
        nsh_core::platform::Idiom::Pad,
        ResumeCase::Unseekable,
        true,
        Some(SourceMutation::Disable),
    );
}
#[test]
fn editing_vod_credentials_during_preparation_does_not_rebind_the_old_url() {
    let Some(home) = isolated!() else { return };
    exercise_admission(
        home,
        nsh_core::platform::Idiom::Pad,
        ResumeCase::Unseekable,
        true,
        Some(SourceMutation::Edit),
    );
}
#[test]
fn deleting_a_vod_source_during_preparation_rejects_its_resolved_url() {
    let Some(home) = isolated!() else { return };
    exercise_admission(
        home,
        nsh_core::platform::Idiom::Pad,
        ResumeCase::Unseekable,
        true,
        Some(SourceMutation::Delete),
    );
}

#[test]
fn tablet_reaches_unfinished_titles_of_two_playlists_from_the_rail() {
    let Some(home) = isolated!() else { return };
    discover(home, nsh_core::platform::Idiom::Pad);
}

#[test]
fn tv_remote_resumes_from_continue_watching_on_the_same_surface() {
    let Some(home) = isolated!() else { return };
    discover(home, nsh_core::platform::Idiom::Tv);
}

#[test]
fn deleting_a_playlist_stops_only_its_own_movie() {
    let Some(home) = isolated!() else { return };
    let (_server, _) = seed_discovery(&home);
    let idiom = nsh_core::platform::Idiom::Desktop;
    let mut app =
        Headless::start_controlled(crate::headless::settings_config(engine(idiom))).unwrap();
    crate::browse_fixture::open_rail_item(&mut app, "Continue watching");
    step(app.press("text:/^Generated Aurora · Film · Generated beta/"));
    step(app.press("text:Resume"));
    step(
        app.wait_outside("movie started", Duration::from_secs(5), || {
            iptv_app::player_has_source(0)
        }),
    );
    let surface = player(&app);
    back_from_player(&mut app, idiom);
    step(app.wait_for("text:Play from beginning"));
    step(app.back());
    step(app.wait_for_gone("text:Play from beginning", Duration::from_secs(5)));
    step(app.back());
    step(app.wait_for_gone("id:vod-screen", Duration::from_secs(5)));

    step(app.open_settings_playlists());
    for name in ["Generated alpha", "Generated beta"] {
        let delete = format!("id:settings-content >> role:button[Delete “{name}”]");
        step(app.press(&delete));
        step(app.press("id:playlist-delete-confirmation >> text:Delete"));
        step(app.wait_for_gone(&delete, Duration::from_secs(5)));
        if name == "Generated alpha" {
            step(
                app.wait_for("id:settings-content >> role:checkbox[/^Generated beta.*On screen/]"),
            );
            assert!(iptv_app::player_has_source(0), "the movie belongs to Beta");
        }
    }
    step(app.wait_outside(
        "deleted playlist's movie stopped",
        Duration::from_secs(5),
        || !iptv_app::player_has_source(0),
    ));
    assert_eq!(player(&app), surface);
}

#[test]
fn desktop_clicks_through_continue_watching_and_recently_added() {
    let Some(home) = isolated!() else { return };
    discover(home, nsh_core::platform::Idiom::Desktop);
}

/// The left panel is one panel: Movies and Shows have the items, sizes and
/// places it has beside Live TV, and Back past it ends at Live TV.
#[test]
fn the_left_panel_of_movies_is_the_one_beside_live_tv() {
    type Row = (String, [f32; 4], Option<u32>);
    fn rows(app: &Headless, page: &str) -> Vec<Row> {
        let screen = app.screen();
        let nodes = screen.layout_nodes();
        let mut top = None;
        ["Search", "Live TV", "Movies", "Shows", "Recordings"]
            .map(|label| {
                let row = format!("{page} >> role:tab[{label}]");
                let id = screen.id(&row).unwrap_or_else(|e| panic!("{row}: {e}"));
                let at = nodes.iter().find(|n| n.id == id).unwrap().bounds;
                let top = *top.get_or_insert(at.origin.y.0);
                let bounds = [
                    at.origin.x.0,
                    at.origin.y.0 - top,
                    at.size.width.0,
                    at.size.height.0,
                ];
                let style = screen.view_style(&row).unwrap();
                let cursor = style.and_then(|style| style.background_color);
                (
                    label.to_owned(),
                    bounds,
                    cursor.filter(|_| label == "Movies"),
                )
            })
            .to_vec()
    }

    let Some(home) = isolated!() else { return };
    let (_server, _) = seed_discovery(&home);
    let mut app = Headless::start_controlled(engine(nsh_core::platform::Idiom::Desktop)).unwrap();
    step(app.wait_for("id:guide-row >> text:Generated live"));
    // The guide starts with its columns open only if it was restored once with
    // no channels, which depends on how soon the first playlist is read.
    step(app.open_guide_groups());
    step(app.wait_for("id:navigation-rail >> role:tab[Movies]"));
    // Past the groups, the panel opens on Search. Movies is two or three down.
    let movies = "id:navigation-rail >> role:tab[Movies]";
    let cursor = |app: &Headless, row: &str| {
        let style = app.screen().view_style(row).unwrap();
        style.and_then(|style| style.background_color)
            == Some((iptv_app::theme::FOCUSED_CELL << 8) | 0xff)
    };
    step(app.press_key("left"));
    step(app.press_key("left"));
    for _ in 0..4 {
        if !cursor(&app, movies) {
            step(app.press_key("down"));
        }
    }
    assert!(cursor(&app, movies), "the cursor is not on Movies");
    let live = rows(&app, "id:navigation-rail");
    step(app.press_key("enter"));
    step(app.wait_for("id:vod-screen >> label:/^Generated Aurora ·/"));

    // Back from the categories opens the panel here.
    step(app.back());
    assert!(cursor(&app, "id:vod-screen >> role:tab[Movies]"));
    assert_eq!(rows(&app, "id:vod-screen"), live);
    let screen = app.screen();
    assert_eq!(
        screen.count("id:vod-screen >> role:tab[Settings]").unwrap(),
        1
    );
    // Only the arrow that closes every full page is above it.
    assert_eq!(screen.count("id:vod-screen >> label:Close").unwrap(), 1);

    // And Back from the panel leaves for Live TV, where it stays.
    for _ in 0..4 {
        step(app.press_key("escape"));
        app.settle();
        assert!(!app.screen().matches("id:vod-screen").unwrap());
        assert!(app.screen().matches("id:guide-row").unwrap());
    }

    // The panel's own Settings and Search work from Movies.
    for (item, page) in [
        ("Search", "id:search-screen"),
        ("Settings", "id:settings-content"),
    ] {
        crate::browse_fixture::open_rail_item(&mut app, "Movies");
        step(app.wait_for("id:vod-screen >> label:/^Generated Aurora ·/"));
        step(app.press(&format!("id:vod-screen >> role:tab[{item}]")));
        step(app.wait_for(page));
        step(app.back());
        step(app.wait_for_gone(page, Duration::from_secs(5)));
    }
}

#[test]
fn sports_stays_on_both_catalog_rails_and_right_reopens_it_from_live_tv() {
    use nsh_core::platform::Idiom;

    fn here() {}
    let Some(home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[
            ("PATINA_SPORTS_HUB", "1"),
            ("PATINA_TEST_SPORTS_FIXTURES", "1"),
        ],
    ) else {
        return;
    };
    let (_server, _) = seed_discovery(&home);
    let mut app =
        Headless::start_controlled(crate::headless::settings_config(engine(Idiom::Desktop)))
            .unwrap();
    step(app.wait_for("id:guide-row >> text:Generated live"));
    let surface = player(&app);

    crate::browse_fixture::open_rail_item(&mut app, "Movies");
    step(app.wait_for("id:vod-screen >> label:/^Generated Aurora ·/"));
    if cfg!(feature = "mixed-screens")
        && std::env::var_os("PATINA_LAB_SLOTS").is_some()
        && std::env::var_os("PATINA_MIXED_BUNDLE").is_some()
    {
        step(app.wait_for("id:tsx-vod-browse-nav"));
    }
    let sports = "id:vod-screen >> role:tab[Sports hub]";
    step(app.wait_for(sports));
    step(app.press("id:vod-screen >> role:tab[Shows]"));
    step(app.wait_for("id:vod-screen >> label:/^Generated Voyage ·/"));
    step(app.press(sports));
    step(app.wait_for_gone("id:vod-screen", Duration::from_secs(5)));
    step(app.wait_for("id:sports-screen"));
    assert_eq!(player(&app), surface);

    // The hub is a section with its own page: Back goes to its left panel and
    // the page stays. The press is what moved the cursor: Up now reaches Live
    // TV, which Enter chooses (with Back doing nothing, Up and Enter would act
    // on the game list instead).
    step(app.back());
    assert!(app.screen().matches("id:sports-screen").unwrap());
    step(app.press_key("up"));
    step(app.press_key("enter"));
    step(app.wait_for_gone("id:sports-screen", Duration::from_secs(5)));
    // The guide is the page: its rail shows (the hub is gone, waited for
    // above).
    step(app.wait_for("id:navigation-rail >> role:tab[Live TV]"));
    // Right on Sports in the Live TV guide's rail reopens the hub: the
    // cursor rests there (the rail always marks Live TV selected, so only
    // the focused item's cell says where the cursor is).
    step(app.press_key("left"));
    step(app.press_key("down"));
    step(app.press_key("down"));
    let focused = (iptv_app::theme::FOCUSED_CELL << 8) | 0xff;
    assert_eq!(
        app.screen()
            .view_style("id:navigation-rail >> label:Sports hub")
            .unwrap()
            .and_then(|style| style.background_color),
        Some(focused),
        "the rail's cursor is not on Sports"
    );
    step(app.press_key("right"));
    step(app.wait_for("id:sports-screen"));
    assert_eq!(player(&app), surface);
}

/// Top and bottom of the first view `selector` matches.
#[track_caller]
fn span(app: &Headless, selector: &str) -> (f32, f32) {
    let screen = app.screen();
    let id = screen.id(selector).unwrap();
    let node = screen.layout_nodes().into_iter().find(|n| n.id == id);
    let b = node.expect("a view laid out").bounds;
    (b.origin.y.0, b.origin.y.0 + b.size.height.0)
}

/// A phone is short on its side: eight destinations do not fit under the
/// guide's header, and Settings, the last, must not be the one cut off.
#[test]
fn a_phones_rail_keeps_settings_on_screen_and_reaches_every_item() {
    fn here() {}
    let Some(home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[
            ("PATINA_SPORTS_HUB", "1"),
            ("PATINA_TEST_SPORTS_FIXTURES", "1"),
        ],
    ) else {
        return;
    };
    let (_server, _) = seed_discovery(&home);
    let mut config = engine(nsh_core::platform::Idiom::Phone);
    config.environment.os = nsh_core::platform::Os::Android;
    let mut app = Headless::start_controlled(crate::headless::settings_config(config)).unwrap();
    step(app.wait_for("id:guide-row >> text:Generated live"));
    const RAIL: &str = "id:navigation-rail";
    let tab = |label: &str| format!("{RAIL} >> role:tab[{label}]");
    step(app.open_guide_groups());
    step(app.wait_for(&tab("Settings")));
    for size in [(792.0, 360.0), (915.0, 412.0), (360.0, 792.0)] {
        for text in [1.0, 1.15, 1.3, 2.0] {
            crate::ipad_windows::present(&mut app, size, text);
            let what = format!("{size:?} at text {text}");
            let (settings, bottom) = span(&app, &tab("Settings"));
            assert!(
                settings >= 0.0 && bottom <= size.1 + 0.5,
                "Settings at {settings}..{bottom}: {what}"
            );
            let scrolls = app.scroll(&tab("Search"), px(1000.0)).is_ok();
            let (last, end) = span(&app, &tab("Recently added"));
            assert!(
                end <= settings + 0.5 && end - last >= 35.5,
                "the last item at {last}..{end}, Settings at {settings}: {what}"
            );
            if scrolls {
                step(app.scroll(&tab("Search"), px(-1000.0)));
            }
            let (first, _) = span(&app, &tab("Search"));
            assert!(first >= span(&app, RAIL).0, "Search at {first}: {what}");
        }
    }
    crate::ipad_windows::present(&mut app, (792.0, 360.0), 1.15);
    step(app.press(&tab("Settings")));
    step(app.wait_for_settings_renderer());
}

/// Live TV chosen in any left panel shows the guide and releases the hub: a
/// section opened over the hub from its panel has its own rail, and Live TV
/// there closes both, not just the section (#1231).
fn live_tv_in_a_section_opened_from_the_hub(
    home: crate::isolated::Home,
    idiom: nsh_core::platform::Idiom,
    section: &str,
) {
    let (_server, _) = seed_discovery(&home);
    let mut app = Headless::start_controlled(engine(idiom)).unwrap();
    step(app.wait_for("id:guide-row >> text:Generated live"));
    crate::browse_fixture::open_rail_item(&mut app, "Sports hub");
    step(app.wait_for("id:sports-screen"));
    step(app.press(&format!("id:sports-navigation-rail >> role:tab[{section}]")));
    step(app.wait_for("id:vod-screen"));
    step(app.press("id:vod-screen >> role:tab[Live TV]"));
    step(app.wait_for_gone("id:vod-screen", Duration::from_secs(5)));
    step(app.wait_for_gone("id:sports-screen", Duration::from_secs(5)));
    // The guide is the page: its rail shows (the vod screen and the hub are
    // gone, waited for above).
    step(app.wait_for("id:navigation-rail >> role:tab[Live TV]"));
}

#[test]
fn on_a_tv_live_tv_in_the_movies_rail_opened_from_the_hub_shows_the_guide() {
    fn here() {}
    let Some(home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[
            ("PATINA_SPORTS_HUB", "1"),
            ("PATINA_TEST_SPORTS_FIXTURES", "1"),
        ],
    ) else {
        return;
    };
    live_tv_in_a_section_opened_from_the_hub(home, nsh_core::platform::Idiom::Tv, "Movies");
}

#[test]
fn on_a_tv_live_tv_in_the_shows_rail_opened_from_the_hub_shows_the_guide() {
    fn here() {}
    let Some(home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[
            ("PATINA_SPORTS_HUB", "1"),
            ("PATINA_TEST_SPORTS_FIXTURES", "1"),
        ],
    ) else {
        return;
    };
    live_tv_in_a_section_opened_from_the_hub(home, nsh_core::platform::Idiom::Tv, "Shows");
}

#[test]
fn on_a_phone_live_tv_in_the_movies_rail_opened_from_the_hub_shows_the_guide() {
    fn here() {}
    let Some(home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[
            ("PATINA_SPORTS_HUB", "1"),
            ("PATINA_TEST_SPORTS_FIXTURES", "1"),
        ],
    ) else {
        return;
    };
    live_tv_in_a_section_opened_from_the_hub(home, nsh_core::platform::Idiom::Phone, "Movies");
}

#[test]
fn on_a_phone_live_tv_in_the_shows_rail_opened_from_the_hub_shows_the_guide() {
    fn here() {}
    let Some(home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[
            ("PATINA_SPORTS_HUB", "1"),
            ("PATINA_TEST_SPORTS_FIXTURES", "1"),
        ],
    ) else {
        return;
    };
    live_tv_in_a_section_opened_from_the_hub(home, nsh_core::platform::Idiom::Phone, "Shows");
}

#[test]
fn continue_watching_refreshes_without_reopening_after_a_queued_save() {
    let Some(home) = isolated!() else { return };
    let (_server, _) = seed_discovery(&home);
    let idiom = nsh_core::platform::Idiom::Desktop;
    let mut app = Headless::start_controlled(engine(idiom)).unwrap();
    let props = observe_props(&mut app);
    step(app.wait_for("id:guide-row >> text:Generated live"));
    crate::browse_fixture::open_rail_item(&mut app, "Movies");
    let brook = "label:/^Generated Brook · Generated alpha/";
    step(app.wait_for(brook));
    step(app.press(brook));
    step(app.wait_for("text:Play from beginning"));
    step(app.press("text:Play"));
    let playing = props.wait(
        &mut app,
        "the previously unwatched movie is playing",
        Duration::from_secs(10),
        |p| {
            p.get("source").is_some_and(|source| {
                source["url"]
                    .as_str()
                    .is_some_and(|url| url.contains("/generated-alpha/generated-pass/11.mp4"))
            })
        },
    );

    let writer = iptv_app::hold_writer();
    assert!(writer.wait_entered(crate::isolated::scaled_duration(Duration::from_secs(5))));
    app.engine().control().dispatch_event(
        player(&app),
        EventKind::NativeEvent,
        EventPayload::Native {
            name: "timeline".into(),
            data: json!({
            "token":playing["source"]["token"],
                "seekId":0,
                "ms":37000,
                "durationMs":120000,
                "seekable":true
            }),
        },
    );
    app.settle();
    back_from_player(&mut app, idiom);
    step(app.wait_for("text:Play from beginning"));
    step(app.press("id:vod-screen >> label:Close"));
    step(app.wait_for("id:vod-continue"));
    step(app.press("id:vod-screen >> label:Close"));
    step(app.wait_for_gone("id:vod-screen", Duration::from_secs(5)));
    crate::browse_fixture::open_rail_item(&mut app, "Continue watching");
    step(app.wait_for("text:/^Generated Aurora · Film · Generated beta/"));
    let saved = "text:/^Generated Brook · Film · Generated alpha/";
    assert_eq!(app.screen().count(saved).unwrap(), 0);
    writer.release();
    step(app.wait_for(saved));
}

#[test]
fn tv_remote_retries_failed_details_and_playback_exactly() {
    let Some(home) = isolated!() else { return };
    recover(
        home,
        nsh_core::platform::Idiom::Tv,
        RecoveryCase::SameSource,
    );
}

#[test]
fn tablet_retries_failed_details_and_playback_exactly() {
    let Some(home) = isolated!() else { return };
    recover(
        home,
        nsh_core::platform::Idiom::Pad,
        RecoveryCase::SameSource,
    );
}

#[test]
fn desktop_retries_failed_details_and_playback_exactly() {
    let Some(home) = isolated!() else { return };
    recover(
        home,
        nsh_core::platform::Idiom::Desktop,
        RecoveryCase::SameSource,
    );
}

#[test]
fn tv_remote_reopens_recently_added_on_a_title_pushed_past_two_thousand_others() {
    let Some(home) = isolated!() else { return };
    deep_focus(home, nsh_core::platform::Idiom::Tv);
}

#[test]
fn tablet_reopens_recently_added_on_a_deep_title_and_loads_the_titles_above() {
    let Some(home) = isolated!() else { return };
    deep_focus(home, nsh_core::platform::Idiom::Pad);
}

pub(crate) fn open_quiet_store(
    home: &crate::isolated::Home,
    extra_bools: &[(&str, bool)],
) -> (std::path::PathBuf, iptv_store_sqlite::Store) {
    let root = crate::isolated::data_dir(home.path());
    std::fs::create_dir_all(&root).unwrap();
    let mut settings = iptv_settings::Settings::new();
    for &(key, value) in [
        ("general.resume_last_channel", false),
        ("guide.autoplay", false),
    ]
    .iter()
    .chain(extra_bools.iter())
    {
        settings
            .set(key, iptv_settings::Value::Bool(value))
            .unwrap();
    }
    std::fs::write(root.join("settings.json"), settings.to_json_string()).unwrap();
    let path = root.join("iptv.sqlite");
    let store = crate::isolated::open_database(&path).unwrap();
    (path, store)
}

fn generated_live_m3u() -> iptv_providers::m3u::M3uPlaylist {
    iptv_providers::m3u::parse_m3u(
        "#EXTM3U\n#EXTINF:-1 group-title=\"Generated group\",Generated live\nhttps://example.test/live.ts\n",
    )
}

pub(crate) fn xtream_source(
    name: &str,
    server_url: &str,
    username: &str,
    password: &str,
) -> Source {
    Source {
        name: name.to_owned(),
        config: SourceConfig::Xtream(XtreamCredentials {
            server_url: server_url.to_owned(),
            username: Secret::new(username.to_owned()),
            password: Secret::new(password.to_owned()),
            user_agent: None,
        }),
    }
}

pub(crate) fn quiet_source_policy() -> iptv_store_sqlite::SourcePolicy {
    iptv_store_sqlite::SourcePolicy {
        refresh_on_start: false,
        ..Default::default()
    }
}

/// Recently added focuses its newest title; the shelf closes, and 2,100
/// newer titles arrive on another playlist meanwhile. Reopening it shows
/// the one bounded page around that title, now 2,101st, with the focus
/// still on it (OK opens it); the titles above load on demand.
fn deep_focus(home: crate::isolated::Home, idiom: nsh_core::platform::Idiom) {
    let server = Server::start(&[("/player_api.php", "{}".into())]);
    let (path, mut store) = open_quiet_store(&home, &[]);
    let parsed = generated_live_m3u();
    let xtream = |name: &str| {
        xtream_source(
            &format!("Generated {name}"),
            &server.base,
            &format!("generated-{name}"),
            "generated-pass",
        )
    };
    let source = store.add_source(&xtream("alpha")).unwrap();
    let movies = iptv_providers::xtream::parse_vod_streams(&HttpResponse::ok(
        r#"[
  {"stream_id": 10, "name": "Generated Aurora", "added": "1700000100", "container_extension": "mp4"},
  {"stream_id": 11, "name": "Generated Brook", "container_extension": "mp4"}
]"#,
    ))
    .unwrap();
    store
        .replace_catalog(
            source,
            &parsed.groups,
            &parsed.channels.items,
            &movies.items,
            &[],
        )
        .unwrap();
    let quiet = quiet_source_policy();
    store.set_source_policy(source, quiet).unwrap();
    drop(store);
    let mut app = Headless::start_controlled(engine(idiom)).unwrap();
    step(app.wait_for_within("text:Generated group", Duration::from_secs(20)));
    let surface = player(&app);
    step(app.open_guide_groups());
    step(app.press("label:Recently added"));
    step(app.wait_for("text:/^Generated Aurora · Film · Generated alpha/"));
    assert_eq!(app.screen().count("id:vod-previous").unwrap(), 0);
    // Aurora, the newest, has the focus; Back closes the shelf.
    step(app.back());
    step(app.wait_for_gone("id:vod-screen", Duration::from_secs(5)));
    // Another playlist brings 2,100 newer titles meanwhile.
    let newer: Vec<_> = (0..2_100)
        .map(|i| {
            json!({
                "stream_id": 1_000 + i,
                "name": format!("Generated newer {i:04}"),
                "added": (1_800_000_000 + i).to_string(),
                "container_extension": "mp4"
            })
        })
        .collect();
    let newer = iptv_providers::xtream::parse_vod_streams(&HttpResponse::ok(
        Value::Array(newer).to_string(),
    ))
    .unwrap();
    let mut store = crate::isolated::open_database(&path).unwrap();
    let beta = store.add_source(&xtream("beta")).unwrap();
    store
        .replace_catalog(beta, &[], &[], &newer.items, &[])
        .unwrap();
    store.set_source_policy(beta, quiet).unwrap();
    drop(store);
    // Reopened, the shelf shows Aurora's page (from the 2,081st title)
    // instead of the newest 40, and does not read the 2,080 above it.
    step(app.open_guide_groups());
    step(app.press("label:Recently added"));
    step(app.wait_for("text:/^Generated Aurora · Film · Generated alpha/"));
    step(app.wait_for("id:vod-previous"));
    // Its neighbors in the new order are there: the oldest newer title
    // just above and Brook (undated) just below.
    step(app.wait_for("text:/^Generated newer 0000 · Film · Generated beta/"));
    step(app.wait_for("text:/^Generated Brook · Film · Generated alpha/"));
    if idiom == nsh_core::platform::Idiom::Tv {
        // OK opens the focused title: still Aurora, found by identity.
        step(app.press_key("enter"));
        step(app.wait_for("text:Play from beginning"));
        step(app.wait_for("id:vod-focused-metadata >> text:Generated Aurora"));
        step(app.back());
        step(app.wait_for("id:vod-previous"));
        // Up walks to the window's first title (the newer 19, 2,081st);
        // one more Up reads the page above and steps onto the newer 20.
        for _ in 0..21 {
            step(app.press_key("up"));
        }
        step(app.wait_for("text:/^Generated newer 0020 · Film/"));
        step(app.press_key("enter"));
        step(app.wait_for("text:Play from beginning"));
        step(app.wait_for("id:vod-focused-metadata >> text:Generated newer 0020"));
        step(app.back());
    } else {
        // The titles above load on demand, a bounded page at a time; the
        // focus stays on Aurora, and more titles remain above.
        step(app.press("id:vod-previous"));
        step(app.wait_for("text:/^Generated newer 0020 · Film/"));
        step(app.wait_for("text:/^Generated Aurora · Film · Generated alpha/"));
        step(app.wait_for("id:vod-previous"));
        step(app.press("text:/^Generated Aurora · Film · Generated alpha/"));
        step(app.wait_for("text:Play from beginning"));
        step(app.back());
    }
    step(app.back());
    step(app.wait_for_gone("id:vod-screen", Duration::from_secs(5)));
    assert_eq!(player(&app), surface, "the same player surface stays");
}

#[test]
fn tv_remote_retry_never_plays_from_a_playlist_edited_after_the_failure() {
    let Some(home) = isolated!() else { return };
    rebind(home, nsh_core::platform::Idiom::Tv);
}

#[test]
fn desktop_retry_never_plays_from_a_playlist_edited_after_the_failure() {
    let Some(home) = isolated!() else { return };
    rebind(home, nsh_core::platform::Idiom::Desktop);
}

/// Playback fails while the playlist is switched off; before Retry, the
/// playlist is switched on again but its credentials were edited, so it is
/// another incarnation under the same id. Retry refuses it: nothing plays,
/// the stale details close and no Retry is offered. Choosing the title
/// again reads it from the playlist as it is now and plays with its new
/// credentials.
fn rebind(home: crate::isolated::Home, idiom: nsh_core::platform::Idiom) {
    let server = Server::start(&[("/player_api.php", "{}".into())]);
    let (path, mut store) = open_quiet_store(&home, &[]);
    let source = store
        .add_source(&xtream_source(
            "Generated edited playlist",
            &server.base,
            "generated-user",
            "generated-old-pass",
        ))
        .unwrap();
    let parsed = generated_live_m3u();
    let movies = iptv_providers::xtream::parse_vod_streams(&HttpResponse::ok(
        r#"[{"stream_id": 10, "name": "Generated Aurora", "container_extension": "mp4"}]"#,
    ))
    .unwrap();
    store
        .replace_catalog(
            source,
            &parsed.groups,
            &parsed.channels.items,
            &movies.items,
            &[],
        )
        .unwrap();
    let enabled = quiet_source_policy();
    store.set_source_policy(source, enabled).unwrap();
    store
        .save_vod_progress(
            &iptv_core::vod::Key {
                source: source.0,
                kind: iptv_core::vod::Kind::Movie,
                id: movies.items[0].id.to_string(),
            },
            None,
            iptv_core::vod::Progress::observed(37_000, Some(120_000), false),
        )
        .unwrap();
    drop(store);
    let mut app = Headless::start_controlled(engine(idiom)).unwrap();
    let props = observe_props(&mut app);
    step(app.wait_for_within("text:Generated group", Duration::from_secs(20)));
    let surface = player(&app);
    step(app.open_guide_groups());
    step(app.press("label:Continue watching"));
    step(app.wait_for("text:/^Generated Aurora · Film · Generated edited playlist/"));
    let tv = idiom == nsh_core::platform::Idiom::Tv;
    if tv {
        step(app.press_key("enter"));
    } else {
        step(app.press("text:/^Generated Aurora · Film/"));
    }
    step(app.wait_for("text:Play from beginning"));
    // Switched off: playback fails, with Retry.
    let mut store = crate::isolated::open_database(&path).unwrap();
    store
        .set_source_policy(
            source,
            iptv_store_sqlite::SourcePolicy {
                enabled: false,
                ..enabled
            },
        )
        .unwrap();
    drop(store);
    if tv {
        step(app.press_key("enter"));
    } else {
        step(app.press("text:Resume"));
    }
    step(app.wait_for("text:Playback unavailable; refresh the playlist and try again"));
    assert_eq!(app.screen().count("id:vod-retry").unwrap(), 1);
    // Switched on again, but with edited credentials: another incarnation
    // under the same id, with the same title identities.
    let mut store = crate::isolated::open_database(&path).unwrap();
    let mut edited = store.source(source).unwrap().unwrap().source;
    let SourceConfig::Xtream(credentials) = &mut edited.config else {
        unreachable!("the generated playlist is Xtream")
    };
    credentials.password = Secret::new("generated-new-pass");
    store.update_source(source, &edited).unwrap();
    store.set_source_policy(source, enabled).unwrap();
    drop(store);
    if tv {
        // Left from Play reaches Retry.
        step(app.press_key("left"));
        step(app.press_key("enter"));
    } else {
        step(app.press("id:vod-retry"));
    }
    step(app.wait_for_gone("text:Play from beginning", Duration::from_secs(10)));
    step(app.wait_for("text:Playback unavailable; refresh the playlist and try again"));
    assert_eq!(
        app.screen().count("id:vod-retry").unwrap(),
        0,
        "no Retry that rebinds"
    );
    assert_eq!(app.screen().count("id:vod-screen").unwrap(), 1);
    props.never("nothing played from the edited playlist", |p| {
        p.get("source")
            .is_some_and(|s| s["url"].as_str().is_some_and(|url| url.contains("/movie/")))
    });
    // Chosen again, the title plays from the playlist as it is now.
    if tv {
        step(app.press_key("enter"));
        step(app.wait_for("text:Play from beginning"));
        step(app.press_key("enter"));
    } else {
        step(app.press("text:/^Generated Aurora · Film/"));
        step(app.wait_for("text:Play from beginning"));
        step(app.press("text:Resume"));
    }
    step(app.wait_for_gone("id:vod-screen", Duration::from_secs(10)));
    assert_eq!(player(&app), surface, "the same player surface plays it");
    let opened = props.wait(
        &mut app,
        "VOD source published",
        Duration::from_secs(10),
        |p| p.get("source").is_some_and(|s| s["url"].as_str().is_some()),
    )["source"]
        .clone();
    assert!(
        opened["url"]
            .as_str()
            .unwrap()
            .ends_with("/movie/generated-user/generated-new-pass/10.mp4"),
        "the playlist's current credentials: {opened}"
    );
}

pub(crate) fn engine(idiom: nsh_core::platform::Idiom) -> EngineConfig {
    let mut config = EngineConfig {
        viewport: Size::new(px(1920.0), px(1080.0)),
        ..EngineConfig::new(Root::of::<iptv_app::App>())
    };
    config.environment.idiom = idiom;
    if idiom == nsh_core::platform::Idiom::Desktop {
        config.environment.os = nsh_core::platform::Os::Linux;
    }
    config
}

pub(crate) fn observe_props(app: &mut Headless) -> PlayerProps {
    observe_player(app, None).0
}
fn observe_player(app: &mut Headless, drawings: Option<Drawings>) -> (PlayerProps, Seeks) {
    let seeks = Seeks::default();
    let history = seeks.clone();
    let props = PlayerProps::default();
    let observed = props.clone();
    app.observe(move |_, batch| {
        for item in &batch.items {
            if let Some(drawn) = &drawings
                && let MountItem::Canvas { id, drawing } = item
            {
                drawn.record(|icons| {
                    icons.insert(*id, drawing.clone());
                });
            }
            if let MountItem::ComponentProps { props: changed, .. } = item {
                for (key, value) in changed {
                    if key.as_ref() == "seek"
                        && let Some(seek) = value.as_ref().filter(|seek| !seek.is_null())
                    {
                        history.record(|seeks| seeks.push(seek.clone()));
                    }
                }
                observed.record(|state| {
                    for (key, value) in changed {
                        state.insert(key.to_string(), value.clone().unwrap_or(Value::Null));
                    }
                });
            }
        }
    });
    (props, seeks)
}

pub(crate) const SERIES_INFO: &str = r#"{
  "info": {"name": "Generated Voyage", "plot": "Generated series plot"},
  "episodes": {
    "1": [
      {"id": 101, "episode_num": 1, "title": "Generated First", "container_extension": "mp4"},
      {"id": 102, "episode_num": 2, "title": "Generated Second", "container_extension": "mp4"}
    ],
    "2": [
      {"id": 201, "episode_num": 1, "title": "Generated Third", "container_extension": "mp4"}
    ]
  }
}"#;

pub(crate) fn episode_key(series: &iptv_core::vod::Key, provider_id: &str) -> iptv_core::vod::Key {
    iptv_core::vod::Key {
        source: series.source,
        kind: iptv_core::vod::Kind::Episode,
        id: format!(
            "{}:{}",
            series.id,
            iptv_providers::ContentId::from_provider(
                iptv_providers::model::SourceKind::Xtream,
                ContentKind::Episode,
                provider_id
            )
        ),
    }
}

#[test]
fn details_retry_refuses_a_replaced_source_with_the_same_series_key() {
    let Some(home) = isolated!() else { return };
    recover(home, nsh_core::platform::Idiom::Pad, RecoveryCase::Replaced);
}

#[test]
fn details_retry_survives_an_initial_source_identity_read_failure() {
    let Some(home) = isolated!() else { return };
    recover(
        home,
        nsh_core::platform::Idiom::Pad,
        RecoveryCase::ReadFailure("guide_revisions"),
    );
}

#[test]
fn details_retry_survives_an_initial_details_snapshot_failure() {
    let Some(home) = isolated!() else { return };
    recover(
        home,
        nsh_core::platform::Idiom::Pad,
        RecoveryCase::ReadFailure("vod_progress"),
    );
}

enum RecoveryCase {
    SameSource,
    Replaced,
    ReadFailure(&'static str),
}

/// Failures on a generated local provider, each followed by Retry. Retry
/// repeats exactly what failed: a series whose details could not be read
/// opens (not the shelf's first page again), and a playback that failed
/// because its playlist was switched off meanwhile plays the same, non-
/// preferred episode in the same way once the playlist is back, after
/// fresh details and a fresh link. The player surface stays the same.
fn recover(home: crate::isolated::Home, idiom: nsh_core::platform::Idiom, case: RecoveryCase) {
    // No provider answers yet: series details cannot be read.
    let server = Server::start(&[]);
    let (path, mut store) = open_quiet_store(&home, &[]);
    let source = store
        .add_source(&xtream_source(
            "Generated retry playlist",
            &server.base,
            "generated-user",
            "generated-pass",
        ))
        .unwrap();
    let parsed = generated_live_m3u();
    let series = iptv_providers::xtream::parse_series_list(&HttpResponse::ok(
        r#"[{"series_id":19,"name":"Generated Voyage","last_modified":"1700000200"}]"#,
    ))
    .unwrap();
    store
        .replace_catalog(
            source,
            &parsed.groups,
            &parsed.channels.items,
            &[],
            &series.items,
        )
        .unwrap();
    let enabled = quiet_source_policy();
    store.set_source_policy(source, enabled).unwrap();
    let series_key = iptv_core::vod::Key {
        source: source.0,
        kind: iptv_core::vod::Kind::Series,
        id: series.items[0].id.to_string(),
    };
    // The first episode was left at 50 s; the second, watched last, at
    // 37 s: details prefer the second.
    for (episode, ms) in [("101", 50_000), ("102", 37_000)] {
        store
            .save_vod_progress(
                &episode_key(&series_key, episode),
                Some(&series_key.id),
                iptv_core::vod::Progress::observed(ms, Some(120_000), false),
            )
            .unwrap();
    }
    drop(store);
    set_progress_updated_at(&path, &episode_key(&series_key, "101"), 1_700_000_100);
    set_progress_updated_at(&path, &episode_key(&series_key, "102"), 1_700_000_200);
    set_progress_updated_at(&path, &series_key, 1_700_000_200);
    let mut app = Headless::start_controlled(engine(idiom)).unwrap();
    let (props, seeks) = observe_player(&mut app, None);
    step(app.wait_for_within("text:Generated group", Duration::from_secs(20)));
    let surface = player(&app);
    step(app.open_guide_groups());
    step(app.press("label:Continue watching"));
    step(app.wait_for("text:/^Generated Voyage · TV series · Generated retry playlist/"));
    let fault = if let RecoveryCase::ReadFailure(table) = case {
        let database = rusqlite::Connection::open(&path).unwrap();
        database
            .pragma_update(None, "key", format!("x'{}'", "54".repeat(32)))
            .unwrap();
        database
            .execute_batch(&format!(
                "ALTER TABLE {table} RENAME TO generated_details_failure"
            ))
            .unwrap();
        // Answer provider requests successfully. The first failure must come from storage.
        server.set("/player_api.php", SERIES_INFO.into());
        Some((database, table))
    } else {
        None
    };
    let tv = idiom == nsh_core::platform::Idiom::Tv;
    if tv {
        step(app.press_key("enter"));
    } else {
        step(app.press("text:/^Generated Voyage · TV series/"));
    }
    step(app.wait_for("text:Details unavailable; refresh the playlist and try again"));
    if let Some((database, table)) = fault {
        database
            .execute_batch(&format!(
                "ALTER TABLE generated_details_failure RENAME TO {table}"
            ))
            .unwrap();
        assert_eq!(
            app.screen().count("id:vod-retry").unwrap(),
            1,
            "first-open storage failure must preserve Retry"
        );
        step(app.press("id:vod-retry"));
        step(app.wait_for("text:Play from beginning"));
        step(app.wait_for("text:/Generated Second/"));
        return;
    }
    assert_eq!(app.screen().count("id:vod-retry").unwrap(), 1);
    assert_eq!(app.screen().count("text:Play from beginning").unwrap(), 0);
    assert_eq!(
        app.screen().count("id:vod-title").unwrap(),
        1,
        "the shelf stays as it was"
    );
    if matches!(case, RecoveryCase::Replaced) {
        let mut store = crate::isolated::open_database(&path).unwrap();
        let same_config = store.source(source).unwrap().unwrap().source;
        let incarnation = store.source_incarnation(source).unwrap();
        store.delete_source(source).unwrap();
        assert_eq!(store.add_source(&same_config).unwrap(), source);
        assert_ne!(store.source_incarnation(source).unwrap(), incarnation);
        store.set_source_policy(source, enabled).unwrap();
        store
            .replace_catalog(
                source,
                &parsed.groups,
                &parsed.channels.items,
                &[],
                &series.items,
            )
            .unwrap();
        drop(store);
        server.set("/player_api.php", SERIES_INFO.into());
        step(app.press("id:vod-retry"));
        step(app.wait_for_gone("id:vod-retry", Duration::from_secs(15)));
        step(app.wait_for_within(
            "id:vod-screen >> text:/^(Details unavailable; refresh the playlist and try again|Play from beginning)$/",
            Duration::from_secs(15),
        ));
        assert_eq!(
            app.screen().count("text:Play from beginning").unwrap(),
            0,
            "Retry opened the replacement source instead of the original series"
        );
        step(app.press("text:/^Generated Voyage · TV series/"));
        step(app.wait_for("text:Play from beginning"));
        step(app.wait_for("text:/Generated Second/"));
        return;
    }
    // The provider answers now: Retry opens the same series.
    server.set("/player_api.php", SERIES_INFO.into());
    if tv {
        // Up from the first title reaches Retry; OK runs it.
        step(app.press_key("up"));
        step(app.press_key("enter"));
    } else {
        step(app.press("id:vod-retry"));
    }
    step(app.wait_for("text:Play from beginning"));
    step(app.wait_for("text:/Generated Second/"));
    assert_eq!(app.screen().count("id:vod-retry").unwrap(), 0);
    // The playlist is switched off before playback: it fails.
    let mut store = crate::isolated::open_database(&path).unwrap();
    store
        .set_source_policy(
            source,
            iptv_store_sqlite::SourcePolicy {
                enabled: false,
                ..enabled
            },
        )
        .unwrap();
    drop(store);
    if tv {
        // The first episode, not the preferred second, from its start.
        // Right on Seasons changes the season; Down enters Episodes.
        for key in ["down", "down", "left", "up", "up", "right"] {
            step(app.press_key(key));
        }
        step(app.press_key("enter"));
    } else {
        // A tap on the first episode plays (resumes) it.
        step(app.press("text:/Generated First/"));
    }
    step(app.wait_for("text:Playback unavailable; refresh the playlist and try again"));
    assert_eq!(app.screen().count("id:vod-retry").unwrap(), 1);
    assert_eq!(
        app.screen().count("text:Play from beginning").unwrap(),
        1,
        "the details stay open"
    );
    // Back on: Retry plays the same episode the same way.
    let mut store = crate::isolated::open_database(&path).unwrap();
    store.set_source_policy(source, enabled).unwrap();
    drop(store);
    if tv {
        // From Restart, Left reaches Play, then Retry.
        for key in ["left", "left", "enter"] {
            step(app.press_key(key));
        }
    } else {
        step(app.press("id:vod-retry"));
    }
    step(app.wait_for_gone("id:vod-screen", Duration::from_secs(10)));
    assert_eq!(player(&app), surface, "the same player surface plays it");
    let opened = props.wait(
        &mut app,
        "VOD source published",
        Duration::from_secs(10),
        |p| p.get("source").is_some_and(|s| s["url"].as_str().is_some()),
    )["source"]
        .clone();
    assert!(
        opened["url"]
            .as_str()
            .unwrap()
            .ends_with("/series/generated-user/generated-pass/101.mp4"),
        "the episode chosen before the failure: {opened}"
    );
    let token = opened["token"].clone();
    send_timeline(&mut app, surface, &token, 0, 0, true);
    if tv {
        seeks.never(
            "Play from beginning stays a restart after Retry",
            |history| history.iter().any(|seek| seek["token"] == token),
        );
    } else {
        seeks.wait(&mut app, "resume seek", Duration::from_secs(5), |history| {
            history
                .iter()
                .any(|seek| seek["token"] == token && seek["ms"] == 50_000)
        });
    }
}

// A native event can still be queued at engine idle. Wait for this exact
// timeline to be accepted, then apply the prop updates produced by the handler.
fn send_timeline(
    app: &mut Headless,
    surface: NodeId,
    token: &Value,
    seek_id: u64,
    ms: u64,
    seekable: bool,
) {
    let accepted = iptv_app::watch_playback_continuation(
        0,
        iptv_app::PlaybackContinuation::TimelineAccepted {
            seek_id,
            token: token.as_u64().unwrap(),
            ms,
        },
    );
    app.engine().control().dispatch_event(
        surface,
        EventKind::NativeEvent,
        EventPayload::Native {
            name: "timeline".into(),
            data: json!({"token":token,"seekId":seek_id,"ms":ms,"durationMs":120000,"seekable":seekable}),
        },
    );
    step(
        app.wait_outside("VOD timeline accepted", Duration::from_secs(5), || {
            accepted.load(Ordering::Acquire)
        }),
    );
    assert!(app.settle(), "timeline prop updates reach the observer");
}

fn seed_discovery(home: &crate::isolated::Home) -> (Server, Vec<iptv_core::vod::Key>) {
    let server = Server::start(&[("/player_api.php", "{}".into())]);
    let (path, mut store) = open_quiet_store(home, &[]);
    let parsed = generated_live_m3u();
    let movies = iptv_providers::xtream::parse_vod_streams(&HttpResponse::ok(
        r#"[
  {"stream_id": 10, "name": "Generated Aurora", "added": "1700000100", "container_extension": "mp4"},
  {"stream_id": 11, "name": "Generated Brook", "container_extension": "mp4"}
]"#,
    ))
    .unwrap();
    let series = iptv_providers::xtream::parse_series_list(&HttpResponse::ok(
        r#"[{"series_id":19,"name":"Generated Voyage","last_modified":"1700000200"}]"#,
    ))
    .unwrap();
    let mut keys = Vec::new();
    for name in ["alpha", "beta"] {
        let source = store
            .add_source(&xtream_source(
                &format!("Generated {name}"),
                &server.base,
                &format!("generated-{name}"),
                "generated-pass",
            ))
            .unwrap();
        store
            .replace_catalog(
                source,
                &parsed.groups,
                &parsed.channels.items,
                &movies.items,
                &series.items,
            )
            .unwrap();
        store
            .set_source_policy(source, quiet_source_policy())
            .unwrap();
        keys.push(iptv_core::vod::Key {
            source: source.0,
            kind: iptv_core::vod::Kind::Movie,
            id: movies.items[0].id.to_string(),
        });
    }
    // Progress times are whole seconds: the second playlist's is newer.
    store
        .save_vod_progress(
            &keys[0],
            None,
            iptv_core::vod::Progress::observed(37_000, Some(120_000), false),
        )
        .unwrap();
    store
        .save_vod_progress(
            &keys[1],
            None,
            iptv_core::vod::Progress::observed(61_000, Some(120_000), false),
        )
        .unwrap();
    drop(store);
    set_progress_updated_at(&path, &keys[0], 1_700_000_100);
    set_progress_updated_at(&path, &keys[1], 1_700_000_200);
    (server, keys)
}

fn set_progress_updated_at(path: &std::path::Path, key: &iptv_core::vod::Key, updated_at: i64) {
    let conn = rusqlite::Connection::open(path).unwrap();
    conn.pragma_update(None, "key", format!("x'{}'", "54".repeat(32)))
        .unwrap();
    let changed = conn.execute(
        "UPDATE vod_progress SET updated_at = ?4 WHERE source_id = ?1 AND kind = ?2 AND content_id = ?3",
        rusqlite::params![key.source, key.kind.name(), key.id, updated_at],
    )
    .unwrap();
    assert_eq!(changed, 1, "expected one saved progress row for {key:?}");
}

/// Two generated Xtream playlists on one local mock server carry the same
/// movie and series ids and titles. Progress saved on both appears together
/// in Continue watching, each with its playlist's name; choosing the newer
/// one resumes it through details on the persistent player surface.
fn discover(home: crate::isolated::Home, idiom: nsh_core::platform::Idiom) {
    let (_server, keys) = seed_discovery(&home);
    let path = crate::isolated::data_dir(home.path()).join("iptv.sqlite");
    let config = engine(idiom);
    let mut app = Headless::start_controlled(config).unwrap();
    let props = observe_props(&mut app);
    // The guide stays the start screen, with both playlists' channels. Not
    // the groups column: it shows only when the guide was empty first, and
    // the playlists can load before the combined guide's first build.
    step(app.wait_for_within(
        "id:guide-row >> nth=1 >> text:Generated live",
        Duration::from_secs(20),
    ));
    assert_eq!(app.screen().count("id:vod-screen").unwrap(), 0);
    let surface = player(&app);
    step(app.open_guide_groups());
    step(app.press("label:Continue watching"));
    step(app.wait_for("id:vod-screen"));
    step(app.wait_for("text:/^Generated Aurora · Film · Generated beta/"));
    assert_eq!(
        app.screen().count("id:vod-title").unwrap(),
        2,
        "one row per playlist, nothing else"
    );
    step(app.wait_for("text:/^Generated Aurora · Film · Generated alpha/"));
    assert_eq!(
        app.screen().count("id:vod-search").unwrap(),
        0,
        "a shelf has no search or filters to step through"
    );
    if idiom == nsh_core::platform::Idiom::Tv {
        // The newest progress is first and focused: OK opens it, OK resumes.
        step(app.press_key("enter"));
        step(app.wait_for("text:Play from beginning"));
        step(app.press_key("enter"));
    } else {
        step(app.press("text:/^Generated Aurora · Film · Generated beta/"));
        step(app.wait_for("text:Play from beginning"));
        step(app.press("text:Resume"));
    }
    step(app.wait_for_gone("id:vod-screen", Duration::from_secs(5)));
    assert_eq!(player(&app), surface, "the same player surface plays it");
    let opened = props.wait(
        &mut app,
        "VOD source published",
        Duration::from_secs(5),
        |p| p.get("source").is_some_and(|s| s["url"].as_str().is_some()),
    )["source"]
        .clone();
    assert!(
        opened["url"]
            .as_str()
            .unwrap()
            .ends_with("/movie/generated-beta/generated-pass/10.mp4"),
        "the chosen playlist's own copy: {opened}"
    );
    let token = opened["token"].clone();
    app.engine().control().dispatch_event(
        surface,
        EventKind::NativeEvent,
        EventPayload::Native {
            name: "timeline".into(),
            data: json!({"token":token,"seekId":0,"ms":0,"durationMs":120000,"seekable":true}),
        },
    );
    let resumed = props.wait(&mut app, "resume seek", Duration::from_secs(5), |p| {
        p.get("seek")
            .is_some_and(|seek| seek.to_string().contains("61000"))
    });
    // Back returns to the title's details on Resume, over the same
    // player, opening nothing; Back again to the shelf on that title, and
    // once more to the guide, the title playing on (#147).
    let opens = iptv_app::player_opens(0);
    back_from_player(&mut app, idiom);
    step(app.wait_for("id:vod-screen"));
    step(app.wait_for("text:Play from beginning"));
    assert!(
        is_selected(&app, "label:Resume"),
        "the movie's details, on Resume"
    );
    assert!(
        app.shows("Generated beta"),
        "the playlist it was chosen from"
    );
    assert_eq!(player(&app), surface, "the same player surface");
    step(app.back());
    step(app.wait_for_gone("text:Play from beginning", Duration::from_secs(5)));
    step(app.wait_for("text:/^Generated Aurora · Film · Generated beta/"));
    assert!(
        is_selected(&app, "label:/^Generated Aurora · Film · Generated beta/"),
        "the shelf, on the title it was opened from"
    );
    step(app.back());
    step(app.wait_for_gone("id:vod-screen", Duration::from_secs(5)));
    assert_eq!(iptv_app::player_opens(0), opens, "Back opens no stream");
    assert_eq!(player(&app), surface);
    // Recently added mixes both playlists' movies and series.
    step(app.open_guide_groups());
    step(app.press("label:Recently added"));
    step(app.wait_for("text:/^Generated Voyage · TV series · Generated alpha/"));
    assert_eq!(app.screen().count("id:vod-title").unwrap(), 6);
    step(app.back());
    step(app.wait_for_gone("id:vod-screen", Duration::from_secs(5)));
    assert_eq!(player(&app), surface);
    assert!(
        iptv_app::player_has_source(0),
        "browsing preserves active VOD playback"
    );
    let seek = resumed["seek"].clone();
    app.engine().control().dispatch_event(surface, EventKind::NativeEvent, EventPayload::Native {
        name: "timeline".into(),
        data: json!({"token":token,"seekId":seek["id"],"ms":67000,"durationMs":120000,"seekable":true}),
    });
    app.settle();
    if idiom == nsh_core::platform::Idiom::Pad {
        step(app.press("id:guide-preview"));
        crate::cov_data_player::strip(&mut app);
        step(app.press("text:Sleep timer · Off"));
        step(app.press_key("down"));
        step(app.press_key("enter"));
        step(app.fast_forward(Duration::from_secs(15 * 60)));
    } else {
        step(app.press_remote(nsh_tv::RemoteKey::Stop));
    }
    step(
        app.wait_outside("VOD stopped", Duration::from_secs(10), || {
            !iptv_app::player_has_source(0)
        }),
    );
    assert_eq!(
        player(&app),
        surface,
        "Stop/sleep never detaches the persistent player"
    );
    step(
        app.wait_outside("final VOD progress saved", Duration::from_secs(10), || {
            crate::isolated::open_database(&path)
                .and_then(|store| store.vod_progress(&keys[1]))
                .is_ok_and(|point| point.position_ms == 67_000)
        }),
    );
}

#[derive(Clone, Copy)]
enum SourceMutation {
    Disable,
    Edit,
    Delete,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ResumeCase {
    Seekable,
    Unseekable,
    EndedBeforeTimeline,
    PriorEndedDuringPreparation,
}

fn exercise(home: crate::isolated::Home, idiom: nsh_core::platform::Idiom, resume: ResumeCase) {
    exercise_preparing(home, idiom, resume, false);
}
fn exercise_preparing(
    home: crate::isolated::Home,
    idiom: nsh_core::platform::Idiom,
    resume: ResumeCase,
    hold_preparation: bool,
) {
    exercise_admission(home, idiom, resume, hold_preparation, None)
}
fn exercise_admission(
    home: crate::isolated::Home,
    idiom: nsh_core::platform::Idiom,
    resume: ResumeCase,
    hold_preparation: bool,
    mutation: Option<SourceMutation>,
) {
    let server = Server::start(&[(
        "/player_api.php",
        r#"{
  "info": {
    "name": "Generated Voyage",
    "plot": "Generated series plot"
  },
  "episodes": {
    "1": [
      {
        "id": 101,
        "episode_num": 1,
        "title": "Generated First",
        "container_extension": "mp4"
      },
      {
        "id": 102,
        "episode_num": 2,
        "title": "Generated Second",
        "container_extension": "mp4"
      }
    ],
    "2": [
      {
        "id": 201,
        "episode_num": 1,
        "title": "Generated Third",
        "container_extension": "mp4"
      }
    ]
  }
}"#
        .into(),
    )]);
    let (path, mut store) = open_quiet_store(&home, &[]);
    let source = store
        .add_source(&xtream_source(
            "Generated on-demand playlist",
            &server.base,
            "generated-user",
            "generated-pass",
        ))
        .unwrap();
    let parsed = generated_live_m3u();
    let movies = iptv_providers::xtream::parse_vod_streams(&HttpResponse::ok(
        r#"[
  {
    "stream_id": 10,
    "name": "Generated Aurora",
    "container_extension": "mp4"
  },
  {
    "stream_id": 11,
    "name": "Generated Brook",
    "container_extension": "mp4"
  }
]"#,
    ))
    .unwrap();
    let series = iptv_providers::xtream::parse_series_list(&HttpResponse::ok(
        r#"[{"series_id":19,"name":"Generated Voyage","category_id":"8"}]"#,
    ))
    .unwrap();
    let categories = iptv_providers::xtream::parse_categories(
        &HttpResponse::ok(r#"[{"category_id":"8","category_name":"Generated serials"}]"#),
        ContentKind::Series,
    )
    .unwrap();
    let mut groups = parsed.groups;
    groups.extend(categories.items);
    store
        .replace_catalog(
            source,
            &groups,
            &parsed.channels.items,
            &movies.items,
            &series.items,
        )
        .unwrap();
    store
        .set_source_policy(source, quiet_source_policy())
        .unwrap();
    let series_key = iptv_core::vod::Key {
        source: source.0,
        kind: iptv_core::vod::Kind::Series,
        id: series.items[0].id.to_string(),
    };
    let second_key = iptv_core::vod::Key {
        source: source.0,
        kind: iptv_core::vod::Kind::Episode,
        id: format!(
            "{}:{}",
            series_key.id,
            iptv_providers::ContentId::from_provider(
                iptv_providers::model::SourceKind::Xtream,
                ContentKind::Episode,
                "102"
            )
        ),
    };
    if resume != ResumeCase::Seekable {
        store
            .save_vod_progress(
                &second_key,
                Some(&series_key.id),
                iptv_core::vod::Progress::observed(37_000, Some(120_000), false),
            )
            .unwrap();
    }
    drop(store);
    let mut config = EngineConfig {
        viewport: Size::new(px(1920.0), px(1080.0)),
        ..EngineConfig::new(Root::of::<iptv_app::App>())
    };
    config.environment.idiom = idiom;
    let check_movie_swipes =
        idiom == nsh_core::platform::Idiom::Pad && resume == ResumeCase::Seekable;
    if check_movie_swipes {
        config.environment.os = nsh_core::platform::Os::Android;
    }
    let mut app = Headless::start_controlled(config).unwrap();
    let drawings = Drawings::default();
    let (props, seeks) = observe_player(&mut app, Some(drawings.clone()));
    step(app.wait_for_within("text:Generated group", Duration::from_secs(20)));
    let surface = player(&app);
    crate::browse_fixture::open_rail_item(&mut app, "Movies");
    step(app.wait_for("id:vod-screen"));
    step(app.wait_for("id:vod-title >> nth=1"));
    assert!(
        app.screen()
            .accessibility_state("id:vod-title >> nth=0")
            .unwrap()
            .selected
    );
    assert!(
        !app.screen()
            .accessibility_state("id:vod-title >> nth=1")
            .unwrap()
            .selected
    );
    if idiom == nsh_core::platform::Idiom::Tv {
        // Right enters the grid; the next Right changes the title, not a filter.
        step(app.press_key("right"));
        step(app.press_key("right"));
        assert!(
            app.screen()
                .accessibility_state("id:vod-title >> nth=1")
                .unwrap()
                .selected
        );
        step(app.wait_for("id:vod-focused-metadata >> text:Generated Brook"));
        step(app.press_key("left"));
        step(app.press_key("left"));
        step(app.wait_for("id:vod-continue"));
    }
    step(app.press("label:/^Generated Aurora ·/"));
    step(app.wait_for("text:Play from beginning"));
    if idiom == nsh_core::platform::Idiom::Tv {
        step(app.press_key("enter"));
    } else {
        step(app.press("text:Play"));
    }
    step(app.wait_for_gone("id:vod-screen", Duration::from_secs(5)));
    assert_eq!(player(&app), surface);
    let opened = props.wait(
        &mut app,
        "VOD source published",
        Duration::from_secs(10),
        |p| p.get("source").is_some_and(|s| s["url"].as_str().is_some()),
    )["source"]
        .clone();
    assert_eq!(opened["live"], false);
    assert!(
        opened["url"]
            .as_str()
            .unwrap()
            .ends_with("/movie/generated-user/generated-pass/10.mp4")
    );
    let token = opened["token"].clone();
    app.engine().control().dispatch_event(
        surface,
        EventKind::NativeEvent,
        EventPayload::Native {
            name: "timeline".into(),
            data: json!({
            "token":token,
            "seekId":0,
            "ms":37000,
            "durationMs":120000,
            "seekable":true}
            ),
        },
    );
    app.settle();
    if check_movie_swipes {
        // Exercise the full-screen video's touch path with a real VOD
        // source selected and a live channel available in the same catalog.
        assert!(app.screen().layout_nodes().iter().any(|node| {
            node.id == surface && node.bounds.size == Size::new(px(1920.0), px(1080.0))
        }));
        let opens = iptv_app::player_opens(0);
        let requests = iptv_app::main_tune_requests();
        for dy in [-300.0, 300.0] {
            crate::touch_zap::swipe_without_preview(&mut app, dy);
            // Cross the 500 ms live switch delay before ruling out a zap.
            step(app.run_for(Duration::from_secs(1)));
            assert_eq!(player(&app), surface);
            assert_eq!(iptv_app::player_opens(0), opens);
            assert_eq!(
                iptv_app::main_tune_requests(),
                requests,
                "live tune dispatched during movie"
            );
            props.never("swipe changed movie", |p| p["source"] != opened);
        }
    }
    if resume == ResumeCase::Seekable {
        replay_ended_movie(&mut app, &props, &drawings, idiom);
    }
    // Back returns to the movie's details on Resume, over the same
    // player, opening nothing; Back again to the movies on that title
    // (#147).
    let opens = iptv_app::player_opens(0);
    back_from_player(&mut app, idiom);
    step(app.wait_for("id:vod-screen"));
    step(app.wait_for("text:Play from beginning"));
    assert!(
        is_selected(&app, "label:Resume"),
        "the movie's details, on Resume"
    );
    assert_eq!(player(&app), surface, "the same player surface");
    step(app.back());
    step(app.wait_for_gone("text:Play from beginning", Duration::from_secs(5)));
    step(app.wait_for("label:/^Generated Aurora ·/"));
    assert!(
        is_selected(&app, "label:/^Generated Aurora ·/"),
        "the movies, on the movie played"
    );
    assert_eq!(iptv_app::player_opens(0), opens, "Back opens no stream");
    step(app.press("id:vod-continue"));
    // Aurora is already on the movies shelf, so wait for the shelf to
    // become Continue watching's single title, not for Aurora's text.
    step(app.wait_until(
        "Continue watching shows only the movie played",
        Duration::from_secs(5),
        |screen| screen.count("id:vod-title") == Ok(1),
    ));
    step(app.wait_for("text:/^Generated Aurora/"));
    step(app.press("id:vod-screen >> label:Close"));
    crate::browse_fixture::open_rail_item(&mut app, "Shows");
    step(app.wait_for("id:vod-screen"));
    step(app.wait_for("label:/^Generated Voyage ·/"));
    step(app.press("label:/^Generated Voyage ·/"));
    step(app.wait_for("text:/Generated First/"));
    let selected = (0..app.screen().count("id:vod-episode").unwrap())
        .filter(|at| {
            app.screen()
                .accessibility_state(&format!("id:vod-episode >> nth={at}"))
                .unwrap()
                .selected
        })
        .count();
    assert_eq!(
        selected, 1,
        "the episode selection has one content identity"
    );
    if resume == ResumeCase::PriorEndedDuringPreparation {
        app.engine().control().dispatch_event(
            surface,
            EventKind::NativeEvent,
            EventPayload::Native {
                name: "state".into(),
                data: json!({"state":"ended"}),
            },
        );
        app.settle();
    }
    let held = hold_preparation.then(iptv_app::hold_source_preparation);
    let previous = props.wait(
        &mut app,
        "previous movie source",
        Duration::from_secs(5),
        |p| p.get("source").is_some_and(|s| !s["token"].is_null()),
    );
    let previous_source = previous["source"].clone();
    let previous_opens = iptv_app::player_opens(0);
    let previous_seek = previous.get("seek").cloned();
    if idiom == nsh_core::platform::Idiom::Tv {
        for label in ["Play from beginning", "Next episode", "Block content"] {
            step(app.press_key("right"));
            assert!(
                app.screen()
                    .accessibility_state(&format!("label:{label}"))
                    .unwrap()
                    .selected
            );
        }
        step(app.press_key("left"));
        step(app.press_key("left"));
        step(app.press_key("left"));
        step(app.press_key("down"));
        step(app.press_key("down"));
        step(app.press_key("right"));
        // Up escapes the horizontal episodes to Seasons, then Down returns
        // to the same selected episode by identity.
        step(app.press_key("up"));
        step(app.press_key("down"));
        step(app.press_key("enter"));
    } else {
        step(app.press("text:/Generated Second/"));
    }
    let mut reader = false;
    if let Some(held) = &held {
        // These controls must stay mounted across native callbacks and the
        // asynchronous source publication, independently of the idle deadline.
        step(app.set_environment("Hold preparation controls", |env| {
            reader = env.screen_reader;
            env.screen_reader = true;
        }));
        step(crate::isolated::wait_outside(
            &mut app,
            "source preparation acknowledged",
            Duration::from_secs(5),
            || held.wait_entered(Duration::ZERO),
        ));
        step(app.wait_for_gone("id:vod-screen", Duration::from_secs(5)));
        props.never("preparation replaced the source", |p| {
            p["source"] != previous_source
        });
        if !app.screen().matches("id:play-bar-layer").unwrap() {
            step(app.press("label:Video"));
        }
        step(app.wait_for("id:play-bar-play-pause"));
        let screen = app.screen();
        for id in ["id:play-bar-rewind", "id:play-bar-forward"] {
            assert!(
                !screen.matches(id).unwrap(),
                "{id} is unavailable until the source is published"
            );
        }
        assert!(
            screen
                .accessibility_state("id:play-bar-seek")
                .unwrap()
                .disabled,
            "the timeline cannot seek in the unpublished source"
        );
        for (name, data) in [
            (
                "timeline",
                json!({"token":previous_source["token"],"seekId":0,"ms":117000,"durationMs":120000,"seekable":true}),
            ),
            ("firstRender", json!({"token":previous_source["token"]})),
            ("position", json!({"ms":119000})),
            ("state", json!({"state":"ended"})),
            (
                "error",
                json!({"code":"ERROR_CODE_IO_NETWORK_CONNECTION_FAILED","http":503}),
            ),
        ] {
            app.engine().control().dispatch_event(
                surface,
                EventKind::NativeEvent,
                EventPayload::Native {
                    name: name.into(),
                    data,
                },
            );
            app.settle();
        }
        if resume == ResumeCase::PriorEndedDuringPreparation {
            assert_eq!(
                app.screen().id("id:play-bar-layer >> label:Play or pause"),
                app.screen().id("id:play-bar-play-pause"),
                "prior EOF cannot label the unpublished title Play again"
            );
            assert!(
                !app.screen()
                    .matches("id:play-bar-layer >> label:Play again")
                    .unwrap(),
                "the unpublished title has no Play again action"
            );
            step(app.press("id:play-bar-play-pause"));
            assert_eq!(
                iptv_app::player_opens(0),
                previous_opens,
                "PlayPause during preparation cannot replay prior EOF or replace this preparation"
            );
        }
        props.never(
            "old media events cannot publish or retry the new selection",
            |p| p["source"] != previous_source,
        );
        props.never("old timeline cannot consume the new resume request", |p| {
            p.get("seek") != previous_seek.as_ref()
        });
        let point = crate::isolated::open_database(&path)
            .unwrap()
            .vod_progress(&second_key)
            .unwrap();
        assert_eq!(point.position_ms, 37_000);
        assert!(!point.completed, "old EOF cannot complete the new episode");
        if let Some(mutation) = mutation {
            let mut store = crate::isolated::open_database(&path).unwrap();
            match mutation {
                SourceMutation::Disable => {
                    let mut policy = store.source_policy(source).unwrap();
                    policy.enabled = false;
                    store.set_source_policy(source, policy).unwrap();
                }
                SourceMutation::Edit => {
                    let mut edited = store.source(source).unwrap().unwrap().source;
                    if let SourceConfig::Xtream(credentials) = &mut edited.config {
                        credentials.password = Secret::new("generated-replacement-password");
                    }
                    store.update_source(source, &edited).unwrap();
                }
                SourceMutation::Delete => {
                    assert!(store.delete_source(source).unwrap());
                }
            }
            drop(store);
            held.release();
            props.wait(
                &mut app,
                "stale VOD authority rejected",
                Duration::from_secs(5),
                |p| p.get("source").is_some_and(Value::is_null),
            );
            assert_eq!(
                iptv_app::player_opens(0),
                previous_opens,
                "a stale resolved source must never reach the decoder"
            );
            assert_eq!(
                player(&app),
                surface,
                "rejection retains the persistent native surface"
            );
            step(app.set_environment("Release preparation controls", |env| {
                env.screen_reader = reader;
            }));
            return;
        }
        held.release();
    }
    step(app.wait_for_gone("id:vod-screen", Duration::from_secs(5)));
    let opened = props.wait(
        &mut app,
        "new episode source published",
        Duration::from_secs(5),
        |p| {
            p.get("source")
                .and_then(|s| s["url"].as_str())
                .is_some_and(|url| url.ends_with("/series/generated-user/generated-pass/102.mp4"))
        },
    )["source"]
        .clone();
    assert_eq!(player(&app), surface);
    assert!(
        opened["url"]
            .as_str()
            .unwrap()
            .ends_with("/series/generated-user/generated-pass/102.mp4")
    );
    if held.is_some() {
        assert_eq!(
            iptv_app::player_opens(0),
            previous_opens + 1,
            "the prepared title publishes exactly one new native source"
        );
    }
    let token = opened["token"].clone();
    if held.is_some() {
        app.engine().control().dispatch_event(
            surface,
            EventKind::NativeEvent,
            EventPayload::Native {
                name: "timeline".into(),
                data: json!({"token":token,"seekId":0,"ms":0,"durationMs":120000,"seekable":true}),
            },
        );
        app.settle();
        let seek = props.wait(
            &mut app,
            "resume seek for current episode",
            Duration::from_secs(5),
            |p| p.get("seek").is_some_and(|s| s["token"] == token),
        )["seek"]
            .clone();
        assert_eq!(seek["token"], token);
        assert_eq!(
            seek["ms"], 37_000,
            "the authoritative new timeline receives the preserved resume request"
        );
        send_timeline(
            &mut app,
            surface,
            &token,
            seek["id"].as_u64().unwrap(),
            37_000,
            true,
        );
        step(app.wait_until(
            "seek controls re-enable after publication",
            Duration::from_secs(5),
            |screen| {
                screen
                    .accessibility_state("label:Rewind")
                    .is_ok_and(|state| !state.disabled)
            },
        ));
        step(app.set_environment("Release preparation controls", |env| {
            env.screen_reader = reader;
        }));
    }
    if resume != ResumeCase::Seekable {
        assert_eq!(
            crate::isolated::open_database(&path)
                .unwrap()
                .vod_progress(&second_key)
                .unwrap()
                .position_ms,
            37_000,
            "retain saved resume until an authoritative native timeline or end"
        );
    }
    // The held preparation path already acknowledged its 37 s resume.
    // A new report with seek ID zero would be stale after that seek.
    if held.is_none() && resume != ResumeCase::EndedBeforeTimeline {
        let seekable = resume == ResumeCase::Seekable;
        let ms = if seekable { 120_000 } else { 7_000 };
        send_timeline(&mut app, surface, &token, 0, ms, seekable);
    }
    app.engine().control().dispatch_event(
        surface,
        EventKind::NativeEvent,
        EventPayload::Native {
            name: "state".into(),
            data: json!({
            "state":"ended"}
            ),
        },
    );
    let tail = props.wait(&mut app, "next episode", Duration::from_secs(10), |p| {
        p.get("source")
            .and_then(|s| s["url"].as_str())
            .is_some_and(|url| url.ends_with("/series/generated-user/generated-pass/201.mp4"))
    });
    assert_eq!(player(&app), surface);
    // Advancing to the next episode also acknowledges Ended in the
    // case where no timeline ever arrived for the previous source.
    if resume != ResumeCase::Seekable && held.is_none() {
        seeks.never("unexpected resume seek", |history| {
            history.iter().any(|seek| seek["token"] == token)
        });
    }
    // The final timeline can mark the tail completed before Ended arrives.
    // The forced final save must not put that series back in Continue watching.
    let tail_token = tail["source"]["token"].clone();
    for ms in [114_000, 119_000] {
        app.engine().control().dispatch_event(
            surface,
            EventKind::NativeEvent,
            EventPayload::Native {
                name: "timeline".into(),
                data: json!({"token":tail_token,"seekId":0,"ms":ms,"durationMs":120000,"seekable":true}),
            },
        );
        app.settle();
    }
    step(app.wait_outside(
        "tail progress saved before EOF",
        Duration::from_secs(5),
        || {
            crate::isolated::open_database(&path)
                .and_then(|store| store.vod_progress(&series_key))
                .is_ok_and(|point| point.position_ms == 119_000)
        },
    ));
    assert!(
        crate::isolated::open_database(&path)
            .unwrap()
            .vod_progress(&series_key)
            .unwrap()
            .completed,
        "a later five-second tick must preserve completion before native EOF"
    );
    for (name, data) in [
        ("state", json!({"state":"ready"})),
        (
            "timeline",
            json!({"token":tail_token,"seekId":0,"ms":120000,"durationMs":120000,"seekable":true}),
        ),
        ("state", json!({"state":"ended"})),
    ] {
        app.engine().control().dispatch_event(
            surface,
            EventKind::NativeEvent,
            EventPayload::Native {
                name: name.into(),
                data,
            },
        );
        app.settle();
    }
    assert!(
        app.screen().layout_nodes().iter().any(|node| {
            node.id == surface && node.bounds.size == Size::new(px(1920.0), px(1080.0))
        }),
        "EOF keeps the episode full screen until the viewer goes Back"
    );
    // Back from the episode: the show's details, the played episode
    // (season 2's first) selected, over the same player, opening nothing
    // (#147).
    let opens = iptv_app::player_opens(0);
    back_from_player(&mut app, idiom);
    step(app.wait_for("id:vod-screen"));
    step(app.wait_for("text:/Generated Third/"));
    assert!(
        is_selected(&app, "label:/^1 · Generated Third/"),
        "the played episode selected"
    );
    assert!(app.shows("Season 2"));
    assert_eq!(player(&app), surface, "the same player surface");
    assert_eq!(iptv_app::player_opens(0), opens, "Back opens no stream");
    // Back again leaves the details for the shows.
    step(app.back());
    step(app.wait_for_gone("text:/Generated Third/", Duration::from_secs(5)));
    step(app.wait_for("label:/^Generated Voyage ·/"));
    assert_eq!(iptv_app::player_opens(0), opens);
    drop(app);
    let store = crate::isolated::open_database(&path).unwrap();
    assert!(store.vod_progress(&second_key).unwrap().completed);
    assert!(store.vod_progress(&series_key).unwrap().completed);
    assert!(
        store
            .vod_page(
                &iptv_core::vod::Query {
                    kind: iptv_core::vod::Kind::Series,
                    continue_watching: true,
                    ..Default::default()
                },
                0,
                20
            )
            .unwrap()
            .0
            .is_empty()
    );
    assert_eq!(
        store
            .vod_progress(&iptv_core::vod::Key {
                source: source.0,
                kind: iptv_core::vod::Kind::Movie,
                id: movies.items[0].id.to_string()
            })
            .unwrap()
            .resume_ms(),
        if resume == ResumeCase::PriorEndedDuringPreparation {
            0
        } else {
            37_000
        }
    );
}

#[test]
/// M3U imports never carry movies or shows: with only an M3U playlist the
/// rail offers neither, on desktop and on TV, rather than a catalog that
/// can only be empty. (An Xtream Codes playlist beside it, also with its
/// imports off, keeps them: `the_empty_state_covers_every_playlist_the_catalog_reads`.)
fn an_m3u_only_library_offers_no_movies_or_shows_on_desktop_and_tv() {
    let Some(home) = isolated!() else { return };
    let mut settings = iptv_settings::Settings::new();
    settings
        .set("guide.autoplay", iptv_settings::Value::Bool(false))
        .unwrap();
    settings
        .set(
            "general.resume_last_channel",
            iptv_settings::Value::Bool(false),
        )
        .unwrap();
    let mut fixture = crate::personalization::start(home, settings);
    let app = &mut fixture.app;
    let surface = player(app);
    for idiom in [
        nsh_core::platform::Idiom::Desktop,
        nsh_core::platform::Idiom::Tv,
    ] {
        step(app.set_environment("library discovery", |env| {
            env.idiom = idiom;
            env.os = if idiom == nsh_core::platform::Idiom::Desktop {
                nsh_core::platform::Os::Linux
            } else {
                nsh_core::platform::Os::Android
            };
        }));
        let (w, h) = if idiom == nsh_core::platform::Idiom::Tv {
            (960.0, 540.0)
        } else {
            (1280.0, 720.0)
        };
        step(app.set_viewport(nsh_core::Size::new(
            nsh_core::prelude::px(w),
            nsh_core::prelude::px(h),
        )));
        if !app
            .screen()
            .matches("id:navigation-rail >> label:Search")
            .unwrap()
        {
            step(app.open_guide_groups());
        }
        step(app.wait_for("id:navigation-rail >> label:Search"));
        for label in ["Movies", "Shows"] {
            assert!(
                !app.screen()
                    .matches(&format!("id:navigation-rail >> label:{label}"))
                    .unwrap(),
                "{label} is not offered on {idiom:?}"
            );
        }
        assert_eq!(player(app), surface);
        assert_eq!(
            iptv_app::player_opens(0),
            0,
            "discovery never tunes live video"
        );
    }
}

const M3U_ONLY: &str = "text:Movies and shows come from Xtream Codes and Stalker playlists. M3U playlists have live channels only.";

/// What the generated Xtream Codes server answers: every request fails,
/// or an account with one live channel and (`movies`) one movie. With
/// `failing_movies` only its movie list fails; while `holding`, the movie
/// list waits. `requests` counts what it was asked.
#[derive(Clone, Copy, Default)]
struct Provider {
    failing: bool,
    failing_movies: bool,
    movies: bool,
    holding: bool,
    held_movie_request: bool,
    renamed_live: bool,
    requests: usize,
}

struct ProviderControl {
    state: Mutex<Provider>,
    released: std::sync::Condvar,
}

impl ProviderControl {
    fn lock(&self) -> std::sync::LockResult<std::sync::MutexGuard<'_, Provider>> {
        self.state.lock()
    }

    fn release_hold(&self) {
        self.state.lock().unwrap().holding = false;
        self.released.notify_all();
    }
}

/// A local Xtream Codes server answering as `provider` says at each
/// request. Its base URL.
fn provider_server(provider: Arc<ProviderControl>) -> String {
    provider_server_with_series(provider, false)
}

fn provider_server_with_series(provider: Arc<ProviderControl>, series: bool) -> String {
    use std::io::{BufRead, BufReader, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut first = String::new();
            let _ = reader.read_line(&mut first);
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
            }
            let target = first.split(' ').nth(1).unwrap_or("/");
            let action = target
                .split(['?', '&'])
                .find_map(|p| p.strip_prefix("action="))
                .unwrap_or("");
            let now = crate::support::now();
            let answer = {
                let mut guard = provider.state.lock().unwrap();
                guard.requests += 1;
                if action == "get_vod_streams" {
                    guard.held_movie_request = guard.holding;
                    guard = provider
                        .released
                        .wait_while(guard, |state| state.holding)
                        .unwrap();
                }
                *guard
            };
            let (status, body) = if answer.failing
                || (answer.failing_movies && action == "get_vod_streams")
            {
                ("503 Service Unavailable", String::new())
            } else if target.starts_with("/xmltv.php") {
                ("200 OK", "<?xml version=\"1.0\"?><tv></tv>".to_owned())
            } else {
                let body = match action {
                    "" | "get_account_info" => format!(
                        concat!(
                            r#"{{"user_info":{{"username":"generated-user","password":"generated-pass","auth":1,"#,
                            r#""status":"Active","exp_date":"{}","is_trial":"0","active_cons":"0","#,
                            r#""max_connections":"1","allowed_output_formats":["ts"]}},"#,
                            r#""server_info":{{"url":"127.0.0.1","port":"{port}","server_protocol":"http","#,
                            r#""timezone":"UTC","timestamp_now":{now}}}}}"#,
                        ),
                        now + 30 * 86_400,
                        port = port,
                        now = now,
                    ),
                    "get_live_categories" => {
                        r#"[{"category_id":"1","category_name":"Generated group","parent_id":0}]"#
                            .to_owned()
                    }
                    "get_live_streams" => {
                        let name = if answer.renamed_live {
                            "Generated refreshed live"
                        } else {
                            "Generated live"
                        };
                        format!(
                            concat!(
                                r#"[{{"num":1,"name":"{name}","stream_type":"live","#,
                                r#""stream_id":1,"category_id":"1","tv_archive":0}}]"#
                            ),
                            name = name,
                        )
                    }
                    "get_vod_streams" if answer.movies => concat!(
                        r#"[{"stream_id":10,"name":"Generated Aurora","added":"1700000100","#,
                        r#""container_extension":"mp4"}]"#
                    )
                    .to_owned(),
                    "get_series_info" if series => SERIES_INFO.to_owned(),
                    _ => "[]".to_owned(),
                };
                ("200 OK", body)
            };
            let _ = write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    format!("http://127.0.0.1:{port}")
}

/// A stored Xtream Codes playlist of the generated provider at `base`, with
/// a live channel and no movies or series, not refreshed at startup.
/// `include_vod` is the global movie and series import. Its store path and
/// source.
fn provider_playlist(
    home: &crate::isolated::Home,
    base: &str,
    include_vod: bool,
) -> (std::path::PathBuf, iptv_library::SourceId) {
    let (path, mut store) = open_quiet_store(home, &[("playlists.include_vod", include_vod)]);
    let source = store
        .add_source(&xtream_source(
            "Generated provider",
            base,
            "generated-user",
            "generated-pass",
        ))
        .unwrap();
    let parsed = generated_live_m3u();
    store
        .replace_catalog(source, &parsed.groups, &parsed.channels.items, &[], &[])
        .unwrap();
    store
        .set_source_policy(source, quiet_source_policy())
        .unwrap();
    (path, source)
}

pub(crate) fn open_movies(app: &mut Headless) {
    crate::browse_fixture::open_rail_item(app, "Movies");
    step(app.wait_for("id:vod-screen"));
}

/// The empty screen's one action: OK where the titles would be (Right from
/// the categories), or a click.
fn empty_action(app: &mut Headless, tv: bool, label: &str) {
    step(app.wait_for(&format!("id:vod-empty >> label:{label}")));
    assert_eq!(app.screen().count("id:vod-empty-action").unwrap(), 1);
    if tv {
        step(app.press_key("right"));
        step(app.press_key("enter"));
    } else {
        step(app.press("id:vod-empty-action"));
    }
}

fn provider(failing: bool, movies: bool) -> Arc<ProviderControl> {
    Arc::new(ProviderControl {
        state: Mutex::new(Provider {
            failing,
            movies,
            ..Default::default()
        }),
        released: std::sync::Condvar::new(),
    })
}

#[test]
fn refreshing_the_catalog_keeps_focus_on_the_vod_rail_item() {
    use crate::cov_data::{IMPORT, act, rail, to_guide};

    let Some(home) = isolated!() else { return };
    let provider = provider(false, true);
    provider.lock().unwrap().renamed_live = true;
    let base = provider_server(provider);
    let (path, source) = provider_playlist(&home, &base, true);
    let mut store = crate::isolated::open_database(&path).unwrap();
    let live = iptv_providers::m3u::parse_m3u(
        "#EXTM3U\n#EXTINF:-1 group-title=\"Generated group\",Generated live\nhttps://example.test/live.ts\n",
    );
    let movies = iptv_providers::xtream::parse_vod_streams(&HttpResponse::ok(
        r#"[{"stream_id":10,"name":"Generated Aurora","added":"1700000100","container_extension":"mp4"}]"#,
    ))
    .unwrap();
    store
        .replace_catalog(
            source,
            &live.groups,
            &live.channels.items,
            &movies.items,
            &[],
        )
        .unwrap();
    drop(store);
    let mut app = Headless::start_controlled(crate::headless::settings_config(engine(
        nsh_core::platform::Idiom::Desktop,
    )))
    .unwrap();
    step(app.wait_for_within("text:Generated live", IMPORT));
    step(app.open_guide_groups());
    step(app.wait_for("id:navigation-rail >> label:Recently added"));
    iptv_app::hold_reports(true);
    rail(&mut app, "Playlists");
    act(&mut app, "Generated provider", "Refresh now");
    step(app.wait_outside("refresh report held", IMPORT, || {
        iptv_app::reports_waiting() > 0
    }));
    to_guide(&mut app);
    step(app.open_guide_groups());
    step(app.press_key("left"));
    // Search to Recently added, past Live TV, Sports hub, Movies, Shows and
    // Continue watching.
    for _ in 0..6 {
        step(app.press_key("down"));
    }
    iptv_app::hold_reports(false);
    step(app.wait_for_import("text:Generated refreshed live"));
    step(app.press_key("enter"));
    step(app.wait_for_within("text:/^Generated Aurora · Film/", IMPORT));
}

fn mounts_lab_slots() -> bool {
    cfg!(feature = "mixed-pilot")
        && std::env::var_os("PATINA_MIXED_BUNDLE").is_some()
        && std::env::var_os("PATINA_LAB_SLOTS").is_some()
}

fn expects_mixed_browse() -> bool {
    mounts_lab_slots() && std::env::var_os("PATINA_VOD_BROWSE_NATIVE").is_none()
}

fn browse_text(part: &str) -> String {
    if expects_mixed_browse() {
        format!("id:tsx-vod-browse-{part}")
    } else {
        format!("id:vod-browse-{part}-native")
    }
}

const EMPTY_MOVIES: &str = "text:No movies found. Refresh the playlist to look for new ones.";

/// A failed import says so and Retry runs it again; an import that found no
/// movies offers Refresh, which says it is importing (nothing to press)
/// and brings the provider's new movie in place. While an import offers
/// nothing, the remote waits on the categories (#146): Right reaches
/// Search, not the empty pane, and Right reaches the action once it shows.
/// A search that finds nothing then offers no action.
fn failed_then_empty(home: crate::isolated::Home, idiom: nsh_core::platform::Idiom) {
    use nsh_core::platform::Idiom;
    use nsh_core::prelude::Size;

    let provider = provider(true, false);
    let base = provider_server(provider.clone());
    let (path, source) = provider_playlist(&home, &base, true);
    let mut store = crate::isolated::open_database(&path).unwrap();
    store
        .record_import_failure(source, iptv_library::ImportErrorKind::Network)
        .unwrap();
    drop(store);
    let tv = idiom == Idiom::Tv;
    let tablet = idiom == Idiom::Pad;
    let mut config = crate::headless::settings_config(engine(idiom));
    let landscape = Size::new(px(if tablet { 1024.0 } else { 1280.0 }), px(800.0));
    if tablet {
        crate::headless::configure_mobile_editor(&mut config);
        config.viewport = landscape;
    }
    let mut app = Headless::start_controlled(config).unwrap();
    let empty = browse_text("empty");
    step(app.wait_for_within("text:Generated group", Duration::from_secs(20)));
    if tablet && std::env::var_os("IPTV_TEST_DEVICE_SIGNALS").is_some() {
        crate::device_signals::report(&mut app, "tablet", false, false);
    }
    open_movies(&mut app);
    let assert_empty_copy = |app: &Headless, expected: &str| {
        let screen = app.screen();
        let copy = format!("id:vod-empty >> {expected}");
        assert_eq!(screen.count(&copy).unwrap(), 1);
        let found = screen.id(&copy).unwrap();
        assert_eq!(screen.id(&empty).unwrap(), found);
    };
    let failed = "text:Last refresh failed: no answer from the server";
    step(app.wait_for(failed));
    step(app.wait_for(&empty));
    assert_empty_copy(&app, failed);
    if !tv {
        let heading = browse_text("heading");
        let retry = "id:vod-empty >> role:button[Retry]";
        step(app.wait_for(&heading));
        step(app.wait_for(retry));
        step(app.set_viewport(Size::new(px(450.0), px(800.0))));
        step(app.wait_for_gone(&heading, Duration::from_secs(5)));
        assert_empty_copy(&app, failed);
        assert!(!app.screen().accessibility_state(retry).unwrap().disabled);

        step(app.set_viewport(landscape));
        step(app.wait_for(&heading));
        assert_empty_copy(&app, failed);
        step(app.wait_for(retry));
    }
    // The provider answers now, still without movies: Retry imports again.
    provider.lock().unwrap().failing = false;
    empty_action(&mut app, tv, "Retry");
    step(app.wait_for_import(EMPTY_MOVIES));
    assert_empty_copy(&app, EMPTY_MOVIES);
    assert_eq!(
        app.screen()
            .count("text:Last refresh failed: no answer from the server")
            .unwrap(),
        0
    );
    // The provider adds a movie and is slow to list it: Refresh says it
    // is importing, with nothing to press, then shows the movie.
    let held = iptv_import::work_ledger::hold_server(
        iptv_import::work_ledger::server_target(&format!("{base}/player_api.php")).unwrap(),
    );
    {
        let mut answer = provider.lock().unwrap();
        answer.movies = true;
        answer.holding = true;
    }
    // Retry's import hid the action: the remote went to the categories,
    // and Right reaches the action now shown.
    empty_action(&mut app, tv, "Refresh now");
    let importing = "text:Importing movies and shows…";
    step(app.wait_for(importing));
    assert_empty_copy(&app, importing);
    assert_eq!(app.screen().count("id:vod-empty-action").unwrap(), 0);
    if tv {
        // Nothing to focus where the titles would be: Right from the
        // categories reaches Search, whose OK opens its field; closing it
        // keeps the remote there, and Left returns to the categories.
        step(app.press_key("right"));
        step(app.press_key("enter"));
        step(app.wait_for("id:vod-search"));
        step(app.back());
        step(app.wait_for_gone("id:vod-search", Duration::from_secs(2)));
        step(app.press_key("left"));
    }
    step(app.wait_outside(
        "provider is holding the movie list",
        crate::headless::IMPORT,
        || provider.lock().unwrap().held_movie_request,
    ));
    drop(held);
    provider.release_hold();
    step(app.wait_for_import("text:Generated Aurora"));
    step(app.wait_for_gone("id:vod-empty", Duration::from_secs(2)));
    if tablet {
        step(app.press("id:vod-title >> text:/Generated Aurora/"));
        if mounts_lab_slots() && std::env::var_os("PATINA_VOD_DETAIL_NATIVE").is_none() {
            step(app.wait_for("id:tsx-vod-detail >> id:vod-action-play"));
            step(app.wait_for_gone("id:vod-detail-actions-native", Duration::from_secs(5)));
        } else {
            step(app.wait_for("id:vod-detail-actions-native >> text:Play"));
            step(app.wait_for_gone("id:vod-pilot-actions", Duration::from_secs(5)));
        }
        step(app.wait_for_gone(&browse_text("heading"), Duration::from_secs(5)));
    } else if !tv {
        // Right from the categories enters the titles; Up from the first
        // title reaches Search; OK opens its field.
        step(app.press_key("right"));
        step(app.press_key("up"));
        step(app.press_key("enter"));
        step(app.wait_for("id:vod-search"));
        step(app.type_text("id:vod-search", "generated nothing"));
        let no_titles = "text:No titles found.";
        step(app.wait_for(no_titles));
        assert_empty_copy(&app, no_titles);
        assert_eq!(app.screen().count("id:vod-empty-action").unwrap(), 0);
    }
}

#[test]
fn tv_remote_retries_a_failed_import_and_refreshes_an_empty_one() {
    let Some(home) = isolated!() else { return };
    failed_then_empty(home, nsh_core::platform::Idiom::Tv);
}

#[test]
fn desktop_retries_a_failed_import_and_refreshes_an_empty_one() {
    let Some(home) = isolated!() else { return };
    failed_then_empty(home, nsh_core::platform::Idiom::Desktop);
}

#[test]
fn tablet_vod_browse_survives_resize_and_opens_details() {
    let Some(home) = isolated!() else { return };
    failed_then_empty(home, nsh_core::platform::Idiom::Pad);
}

/// A provider whose movie list fails while its live channels import: the
/// refresh keeps the channels, and Movies offers Retry, not an empty list.
#[test]
fn a_movie_list_that_failed_offers_retry_not_an_empty_catalog() {
    let Some(home) = isolated!() else { return };
    let provider = provider(false, true);
    provider.lock().unwrap().failing_movies = true;
    let base = provider_server(provider.clone());
    provider_playlist(&home, &base, true);
    let mut app = Headless::start_controlled(engine(nsh_core::platform::Idiom::Desktop)).unwrap();
    step(app.wait_for_within("text:Generated group", Duration::from_secs(20)));
    open_movies(&mut app);
    empty_action(&mut app, false, "Refresh now");
    step(app.wait_for_import("text:Last refresh failed: the server turned the request down"));
    assert_eq!(app.screen().count(EMPTY_MOVIES).unwrap(), 0);
    assert!(app.screen().count("text:Generated live").unwrap() > 0);
    provider.lock().unwrap().failing_movies = false;
    empty_action(&mut app, false, "Retry");
    step(app.wait_for_import("text:Generated Aurora"));
}

/// The catalog reads every enabled playlist, so its empty state does too:
/// an M3U playlist on screen does not hide another playlist's import switch.
#[test]
fn the_empty_state_covers_every_playlist_the_catalog_reads() {
    let Some(home) = isolated!() else { return };
    let base = provider_server(provider(false, true));
    let (path, _) = provider_playlist(&home, &base, false);
    let mut store = crate::isolated::open_database(&path).unwrap();
    let m3u = home.path().join("generated.m3u");
    let text = "#EXTM3U\n#EXTINF:-1 group-title=\"Generated local\",Generated local live\nhttps://example.test/local.ts\n";
    std::fs::write(&m3u, text).unwrap();
    let local = store
        .add_source(&Source {
            name: "Generated file playlist".into(),
            config: SourceConfig::M3u(iptv_providers::model::M3uSourceConfig {
                location: iptv_providers::SecretUrl::new(m3u.to_string_lossy()),
                user_agent: None,
                referrer: None,
                origin: None,
            }),
        })
        .unwrap();
    let parsed = iptv_providers::m3u::parse_m3u(text);
    store
        .replace_catalog(local, &parsed.groups, &parsed.channels.items, &[], &[])
        .unwrap();
    store
        .set_source_policy(
            local,
            iptv_store_sqlite::SourcePolicy {
                refresh_on_start: false,
                ..Default::default()
            },
        )
        .unwrap();
    store.set_active_source(local).unwrap();
    store.set_all_playlists(false).unwrap();
    drop(store);
    let mut app = Headless::start_controlled(crate::headless::settings_config(engine(
        nsh_core::platform::Idiom::Desktop,
    )))
    .unwrap();
    step(app.wait_for_within("text:/^Generated local live/", Duration::from_secs(20)));
    // The M3U playlist alone on screen, from its Settings → Playlists row.
    step(app.open_playlist_actions("Generated file playlist"));
    step(app.wait_for("text:Show this playlist"));
    step(app.press("text:Show this playlist"));
    // Settings closes on the combined guide, which lists the M3U channel
    // too; if the playlist was already active, close Settings before using the
    // navigation rail.
    if app
        .screen()
        .matches("id:settings-content >> role:button[Close]")
        .unwrap()
    {
        step(app.press("id:settings-content >> role:button[Close]"));
    }
    step(app.wait_for_gone("text:/^Generated live/", Duration::from_secs(20)));
    step(app.wait_for("text:Generated local live"));
    assert_eq!(
        app.screen().count("text:/^Generated live/").unwrap(),
        0,
        "the M3U playlist alone is on screen"
    );
    open_movies(&mut app);
    step(app.wait_for("text:Movie and series imports are off for this playlist."));
    step(app.wait_for("id:vod-empty >> label:Playlist settings"));
    assert_eq!(app.screen().count(M3U_ONLY).unwrap(), 0);
}

/// Combined playlists: one Retry imports both failed playlists again. The
/// first is now empty and the second, still failing, takes the screen. The
/// remote leaves the action rather than retrying a playlist it was not shown.
#[test]
fn tv_remote_never_moves_onto_another_playlists_action() {
    let Some(home) = isolated!() else { return };
    let first = provider(false, false);
    let second = provider(true, false);
    let (path, a) = provider_playlist(&home, &provider_server(first), true);
    let mut store = crate::isolated::open_database(&path).unwrap();
    let b = store
        .add_source(&Source {
            name: "Generated second".into(),
            config: SourceConfig::Xtream(XtreamCredentials {
                server_url: provider_server(second.clone()),
                username: Secret::new("generated-user"),
                password: Secret::new("generated-pass"),
                user_agent: None,
            }),
        })
        .unwrap();
    store
        .set_source_policy(
            b,
            iptv_store_sqlite::SourcePolicy {
                refresh_on_start: false,
                ..Default::default()
            },
        )
        .unwrap();
    use iptv_library::ImportErrorKind;
    store
        .record_import_failure(a, ImportErrorKind::Network)
        .unwrap();
    store
        .record_import_failure(b, ImportErrorKind::HttpStatus)
        .unwrap();
    store.set_all_playlists(true).unwrap();
    drop(store);
    let mut app = Headless::start_controlled(engine(nsh_core::platform::Idiom::Tv)).unwrap();
    // The combined guide's channel, not its groups column (see `discover`).
    step(app.wait_for_within(
        "id:guide-row >> text:Generated live",
        Duration::from_secs(20),
    ));
    open_movies(&mut app);
    step(app.wait_for_import("text:Last refresh failed: no answer from the server"));
    let before = second.lock().unwrap().requests;
    empty_action(&mut app, true, "Retry");
    step(app.wait_for_import("text:Last refresh failed: the server turned the request down"));
    assert!(
        second.lock().unwrap().requests > before,
        "one Retry asks the second failed playlist too"
    );
    step(app.wait_until(
        "second playlist Retry is visible without remote focus",
        Duration::from_secs(5),
        |screen| {
            screen
                .matches("id:vod-empty >> label:Retry")
                .unwrap_or(false)
                && screen
                    .accessibility_state("id:vod-empty-action")
                    .is_ok_and(|state| !state.selected)
        },
    ));
    let asked = second.lock().unwrap().requests;
    let dispatched = iptv_app::watch_playback_continuation(
        0,
        iptv_app::PlaybackContinuation::VodRefreshDispatched { source: b.0 },
    );
    // OK where the remote now is (the categories) moves focus onto the
    // second playlist's Retry without dispatching it.
    step(app.press_key("enter"));
    step(app.wait_until(
        "first OK moves remote focus onto the second playlist's Retry",
        Duration::from_secs(5),
        |screen| {
            screen
                .matches("id:vod-empty >> label:Retry")
                .unwrap_or(false)
                && screen
                    .accessibility_state("id:vod-empty-action")
                    .is_ok_and(|state| state.selected)
        },
    ));
    assert!(
        !dispatched.load(Ordering::Acquire),
        "moving focus dispatched the second playlist's Retry"
    );
    assert_eq!(
        second.lock().unwrap().requests,
        asked,
        "the second playlist"
    );
    // Reached again, the second playlist's Retry runs.
    step(app.press_key("enter"));
    step(
        app.wait_outside("second playlist retried", Duration::from_secs(10), || {
            dispatched.load(Ordering::Acquire) && second.lock().unwrap().requests > asked
        }),
    );
}

/// With the movie and series import off, the empty screen opens that
/// playlist's actions at the import switch. Nothing switches it on by
/// itself; once the viewer does and refreshes, the movie arrives.
#[test]
fn an_import_switched_off_opens_that_playlists_import_switch() {
    let Some(home) = isolated!() else { return };
    let base = provider_server(provider(false, true));
    provider_playlist(&home, &base, false);
    let mut app = Headless::start_controlled(engine(nsh_core::platform::Idiom::Desktop)).unwrap();
    step(app.wait_for_within("text:Generated group", Duration::from_secs(20)));
    open_movies(&mut app);
    step(app.wait_for("text:Movie and series imports are off for this playlist."));
    empty_action(&mut app, false, "Playlist settings");
    step(app.wait_for_gone("id:vod-screen", Duration::from_secs(2)));
    step(app.wait_for("text:Movies and series: No"));
    step(app.press("text:Movies and series: No"));
    step(app.wait_for("text:Movies and series: Yes"));
    step(app.press("text:Refresh now"));
    step(app.wait_for_import("text:Generated provider"));
    step(app.back());
    step(app.wait_for_gone("text:Generated provider", Duration::from_secs(5)));
    open_movies(&mut app);
    step(app.wait_for_import("text:Generated Aurora"));
}

/// Keep peer browse headers mounted while the main detail changes, then open
/// the same typed detail renderer in a peer and exercise its independent mount.
#[test]
fn mixed_vod_detail_header_preserves_native_fallback_and_updates_in_mounted_tsx_lab_slot() {
    let Some(home) = isolated!() else { return };
    let base = provider_server_with_series(provider(false, true), true);
    seed_screen_catalog(&home, &base, false);
    let config = engine(nsh_core::platform::Idiom::Desktop);
    #[cfg(feature = "mixed-pilot")]
    let (config, mounted_tsx) = {
        let mut config = config;
        let mounted = crate::headless::mount_mixed_bundle(&mut config);
        let lab = std::env::var_os("PATINA_LAB_SLOTS").is_some();
        assert!(!lab || mounted, "Lab requires a mounted bundle");
        (
            config,
            mounted && lab && std::env::var_os("PATINA_VOD_DETAIL_NATIVE").is_none(),
        )
    };
    #[cfg(not(feature = "mixed-pilot"))]
    let mounted_tsx = false;

    let mut app = Headless::start_controlled(config).unwrap();
    let host_presses = crate::recorded::Recorded::<HashMap<NodeId, bool>>::default();
    if mounted_tsx {
        let observed = host_presses.clone();
        app.observe(move |_, batch| {
            observed.record(|presses| {
                for item in &batch.items {
                    match item {
                        MountItem::Create { id, .. } => {
                            presses.insert(*id, false);
                        }
                        MountItem::Events { id, events } => {
                            presses.insert(*id, events.contains(EventKind::Press));
                        }
                        MountItem::Delete { id } => {
                            presses.remove(id);
                        }
                        _ => {}
                    }
                }
            });
        });
    }
    step(app.wait_for_within(
        "id:guide-row >> text:Generated live",
        Duration::from_secs(20),
    ));
    // Open peers from their native guides, then keep their browse headers
    // mounted while the main window moves through two details screens.
    for id in 1..iptv_core::multiview::MAX_SURFACES {
        step(app.press_key("mod+n"));
        step(app.wait_for(&format!("id:auxiliary-player-{id} >> id:guide-ui")));
    }
    let mounted_browse = expects_mixed_browse();
    let heading = browse_text("heading");
    let mut peer_headings = Vec::new();
    for id in 1..iptv_core::multiview::MAX_SURFACES {
        let window = format!("id:auxiliary-player-{id}");
        crate::desktop_workflows::open_window_rail_item(&mut app, &window, "Movies");
        let selector = format!("{window} >> {heading}");
        step(app.wait_for(&selector));
        let node = app.screen().id(&selector).unwrap();
        let category = format!("{window} >> id:vod-browse-heading >> text:All movies");
        assert_eq!(app.screen().count(&category).unwrap(), 1);
        assert_eq!(app.screen().id(&category), Ok(node));
        peer_headings.push((node, selector));
    }
    let main = "id:app-ui";
    crate::desktop_workflows::open_window_rail_item(&mut app, main, "Movies");
    let main_heading = format!("{main} >> {heading}");
    let native_detail = format!("{main} >> id:vod-detail-info-native");
    let native_actions = format!("{main} >> id:vod-detail-actions-native");
    step(app.wait_for(&main_heading));
    let aurora = format!("{main} >> id:vod-title >> text:/Generated Aurora/");
    let beacon = format!("{main} >> id:vod-title >> text:/Generated Beacon/");
    step(app.wait_for(&aurora));
    let verify_browse = |app: &mut Headless| {
        if mounted_browse {
            step(app.wait_for(&format!("{main} >> id:tsx-vod-browse-source")));
            step(app.wait_for(&format!("{main} >> id:tsx-vod-browse-nav")));
            step(app.wait_for(&format!("{main} >> id:tsx-vod-browse-tools")));
            step(app.wait_for("id:auxiliary-player-1 >> id:tsx-vod-browse-nav"));
            step(app.wait_for("id:auxiliary-player-1 >> id:tsx-vod-browse-tools"));
            step(app.wait_for(&format!(
                "{main} >> id:tsx-vod-browse-tools >> label:Sort · Name"
            )));
            step(app.press(&format!("{main} >> id:vod-tool-sort")));
            step(app.wait_for(&format!(
                "{main} >> id:tsx-vod-browse-tools >> label:Sort · Recently added"
            )));
            assert!(
                app.screen()
                    .matches(
                        "id:auxiliary-player-1 >> id:tsx-vod-browse-tools >> label:Sort · Name"
                    )
                    .unwrap(),
                "sorting main VOD browse must not mutate peer surface 1 sort tool"
            );
        } else {
            assert_eq!(app.screen().count("id:tsx-vod-browse-nav").unwrap(), 0);
            assert_eq!(app.screen().count("id:tsx-vod-browse-tools").unwrap(), 0);
        }
    };
    if let Ok(design) = std::env::var("PATINA_TEST_SURFACE") {
        let selector = format!("{main} >> id:{design}-movies");
        step(app.wait_for(&selector));
        step(app.press(&selector));
    } else {
        step(app.press(&aurora));
    }
    step(app.wait_for_gone(&main_heading, Duration::from_secs(5)));

    if mounted_tsx {
        step(app.wait_for("id:tsx-vod-detail >> id:vod-pilot-detail-header"));
        step(app.wait_for("id:tsx-vod-detail >> id:vod-pilot-title"));
        step(app.wait_for("id:vod-pilot-detail-header >> text:Generated Aurora"));
        step(app.wait_for("id:vod-pilot-detail-header >> text:/8\\.4/"));
        step(app.wait_for("id:vod-pilot-actions >> id:vod-action-play"));
        step(app.wait_for("id:vod-pilot-actions >> id:vod-action-restart"));
        step(app.wait_for("id:vod-pilot-actions >> id:vod-action-block"));
        assert_eq!(
            app.screen().count(&native_detail).unwrap(),
            0,
            "native detail info must not render alongside mounted TSX lab slot"
        );
        assert_eq!(
            app.screen().count(&native_actions).unwrap(),
            0,
            "native detail actions must not render alongside mounted TSX lab slot"
        );

        // Press a real mounted TSX detail button and verify it routes through
        // VodPilot.send -> native VodStore::toggle_block() -> Rust parental
        // policy prompt ("Choose a new PIN") while keeping focus/selection.
        step(app.wait_for("id:vod-pilot-actions >> text:Block content"));
        let play = "id:vod-pilot-actions >> id:vod-action-play";
        // Headless presses also honor accessibilityState.disabled. Check
        // the Press event NSH mounts on whichever node renders this action.
        host_presses.wait_with_screen(
            &mut app,
            "the available VOD button mounts its native Press event",
            Duration::from_secs(5),
            |screen, presses| {
                screen
                    .id(play)
                    .is_ok_and(|id| presses.get(&id) == Some(&true))
            },
        );
        step(app.press("id:vod-action-block"));
        step(app.wait_for("text:Choose a new PIN"));
        step(app.wait_until(
            "the covered Play button reports disabled",
            Duration::from_secs(5),
            |screen| {
                screen
                    .accessibility_state(play)
                    .is_ok_and(|state| state.disabled)
            },
        ));
        assert_eq!(
            app.screen().press_target(play).unwrap(),
            None,
            "the covered VOD action still advertises a press target"
        );
        host_presses.wait_with_screen(
            &mut app,
            "the covered VOD button unmounts its native Press event",
            Duration::from_secs(5),
            |screen, presses| {
                screen
                    .id(play)
                    .is_ok_and(|id| presses.get(&id) == Some(&false))
            },
        );
        step(app.back());
        step(app.wait_for_gone("text:Choose a new PIN", Duration::from_secs(5)));
        host_presses.wait_with_screen(
            &mut app,
            "the uncovered VOD button remounts its native Press event",
            Duration::from_secs(5),
            |screen, presses| {
                screen
                    .press_target(play)
                    .is_ok_and(|target| target.is_some_and(|id| presses.get(&id) == Some(&true)))
            },
        );

        step(app.back());
        step(app.wait_for_gone("id:vod-pilot-detail-header", Duration::from_secs(5)));
        step(app.wait_for(&main_heading));
        step(app.wait_for(&beacon));
        let grid = format!("{main} >> id:vod-poster-grid");
        let browse_node = app.screen().id(&main_heading).unwrap();
        let grid_node = app.screen().id(&grid).unwrap();
        step(app.press_key("right"));
        step(app.wait_for(&format!(
            "{main} >> id:vod-focused-metadata >> text:Generated Beacon"
        )));
        assert_eq!(app.screen().id(&main_heading).unwrap(), browse_node);
        assert_eq!(app.screen().id(&grid).unwrap(), grid_node);
        step(app.press(&format!("{main} >> id:vod-browse-heading")));
        step(app.wait_for(&format!("{main} >> id:vod-category")));
        verify_browse(&mut app);
        step(app.press(&beacon));
        step(app.wait_for_gone(&main_heading, Duration::from_secs(5)));
        step(app.wait_for("id:tsx-vod-detail >> id:vod-pilot-detail-header"));
        step(app.wait_for("id:vod-pilot-detail-header >> text:Generated Beacon"));
        step(app.wait_for("id:vod-pilot-detail-header >> text:/7\\.6/"));
        assert_eq!(
            app.screen().count(&native_detail).unwrap(),
            0,
            "native detail info must remain hidden after switching VOD titles"
        );
        assert_eq!(
            app.screen().count(&native_actions).unwrap(),
            0,
            "native detail actions must remain hidden after switching VOD titles"
        );
    } else {
        step(app.wait_for(&format!("{native_detail} >> text:Generated Aurora")));
        step(app.wait_for(&format!("{native_actions} >> text:Play")));
        step(app.press(&format!("{native_actions} >> text:Block content")));
        step(app.wait_for("text:Choose a new PIN"));
        step(app.back());
        step(app.wait_for_gone("text:Choose a new PIN", Duration::from_secs(5)));
        step(app.wait_for(&format!("{native_actions} >> text:Play")));
        assert_eq!(
            app.screen().count("id:vod-pilot-detail-header").unwrap(),
            0,
            "TSX pilot header must not render in default native mode"
        );
        assert_eq!(
            app.screen().count("id:vod-pilot-actions").unwrap(),
            0,
            "TSX pilot actions must not render in default native mode"
        );
        step(app.back());
        step(app.wait_for(&main_heading));
        step(app.wait_for(&beacon));
        step(app.press(&format!("{main} >> id:vod-browse-heading")));
        step(app.wait_for(&format!("{main} >> id:vod-category")));
        verify_browse(&mut app);
        step(app.press(&beacon));
        step(app.wait_for_gone(&main_heading, Duration::from_secs(5)));
        step(app.wait_for(&format!("{native_detail} >> text:Generated Beacon")));
        assert_eq!(
            app.screen().count("id:vod-pilot-detail-header").unwrap(),
            0,
            "TSX pilot header must stay absent after switching titles in native mode"
        );
    }

    for (node, selector) in peer_headings {
        assert_eq!(app.screen().id(&selector).unwrap(), node);
    }

    let peer = "id:auxiliary-player-1";
    if mounted_browse {
        step(app.press(&format!(
            "{peer} >> id:tsx-vod-browse-nav >> role:tab[Shows]"
        )));
        step(app.wait_for(&format!(
            "{peer} >> id:vod-browse-heading >> text:All shows"
        )));
        step(app.press(&format!(
            "{peer} >> id:tsx-vod-browse-nav >> role:tab[Movies]"
        )));
        step(app.wait_for(&format!(
            "{peer} >> id:vod-browse-heading >> text:All movies"
        )));
    }
    let detail_title = |window: &str, title: &str| {
        let header = if mounted_tsx {
            "id:tsx-vod-detail >> id:vod-pilot-detail-header"
        } else {
            "id:vod-detail-info-native"
        };
        format!("{window} >> {header} >> text:{title}")
    };
    let open_peer_title = |app: &mut Headless, window: &str| {
        let title = format!("{window} >> id:vod-title >> text:/Generated Aurora/");
        step(app.wait_for(&title));
        step(app.press(&title));
        step(app.wait_for(&detail_title(window, "Generated Aurora")));
        let native = format!("{window} >> id:vod-detail-actions-native");
        if mounted_tsx {
            step(app.wait_for(&format!(
                "{window} >> id:tsx-vod-detail >> id:vod-action-block"
            )));
            assert_eq!(app.screen().count(&native).unwrap(), 0);
        } else {
            step(app.wait_for(&format!("{native} >> text:Play")));
            assert_eq!(
                app.screen()
                    .count(&format!("{window} >> id:tsx-vod-detail"))
                    .unwrap(),
                0
            );
        }
    };
    let main_title = detail_title(main, "Generated Beacon");
    let main_node = app.screen().id(&main_title).unwrap();
    open_peer_title(&mut app, peer);
    assert_eq!(app.screen().id(&main_title).unwrap(), main_node);
    let peer_block = |window: &str| {
        let control = if mounted_tsx {
            "id:vod-action-block"
        } else {
            "role:button[Block content]"
        };
        format!("{window} >> {control}")
    };
    let replay = std::env::var_os("PATINA_VOD_REPLAY").is_some();
    assert!(
        !replay || mounted_tsx,
        "VOD replay requires mounted Lab bundle"
    );
    let replay_action = |app: &mut Headless, window: &str, count: usize| {
        step(app.press(&format!("{window} >> id:replay-vod-action")));
        step(app.wait_for(&format!("{window} >> text:VOD replay complete {count}")));
        assert_eq!(app.screen().count("text:Choose a new PIN").unwrap(), 0);
    };
    if replay {
        step(app.press(&format!("{peer} >> id:save-vod-action")));
        step(app.wait_for(&format!("{peer} >> text:Saved VOD action 1")));
    }
    step(app.press(&peer_block(peer)));
    let peer_pin = format!("{peer} >> id:parental-layer >> text:Choose a new PIN");
    step(app.wait_for(&peer_pin));
    step(app.press(&format!("{peer} >> id:parental-cancel")));
    step(app.wait_for_gone(&peer_pin, Duration::from_secs(5)));
    step(app.wait_for(&peer_block(peer)));
    if replay {
        // The captured action was retired by the cover even though this detail
        // is still mounted and displays the same title and action label.
        replay_action(&mut app, peer, 1);
        step(app.press(&format!("{peer} >> id:save-vod-action")));
        step(app.wait_for(&format!("{peer} >> text:Saved VOD action 2")));
    }
    step(app.press_window_close("player-window-1"));
    step(app.wait_for_gone(peer, Duration::from_secs(5)));
    if replay {
        replay_action(&mut app, main, 2);
    }
    step(app.press_key("mod+n"));
    let replacement = "id:auxiliary-player-4";
    step(app.wait_for(&format!("{replacement} >> id:guide-ui")));
    crate::desktop_workflows::open_window_rail_item(&mut app, replacement, "Movies");
    open_peer_title(&mut app, replacement);
    if replay {
        // Same item, same surface, fresh mount. An old command must remain inert.
        replay_action(&mut app, replacement, 3);
    }
    step(app.press(&peer_block(replacement)));
    let replacement_pin = format!("{replacement} >> id:parental-layer >> text:Choose a new PIN");
    step(app.wait_for(&replacement_pin));
    step(app.press(&format!("{replacement} >> id:parental-cancel")));
    step(app.wait_for_gone(&replacement_pin, Duration::from_secs(5)));
    step(app.wait_for(&peer_block(replacement)));
    assert_eq!(app.screen().id(&main_title).unwrap(), main_node);

    // The typed season control stays with the existing native virtualized list.
    let close = format!("{replacement} >> id:vod-screen >> label:Close");
    step(app.press(&close));
    step(app.wait_for(&format!("{replacement} >> id:vod-title")));
    step(app.press(&close));
    step(app.wait_for_gone(
        &format!("{replacement} >> id:vod-screen"),
        Duration::from_secs(5),
    ));
    crate::desktop_workflows::open_window_rail_item(&mut app, replacement, "Shows");
    if let Ok(design) = std::env::var("PATINA_TEST_SURFACE") {
        let selector = format!("{replacement} >> id:{design}-shows");
        step(app.wait_for(&selector));
        step(app.press(&selector));
    } else {
        step(app.press(&format!(
            "{replacement} >> id:vod-title >> text:/Generated Voyage/"
        )));
    }
    let season = if mounted_tsx {
        "id:vod-season"
    } else {
        "role:button[Season 1]"
    };
    step(app.wait_for(&format!("{replacement} >> {season}")));
    step(app.wait_for(&format!(
        "{replacement} >> id:vod-episode >> text:/Generated First/"
    )));
    step(app.press(&format!("{replacement} >> {season}")));
    step(app.wait_for(&format!("{replacement} >> role:button[Season 2]")));
    step(app.wait_for(&format!(
        "{replacement} >> id:vod-episode >> text:/Generated Third/"
    )));
    assert_eq!(app.screen().id(&main_title).unwrap(), main_node);
}

fn seed_screen_catalog(home: &crate::isolated::Home, base: &str, paged: bool) {
    let (path, source) = provider_playlist(home, base, true);
    let mut store = crate::isolated::open_database(&path).unwrap();
    let live = iptv_providers::m3u::parse_m3u(
        "#EXTM3U\n#EXTINF:-1 group-title=\"Generated group\",Generated live\nhttps://example.test/live.ts\n",
    );
    let movies = iptv_providers::xtream::parse_vod_streams(&HttpResponse::ok(
        if paged {
            r#"[
              {"stream_id":10,"name":"Generated Aurora","added":"1700000200","container_extension":"mp4"},
              {"stream_id":11,"name":"Generated Beacon","added":"1700000100","container_extension":"mp4"},
              {"stream_id":12,"name":"Generated C","added":"1700000090","container_extension":"mp4"},
              {"stream_id":13,"name":"Generated D","added":"1700000080","container_extension":"mp4"},
              {"stream_id":14,"name":"Generated E","added":"1700000070","container_extension":"mp4"},
              {"stream_id":15,"name":"Generated F","added":"1700000060","container_extension":"mp4"},
              {"stream_id":16,"name":"Generated G","added":"1700000050","container_extension":"mp4"}
            ]"#
        } else {
            r#"[
            {"stream_id":10,"name":"Generated Aurora","added":"1700000200","rating":"8.4","container_extension":"mp4"},
            {"stream_id":11,"name":"Generated Beacon","added":"1700000100","rating":"7.6","container_extension":"mp4"}
        ]"#
        },
    ))
    .unwrap();
    let series = iptv_providers::xtream::parse_series_list(&HttpResponse::ok(
        r#"[{"series_id":19,"name":"Generated Voyage","last_modified":"1700000200"}]"#,
    ))
    .unwrap();
    store
        .replace_catalog(
            source,
            &live.groups,
            &live.channels.items,
            &movies.items,
            &series.items,
        )
        .unwrap();
    drop(store);
}

#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_collection_pages_and_opens_movie_and_series_details() {
    let view = std::env::var("PATINA_TEST_VIEW");
    let Ok(design) = view
        .clone()
        .or_else(|_| std::env::var("PATINA_TEST_COLLECTION"))
    else {
        return;
    };
    let Some(home) = isolated!() else { return };
    let base = provider_server_with_series(provider(false, true), true);
    seed_screen_catalog(&home, &base, true);
    let mut config = engine(nsh_core::platform::Idiom::Desktop);
    assert!(crate::headless::mount_mixed_bundle(&mut config));
    let mut app = Headless::start_controlled(config).unwrap();
    let initial = if view.is_ok() {
        format!("id:{design}-guide-0 >> text:/^Generated live/")
    } else {
        "id:guide-row >> text:Generated live".into()
    };
    step(app.wait_for_within(&initial, Duration::from_secs(20)));
    let main = "id:app-ui";
    step(app.press_key("mod+n"));
    let peer = "id:auxiliary-player-1";
    step(app.wait_for(&format!("{peer} >> id:guide-ui")));
    crate::desktop_workflows::open_window_rail_item(&mut app, main, "Movies");
    let grid = format!("{main} >> id:vod-poster-grid");
    let shelf = format!("{main} >> id:{design}-movies");
    let first = format!("{main} >> id:{design}-movies-0");
    step(app.wait_for(&format!("{first} >> text:Generated Aurora")));
    assert_eq!(app.screen().count(&grid).unwrap(), 0);
    if view.is_ok() {
        assert_eq!(
            app.screen()
                .count(&format!("{main} >> id:tsx-vod-browse-tools"))
                .unwrap(),
            0
        );
    }
    step(app.press(&format!("{main} >> id:{design}-movies-next")));
    step(app.wait_for(&format!("{first} >> text:Generated G")));
    step(app.press(&format!("{main} >> id:{design}-movies-previous")));
    step(app.wait_for(&format!("{first} >> text:Generated Aurora")));
    step(app.press(&first));
    let close = if view.is_ok() {
        step(app.wait_for(&format!(
            "{main} >> id:{design}-movies-detail >> text:Generated Aurora"
        )));
        assert_eq!(
            app.screen()
                .count(&format!("{main} >> id:vod-pilot-detail-header"))
                .unwrap(),
            0
        );
        format!("{main} >> id:{design}-movies-close")
    } else {
        step(app.wait_for(&format!(
            "{main} >> id:vod-pilot-detail-header >> text:Generated Aurora"
        )));
        format!("{main} >> id:vod-screen >> label:Close")
    };
    step(app.press(&close));
    step(app.wait_for(&shelf));
    crate::desktop_workflows::open_window_rail_item(&mut app, peer, "Shows");
    let show = format!("{peer} >> id:{design}-shows-0");
    step(app.wait_for(&format!("{show} >> text:Generated Voyage")));
    step(app.press(&show));
    if view.is_ok() {
        let episode = format!("{peer} >> id:{design}-shows-episode-0");
        step(app.wait_for(&format!("{episode} >> text:/Generated First/")));
        step(app.press(&format!("{peer} >> id:{design}-shows-season-1")));
        step(app.wait_for(&format!("{episode} >> text:/Generated Third/")));
    } else {
        step(app.wait_for(&format!("{peer} >> id:vod-season")));
    }
    assert_eq!(app.screen().count(&shelf).unwrap(), 1);
}
