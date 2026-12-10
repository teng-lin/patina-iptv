//! Native Sports navigation, admission and player publication on a local lineup.

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use iptv_providers::SecretUrl;
use iptv_settings::{Settings, Value};
use iptv_store_sqlite::GuideSource;
use nsh_core::{MountItem, Size, platform::Idiom, prelude::px};
use serde_json::json;

use crate::{
    Headless,
    browse_fixture::open_rail_item,
    isolated::{Home, open_database},
    personalization::{Fixture, launch_playlist, loaded_stream, step},
    sports_ui::{has_text, wait_text},
    support::Server,
};

const WAIT: Duration = Duration::from_secs(10);
const DELAY: Duration = Duration::from_millis(250);
const CURRENT_GAME: &str = "Northport – Lake City";
const OTHER_GAME: &str = "Northport – Summit";

fn launch(home: Home, server: &Server, archive: bool) -> Fixture {
    let guide = home.path().join("sports.xml");
    std::fs::write(
        &guide,
        iptv_app::generated_sports_guide(crate::support::now()),
    )
    .unwrap();
    let catchup = if archive {
        " catchup=\"shift\" catchup-days=\"2\""
    } else {
        ""
    };
    let playlist = format!(
        "#EXTM3U\n\
         #EXTINF:-1 tvg-id=\"a\" group-title=\"Generated\",Local A\n{}\n\
         #EXTINF:-1 tvg-id=\"b\" group-title=\"Generated\"{catchup},Local B\n{}\n\
         #EXTINF:-1 tvg-id=\"c\" group-title=\"Generated\",Local C\n{}\n",
        server.url("/a.m3u8"),
        server.url("/b.m3u8"),
        server.url("/c.m3u8"),
    );
    let mut settings = Settings::new();
    for (key, value) in [
        ("general.resume_last_channel", Value::Bool(false)),
        ("guide.autoplay", Value::Bool(false)),
        ("guide.switch_delay", Value::ms(DELAY.as_millis() as i64)),
        ("epg.update", Value::choice("on_request")),
    ] {
        settings.set(key, value).unwrap();
    }
    let mut fixture = launch_playlist(
        home,
        settings,
        true,
        &playlist,
        |path, source| {
            let mut store = open_database(path).unwrap();
            store
                .set_guide_sources(
                    source,
                    &[GuideSource {
                        feed: iptv_epg::FeedId(408),
                        provider_index: None,
                        url: SecretUrl::new(guide.to_string_lossy()),
                        name: Some("Generated Sports guide".into()),
                        enabled: true,
                        shift_minutes: 0,
                    }],
                )
                .unwrap();
        },
        |config| config.environment.idiom = Idiom::Tv,
        |_| {},
    );
    step(fixture.app.wait_for_within("text:Generated live", WAIT));
    fixture
}

fn select(app: &mut Headless) {
    step(app.press_key("enter"));
    step(app.run_for(DELAY));
}

fn wait_open(app: &mut Headless, before: u64) {
    step(
        app.wait_outside("native player publishes a new source", WAIT, || {
            iptv_app::player_opens(0) > before
        }),
    );
    crate::cov_data_player::send(app, "state", json!({ "state": "ready" }));
}

#[test]
fn portrait_touch_opens_game_details_and_only_explicit_watch_starts_playback() {
    fn here() {}
    let Some(home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[("PATINA_SPORTS_HUB", "1")],
    ) else {
        return;
    };
    let server = streams();
    let mut fixture = launch(home, &server, false);
    let app = &mut fixture.app;
    step(app.set_viewport(Size::new(px(390.0), px(740.0))));
    let surface = crate::vod_library::player(app);
    let requests = iptv_app::main_tune_requests();
    let before = iptv_app::player_opens(0);
    let entry = "id:guide-sports-entry";
    step(app.wait_for(entry));
    step(app.press(entry));
    let game = "id:sports-agenda-events >> role:button[Northport – Lake City]";
    step(app.wait_for(game));
    step(app.press(game));
    wait_text(app, "sports-details-title", CURRENT_GAME);
    assert_eq!(iptv_app::main_tune_requests(), requests);

    let watch = "id:sports-details >> role:button[Watch on Local feed 1]";
    step(app.wait_for(watch));
    step(app.press(watch));
    step(app.run_for(DELAY));
    wait_open(app, before);
    assert_eq!(iptv_app::main_tune_requests(), requests + 1);
    assert!(app.screen().accessibility_state(game).unwrap().selected);
    assert_eq!(crate::vod_library::player(app), surface);

    step(app.press("id:sports-corner-back"));
    step(app.wait_for_gone("id:sports-screen", WAIT));
    let sports = "id:navigation-rail >> role:tab[Sports]";
    step(app.wait_for(sports));
    assert!(app.screen().accessibility_state(sports).unwrap().selected);
    assert!(
        !app.screen()
            .accessibility_state("id:navigation-rail >> role:tab[Live TV]")
            .unwrap()
            .selected
    );
    assert_eq!(crate::vod_library::player(app), surface);
    step(app.press_key("enter"));
    step(app.wait_for(game));
}

