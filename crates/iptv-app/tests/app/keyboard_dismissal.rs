//! A floating IME reports visibility changes with an inset height of zero.

use crate::AppHeadlessExt;
use crate::{Headless, personalization};
use personalization::step;
use std::time::Duration;

use nsh_core::{Command, EventKind, EventPayload, NodeId};
use nsh_tv::RemoteKey;

fn node(app: &Headless, test_id: &str) -> NodeId {
    app.screen()
        .layout_nodes()
        .into_iter()
        .find(|node| node.test_id.as_deref() == Some(test_id))
        .unwrap_or_else(|| panic!("missing {test_id}"))
        .id
}

fn visibility(app: &mut Headless, visible: bool) {
    app.engine().control().dispatch_event(
        node(app, "ime-visibility"),
        EventKind::NativeEvent,
        EventPayload::Native {
            name: "visibility".into(),
            data: visible.into(),
        },
    );
    app.settle();
    step(app.wait(Duration::ZERO));
}

fn unfocused(app: &Headless, field: NodeId) -> bool {
    app.screen()
        .commands()
        .iter()
        .any(|(id, command)| *id == field && matches!(command, Command::Blur))
}

fn fixture(here: &str) -> Option<personalization::Fixture> {
    let home = crate::isolated::run_with_env(here, &[("IPTV_TEST_FLOATING_IME", "1")])?;
    Some(personalization::start(home, iptv_settings::Settings::new()))
}

#[test]
fn search_blurs_only_after_the_floating_keyboard_was_shown_and_hidden() {
    fn here() {}
    let Some(mut fixture) = fixture(std::any::type_name_of_val(&here)) else {
        return;
    };
    let app = &mut fixture.app;

    step(app.press_remote(RemoteKey::Search));
    step(app.wait_for("id:search-field"));
    let field = node(app, "search-field");
    app.clear_commands();
    visibility(app, false);
    assert!(!unfocused(app, field), "initial hidden state keeps editing");
    visibility(app, true);
    step(app.type_text("id:search-field", "Local"));
    step(app.run_for(Duration::from_millis(200)));
    let tab = "id:search-screen >> text:Channels · 3";
    step(app.wait_for(tab));
    assert!(!unfocused(app, field), "typing keeps the editor focused");

    visibility(app, false);
    assert!(unfocused(app, field), "dismissal must end native input");
    assert_eq!(
        app.screen().input_text("id:search-field").unwrap(),
        Some("Local")
    );
    let before = app.screen().span_style(tab).unwrap().color;
    step(app.press_key("down"));
    assert_ne!(
        app.screen().span_style(tab).unwrap().color,
        before,
        "the first Down focuses the Search tab"
    );

    step(app.press_key("up"));
    step(app.press_key("enter"));
    visibility(app, true);
    app.clear_commands();
    visibility(app, false);
    assert!(
        unfocused(app, field),
        "the reopened editor is dismissed again"
    );
}

#[test]
fn a_late_program_index_keeps_the_dismissed_search_field_focused() {
    fn here() {}
    let Some(mut fixture) = fixture(std::any::type_name_of_val(&here)) else {
        return;
    };
    let app = &mut fixture.app;
    // Adopting the full stored guide after the first rows appear can
    // invalidate an index and arm a new 30 ms timer while Search is open.
    step(
        app.wait_outside("stored guide adopted", Duration::from_secs(20), || {
            iptv_app::startup::marked("guide window shown")
        }),
    );
    let index = iptv_runtime::boundary_delay::hold_next("search", "program_index");

    step(app.press_remote(RemoteKey::Search));
    step(app.wait_for("id:search-field"));
    visibility(app, true);
    step(app.type_text("id:search-field", "Local"));
    step(app.run_for(Duration::from_millis(200)));
    let tab = "id:search-screen >> text:Channels · 3";
    step(app.wait_for(tab));
    // The debounce advance also fired the index timer. Only the worker remains.
    step(app.wait_outside(
        "program index ready to publish",
        Duration::from_secs(5),
        || index.is_entered(),
    ));
    visibility(app, false);

    index.release();
    step(app.wait_for("id:search-screen >> text:Programs · no guide data"));
    let before = app.screen().span_style(tab).unwrap().color;
    step(app.press_key("down"));
    assert_ne!(
        app.screen().span_style(tab).unwrap().color,
        before,
        "Down should move from the search field to the tabs"
    );
}

