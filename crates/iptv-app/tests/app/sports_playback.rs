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
    launch_with_guide(
        home,
        server,
        archive,
        iptv_app::generated_sports_guide(crate::support::now()),
        |_| {},
    )
}

fn launch_with_guide(
    home: Home,
    server: &Server,
    archive: bool,
    xml: String,
    configure: impl FnOnce(&mut nsh_engine::EngineConfig),
) -> Fixture {
    let guide = home.path().join("sports.xml");
    std::fs::write(&guide, xml).unwrap();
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
        |config| {
            config.environment.idiom = Idiom::Tv;
            configure(config);
        },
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
fn portrait_tap_plays_a_game_and_more_options_leaves_the_preview_in_place() {
    fn here() {}
    let Some(home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[("PATINA_SPORTS_HUB", "1")],
    ) else {
        return;
    };
    let server = streams();
    let mut fixture = launch_with_guide(
        home,
        &server,
        false,
        iptv_app::generated_sports_guide(crate::support::now()),
        |config| {
            config.environment.idiom = Idiom::Phone;
            config.environment.os = nsh_core::platform::Os::Android;
        },
    );
    let app = &mut fixture.app;
    step(app.set_viewport(Size::new(px(740.0), px(390.0))));
    let surface = crate::vod_library::player(app);
    let requests = iptv_app::main_tune_requests();
    let before = iptv_app::player_opens(0);
    open_rail_item(app, "Sports");
    step(app.wait_for("id:sports-timeline >> id:sports-game"));
    assert!(!app.screen().matches("id:sports-agenda").unwrap());

    step(app.set_viewport(Size::new(px(390.0), px(740.0))));
    let game = "id:sports-agenda-events >> role:button[Northport – Lake City]";
    step(app.wait_for(game));
    step(app.press("role:button[More options for Northport – Lake City]"));
    wait_text(app, "sports-details-title", CURRENT_GAME);
    assert_eq!(iptv_app::main_tune_requests(), requests);
    step(app.press("id:sports-details >> role:button[Back]"));
    step(app.wait_for_gone("id:sports-details", WAIT));

    step(app.press(game));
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
    let sports_tab = "id:search-screen >> role:tab[Sports · 2]";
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

    assert!(
        !app.screen()
            .matches("id:sports-preview-fullscreen")
            .unwrap()
    );
    step(app.press("id:sports-preview"));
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

    open_rail_item(app, "Sports");
    wait_text(app, "sports-focused-event", CURRENT_GAME);
    step(app.press_key("enter"));
    step(app.press_key("m"));
    wait_text(app, "sports-details-title", CURRENT_GAME);
    step(app.run_for(DELAY));
    assert_eq!(iptv_app::main_tune_requests(), requests);
    assert_eq!(iptv_app::player_opens(0), opens);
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
    step(app.long_press("id:sports-timeline >> role:cell[/^Northport – Lake City/] >> nth=0"));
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

#[test]
fn a_due_sports_reminder_opens_its_game_and_cancel_retires_the_notification() {
    use nsh_core::{
        Command, EventKind, EventPayload, PayloadValue, ROOT_ID,
        notifications::{NotificationCommand, NotificationEvent},
    };

    fn here() {}
    let Some(home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[("PATINA_SPORTS_HUB", "1")],
    ) else {
        return;
    };
    let server = streams();
    let now = crate::support::now().div_euclid(60) * 60;
    // Kickoff is still in the future, with a ten-minute alarm already due.
    // No clock advances or external notifications are needed.
    let title = "Northport vs Summit";
    let xml = iptv_app::generated_sports_guide(now).replace(
        &format!(
            "start=\"{}\" stop=\"{}\"><title>{title}",
            iptv_epg::format_xmltv_time(now + 3_600),
            iptv_epg::format_xmltv_time(now + 9_000)
        ),
        &format!(
            "start=\"{}\" stop=\"{}\"><title>{title}",
            iptv_epg::format_xmltv_time(now + 420),
            iptv_epg::format_xmltv_time(now + 5_820)
        ),
    );
    let mut fixture = launch_with_guide(home, &server, false, xml, |config| {
        config.environment.notifications = true;
    });
    let app = &mut fixture.app;
    step(app.set_viewport(Size::new(px(390.0), px(740.0))));
    let commands = crate::recorded::Recorded::<Vec<NotificationCommand>>::default();
    let recorded = commands.clone();
    app.observe(move |_, batch| {
        for item in &batch.items {
            if let MountItem::Command {
                command: Command::Notification(command),
                ..
            } = item
            {
                recorded.record(|commands| commands.push(command.clone()));
            }
        }
    });
    assert!(!app.screen().matches("id:guide-sports-entry").unwrap());
    open_rail_item(app, "Sports");
    step(app.press("id:sports-agenda-groups >> role:tab[NBA]"));
    let game = "id:sports-agenda-events >> role:button[Northport – Summit]";
    step(app.press(game));
    wait_text(app, "sports-details-title", OTHER_GAME);
    let add = "id:sports-details >> role:button[Remind me 10 minutes before kickoff]";
    let cancel = "id:sports-details >> role:button[Cancel reminder]";
    step(app.press(add));
    step(app.wait_for(cancel));
    let shown = commands.wait(
        app,
        "the selected matchup reached the notification host",
        WAIT,
        |items| {
            items.iter().any(|item| matches!(
            item,
            NotificationCommand::Show { notification, .. } if notification.title == OTHER_GAME
        ))
        },
    );
    let (request, notice) = shown
        .iter()
        .find_map(|item| match item {
            NotificationCommand::Show { id, notification } if notification.title == OTHER_GAME => {
                Some((*id, notification))
            }
            _ => None,
        })
        .expect("recorded Sports notification");
    let saved = open_database(&fixture.path)
        .unwrap()
        .sports_reminders()
        .unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(notice.id, format!("patina-sports-{}", saved[0].key.0));
    assert_eq!(saved[0].lead_seconds, 600);

    let opens = iptv_app::player_opens(0);
    let back = "id:sports-details >> role:button[Back]";
    step(app.press(back));
    step(app.wait_for_gone("id:sports-details-title", WAIT));
    step(app.press("role:button[More options for Northport – Lake City]"));
    wait_text(app, "sports-details-title", CURRENT_GAME);
    step(app.press(back));
    step(app.wait_for_gone("id:sports-details-title", WAIT));

    let notify = |app: &Headless, fields| {
        app.engine().control().dispatch_event(
            ROOT_ID,
            EventKind::Notification,
            EventPayload::Map(fields),
        );
    };
    notify(
        app,
        vec![
            (
                NotificationEvent::ID,
                PayloadValue::Number(f64::from(request)),
            ),
            (NotificationEvent::SHOWN, PayloadValue::Bool(true)),
        ],
    );
    notify(
        app,
        vec![(
            NotificationEvent::PRESSED,
            PayloadValue::Str(notice.id.clone()),
        )],
    );
    wait_text(app, "sports-details-title", OTHER_GAME);
    assert_eq!(
        iptv_app::player_opens(0),
        opens,
        "a notification opens details without tuning"
    );

    step(app.press(cancel));
    step(app.wait_for(add));
    commands.wait(
        app,
        "the saved reminder's notification closed",
        WAIT,
        |items| {
            items
                .iter()
                .any(|item| matches!(item, NotificationCommand::Close(id) if id == &notice.id))
        },
    );
    assert!(
        open_database(&fixture.path)
            .unwrap()
            .sports_reminders()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn adding_a_team_to_favorites_updates_the_group_and_persists_the_exact_team() {
    use iptv_library::inspection::SportsPreference;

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
    open_rail_item(app, "Sports");
    wait_text(app, "sports-focused-event", CURRENT_GAME);
    let follow = "id:sports-details >> role:button[Add Northport to Favorites]";
    let unfollow = "id:sports-details >> role:button[Remove Northport from Favorites]";
    step(app.press_key("m"));
    step(app.press(follow));
    step(app.wait_for(unfollow));
    let follows = || {
        open_database(&fixture.path)
            .unwrap()
            .sports_follows()
            .unwrap()
    };
    assert_eq!(follows(), [SportsPreference::Team("nba:northport".into())]);

    let close = "id:sports-details >> role:button[Back]";
    step(app.press(close));
    step(app.wait_for_gone("id:sports-details-title", WAIT));
    let following = "id:sports-groups >> role:tab[Favorites]";
    step(app.press(following));
    step(
        app.wait_until("the Favorites tab is selected", WAIT, |screen| {
            screen
                .accessibility_state(following)
                .is_ok_and(|state| state.selected)
        }),
    );
    wait_text(app, "sports-focused-event", CURRENT_GAME);
    step(app.press_key("m"));
    step(app.press(unfollow));
    step(app.wait_for(follow));
    assert!(follows().is_empty());
    step(app.press(close));
    step(app.wait_for_gone("id:sports-details-title", WAIT));
    wait_text(app, "sports-focused-event", "Favorites");
}

#[test]
fn hiding_and_restoring_a_team_updates_the_saved_sports_layout() {
    use iptv_core::sports::TeamKey;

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
    let team_key = TeamKey("nba:northport".into());
    let read_hidden = || {
        open_database(&fixture.path)
            .and_then(|store| store.sports_browse_preferences())
            .map(|preferences| preferences.hidden_teams.get(&team_key).cloned())
    };
    let league = "id:sports-groups >> role:tab[NBA]";
    let team = "role:button[Northport]";
    let opponent = "role:button[Lake City]";
    let menu = "id:sports-options";

    open_rail_item(app, "Sports");
    step(app.press(league));
    step(app.wait_for(team));
    step(app.long_press(team));
    step(app.press("id:sports-options >> role:menuitem[Hide team]"));
    step(app.wait_for_gone(menu, WAIT));
    step(app.wait_for_gone(team, WAIT));
    step(
        app.wait_outside("the team is hidden in the saved profile", WAIT, || {
            read_hidden().is_ok_and(|name| name.as_deref() == Some("Northport"))
        }),
    );

    step(app.press("id:sports-corner-back"));
    step(app.wait_for_gone("id:sports-screen", WAIT));
    open_rail_item(app, "Sports");
    step(app.press(league));
    step(app.wait_for(opponent));
    assert!(!app.screen().matches(team).unwrap());

    step(app.long_press("id:sports-groups >> role:tab[Favorites]"));
    step(app.press("id:sports-options >> role:menuitem[Manage hidden items]"));
    step(app.press("id:sports-options >> role:menuitem[Show Northport]"));
    step(app.wait_for_gone(menu, WAIT));
    step(app.press(league));
    step(app.wait_for(team));
    step(
        app.wait_outside("the restored team is saved in the profile", WAIT, || {
            read_hidden().is_ok_and(|name| name.is_none())
        }),
    );
}

#[test]
fn recording_a_verified_game_uses_its_current_airing_and_leaves_playback_alone() {
    fn here() {}
    let Some(home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[("PATINA_SPORTS_HUB", "1")],
    ) else {
        return;
    };
    let server = streams();
    // The recorder checks free space at an estimated bitrate. A short airing
    // exercises admission without asking the runner for an hour of disk space.
    let now = crate::support::now().div_euclid(60) * 60;
    let scheduled_end = now + 180;
    let initial_stop = iptv_epg::format_xmltv_time(now + 3_600);
    let short_stop = iptv_epg::format_xmltv_time(scheduled_end);
    let guide = iptv_app::generated_sports_guide(now).replace(
        &format!("stop=\"{initial_stop}\""),
        &format!("stop=\"{short_stop}\""),
    );
    let mut fixture = launch_with_guide(home, &server, false, guide, |_| {});
    let app = &mut fixture.app;
    let player = crate::vod_library::player(app);
    let before = iptv_app::player_opens(0);
    step(app.press_key("right"));
    select(app);
    wait_open(app, before);
    let opens = iptv_app::player_opens(0);
    open_rail_item(app, "Sports");
    wait_text(app, "sports-focused-event", CURRENT_GAME);
    step(app.press_key("m"));
    step(app.press("id:sports-details >> role:button[Record now on Local feed 1]"));

    let jobs = || {
        open_database(&fixture.path)
            .unwrap()
            .recording_jobs()
            .unwrap()
    };
    step(app.wait_outside(
        "the Sports recording reached the durable job store",
        WAIT,
        || {
            jobs()
                .iter()
                .any(|job| job.request.title == "Northport vs Lake City")
        },
    ));
    let stored = jobs();
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].request.channel_name, "Local B");
    assert_eq!(stored[0].request.end, scheduled_end);
    assert_eq!(
        stored[0].request.source, fixture.source.0,
        "recording uses the airing playlist"
    );
    assert_eq!(iptv_app::player_opens(0), opens);
    assert!(iptv_app::player_has_source(0));
    assert_eq!(crate::vod_library::player(app), player);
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