#[test]
fn library_search_returns_to_live_tv_after_opening_a_sports_result() {
    fn here() {}
    let Some(home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[("PATINA_SPORTS_HUB", "1")],
    ) else {
        return;
    };
    let server = streams();
    let mut fixture = launch(home, &server, false);
    let app = &mut fixture.app;
    open_rail_item(app, "Search");
    step(app.type_text("id:search-field", "Northport"));
    step(app.run_for(DELAY));
    let sports_tab = "id:search-screen >> role:tab[/Sports/]";
    step(app.wait_for(sports_tab));
    step(app.press(sports_tab));
    let result = "id:search-screen >> role:button[Northport – Lake City]";
    step(app.wait_for(result));
    step(app.press(result));
    wait_text(app, "sports-details-title", CURRENT_GAME);

    step(app.press_key("escape"));
    step(app.wait_for(result));
    assert!(app.screen().accessibility_state(result).unwrap().selected);
    step(app.press("id:search-screen >> role:button[Close]"));
    step(app.wait_for_gone("id:search-screen", WAIT));
    step(app.wait_for_gone("id:sports-screen", WAIT));
    step(app.wait_for("text:Generated live"));
}

#[test]
fn watching_a_verified_airing_previews_then_promotes_and_back_restores_the_game() {
    fn here() {}
    let Some(home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[("PATINA_SPORTS_HUB", "1")],
    ) else {
        return;
    };
    let server = streams();
    let mut fixture = launch(home, &server, false);
    let app = &mut fixture.app;
    let surface = crate::vod_library::player(app);
    let initial = iptv_app::player_opens(0);
    step(app.press_key("right"));
    select(app);
    wait_open(app, initial);
    let ordinary = iptv_app::player_opens(0);
    let requests = iptv_app::main_tune_requests();

    open_rail_item(app, "Sports");
    wait_text(app, "sports-focused-event", CURRENT_GAME);
    step(app.press_key("down"));
    step(app.press_key("right"));
    wait_text(app, "sports-focused-event", OTHER_GAME);
    step(app.run_for(DELAY));
    assert_eq!(iptv_app::main_tune_requests(), requests);
    assert_eq!(iptv_app::player_opens(0), ordinary);
    step(app.press_key("left"));
    wait_text(app, "sports-focused-event", CURRENT_GAME);

    select(app);
    wait_open(app, ordinary);
    let sports = iptv_app::player_opens(0);
    assert_eq!(iptv_app::main_tune_requests(), requests + 1);
    assert!(has_text(app.screen(), "sports-focused-event", CURRENT_GAME));
    assert_eq!(crate::vod_library::player(app), surface);

    step(app.press_key("enter"));
    step(app.wait_for_gone("id:sports-screen", WAIT));
    assert_eq!(iptv_app::player_opens(0), sports);
    // Back dismisses the standard playing panel before returning to browse.
    step(app.back());
    assert!(!app.screen().matches("id:sports-screen").unwrap());
    step(app.back());
    wait_text(app, "sports-focused-event", CURRENT_GAME);
    assert_eq!(iptv_app::player_opens(0), sports);
    assert_eq!(crate::vod_library::player(app), surface);
}

#[test]
fn back_cancels_an_explicit_sports_choice_during_the_switch_delay() {
    fn here() {}
    let Some(home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[("PATINA_SPORTS_HUB", "1")],
    ) else {
        return;
    };
    let server = streams();
    let mut fixture = launch(home, &server, false);
    let app = &mut fixture.app;
    let before = iptv_app::player_opens(0);
    step(app.press_key("right"));
    select(app);
    wait_open(app, before);
    let opens = iptv_app::player_opens(0);
    let requests = iptv_app::main_tune_requests();

    open_rail_item(app, "Sports");
    wait_text(app, "sports-focused-event", CURRENT_GAME);
    step(app.press_key("enter"));
    step(app.back());
    step(app.wait_for_gone("id:sports-screen", WAIT));
    step(app.run_for(DELAY));
    assert_eq!(iptv_app::main_tune_requests(), requests);
    assert_eq!(iptv_app::player_opens(0), opens);
    assert!(iptv_app::player_has_source(0));
}

