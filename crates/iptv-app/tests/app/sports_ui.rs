//! Sports fixture journeys through the actual native screen on a controlled clock.

use std::time::Duration;

use iptv_settings::{Settings, Target, Value, keys::SPORTS_ENABLED};
use nsh_core::{
    Checked, Size,
    platform::{Idiom, Os},
    prelude::px,
};
use nsh_engine::EngineConfig;

use crate::{AppHeadlessExt, Headless, browse_fixture::open_rail_item, personalization::step};

pub(super) fn has_text(screen: &nsh_testing::Screen, id: &str, value: &str) -> bool {
    screen.layout_nodes().into_iter().any(|node| {
        !node.hidden
            && node.test_id.as_deref() == Some(id)
            && node.text.is_some_and(|text| text.text.text == value)
    })
}

pub(super) fn wait_text(app: &mut Headless, id: &str, value: &str) {
    step(app.wait_until(value, Duration::from_secs(10), |screen| {
        has_text(screen, id, value)
    }));
}

fn open(idiom: Idiom) -> Headless {
    open_state(idiom, "sports-guide")
}

fn open_state(idiom: Idiom, state: &str) -> Headless {
    let mut config = EngineConfig {
        viewport: Size::new(px(1280.0), px(720.0)),
        ..EngineConfig::new(iptv_app::mount_page_state(state).unwrap())
    };
    config.environment.idiom = idiom;
    config.environment.os = match idiom {
        Idiom::Tv => Os::Android,
        _ => Os::Linux,
    };
    let mut app = Headless::start_controlled(config).unwrap();
    wait_text(&mut app, "sports-focused-event", "Northport – Lake City");
    app
}

#[test]
fn team_rows_render_logos_and_keep_initials_for_missing_artwork() {
    let Some(_home) = isolated!() else { return };
    let mut app = open_state(Idiom::Desktop, "sports-guide-logos");
    step(app.fail_images("asset:/generated/missing-team-logo.png"));
    step(
        app.wait_until("two team logos", Duration::from_secs(3), |screen| {
            screen
                .layout_nodes()
                .iter()
                .filter(|node| !node.hidden && node.test_id.as_deref() == Some("sports-team-logo"))
                .count()
                == 2
        }),
    );
    wait_text(&mut app, "sports-team-initials", "EB");
    let screen = app.screen();
    assert!(!has_text(screen, "sports-team-initials", "NP"));
    assert!(!has_text(screen, "sports-team-initials", "LC"));
    assert!(has_text(screen, "sports-team-initials", "BV"));
    assert!(screen.matches("text:Northport").unwrap());
    assert!(screen.matches("text:Lake City").unwrap());
}

#[test]
fn timeline_gives_team_names_room_and_hides_unidentified_airings() {
    let Some(_home) = isolated!() else { return };
    let mut app = open_state(Idiom::Desktop, "sports-guide-logos");
    let team = "Milltown City Mariners";
    wait_text(&mut app, "sports-team-name", team);
    let screen = app.screen();
    assert!(!has_text(screen, "sports-team-name", "Other sports"));
    assert!(!has_text(screen, "sports-team-name", "Summit"));
    assert!(screen.matches("id:sports-time-gap").unwrap());
    let next = "role:button[Next game · East Bay – Milltown City Mariners]";
    assert!(screen.matches(next).unwrap());
    let nodes = screen.layout_nodes();
    let name = nodes
        .iter()
        .find(|node| {
            node.test_id.as_deref() == Some("sports-team-name")
                && node
                    .text
                    .as_ref()
                    .is_some_and(|text| text.text.text == team)
        })
        .unwrap()
        .bounds;
    let programs = nodes
        .iter()
        .find(|node| node.test_id.as_deref() == Some("sports-team-programs"))
        .unwrap()
        .bounds;
    assert!(name.size.width >= px(175.0));
    assert!(name.origin.x + name.size.width <= programs.origin.x);
    step(app.press_key("down"));
    wait_text(&mut app, "sports-focused-event", "Bayview – Red Valley");
    step(app.press_key("down"));
    wait_text(&mut app, "sports-focused-event", "Northport – Summit");
    wait_text(&mut app, "sports-team-name", "Summit");
    step(app.press(next));
    wait_text(
        &mut app,
        "sports-focused-event",
        "East Bay – Milltown City Mariners",
    );
    wait_text(&mut app, "sports-team-name", "Milltown City Mariners");
}

