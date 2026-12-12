//! Sports fixture journeys through the actual native screen on a controlled clock.

use std::time::Duration;

use iptv_settings::{Settings, Target, Value, keys::SPORTS_ENABLED};
use nsh_core::{
    ApproxTextEngine, Checked, EventKind, EventPayload, PayloadValue, Points, Size, TextEngine,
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

fn open_tv_panel(state: &str) -> Headless {
    let mut config = EngineConfig {
        viewport: Size::new(px(960.0), px(540.0)),
        ..EngineConfig::new(iptv_app::mount_page_state(state).unwrap())
    };
    config.environment.idiom = Idiom::Tv;
    config.environment.os = Os::Android;
    Headless::start_controlled(config).unwrap()
}

#[test]
fn sports_panel_channel_text_stays_inside_its_row() {
    let Some(_home) = isolated!() else { return };
    for (state, names) in [
        ("sports-panel-one", &["Crown Sports Main Event"][..]),
        (
            "sports-panel-three",
            &[
                "Pinnacle Network",
                "Crown Sports Main Event",
                "Harbor Sports",
            ],
        ),
    ] {
        let mut app = open_tv_panel(state);
        for name in names {
            step(app.wait_for(&format!(
                "id:menu-panel >> role:menuitem[/^{name} · Guide says/]"
            )));
        }
        let nodes = app.screen().layout_nodes();
        let mut previous_bottom = px(0.0);
        for name in names {
            let selector = format!("id:menu-panel >> role:menuitem[/^{name} · Guide says/]");
            let row = app.screen().layout(&selector).unwrap().unwrap().bounds;
            assert!(
                row.origin.y >= previous_bottom,
                "{name} overlaps the previous row"
            );
            previous_bottom = row.origin.y + row.size.height;

            let labels: Vec<_> = nodes
                .iter()
                .filter_map(|node| {
                    let text = node.text.as_ref()?;
                    let value = &text.text.text;
                    (node.bounds.origin.y >= row.origin.y
                        && node.bounds.origin.y < previous_bottom
                        && (value == name || value.starts_with("Guide says “")))
                    .then_some(text)
                })
                .collect();
            assert_eq!(
                labels.len(),
                2,
                "{name} must contain its title and guide text"
            );
            for label in labels {
                assert!(
                    label.content.origin.y + label.content.size.height <= previous_bottom,
                    "{name} draws {:?} beyond its row",
                    label.text.text
                );
                assert_eq!(
                    label.text.max_lines, 1,
                    "{name} leaves {:?} unbounded",
                    label.text.text
                );
            }
        }
        let first = format!(
            "id:menu-panel >> role:menuitem[/^{} · Guide says/]",
            names[0]
        );
        assert!(app.screen().accessibility_state(&first).unwrap().selected);
    }

    for (idiom, width, height) in [(Idiom::Tv, 960.0, 540.0), (Idiom::Pad, 800.0, 1280.0)] {
        let mut config = EngineConfig {
            viewport: Size::new(px(width), px(height)),
            ..EngineConfig::new(iptv_app::mount_page_state("sports-panel-messy").unwrap())
        };
        config.environment.idiom = idiom;
        config.environment.os = Os::Android;
        config.environment.font_scale = 1.3;
        let mut app = Headless::start_controlled(config).unwrap();

        if idiom == Idiom::Pad {
            let watched = "id:menu-panel >> role:menuitem[/^Pinnacle Network.*Guide says/]";
            step(app.wait_for(watched));
            assert_panel_label_fits(
                &app,
                watched,
                "id:menu-panel >> text:/^Pinnacle Network International/",
            );
            assert_panel_label_fits(
                &app,
                watched,
                "id:menu-panel >> text:/^Guide says/ >> nth=0",
            );
        }

        let first = "id:menu-panel >> role:menuitem[/^Not this game on Pinnacle Network/]";
        if idiom == Idiom::Tv {
            for _ in 0..8 {
                if app
                    .screen()
                    .accessibility_state(first)
                    .is_ok_and(|state| state.selected)
                {
                    break;
                }
                step(app.press_key("down"));
            }
            assert!(app.screen().accessibility_state(first).unwrap().selected);
            let action = app.screen().layout(first).unwrap().unwrap();
            assert!(!action.hidden && !action.clipped);
        } else {
            step(app.wait_for(first));
        }
        assert_panel_label_fits(
            &app,
            first,
            "id:menu-panel >> text:/^Not this game on Pinnacle Network/",
        );
    }
}

fn assert_panel_label_fits(app: &Headless, row: &str, label: &str) {
    let row = app.screen().layout(row).unwrap().unwrap().bounds;
    let id = app.screen().id(label).unwrap();
    let label = app
        .screen()
        .layout_nodes()
        .into_iter()
        .find(|node| node.id == id)
        .unwrap();
    let text = label.text.unwrap();
    let measured = ApproxTextEngine.measure(
        &ApproxTextEngine.prepare(&text.text),
        Some(text.content.size.width),
    );
    assert!(
        text.content.origin.y >= row.origin.y - px(1.0)
            && text.content.origin.y + measured.height <= row.origin.y + row.size.height + px(1.0),
        "{:?} at {:?} needs {:?} of height inside {:?}",
        text.text.text,
        text.content,
        measured.height,
        row,
    );
}

#[test]
fn sports_panel_reveals_the_whole_score_without_scrolling() {
    fn here() {}
    let Some(_home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[("TZ", "EST5"), ("IPTV_TEST_UTC_OFFSET_MINUTES", "-300")],
    ) else {
        return;
    };
    for state in ["sports-panel-final", "sports-panel-final-three"] {
        assert_tv_panel_score_reveal(state);
    }
}

fn assert_tv_panel_score_reveal(state: &str) {
    let mut app = open_tv_panel(state);
    let show = "id:menu-panel >> role:menuitem[/^Show the score · Only this game/]";
    let hide = "id:menu-panel >> role:menuitem[/^Hide the score · Only this game/]";
    step(app.wait_for("id:menu-panel >> text:/UTC/"));
    if state == "sports-panel-final-three" {
        step(app.wait_for(
            "id:menu-panel >> role:menuitem[Watch from kickoff · Replay on Meridian Sport 1]",
        ));
        for _ in 0..16 {
            if app
                .screen()
                .accessibility_state(show)
                .is_ok_and(|state| state.selected)
            {
                break;
            }
            step(app.press_key("down"));
        }
        assert!(app.screen().accessibility_state(show).unwrap().selected);
    }
    step(app.wait_for(show));
    assert!(!app.screen().matches("id:menu-panel >> text:/1–1/").unwrap());
    let row_label_size = app
        .screen()
        .span_style("id:menu-panel >> text:Show the score")
        .unwrap()
        .font_size;
    let hidden_height = panel_heading_height(&app);

    step(app.press(show));
    step(app.wait_for(hide));
    assert_tv_panel_score(&app, row_label_size, hidden_height);
    assert!(app.screen().accessibility_state(hide).unwrap().selected);
    assert!(!app.screen().layout(hide).unwrap().unwrap().clipped);
    assert!(!app.screen().layout_nodes().iter().any(|node| {
        node.test_id.as_deref() == Some("sports-event-time")
            && node
                .text
                .as_ref()
                .is_some_and(|text| text.text.text.contains("1–1"))
    }));

    step(app.press(hide));
    step(app.wait_for(show));
    assert!(!app.screen().matches("id:menu-panel >> text:/1–1/").unwrap());
    assert_eq!(panel_heading_height(&app), hidden_height);

    step(app.press_key("escape"));
    step(app.wait_for_gone("id:menu-title", Duration::from_secs(3)));
    step(app.press("role:button[Show scores]"));
    step(app.wait_for("role:button[Hide scores]"));
    step(app.press_key("m"));
    step(app.wait_for("id:menu-panel >> text:1–1"));
    assert_tv_panel_score(&app, row_label_size, hidden_height);
}

fn panel_heading_height(app: &Headless) -> Points {
    app.screen()
        .layout("id:menu-heading-band")
        .unwrap()
        .unwrap()
        .bounds
        .size
        .height
}

fn assert_tv_panel_score(app: &Headless, row_label_size: Points, hidden_height: Points) {
    let score_id = app.screen().id("id:menu-panel >> text:/1–1/").unwrap();
    let score = app
        .screen()
        .layout_nodes()
        .into_iter()
        .find(|node| node.id == score_id && !node.hidden)
        .and_then(|node| node.text)
        .expect("the panel draws the revealed score");
    let full = ApproxTextEngine.measure(&ApproxTextEngine.prepare(&score.text), None);
    assert!(
        full.width <= score.content.size.width,
        "the score is cut off: {:?} needs {} points in a {}-point line",
        score.text.text,
        full.width.0,
        score.content.size.width.0
    );
    let visible_score = app
        .screen()
        .layout("id:menu-panel >> text:1–1")
        .unwrap()
        .unwrap();
    assert!(!visible_score.clipped && !visible_score.hidden);
    let score_size = score.text.spans[0].style.font_size;
    assert!(
        score_size >= row_label_size && score_size >= px(16.0),
        "score size {} pt is smaller than the {} pt row label or 16 pt minimum",
        score_size.0,
        row_label_size.0
    );
    let heading = app
        .screen()
        .layout("id:menu-heading-band")
        .unwrap()
        .unwrap()
        .bounds;
    let title = app
        .screen()
        .layout("id:menu-title")
        .unwrap()
        .unwrap()
        .bounds;
    assert_eq!(
        heading.intersect(&visible_score.bounds),
        visible_score.bounds
    );
    assert!(visible_score.bounds.origin.y >= title.origin.y + title.size.height);
    assert_eq!(
        heading.size.height,
        hidden_height + visible_score.bounds.size.height
    );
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
    // Every team keeps a row; a game outside the visible hours is an edge chip.
    assert!(has_text(screen, "sports-team-name", "Summit"));
    assert!(screen.matches("id:sports-edge-chip").unwrap());
    assert!(screen.matches("id:sports-time-gap").unwrap());
    assert!(
        !screen
            .matches("id:sports-screen >> role:button[Game details]")
            .unwrap()
    );
    let next = "role:button[Next game]";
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
    // Rows run live games first, then by kickoff: Summit's later game is last.
    for _ in 0..8 {
        if has_text(app.screen(), "sports-focused-event", "Northport – Summit") {
            break;
        }
        step(app.press_key("down"));
    }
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
fn a_game_outside_the_visible_hours_is_an_edge_chip_that_jumps_to_it() {
    let Some(_home) = isolated!() else { return };
    let mut app = open_state(Idiom::Desktop, "sports-guide-logos");
    wait_text(&mut app, "sports-team-name", "Summit");
    let chip = "id:sports-edge-chip";
    let screen = app.screen();
    assert!(screen.matches(chip).unwrap());
    assert!(
        screen
            .matches("role:button[/^Northport – Summit · /]")
            .unwrap(),
        "the chip names its game for a screen reader"
    );
    assert!(
        !screen
            .matches("id:sports-game >> text:Northport – Summit")
            .unwrap(),
        "the game itself is out of view"
    );
    step(app.press("id:sports-edge-chip >> nth=0"));
    wait_text(&mut app, "sports-focused-event", "Northport – Summit");
    step(
        app.wait_until("the game in view", Duration::from_secs(3), |screen| {
            screen
                .matches("id:sports-game >> text:Northport – Summit")
                .unwrap()
        }),
    );
}

#[test]
fn overlapping_games_share_one_team_label_and_keep_both_lanes_selectable() {
    let Some(_home) = isolated!() else { return };
    let mut app = open_state(Idiom::Desktop, "sports-guide-overlap");
    wait_text(&mut app, "sports-team-name", "Northport");
    let nodes = app.screen().layout_nodes();
    let name = nodes
        .iter()
        .find(|node| {
            node.test_id.as_deref() == Some("sports-team-name")
                && node
                    .text
                    .as_ref()
                    .is_some_and(|text| text.text.text == "Northport")
        })
        .unwrap();
    let column = nodes.iter().find(|node| node.id == name.parent).unwrap();
    let programs = nodes
        .iter()
        .find(|node| {
            node.parent == column.parent && node.test_id.as_deref() == Some("sports-team-programs")
        })
        .unwrap();
    let games: Vec<_> = nodes
        .iter()
        .filter(|node| {
            node.parent == programs.id
                && !node.hidden
                && node.test_id.as_deref() == Some("sports-game")
        })
        .collect();
    let [first, second] = games.as_slice() else {
        panic!("the Northport row should contain exactly two games");
    };
    assert_eq!(column.bounds.origin.y, programs.bounds.origin.y);
    assert_eq!(column.bounds.size.height, programs.bounds.size.height);
    assert!(first.bounds.origin.y + first.bounds.size.height <= second.bounds.origin.y);
    assert!(second.bounds.origin.x < first.bounds.origin.x + first.bounds.size.width);

    step(app.press_key("right"));
    wait_text(&mut app, "sports-focused-event", "Lake City – Northport");
    step(app.press_key("left"));
    wait_text(&mut app, "sports-focused-event", "Northport – Lake City");
    app.engine().control().dispatch_event(
        second.id,
        EventKind::AccessibilityAction,
        EventPayload::Map(vec![("actionName", PayloadValue::Str("longpress".into()))]),
    );
    wait_text(&mut app, "menu-title", "Lake City – Northport");
}

#[test]
fn remote_skips_certified_gap_and_returns_to_the_same_game() {
    let Some(_home) = isolated!() else { return };
    let mut app = open(Idiom::Tv);
    step(app.press_key("right"));
    wait_text(&mut app, "sports-focused-event", "Northport – Summit");
    step(app.wait_for("id:sports-preview >> text:Arena 1"));

    step(app.press_key("enter"));
    wait_text(&mut app, "menu-title", "Northport – Summit");
    step(app.press_key("escape"));
    step(app.wait_for_gone("id:menu-title", Duration::from_secs(3)));
    wait_text(&mut app, "sports-focused-event", "Northport – Summit");
    step(app.wait_for("id:sports-preview >> text:Arena 1"));
}

#[test]
fn selecting_a_future_team_keeps_its_game_in_view_after_details_close() {
    let Some(_home) = isolated!() else { return };
    let mut app = open(Idiom::Desktop);
    step(app.press_key("right"));
    let team = "id:sports-timeline >> role:button[Summit]";
    step(app.wait_for(team));
    step(app.press(team));
    wait_text(&mut app, "menu-title", "Northport – Summit");

    step(app.press("id:menu-panel >> role:button[Back]"));
    step(app.wait_for_gone("id:menu-title", Duration::from_secs(3)));
    step(app.wait_for("id:sports-timeline >> role:cell[/Northport – Summit/]"));
}

#[test]
fn scores_toggle_shows_scores_in_the_timeline_and_hides_them_again() {
    let Some(_home) = isolated!() else { return };
    let mut app = open(Idiom::Desktop);
    let shown = "id:sports-game >> text:/68–64/";
    assert!(!app.screen().matches(shown).unwrap());
    let cell_bounds = |app: &Headless| {
        app.screen()
            .layout_nodes()
            .into_iter()
            .filter(|cell| cell.test_id.as_deref() == Some("sports-game"))
            .map(|cell| cell.bounds)
            .collect::<Vec<_>>()
    };
    let before = cell_bounds(&app);
    assert!(!before.is_empty());

    step(app.press("role:button[Show scores]"));
    step(app.wait_for(shown));
    assert_eq!(cell_bounds(&app), before);
    step(app.press("role:button[Hide scores]"));
    step(app.wait_for_gone(shown, Duration::from_secs(3)));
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
fn portrait_game_panel_keeps_back_in_view_and_the_selected_game() {
    let Some(_home) = isolated!() else { return };
    let mut app = open(Idiom::Desktop);
    step(app.set_viewport(Size::new(px(360.0), px(420.0))));
    let game = "id:sports-agenda-events >> role:button[Northport – Lake City]";
    step(app.wait_for(game));
    step(app.long_press(game));
    wait_text(&mut app, "menu-title", "Northport – Lake City");
    wait_text(&mut app, "menu-kicker", "NBA");

    let layout =
        |app: &Headless, selector: &str| app.screen().layout(selector).unwrap().unwrap().bounds;
    let back = "id:menu-panel >> role:button[Back]";
    let shown = layout(&app, back);
    assert!(shown.origin.y.0 + shown.size.height.0 <= 420.0);
    assert!(shown.origin.x.0 + shown.size.width.0 <= 360.0);
    let panel = layout(&app, "id:menu-panel");
    assert!(
        panel.size.width.0 <= 360.0,
        "the panel fits a narrow screen"
    );
    step(app.press(back));
    step(app.wait_for_gone("id:menu-title", Duration::from_secs(3)));
    assert!(app.screen().accessibility_state(game).unwrap().selected);
}

#[test]
fn group_and_team_menus_reorder_hide_and_restore_entries_by_identity() {
    let Some(_home) = isolated!() else { return };
    let mut app = open(Idiom::Desktop);
    let team = "role:button[Northport]";
    let group = "id:sports-groups >> role:tab[NBA]";
    let favorites = "id:sports-groups >> role:tab[Favorites]";
    let options = |label| format!("id:menu-panel >> role:menuitem[{label}]");
    let y = |app: &Headless, selector: &str| {
        app.screen()
            .layout(selector)
            .unwrap()
            .unwrap()
            .bounds
            .origin
            .y
    };

    step(app.wait_for(favorites));
    step(app.wait_for(team));
    let before = y(&app, team);
    step(app.right_click(team));
    step(app.press(&options("Move up")));
    step(app.wait_for_gone("id:menu-title", Duration::from_secs(3)));
    assert!(y(&app, team) < before);
    step(app.long_press(team));
    step(app.press(&options("Hide team")));
    step(app.wait_for_gone(team, Duration::from_secs(3)));

    step(app.right_click(group));
    step(app.press(&options("Hide group")));
    step(app.wait_for_gone(group, Duration::from_secs(3)));
    step(app.long_press(favorites));
    step(app.press(&options("Manage hidden items")));
    step(app.press(&options("Show NBA")));
    step(app.wait_for(group));
    step(app.long_press(favorites));
    step(app.press(&options("Manage hidden items")));
    step(app.press(&options("Show Northport")));
    step(app.press(group));
    step(app.wait_for(team));
}

#[test]
fn the_compact_rail_reveals_remote_focus_and_team_options_preserve_game_details() {
    let Some(_home) = isolated!() else { return };
    let mut app = open(Idiom::Desktop);
    step(app.set_viewport(Size::new(px(390.0), px(740.0))));
    let options = "role:button[More options for Northport – Summit]";
    step(app.wait_for(options));
    let settings = "id:sports-navigation-rail >> role:tab[Settings]";
    assert!(
        app.screen()
            .layout(settings)
            .unwrap()
            .is_some_and(|tab| tab.clipped)
    );
    step(app.press_key("left"));
    step(app.press_key("left"));
    for _ in 0..6 {
        step(app.press_key("down"));
    }
    step(app.wait_until(
        "focused destination is visible",
        Duration::from_secs(3),
        |screen| {
            screen
                .layout(settings)
                .unwrap()
                .is_some_and(|tab| !tab.hidden && !tab.clipped)
        },
    ));
    // Return through the Sports tab and to the upcoming game's own actions.
    for _ in 0..6 {
        step(app.press_key("up"));
    }
    step(app.press_key("right"));
    step(app.press(options));
    wait_text(&mut app, "menu-title", "Northport – Summit");
    let team = "id:menu-panel >> role:menuitem[More options for Northport]";
    step(app.press(team));
    let hide = "id:menu-panel >> role:menuitem[Hide team]";
    step(app.wait_for(hide));
    assert!(
        !app.screen()
            .matches("id:menu-panel >> role:menuitem[Move up]")
            .unwrap()
    );
    step(app.press("id:menu-panel >> role:button[Back]"));
    wait_text(&mut app, "menu-title", "Northport – Summit");
    step(app.press(team));
    step(app.press(hide));
    step(app.wait_for_gone("id:menu-title", Duration::from_secs(3)));
    step(app.wait_for_gone(options, Duration::from_secs(3)));
    assert!(
        app.screen()
            .matches("role:button[Bayview – Red Valley]")
            .unwrap()
    );
}

#[test]
fn rotating_to_the_agenda_moves_focus_off_a_game_hidden_on_that_layout() {
    let Some(_home) = isolated!() else { return };
    let mut app = open(Idiom::Desktop);
    let team = "role:button[Lake City]";
    step(app.wait_for(team));
    step(app.right_click(team));
    step(app.press("id:menu-panel >> role:menuitem[Hide team]"));
    step(app.wait_for_gone(team, Duration::from_secs(3)));
    wait_text(&mut app, "sports-focused-event", "Northport – Lake City");

    step(app.set_viewport(Size::new(px(390.0), px(740.0))));
    let remaining = "id:sports-agenda-events >> role:button[Northport – Summit]";
    step(app.wait_until(
        "the visible game on Northport’s row receives focus",
        Duration::from_secs(3),
        |screen| {
            screen
                .accessibility_state(remaining)
                .is_ok_and(|state| state.selected)
        },
    ));
    assert!(
        !app.screen()
            .matches("id:sports-agenda-events >> role:button[Northport – Lake City]")
            .unwrap()
    );
    step(app.press_key("enter"));
    wait_text(&mut app, "menu-title", "Northport – Summit");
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
    let schedule_only = "Not on your channels";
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
    assert!(
        !app.screen()
            .matches("id:sports-agenda-actions >> role:button[/^(Enable|Disable) fixture data$/]")
            .unwrap()
    );
    let game = "id:sports-agenda-events >> role:button[Northport – Lake City]";
    step(app.press(game));
    assert!(!app.screen().matches("id:sports-fixture-consent").unwrap());
    wait_text(&mut app, "menu-title", "Northport – Lake City");
    step(app.wait_for(
        "id:menu-panel >> text:None of your channels lists this game. Your provider may not carry it.",
    ));
    assert!(
        !app.screen()
            .matches("id:menu-panel >> role:menuitem[/Verified/]")
            .unwrap()
    );
    step(app.press("id:menu-panel >> role:button[Back]"));
    step(app.wait_for_gone("id:menu-title", Duration::from_secs(3)));

    step(app.press("id:sports-corner-back"));
    step(app.wait_for_gone("id:sports-screen", Duration::from_secs(3)));
    step(app.wait_for("id:wizard-welcome-sports"));
    crate::device_signals::report(&mut app, "tablet", false, false);
    assert!(app.screen().matches("id:wizard-welcome-sports").unwrap());

    step(app.press("id:wizard-welcome-sports"));
    step(app.press("id:sports-screen >> role:button[Settings]"));
    let setting = "id:settings-content >> role:switch[/^Fixture data/]";
    step(app.wait_for(setting));
    assert_eq!(
        app.screen().accessibility_state(setting).unwrap().checked,
        Some(Checked::True)
    );
    let blocked = home.data_dir().join("settings.json.tmp");
    std::fs::create_dir(&blocked).unwrap();
    step(app.press(setting));
    step(
        app.wait_for("text:Settings could not be saved. Check storage permissions and try again."),
    );
    assert_eq!(
        app.screen().accessibility_state(setting).unwrap().checked,
        Some(Checked::False)
    );
    std::fs::remove_dir(&blocked).unwrap();

    step(app.press("id:settings-content >> role:button[Close]"));
    step(app.wait_for_gone("id:settings-screen", Duration::from_secs(3)));
    let cancel = "id:sports-fixture-consent >> role:button[Cancel]";
    step(app.press(cancel));
    step(app.wait_for("id:wizard-welcome-sports"));
    step(app.press("id:wizard-welcome-sports"));
    step(app.press("id:sports-fixture-consent >> role:button[Enable fixture data]"));
    wait_text(&mut app, "sports-agenda-watch-state", schedule_only);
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
    wait_text(&mut app, "menu-title", "Northport – Lake City");

    step(app.press_key("escape"));
    step(app.wait_for_gone("id:menu-title", Duration::from_secs(3)));
    step(app.wait_for(result));
    assert!(app.screen().accessibility_state(result).unwrap().selected);

    step(app.set_viewport(Size::new(px(680.0), px(1000.0))));
    assert!(app.screen().accessibility_state(result).unwrap().selected);
    step(app.press("id:search-screen >> role:button[Close]"));
    step(app.wait_for_gone("id:search-screen", Duration::from_secs(3)));
    let game = "id:sports-agenda-events >> role:button[Northport – Lake City]";
    step(app.wait_for(game));
    assert!(app.screen().accessibility_state(game).unwrap().selected);
    step(app.press("id:sports-corner-back"));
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
    const TAB: &str = "id:navigation-rail >> role:tab[Sports hub]";
    const SETTINGS: &str = "id:navigation-rail >> role:tab[Settings]";
    const SWITCH: &str = "id:settings-content >> role:switch[/^Sports Hub/]";
    const FIXTURES: &str = "id:settings-content >> role:switch[/^Fixture data/]";
    const CLOSE: &str = "id:settings-content >> role:button[Close]";
    const WAIT: Duration = Duration::from_secs(5);

    let open_setting = |app: &mut Headless| {
        open_rail_item(app, "Settings");
        step(app.press("id:settings-content >> role:tab[Sports]"));
        step(app.wait_for(SWITCH));
    };
    let toggle = |app: &mut Headless, switch: &str, key: &str, enabled| {
        step(app.press(switch));
        let expected = if enabled {
            Checked::True
        } else {
            Checked::False
        };
        step(
            app.wait_until("Sports settings toggle state", WAIT, |screen| {
                screen
                    .accessibility_state(switch)
                    .is_ok_and(|state| state.checked == Some(expected))
            }),
        );
        step(app.wait_outside("saved Sports setting", WAIT, || {
            std::fs::read_to_string(&path).ok().is_some_and(|json| {
                Settings::from_json(&json).is_ok_and(|(settings, _)| {
                    settings.stored(key, &Target::Global) == Some(&Value::Bool(enabled))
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

    toggle(app, SWITCH, SPORTS_ENABLED.as_str(), true);
    open_rail(app);
    step(app.press(TAB));
    step(app.wait_for("id:sports-screen >> text:Northport – Lake City"));
    step(app.wait_for("id:sports-screen >> text:Not on your channels"));
    assert!(
        !app.screen()
            .matches("id:sports-screen >> role:button[/^(Enable|Disable) fixture data$/]")
            .unwrap()
    );
    assert!(!app.screen().matches("id:sports-fixture-consent").unwrap());

    step(app.press("id:sports-corner-back"));
    step(app.wait_for_gone("id:sports-screen", WAIT));
    open_setting(app);
    toggle(
        app,
        FIXTURES,
        iptv_settings::keys::SPORTS_ESPN_FIXTURES.as_str(),
        false,
    );
    open_rail(app);
    step(app.press(TAB));
    step(app.wait_for("id:sports-empty >> text:/^(No sports airings listed on your channels|Sports guide coverage is unavailable)$/"));
    assert!(
        !app.screen()
            .matches("id:sports-screen >> text:Northport – Lake City")
            .unwrap()
    );

    step(app.press("id:sports-corner-back"));
    step(app.wait_for_gone("id:sports-screen", WAIT));
    open_setting(app);
    toggle(app, SWITCH, SPORTS_ENABLED.as_str(), false);
    open_rail(app);
    step(app.wait_for_gone(TAB, WAIT));
}