#[test]
fn pending_transport_never_changes_the_playing_channel_before_publication() {
    fn here() {}
    let Some(home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[("PATINA_SPORTS_HUB", "1")],
    ) else {
        return;
    };
    let server = streams();
    let mut fixture = launch(home, &server, false);
    let app = &mut fixture.app;
    let initial = iptv_app::player_opens(0);
    step(app.press_key("right"));
    select(app);
    wait_open(app, initial);
    let opens = iptv_app::player_opens(0);
    let requests = iptv_app::main_tune_requests();

    open_rail_item(app, "Sports");
    wait_text(app, "sports-focused-event", CURRENT_GAME);
    let preparation = iptv_app::hold_source_preparation();
    let finished =
        iptv_app::watch_playback_continuation(0, iptv_app::PlaybackContinuation::LivePreparation);
    select(app);
    step(app.wait_outside(
        "the Sports selection is preparing its transport",
        WAIT,
        || preparation.wait_entered(Duration::ZERO),
    ));
    assert!(iptv_app::player_has_source(0));
    assert_eq!(iptv_app::player_opens(0), opens);

    step(app.back());
    step(app.wait_for_gone("id:sports-screen", WAIT));
    step(app.wait_for("id:guide-header-details >> text:Generated live"));
    drop(preparation);
    step(
        app.wait_outside("the canceled Sports preparation completed", WAIT, || {
            finished.load(std::sync::atomic::Ordering::Acquire)
        }),
    );
    assert_eq!(iptv_app::main_tune_requests(), requests);
    assert!(
        app.screen()
            .matches("id:guide-header-details >> text:Generated live")
            .unwrap()
    );
}

#[test]
fn a_new_sports_watch_replaces_pending_preparation_without_reopening_the_prior_channel() {
    fn here() {}
    let Some(home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[("PATINA_SPORTS_HUB", "1")],
    ) else {
        return;
    };
    let server = streams();
    let mut fixture = launch(home, &server, false);
    let app = &mut fixture.app;
    let before = iptv_app::player_opens(0);
    step(app.press_key("right"));
    select(app);
    wait_open(app, before);
    let opens = iptv_app::player_opens(0);
    let requests = iptv_app::main_tune_requests();

    open_rail_item(app, "Sports");
    wait_text(app, "sports-focused-event", CURRENT_GAME);
    let preparation = iptv_app::hold_source_preparation();
    select(app);
    step(
        app.wait_outside("the first Sports transport is preparing", WAIT, || {
            preparation.wait_entered(Duration::ZERO)
        }),
    );

    step(app.press_key("enter"));
    drop(preparation);
    step(app.run_for(DELAY));
    step(
        app.wait_outside("the succeeding Sports watch is admitted", WAIT, || {
            iptv_app::main_tune_requests() > requests
        }),
    );
    wait_open(app, opens);
    assert_eq!(iptv_app::main_tune_requests(), requests + 1);
    assert_eq!(iptv_app::player_opens(0), opens + 1);
    assert!(has_text(app.screen(), "sports-focused-event", CURRENT_GAME));
}