#[test]
fn remote_skips_certified_gap_and_returns_to_the_same_game() {
    let Some(_home) = isolated!() else { return };
    let mut app = open(Idiom::Tv);
    step(app.press_key("right"));
    wait_text(&mut app, "sports-focused-event", "Northport – Summit");
    step(app.wait_for("id:sports-preview >> text:Arena 1"));

    step(app.press_key("enter"));
    wait_text(&mut app, "sports-details-title", "Northport – Summit");
    step(app.press_key("escape"));
    step(app.wait_for_gone("id:sports-details-title", Duration::from_secs(3)));
    wait_text(&mut app, "sports-focused-event", "Northport – Summit");
    step(app.wait_for("id:sports-preview >> text:Arena 1"));
}

#[test]
fn hidden_scores_offer_start_over_before_preview() {
    let Some(_home) = isolated!() else { return };
    let mut app = open(Idiom::Desktop);
    assert!(!app.screen().matches("text:/68–64/").unwrap());
    step(app.press_key("enter"));
    let start_over = "id:sports-start-over >> role:button[Start from beginning]";
    step(app.wait_for(start_over));
    assert!(
        app.screen()
            .accessibility_state(start_over)
            .unwrap()
            .selected
    );
    step(app.wait_for("id:sports-start-over >> role:button[Watch live]"));
    assert!(!app.screen().matches("label:/68–64/").unwrap());
    step(app.press_key("escape"));
    step(app.wait_for_gone("id:sports-start-over", Duration::from_secs(3)));
    wait_text(&mut app, "sports-focused-event", "Northport – Lake City");
}

#[test]
fn portrait_details_scroll_with_back_in_view_and_keep_the_selected_game() {
    let Some(_home) = isolated!() else { return };
    let mut app = open(Idiom::Desktop);
    step(app.set_viewport(Size::new(px(360.0), px(420.0))));
    let game = "id:sports-agenda-events >> role:button[Northport – Lake City]";
    step(app.wait_for(game));
    step(app.press(game));
    wait_text(&mut app, "sports-details-title", "Northport – Lake City");

    let actions = app
        .screen()
        .layout_nodes()
        .into_iter()
        .find(|node| node.test_id.as_deref() == Some("sports-details-actions"))
        .unwrap();
    let content = actions.scroll.unwrap().content_size.unwrap();
    assert!(
        content.height > actions.bounds.size.height,
        "action content height of {} should exceed its viewport height of {}",
        content.height.0,
        actions.bounds.size.height.0,
    );
    let layout =
        |app: &Headless, selector: &str| app.screen().layout(selector).unwrap().unwrap().bounds;
    let back = "id:sports-details >> role:button[Back]";
    let footer = layout(&app, back);
    assert!(footer.origin.y.0 + footer.size.height.0 <= 420.0);
    let guide = "id:sports-details >> role:button[Open Live TV guide]";
    let before = layout(&app, guide).origin.y;
    step(app.scroll("id:sports-details-actions", px(500.0)));
    assert!(layout(&app, guide).origin.y < before);
    assert_eq!(layout(&app, back), footer);
    step(app.press(back));
    step(app.wait_for_gone("id:sports-details", Duration::from_secs(3)));
    assert!(app.screen().accessibility_state(game).unwrap().selected);
}

