//! The focused Live games card on a synthetic Premier League matchday.

use std::time::{Duration, UNIX_EPOCH};

use iptv_app::{PremierLeagueScenario, generated_premier_league_lineup, premier_league_team_key};
use iptv_library::inspection::SportsPreference;
use iptv_providers::SecretUrl;
use iptv_settings::{Settings, Value, keys};
use iptv_store_sqlite::GuideSource;
use nsh_core::{Size, platform::Idiom, prelude::px};

use crate::{
    browse_fixture::open_rail_item,
    isolated::open_database,
    personalization::{launch_playlist, step},
    sports_playback::{DELAY, WAIT, streams, wait_open},
    sports_ui::wait_text,
};

#[test]
fn focused_premier_league_strip_card_shows_home_first_with_an_en_dash() {
    fn here() {}
    let scenario = PremierLeagueScenario::Matchday;
    let Some(home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[
            ("PATINA_SPORTS_HUB", "1"),
            ("PATINA_TEST_SPORTS_FIXTURES", scenario.fixture_name()),
            ("IPTV_TEST_USE_ENGINE_WALL_CLOCK", "1"),
            ("TZ", "UTC0"),
            ("IPTV_TEST_UTC_OFFSET_MINUTES", "0"),
        ],
    ) else {
        return;
    };
    let day = 86_400;
    let now = crate::support::now().div_euclid(day) * day + 15 * 3600 + 50 * 60;
    let server = streams();
    let (playlist, guide) = generated_premier_league_lineup(scenario, now, |channel| {
        server.url(&format!("/a.m3u8?channel={channel}"))
    });
    let guide_path = home.path().join("pl.xml");
    std::fs::write(&guide_path, guide).unwrap();
    let mut settings = Settings::new();
    for (key, value) in [
        (keys::SPORTS_ENABLED.as_str(), Value::Bool(true)),
        (keys::SPORTS_ESPN_FIXTURES.as_str(), Value::Bool(true)),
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
                        feed: iptv_epg::FeedId(409),
                        provider_index: None,
                        url: SecretUrl::new(guide_path.to_string_lossy()),
                        name: Some("Generated Premier League guide".into()),
                        enabled: true,
                        shift_minutes: 0,
                    }],
                )
                .unwrap();
            let team = premier_league_team_key("THU").expect("the fictional home club");
            store
                .set_sports_follow(&SportsPreference::Team(team.0), true)
                .unwrap();
        },
        |config| {
            config.environment.idiom = Idiom::Tv;
            config.clock =
                nsh_core::time::Clock::manual(UNIX_EPOCH + Duration::from_secs(now as u64));
        },
        |_| {},
    );
    let app = &mut fixture.app;
    step(app.wait_for_within("text:Generated Evening News", WAIT));

    open_rail_item(app, "Sports hub");
    wait_text(
        app,
        "sports-focused-event",
        "Thornwick United – Calderby Rovers",
    );
    step(app.set_viewport(Size::new(px(580.0), px(2200.0))));
    step(app.press("id:sports-agenda-groups >> role:tab[Premier League]"));
    step(app.wait_for(
        "id:sports-agenda-events >> role:button[Riverhall Borough – Barrowfen Mariners]",
    ));
    step(app.press(
        "id:sports-agenda-events >> role:button[More options for Thornwick United – Calderby Rovers]",
    ));
    wait_text(app, "menu-title", "Thornwick United – Calderby Rovers");
    let before = iptv_app::player_opens(0);
    step(app.press("id:menu-panel >> role:menuitem[/^Pinnacle Network/]"));
    step(app.run_for(DELAY));
    wait_open(app, before);
    step(app.wait_for_gone("id:sports-screen", WAIT));
    step(app.set_viewport(Size::new(px(1920.0), px(1080.0))));
    wait_text(
        app,
        "player-banner-game",
        "Thornwick United – Calderby Rovers",
    );

    step(app.press_key("enter"));
    step(app.wait_for("id:play-bar-live-games >> text:Live games"));
    step(app.press("id:play-bar-live-games"));
    let tile = "id:recent-strip >> label:/^Thornwick United versus Calderby Rovers,.*Playing$/";
    step(app.wait_for(tile));
    step(app.press_key("left"));
    wait_text(
        app,
        "recent-strip-game-matchup",
        "Thornwick United – Calderby Rovers",
    );
}