#[test]
fn a_committed_guide_change_rejects_a_prepared_sports_stream() {
    fn here() {}
    let Some(home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[("PATINA_SPORTS_HUB", "1")],
    ) else {
        return;
    };
    let server = streams();
    let mut fixture = launch(home, &server, false);
    let app = &mut fixture.app;
    let surface = crate::vod_library::player(app);
    let opened = Arc::new(Mutex::new(Vec::<String>::new()));
    let observed = opened.clone();
    app.observe(move |_, batch| {
        for item in &batch.items {
            if let MountItem::ComponentProps { id, props } = item
                && *id == surface
            {
                for (name, value) in props {
                    if name.as_ref() == "source"
                        && let Some(source) = value.as_ref().map(crate::support::upstream_source)
                        && let Some(url) = source["url"].as_str()
                    {
                        observed.lock().unwrap().push(url.to_owned());
                    }
                }
            }
        }
    });
    let prior_url = server.url("/a.m3u8");
    let initial = iptv_app::player_opens(0);
    step(app.press_key("right"));
    select(app);
    wait_open(app, initial);
    loaded_stream(app, &opened, &prior_url);
    let requests = iptv_app::main_tune_requests();

    open_rail_item(app, "Sports");
    wait_text(app, "sports-focused-event", CURRENT_GAME);
    let preparation = iptv_app::hold_source_preparation();
    let finished =
        iptv_app::watch_playback_continuation(0, iptv_app::PlaybackContinuation::LivePreparation);
    select(app);
    step(
        app.wait_outside("Sports starts preparing the selected stream", WAIT, || {
            preparation.wait_entered(Duration::ZERO)
        }),
    );

    // Model a refresh that has committed to the store while the published
    // guide still shows the original airing. Let relay preparation complete
    // without updating the app's cached schedule or the focused event.
    assert!(
        open_database(&fixture.path)
            .unwrap()
            .delete_epg(fixture.source)
            .unwrap()
    );
    assert!(has_text(app.screen(), "sports-focused-event", CURRENT_GAME));
    drop(preparation);
    step(
        app.wait_outside("the Sports preparation resolved", WAIT, || {
            finished.load(std::sync::atomic::Ordering::Acquire)
        }),
    );
    assert_eq!(iptv_app::main_tune_requests(), requests);
    // Releasing the staged reservation can reauthorize the previous channel
    // if its generated transport has ended. The rejected game must never
    // reach the native player even when the previous channel needs a reopen.
    step(
        app.wait_outside("the previous channel has a source", WAIT, || {
            iptv_app::player_has_source(0)
        }),
    );
    let publications = opened.lock().unwrap();
    assert!(!publications.is_empty());
    assert!(
        publications.iter().all(|url| url == &prior_url),
        "only the original channel may be published after the guide change: {publications:?}"
    );
}

#[test]
fn first_ok_on_a_live_game_with_catchup_requires_an_explicit_viewing_choice() {
    fn here() {}
    let Some(home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[("PATINA_SPORTS_HUB", "1")],
    ) else {
        return;
    };
    let server = streams();
    let mut fixture = launch(home, &server, true);
    let app = &mut fixture.app;
    let opens = iptv_app::player_opens(0);
    let requests = iptv_app::main_tune_requests();
    open_rail_item(app, "Sports");
    wait_text(app, "sports-focused-event", CURRENT_GAME);
    select(app);
    step(app.wait_for("id:sports-start-over"));
    assert_eq!(iptv_app::main_tune_requests(), requests);
    assert_eq!(iptv_app::player_opens(0), opens);
    step(app.back());
    step(app.wait_for_gone("id:sports-start-over", WAIT));
    assert!(has_text(app.screen(), "sports-focused-event", CURRENT_GAME));
}

#[test]
fn a_verified_game_adds_a_tile_without_restarting_the_main_player() {
    fn here() {}
    let Some(home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[("PATINA_SPORTS_HUB", "1")],
    ) else {
        return;
    };
    let server = streams();
    let mut fixture = launch(home, &server, false);
    let app = &mut fixture.app;
    let initial = iptv_app::player_opens(0);
    step(app.press_key("right"));
    select(app);
    wait_open(app, initial);
    let main = iptv_app::player_opens(0);

    open_rail_item(app, "Sports");
    wait_text(app, "sports-focused-event", CURRENT_GAME);
    step(app.press("id:sports-screen >> role:button[Game details]"));
    let add = "id:sports-details >> role:button[Add Local feed 1 live to multiview]";
    step(app.wait_for(add));
    step(app.press(add));
    step(app.run_for(DELAY));
    step(app.wait_outside(
        "a prepared game is published on the secondary tile",
        WAIT,
        || iptv_app::player_has_source(1),
    ));
    assert!(iptv_app::player_has_source(0));
    assert_eq!(iptv_app::player_opens(0), main);
}

fn streams() -> Server {
    let manifest = "#EXTM3U\n#EXT-X-TARGETDURATION:6\n#EXTINF:6,\nsegment.ts\n#EXT-X-ENDLIST\n";
    let mut segment = vec![0_u8; 188];
    segment[0] = 0x47;
    Server::start(&[
        ("/a.m3u8", manifest.into()),
        ("/b.m3u8", manifest.into()),
        ("/c.m3u8", manifest.into()),
        ("/segment.ts", String::from_utf8(segment).unwrap()),
    ])
}