#[test]
fn espn_is_named_at_the_native_fixture_consent_prompt() {
    fn here() {}
    let Some(home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[
            ("PATINA_SPORTS_HUB", "1"),
            ("PATINA_TEST_SPORTS_FIXTURES", "0"),
        ],
    ) else {
        return;
    };
    let mut settings = iptv_settings::Settings::new();
    settings
        .set(
            iptv_settings::keys::SPORTS_ESPN_FIXTURES.as_str(),
            iptv_settings::Value::Bool(false),
        )
        .unwrap();
    std::fs::create_dir_all(home.data_dir()).unwrap();
    std::fs::write(
        home.data_dir().join("settings.json"),
        settings.to_json_string(),
    )
    .unwrap();
    let config = EngineConfig {
        viewport: Size::new(px(1280.0), px(720.0)),
        ..EngineConfig::new(nsh_core::element::Root::of::<iptv_app::App>())
    };
    let mut app = Headless::start_controlled(config).unwrap();
    step(app.press("id:wizard-welcome-sports"));
    step(app.wait_for("id:sports-fixture-consent >> text:Enable fixture data from ESPN?"));
    let cancel = "id:sports-fixture-consent >> role:button[Cancel]";
    assert!(app.screen().accessibility_state(cancel).unwrap().selected);
    step(app.press_key("home"));
    step(app.press_key("/"));
    assert!(app.screen().matches("id:sports-fixture-consent").unwrap());
    assert!(!app.screen().matches("id:search-screen").unwrap());
    step(app.press(cancel));
    step(app.wait_for_gone("id:sports-fixture-consent", Duration::from_secs(3)));
    step(app.wait_for("id:wizard-welcome-sports"));
}

#[test]
fn fixture_browsing_starts_enabled_and_back_returns_to_setup() {
    fn here() {}
    let Some(home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[
            ("PATINA_SPORTS_HUB", "1"),
            ("PATINA_TEST_SPORTS_FIXTURES", "1"),
            ("IPTV_TEST_DEVICE_SIGNALS", "1"),
            ("IPTV_TEST_PLATFORM", "android"),
        ],
    ) else {
        return;
    };
    let config = EngineConfig {
        viewport: Size::new(px(390.0), px(760.0)),
        ..EngineConfig::new(nsh_core::element::Root::of::<iptv_app::App>())
    };
    let mut app = Headless::start_controlled(config).unwrap();
    step(app.wait_for("id:wizard-welcome-add"));
    crate::device_signals::report(&mut app, "phone", true, false);
    step(app.wait_for("id:wizard-welcome-sports"));
    step(app.press("id:wizard-welcome-sports"));
    let schedule_only = "Schedule only · No verified local channel";
    wait_text(&mut app, "sports-agenda-watch-state", schedule_only);
    let nba = "id:sports-agenda-groups >> role:tab[NBA]";
    step(app.press(nba));
    step(
        app.wait_until("NBA is selected", Duration::from_secs(3), |screen| {
            screen
                .accessibility_state(nba)
                .is_ok_and(|tab| tab.selected)
        }),
    );
    wait_text(&mut app, "sports-agenda-watch-state", schedule_only);
    step(app.wait_for("id:sports-screen >> role:button[Add a playlist]"));
    let game = "id:sports-agenda-events >> role:button[Northport – Lake City]";
    step(app.press(game));
    assert!(!app.screen().matches("id:sports-fixture-consent").unwrap());
    wait_text(&mut app, "sports-details-title", "Northport – Lake City");
    wait_text(&mut app, "sports-details-watch-state", schedule_only);
    assert!(
        !app.screen()
            .matches("id:sports-details >> label:/^Watch /")
            .unwrap()
    );
    step(app.press("id:sports-details >> role:button[Back]"));
    step(app.wait_for_gone("id:sports-details", Duration::from_secs(3)));

    step(app.press("id:sports-preview >> role:button[Back]"));
    step(app.wait_for_gone("id:sports-screen", Duration::from_secs(3)));
    step(app.wait_for("id:wizard-welcome-sports"));
    crate::device_signals::report(&mut app, "tablet", false, false);
    assert!(app.screen().matches("id:wizard-welcome-sports").unwrap());
    let blocked = home.data_dir().join("settings.json.tmp");
    std::fs::create_dir(&blocked).unwrap();
    step(app.press("id:wizard-welcome-sports"));
    step(app.press("id:sports-screen >> role:button[Disable fixture data]"));
    step(app.wait_for_gone("id:sports-screen", Duration::from_secs(3)));
    step(
        app.wait_for("text:Settings could not be saved. Check storage permissions and try again."),
    );
    std::fs::remove_dir(&blocked).unwrap();
    step(app.press("id:wizard-welcome-sports"));
    let opt_in = "id:sports-fixture-consent >> role:button[Enable fixture data]";
    step(app.press(opt_in));
    // The agenda actions can move when the fixture response changes the focus.
    wait_text(&mut app, "sports-agenda-watch-state", schedule_only);
    step(app.press("id:sports-screen >> role:button[Disable fixture data]"));
    step(app.wait_for_gone("id:sports-screen", Duration::from_secs(3)));
    let path = home.data_dir().join("settings.json");
    step(
        app.wait_outside("saved ESPN off preference", Duration::from_secs(3), || {
            std::fs::read_to_string(&path).ok().is_some_and(|json| {
                !iptv_settings::Settings::from_json(&json).unwrap().0.bool(
                    iptv_settings::keys::SPORTS_ESPN_FIXTURES,
                    &iptv_settings::Target::Global,
                )
            })
        }),
    );
    step(app.press("id:wizard-welcome-sports"));
    step(app.wait_for(opt_in));
}