#[test]
fn multiview_picker_blurs_after_the_floating_keyboard_is_hidden() {
    fn here() {}
    let Some(mut fixture) = fixture(std::any::type_name_of_val(&here)) else {
        return;
    };
    let app = &mut fixture.app;

    step(app.press("id:guide-channel >> text:Local A"));
    step(app.run_for(Duration::from_millis(500)));
    step(app.wait_for("text:▶"));
    step(app.press("id:guide-channel >> text:Local A"));
    step(app.press("label:Video"));
    step(app.wait_for("label:Multiview"));
    step(app.press("label:Multiview"));
    let field = "id:multiview-channel-search";
    step(app.wait_for(field));
    step(app.type_text(field, "Local B"));
    let row = "id:multiview-picker-channels >> text:2  Local B";
    step(app.wait_for(row));
    let field_id = node(app, "multiview-channel-search");
    visibility(app, true);
    app.clear_commands();

    visibility(app, false);
    assert!(unfocused(app, field_id), "dismissal must end native input");
    assert_eq!(app.screen().input_text(field).unwrap(), Some("Local B"));
    let before = app.screen().span_style(row).unwrap().color;
    step(app.press_key("down"));
    assert_ne!(
        app.screen().span_style(row).unwrap().color,
        before,
        "the first Down focuses the filtered channel"
    );
}

#[test]
fn wizard_backdrop_hides_keyboard_but_keeps_the_draft_until_done_or_cancel() {
    use nsh_core::{Point, ROOT_ID, ViewKind, prelude::px};

    let Some(_home) = isolated!() else { return };
    let mut app = crate::cov_data::start();
    step(app.wait_for_first_run_wizard("id:wizard-welcome"));
    step(app.press("id:wizard-welcome-add"));
    let row = "id:wizard-field-PlaylistUrl";
    let backdrop = "id:wizard-entry-backdrop";
    let url = "https://example.test/list.m3u";
    for action in ["Cancel", "Done"] {
        step(app.press(row));
        step(app.wait_for(backdrop));
        let field = app
            .screen()
            .layout_nodes()
            .into_iter()
            .find(|node| node.kind == ViewKind::Input && !node.hidden)
            .expect("wizard URL input");
        let input = format!("view:{}", field.id);
        assert_eq!(app.screen().input_field_text(&input).unwrap(), Some(""));
        step(app.type_text(&input, url));
        assert_eq!(app.screen().input_field_text(&input).unwrap(), Some(url));
        app.clear_commands();
        step(app.press_at(backdrop, Point::new(px(8.0), px(8.0))));
        assert!(
            unfocused(&app, ROOT_ID),
            "outside tap requests IME dismissal"
        );
        assert_eq!(app.screen().input_field_text(&input).unwrap(), Some(url));
        step(app.press(&format!("text:{action}")));
        step(app.wait_for_gone(backdrop, Duration::from_secs(3)));
    }
    step(app.wait_for(&format!("{row} >> text:{url}")));
}

/// Android spends an arrow press on finding a focus while no view of the app
/// has one, so the closed editor must leave the focus on the app's own root.
#[test]
fn a_closed_setup_field_gives_the_remote_its_focus_back() {
    use nsh_core::ViewKind;

    let Some(_home) = isolated!() else { return };
    iptv_app::use_remote_key_phases();
    let mut app = crate::cov_data::start();
    step(app.wait_for_first_run_wizard("id:wizard-welcome"));
    step(app.press("id:wizard-welcome-add"));
    for close in ["submit", "Done", "Cancel"] {
        step(app.press("id:wizard-field-PlaylistUrl"));
        step(app.wait_for("id:wizard-entry-backdrop"));
        let field = app
            .screen()
            .layout_nodes()
            .into_iter()
            .find(|node| node.kind == ViewKind::Input && !node.hidden)
            .expect("wizard URL input");
        let input = format!("view:{}", field.id);
        step(app.type_text(&input, "https://example.test/list.m3u"));
        app.clear_commands();
        if close == "submit" {
            step(app.submit(&input));
        } else {
            step(app.press(&format!("text:{close}")));
        }
        step(app.wait_for_gone("id:wizard-entry-backdrop", Duration::from_secs(3)));

        let moves: Vec<_> = app
            .screen()
            .commands()
            .iter()
            .filter(|(_, command)| matches!(command, Command::Focus | Command::Blur))
            .cloned()
            .collect();
        assert!(
            matches!(moves.last(), Some((node, Command::Focus)) if *node != field.id),
            "{close} left the remote without a focus: {moves:?}"
        );
    }
}