#[test]
fn fixture_only_setup_recovers_when_the_first_response_is_unavailable() {
    fn here() {}
    let Some(_home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[
            ("PATINA_SPORTS_HUB", "1"),
            ("PATINA_TEST_SPORTS_FIXTURES", "unavailable"),
        ],
    ) else {
        return;
    };
    let config = EngineConfig {
        viewport: Size::new(px(1280.0), px(720.0)),
        ..EngineConfig::new(nsh_core::element::Root::of::<iptv_app::App>())
    };
    let mut app = Headless::start_controlled(config).unwrap();
    step(app.press("id:wizard-welcome-sports"));
    step(app.wait_for("id:sports-empty >> text:Sports fixtures are unavailable"));
    step(app.wait_for("id:sports-screen >> role:button[Update fixtures]"));
    step(app.wait_for("id:sports-screen >> role:button[Add a playlist]"));
}

#[test]
fn fixture_search_opens_the_same_game_and_restores_its_result() {
    fn here() {}
    let Some(_home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[
            ("PATINA_SPORTS_HUB", "1"),
            ("PATINA_TEST_SPORTS_FIXTURES", "1"),
        ],
    ) else {
        return;
    };
    let mut config = EngineConfig {
        viewport: Size::new(px(1280.0), px(720.0)),
        ..EngineConfig::new(nsh_core::element::Root::of::<iptv_app::App>())
    };
    config.environment.idiom = Idiom::Desktop;
    config.environment.os = Os::Linux;
    let mut app = Headless::start_controlled(config).unwrap();
    step(app.press("id:wizard-welcome-sports"));
    wait_text(&mut app, "sports-focused-event", "Northport – Lake City");
    step(app.press("id:sports-groups >> role:tab[NFL]"));
    wait_text(&mut app, "sports-focused-event", "Ridgefield – High Plains");
    step(app.wait_for("id:sports-timeline >> role:cell[/Ridgefield – High Plains/]"));
    step(app.press("id:sports-groups >> role:tab[College football]"));
    wait_text(&mut app, "sports-focused-event", "Copper State – Pine Tech");
    step(app.wait_for("id:sports-timeline >> role:cell[/Copper State – Pine Tech/]"));
    step(app.press("id:sports-groups >> role:tab[NBA]"));
    wait_text(&mut app, "sports-focused-event", "Northport – Lake City");

    step(app.press("id:sports-screen >> role:button[Search]"));
    step(app.type_text("id:search-field", "Northport"));
    step(app.run_for(Duration::from_millis(200)));
    let result = "id:search-screen >> role:button[Northport – Lake City]";
    step(app.wait_for(result));
    assert!(!app.screen().matches("role:tab[/Programs/]").unwrap());
    assert!(!app.screen().matches("text:/29–24/").unwrap());
    step(app.press(result));
    wait_text(&mut app, "sports-details-title", "Northport – Lake City");

    step(app.press_key("escape"));
    step(app.wait_for_gone("id:sports-details-title", Duration::from_secs(3)));
    step(app.wait_for(result));
    assert!(app.screen().accessibility_state(result).unwrap().selected);

    step(app.set_viewport(Size::new(px(680.0), px(1000.0))));
    assert!(app.screen().accessibility_state(result).unwrap().selected);
    step(app.press("id:search-screen >> role:button[Close]"));
    step(app.wait_for_gone("id:search-screen", Duration::from_secs(3)));
    let game = "id:sports-agenda-events >> role:button[Northport – Lake City]";
    step(app.wait_for(game));
    assert!(app.screen().accessibility_state(game).unwrap().selected);
    step(app.press("id:sports-preview >> role:button[Back]"));
    step(app.wait_for_gone("id:sports-screen", Duration::from_secs(3)));
    step(app.wait_for("id:wizard-welcome-add"));
}

#[test]
fn sports_master_setting_defaults_off_and_updates_the_live_rail() {
    fn here() {}
    let Some(home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[
            ("PATINA_SPORTS_HUB", "0"),
            ("PATINA_TEST_SPORTS_FIXTURES", "1"),
        ],
    ) else {
        return;
    };
    let path = home.data_dir().join("settings.json");
    let mut settings = Settings::new();
    for key in ["general.resume_last_channel", "guide.autoplay"] {
        settings.set(key, Value::Bool(false)).unwrap();
    }
    let playlist = "#EXTM3U\n#EXTINF:-1,Local A\nhttp://127.0.0.1:1/generated.ts\n";
    let mut fixture = crate::personalization::start_with_playlist(home, settings, true, playlist);
    let app = &mut fixture.app;
    const TAB: &str = "id:navigation-rail >> role:tab[Sports]";
    const SETTINGS: &str = "id:navigation-rail >> role:tab[Settings]";
    const SWITCH: &str = "id:settings-content >> role:switch[/^Sports Hub/]";
    const CLOSE: &str = "id:settings-content >> role:button[Close]";
    const WAIT: Duration = Duration::from_secs(5);

    let open_setting = |app: &mut Headless| {
        open_rail_item(app, "Settings");
        step(app.press("id:settings-content >> role:tab[Sports]"));
        step(app.wait_for(SWITCH));
    };
    let toggle = |app: &mut Headless, enabled| {
        step(app.press(SWITCH));
        let expected = if enabled {
            Checked::True
        } else {
            Checked::False
        };
        step(app.wait_until("Sports Hub toggle state", WAIT, |screen| {
            screen
                .accessibility_state(SWITCH)
                .is_ok_and(|state| state.checked == Some(expected))
        }));
        step(app.wait_outside("saved Sports Hub setting", WAIT, || {
            std::fs::read_to_string(&path).ok().is_some_and(|json| {
                Settings::from_json(&json).is_ok_and(|(settings, _)| {
                    settings.stored(SPORTS_ENABLED.as_str(), &Target::Global)
                        == Some(&Value::Bool(enabled))
                })
            })
        }));
        step(app.press(CLOSE));
        step(app.wait_for_gone("id:settings-screen", WAIT));
    };
    let open_rail = |app: &mut Headless| {
        if !app.screen().matches(SETTINGS).unwrap() {
            step(app.open_guide_groups());
        }
        step(app.wait_for(SETTINGS));
    };

    open_rail(app);
    assert!(!app.screen().matches(TAB).unwrap());
    open_setting(app);
    assert_eq!(
        app.screen().accessibility_state(SWITCH).unwrap().checked,
        Some(Checked::False)
    );

    toggle(app, true);
    open_rail(app);
    step(app.press(TAB));
    step(app.wait_for("id:sports-screen >> text:Northport – Lake City"));
    step(app.wait_for("id:sports-screen >> text:Schedule only · No verified local channel"));
    step(app.wait_for("id:sports-screen >> role:button[Disable fixture data]"));
    assert!(!app.screen().matches("id:sports-fixture-consent").unwrap());

    step(app.press("id:sports-preview >> role:button[Back]"));
    step(app.wait_for_gone("id:sports-screen", WAIT));
    open_setting(app);
    toggle(app, false);
    open_rail(app);
    step(app.wait_for_gone(TAB, WAIT));
}
