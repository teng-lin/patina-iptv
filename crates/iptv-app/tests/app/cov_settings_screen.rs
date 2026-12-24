//! The guide's menu, the favorites editor and the settings screen,
//! headless: the menu's items (search, favorites, details, guide data,
//! play from the beginning, disabled items), the favorites editor by
//! keys and taps, and every kind of settings row and editor (a switch, a
//! choice with swatches, a stepper, a text with a rejected value, a
//! confirmation, the remote's key list, commands that open other screens
//! or update the guide), what they store, and Back at the top level,
//! which is the platform's.
//!
//! Synthetic data only: a playlist "picked" from a file, with a local
//! XMLTV guide.

use crate::AppHeadlessExt;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::headless::Headless;
use iptv_epg::format_xmltv_time;
use iptv_settings::Value;
use nsh_core::Checked;
use nsh_core::picker::PickedFile;
use nsh_core::{ImageData, Size, element::Root, prelude::*};
use nsh_engine::EngineConfig;
use nsh_testing::Screen;

const IMPORT: Duration = Duration::from_secs(30);
const GONE: Duration = Duration::from_secs(3);
const DESCRIPTION: &str = "Generated synopsis from the imported guide.";

#[track_caller]
fn step(r: Result<(), String>) {
    if let Err(e) = r {
        panic!("{e}");
    }
}

fn guide(now: i64) -> String {
    let mut xml = String::from("<?xml version=\"1.0\"?><tv>");
    for (id, title) in [("one", "Quiet Harbour"), ("two", "Golden Engine")] {
        xml.push_str(&format!(
            "<channel id=\"{id}\"><display-name>{id}</display-name></channel>\
             <programme channel=\"{id}\" start=\"{}\" stop=\"{}\"><title>{title}</title><desc>{DESCRIPTION}</desc></programme>",
            format_xmltv_time(now - 1800),
            format_xmltv_time(now + 1800)
        ));
    }
    xml + "</tv>"
}

#[track_caller]
fn saved(app: &mut Headless, home: &Path, key: &str, expected: Value) {
    let path = crate::isolated::data_dir(home).join("settings.json");
    crate::personalization::saved_settings(app, &path, |settings| {
        settings.stored(key, &iptv_settings::Target::Global) == Some(&expected)
    });
}

#[test]
fn menus_favorites_and_settings() {
    let Some(home) = isolated!() else { return };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let guide_path = home.path().join("guide.xml");
    std::fs::write(&guide_path, guide(now)).unwrap();
    let playlist = format!(
        "#EXTM3U url-tvg=\"{}\"\n\
         #EXTINF:-1 tvg-id=\"one\" catchup=\"shift\" catchup-days=\"3\" group-title=\"News\",Test Channel One\nhttp://stream.example.test/1.m3u8\n\
         #EXTINF:-1 tvg-id=\"two\" group-title=\"News\",Test Channel Two\nhttp://stream.example.test/2.m3u8\n",
        guide_path.display()
    );
    let config = EngineConfig {
        viewport: Size::new(px(1920.0), px(1080.0)),
        ..EngineConfig::new(Root::of::<iptv_app::App>())
    };
    let mut app = Headless::start_controlled(crate::headless::settings_config(config)).unwrap();
    app.answer_picks_myself();
    step(app.wait_for("id:wizard-welcome"));
    step(app.press("id:wizard-welcome-add"));
    step(app.press("id:wizard-source-type"));
    step(app.wait_for("text:Playlist file"));
    step(app.press("text:Playlist file"));
    step(app.wait_for("text:Choose a file…"));
    step(app.press("text:Choose a file…"));
    // The request can arrive after the tap settles.
    step(
        app.wait_until("the playlist file picker", nsh_testing::WAIT, |screen| {
            !screen.picks().is_empty()
        }),
    );
    step(app.answer_pick(vec![PickedFile::new(
        "synthetic.m3u",
        "audio/x-mpegurl",
        ImageData::new(playlist.into_bytes()),
    )]));
    step(app.wait_for("text:synthetic.m3u"));
    step(app.press("text:Add playlist"));
    step(app.wait_for_import("text:Playlist added"));
    step(app.press("text:Watch"));
    step(app.wait_for_within("text:Golden Engine", IMPORT));

    menu(&mut app);
    favorites(&mut app);
    settings(&mut app, home.path());
    leaving(&mut app);

    // Last (its field keeps the keyboard focus once it hides): keys in the
    // menu, Down to the next item and back, OK on Search opens it.
    step(app.press_key("right"));
    step(app.press_key("right"));
    open_menu(&mut app);
    step(app.press_key("down"));
    step(app.press_key("up"));
    step(app.press_key("enter"));
    step(app.wait_for("text:No recent searches yet"));
    step(app.press("id:search-screen >> role:button[Close]"));
    step(app.wait_for_gone("text:No recent searches yet", GONE));
}

/// Back (Escape) until `done` holds: a screen over another may first end
/// typing in its field.
#[track_caller]
fn back_until(app: &mut Headless, done: impl Fn(&Screen) -> bool) {
    for _ in 0..4 {
        if done(app.screen()) {
            return;
        }
        step(app.back());
    }
    assert!(done(app.screen()), "still open: {:?}", app.screen().texts());
}

/// The full menu on the focused program's header.
#[track_caller]
fn open_menu(app: &mut Headless) {
    crate::personalization::open_program_menu(app);
    step(app.wait_for("text:Manage favorites…"));
}

fn menu(app: &mut Headless) {
    // The menu names the program, the channel and the list; it offers no
    // placeholder for what the app cannot do.
    open_menu(app);
    assert!(app.screen().matches("role:menuitem").unwrap());
    step(app.wait_for("text:/^Quiet Harbour · /"));
    step(app.wait_for("text:Test Channel One >> nth=1"));
    for placeholder in ["Open in another player", "Remind me", "Save to my list"] {
        assert!(!app.shows(placeholder), "{placeholder} is not offered");
    }
    // Favorites: added, and the menu then offers to remove it.
    step(app.press("text:Add to favorites"));
    step(app.wait_for_gone("text:Manage favorites…", GONE));
    open_menu(app);
    step(app.wait_for("text:Remove from favorites"));
    // Menu again closes it.
    step(app.press_key("m"));
    step(app.wait_for_gone("text:Remove from favorites", GONE));

    // Details: the description over the guide; Back closes it, as does a
    // tap.
    open_menu(app);
    step(app.press("text:Details"));
    step(app.wait_for(&format!("text:{DESCRIPTION}")));
    step(app.wait_for("text:/^Test Channel One · /"));
    step(app.press_key("backspace"));
    step(app.wait_until("details hidden", GONE, |s| {
        !s.texts()
            .iter()
            .any(|t| t.starts_with("Test Channel One · "))
    }));
    open_menu(app);
    step(app.press("text:Details"));
    step(app.wait_for("text:/^Test Channel One · /"));
    step(app.press_key("m"));
    step(app.wait_until("details hidden", GONE, |s| {
        !s.texts()
            .iter()
            .any(|t| t.starts_with("Test Channel One · "))
    }));
    open_menu(app);
    step(app.press("text:Details"));
    step(app.wait_for("text:/^Test Channel One · /"));
    step(app.press(&format!("text:{DESCRIPTION}")));
    step(app.wait_until("details hidden", GONE, |s| {
        !s.texts()
            .iter()
            .any(|t| t.starts_with("Test Channel One · "))
    }));

    // Guide data for the channel: its chooser; Back closes it.
    open_menu(app);
    step(app.press("text:Choose guide data…"));
    step(app.wait_for("text:Guide data for Test Channel One"));
    assert!(!app.shows("Manage favorites…"));
    // Back ends typing in its search field, then closes it.
    back_until(app, |s| !s.shows("Guide data for Test Channel One"));

    // Back closes the menu.
    open_menu(app);
    step(app.back());
    step(app.wait_for_gone("text:Manage favorites…", GONE));

    // Play from the beginning: the replay, full screen; Back returns.
    open_menu(app);
    step(app.press("text:Play from the beginning"));
    step(app.wait_for_gone("text:Manage favorites…", GONE));
    step(app.wait_for("text:▶"));
    step(app.back());
    step(app.back());
    step(app.wait_for("role:grid[All channels]"));
}

/// The favorites editor's title (empty while it is closed).
const EDITOR: &str = "text:/^Favorites · /";

fn favorites(app: &mut Headless) {
    // Opened on the list on screen: one of two starred (Channel One).
    open_menu(app);
    step(app.press("text:Manage favorites…"));
    step(app.wait_for("text:/^Favorites · .* · 1 of 2$/"));
    step(app.wait_for("text:Tap a channel to add or remove it"));
    assert!(app.screen().matches("role:checkbox").unwrap());
    // Left preserves favorites; Right adds all, OK toggles the focused one.
    step(app.press_key("left"));
    step(app.wait_for("text:/ · 1 of 2$/"));
    step(app.wait_for(
        "text:OK add or remove   ▲ toolbar above first channel   ▶ add all in this list   Back done",
    ));
    step(app.press_key("right"));
    step(app.wait_for("text:/ · 2 of 2$/"));
    step(app.press_key("down"));
    step(app.press_key("up"));
    step(app.press_key("enter"));
    step(app.wait_for("text:/ · 1 of 2$/"));
    // Taps: a row toggles, the buttons do the whole list.
    step(app.press("text:☆"));
    step(app.wait_for("text:/ · 2 of 2$/"));
    step(app.press("text:Remove all"));
    step(app.wait_for("id:favorites-clear-confirmation"));
    step(app.wait_for("text:/ · 2 of 2$/"));
    step(app.press("id:favorites-clear-confirmation >> text:Cancel"));
    step(app.wait_for_gone("id:favorites-clear-confirmation", GONE));
    step(app.wait_for("text:/ · 2 of 2$/"));
    step(app.press("text:Remove all"));
    step(app.wait_for("id:favorites-clear-confirmation"));
    step(app.back());
    step(app.wait_for_gone("id:favorites-clear-confirmation", GONE));
    step(app.wait_for("text:/ · 2 of 2$/"));
    step(app.press("text:Remove all"));
    step(app.wait_for("id:favorites-clear-confirmation"));
    step(app.press("id:favorites-clear-confirmation >> text:Remove all"));
    step(app.wait_for_gone("id:favorites-clear-confirmation", GONE));
    step(app.wait_for("text:/ · 0 of 2$/"));
    step(app.press("text:Add all"));
    step(app.wait_for("text:/ · 2 of 2$/"));
    step(app.press("text:Done"));
    step(app.wait_for_gone(EDITOR, GONE));
    // Back (a key) leaves it too.
    open_menu(app);
    step(app.press("text:Manage favorites…"));
    step(app.wait_for(EDITOR));
    step(app.back());
    step(app.wait_for_gone(EDITOR, GONE));
}

/// The text field of a text sheet, if one is open.
fn field_id(screen: &Screen) -> Option<u32> {
    screen
        .layout_nodes()
        .into_iter()
        .filter(|n| matches!(n.kind, nsh_core::ViewKind::Input) && !n.hidden)
        .map(|n| n.id)
        .next_back()
}

/// The text sheet's field, as a selector, once it is open.
#[track_caller]
fn input(app: &mut Headless) -> String {
    step(app.wait_until("the text sheet", GONE, |s| field_id(s).is_some()));
    format!("view:{}", field_id(app.screen()).unwrap())
}

#[track_caller]
fn sheet_closed(app: &mut Headless) {
    step(app.wait_until("the text sheet closed", GONE, |s| field_id(s).is_none()));
}

/// Waits for the settings row `label` to read `value`.
fn row_value(app: &mut Headless, label: &str, value: &str) {
    let (label, value) = (label.to_owned(), value.to_owned());
    step(app.wait_until(
        &format!("{label} reading {value}"),
        Duration::from_secs(3),
        move |s| {
            let texts = s.texts();
            texts
                .iter()
                .position(|t| *t == label)
                .is_some_and(|i| texts[i..].iter().take(4).any(|t| *t == value))
        },
    ));
}

const PAGES_HINT: &str = "text:▲▼ page   ▶ OK its settings   Back close";
const ROWS_HINT: &str = "text:▲▼ move   OK change   ◀ Back pages";
/// The menu's Settings.
const MENU_SETTINGS: &str = "text:Settings >> nth=0";

fn settings(app: &mut Headless, home: &Path) {
    let mixed = crate::headless::mixed_settings_active();
    open_menu(app);
    step(app.press(MENU_SETTINGS));
    step(app.wait_for_settings_renderer());
    step(app.wait_for_settings_row(
        "general.resume_last_channel",
        "Play the last channel on start",
        "switch",
    ));
    if mixed {
        step(app.wait_for("id:tsx-settings >> id:active-page-general"));
        step(app.wait_for("id:tsx-settings >> id:row-list"));
    }
    assert!(app.screen().matches("role:tab").unwrap());
    assert!(app.screen().matches("role:switch").unwrap());
    assert!(
        !app.screen()
            .accessibility_state("role:switch[/Play the last channel on start/]")
            .unwrap()
            .selected
    );
    // The pages, by keys: the hint, and what the page offers.
    step(app.press_key("down"));
    step(app.press_key("up"));
    step(app.wait_for(PAGES_HINT));
    step(app.wait_for("text:/^\\d+ of \\d+ settings here can be changed now$/"));
    // Into the rows: the startup switches come first. Backup and Restore,
    // under Data and privacy, say what a backup holds and what a restore
    // replaces; globally unavailable rows do not interrupt navigation.
    const FIRST: &str = "text:Start playing the channel that was on when the app was last closed.";
    const BACKUP: &str = "text:Write playlists with their logins, settings and history to an unencrypted backup file.";
    step(app.press_key("right"));
    step(app.wait_for(ROWS_HINT));
    // Screens that offer a layout put its row above them. The native ones and
    // the rollback bundle offer none.
    if app
        .screen()
        .matches("id:tsx-settings >> id:row-general.layout")
        .unwrap()
    {
        step(
            app.wait_for("text:Choose how Patina looks. Your channels and settings stay the same."),
        );
        step(app.press_key("down"));
    }
    step(app.wait_for(FIRST));
    for _ in 0..10 {
        if app.screen().matches(BACKUP).unwrap() {
            break;
        }
        step(app.press_key("down"));
    }
    step(app.wait_for(BACKUP));
    step(app.press_key("down"));
    step(
        app.wait_for("text:Replace all data from a Patina backup or add playlists from TiviMate."),
    );
    for _ in 0..10 {
        if app.screen().matches(FIRST).unwrap() {
            break;
        }
        step(app.press_key("up"));
    }
    step(app.wait_for(FIRST));
    // A failed write is visible and leaves the live setting unchanged.
    let data = crate::isolated::data_dir(home);
    let blocked = data.join("settings.json.tmp");
    std::fs::create_dir(&blocked).unwrap();
    row_value(app, "Play the last channel on start", "On");
    step(app.press_key("enter"));
    step(
        app.wait_for("text:Settings could not be saved. Check storage permissions and try again."),
    );
    row_value(app, "Play the last channel on start", "On");
    std::fs::remove_dir(&blocked).unwrap();
    // Retrying persists the setting once the write failure is removed.
    step(app.press_key("enter"));
    row_value(app, "Play the last channel on start", "Off");
    saved(app, home, "general.resume_last_channel", Value::Bool(false));
    // Unimplemented settings are absent on test and production configurations alike.
    assert!(!app.screen().matches("text:On-screen keyboard").unwrap());
    assert!(!app.screen().matches("text:Not available yet").unwrap());

    // The Playlists page: each playlist with its check box, then adding,
    // refreshing and ordering them; no default User-Agent (#366).
    step(app.open_settings_page("playlists", "Playlists"));
    step(app.wait_for("text:Add a playlist"));
    assert!(!app.screen().matches("text:Default User-Agent").unwrap());
    assert!(app.screen().matches("text:Manage playlists").unwrap());
    step(app.wait_for("role:checkbox[/^synthetic/]"));
    // One playlist: nothing to arrange.
    assert!(!app.screen().matches("text:Reorder playlists").unwrap());
    // Shown in lists (its check box; `combined_playlists` hides one).
    assert!(
        app.screen()
            .accessibility_state("role:checkbox[/^synthetic/]")
            .is_ok_and(|state| state.checked == Some(nsh_core::Checked::True))
    );

    appearance(app, home);
    guide_data(app, home);
    other_pages(app);

    // Back: the rows, then the pages, then the screen closes; it opens on
    // the page shown last.
    step(app.open_settings_page("remote", "Keyboard"));
    step(app.press_key("right"));
    step(app.wait_for(ROWS_HINT));
    step(app.back());
    step(app.wait_for(PAGES_HINT));
    step(app.press_key("left"));
    step(app.back());
    step(app.wait_for_gone(PAGES_HINT, GONE));
    if mixed {
        step(app.wait_for_gone("id:tsx-settings", GONE));
    }
    open_menu(app);
    step(app.press(MENU_SETTINGS));
    step(app.wait_for_settings_renderer());
    step(app.wait_for_settings_row("remote.customize", "Edit keyboard shortcuts", "button"));
    let edit_keys =
        crate::headless::settings_row_selector("remote.customize", "Edit keyboard shortcuts");
    step(app.press_key("backspace"));
    step(app.wait_for_gone("text:Edit keyboard shortcuts", GONE));
    step(app.wait_for_gone(&edit_keys, GONE));
    if mixed {
        step(app.wait_for_gone("id:tsx-settings", GONE));
    }
}

fn appearance(app: &mut Headless, home: &Path) {
    let mixed = crate::headless::mixed_settings_active();
    // A color: the choice at the right, the current one ticked, each with
    // its swatch; a tap picks.
    step(app.open_settings_page("appearance", "Appearance"));
    step(app.wait_for_settings_row("appearance.accent", "Accent color", "button"));
    row_value(app, "Accent color", "Blue");
    step(app.press_settings_row("appearance.accent", "Accent color", "button"));
    step(app.wait_for(crate::headless::settings_editor_selector()));
    if mixed {
        step(app.wait_for("id:tsx-settings >> id:swatch-option-0"));
        step(app.wait_for("id:tsx-settings >> id:active-option-2"));
    }
    step(app.wait_for("text:✓  Blue"));
    assert!(app.screen().matches("role:option").unwrap());
    let red = if mixed {
        "id:tsx-settings >> role:option[Red]"
    } else {
        "text:Red"
    };
    step(app.press(red));
    step(app.wait_for_gone("text:✓  Blue", GONE));
    row_value(app, "Accent color", "Red");
    saved(app, home, "appearance.accent", Value::color("red"));
    // By keys: OK opens, Down moves, OK picks; Back cancels.
    step(app.press_settings_row("appearance.background", "Background color", "button"));
    step(app.wait_for(crate::headless::settings_editor_selector()));
    step(app.wait_for("text:✓  Dark"));
    step(app.back());
    step(app.wait_for_gone("text:✓  Dark", GONE));
    step(app.press_key("enter"));
    step(app.wait_for("text:▲▼ choose   OK keep   Back cancel"));
    step(app.back());
    step(app.wait_for(ROWS_HINT));
    step(app.press_key("enter"));
    step(app.wait_for("text:▲▼ choose   OK keep   Back cancel"));
    step(app.press_key("down"));
    step(app.press_key("pagedown"));
    step(app.press_key("pageup"));
    step(app.press_key("enter"));
    step(app.wait_for(ROWS_HINT));

    // A number: the stepper with its range; − and + by taps and keys,
    // Cancel keeps the old value, Keep (or OK) the new one.
    let label = "Video showing through screens";
    let trans_row = crate::headless::settings_row_selector("appearance.ui_transparency", label);
    step(app.wait_for_settings_row("appearance.ui_transparency", label, "button"));
    row_value(app, label, "20 %");
    step(app.press(&trans_row));
    step(app.wait_for(crate::headless::settings_editor_selector()));
    step(app.wait_for("text:From 0 % to 80 %, in steps of 5 %"));
    step(app.wait_for("text:◀  20 %  ▶"));
    step(app.press_settings_editor_button("plus", "+"));
    step(app.wait_for("text:◀  25 %  ▶"));
    step(app.press_settings_editor_button("cancel", "Cancel"));
    step(app.wait_for_gone("text:◀  25 %  ▶", GONE));
    row_value(app, label, "20 %");
    step(app.press(&trans_row));
    step(app.press_settings_editor_button("minus", "−"));
    step(app.wait_for("text:◀  15 %  ▶"));
    step(app.press_settings_editor_button("save", "Keep"));
    row_value(app, label, "15 %");
    saved(app, home, "appearance.ui_transparency", Value::Int(15));
    step(app.press(&trans_row));
    step(app.press_key("right"));
    step(app.wait_for("text:◀  20 %  ▶"));
    step(app.wait_for("text:◀▶ change   OK keep   Back cancel"));
    step(app.press_key("pageup"));
    step(app.wait_for("text:◀  70 %  ▶"));
    step(app.press_key("enter"));
    row_value(app, label, "70 %");
    saved(app, home, "appearance.ui_transparency", Value::Int(70));
}

fn guide_data(app: &mut Headless, home: &Path) {
    step(app.open_settings_page("epg", "TV guide data"));
    row_value(app, "Update guide", "Every day");
    for retired in [
        "Update the guide now",
        "Delete stored guide data",
        "Add a guide source",
        "Download the guide every",
        "Update when the app starts",
        "Update after a playlist changes",
        "Keep finished programs for",
        "Keep program descriptions",
    ] {
        assert!(
            !app.screen().matches(&format!("text:{retired}")).unwrap(),
            "{retired}"
        );
    }
    step(app.press_settings_row("epg.manage_sources", "Guide sources", "button"));
    let sources = "text:/^Guide data · /";
    step(app.wait_for(sources));
    step(app.press("text:Update the guide now"));
    step(app.run_until("the guide updated", IMPORT, |s| {
        s.texts().iter().any(|t| t.starts_with("Last update "))
    }));
    let guide_path = home.join("guide.xml");
    let kept = std::fs::read(&guide_path).unwrap();
    std::fs::remove_file(&guide_path).unwrap();
    step(app.press("text:Update the guide now"));
    step(app.wait_for_import("id:guide-data-list >> text:Retry"));
    step(app.press("text:1.  The provider's guide"));
    let retry = "id:guide-source-actions >> text:Retry";
    step(app.wait_for(retry));
    step(app.run_for(Duration::from_millis(2_500)));
    step(app.wait_for_gone("text:Guide updated", GONE));
    std::fs::write(&guide_path, kept).unwrap();
    step(app.press(retry));
    step(app.wait_for_import("text:Guide updated"));
    assert!(app.screen().matches(retry).unwrap());
    step(app.back());
    step(app.wait_for_gone("id:guide-source-actions", GONE));
    step(app.wait_for_gone("id:guide-data-list >> text:Retry", IMPORT));
    step(app.press("text:Delete stored guide data"));
    let confirm = "text:/^Delete guide data for /";
    step(app.wait_for(confirm));
    step(app.wait_for(concat!(
        "text:The stored programs from every guide source of this playlist are deleted. ",
        "Channels, guide sources and other playlists are kept. ",
        "The guide stays empty until it is downloaded again."
    )));
    step(app.press("text:Cancel"));
    step(app.wait_for_gone(confirm, GONE));
    step(app.press("text:Delete stored guide data"));
    step(app.press_key("down"));
    step(app.press_key("enter"));
    step(app.wait_for_within("text:Guide data deleted", IMPORT));
    step(app.run_for(Duration::from_millis(2_500)));
    step(app.wait_for_gone("text:Guide data deleted", GONE));
    back_until(app, |s| s.matches(sources) == Ok(false));
}

fn other_pages(app: &mut Headless) {
    // Parental controls now expose working PIN and protection settings.
    step(app.open_settings_page("parental", "Parental control"));
    step(app.wait_for("text:Set the PIN"));
    step(app.wait_for("text:Protect live channels"));
    step(app.wait_for("text:Protect movies and series"));
    // About: the compiled version and source commit.
    step(app.open_settings_page("about", "About"));
    step(app.wait_for(&format!(
        "text:v{}({})",
        env!("CARGO_PKG_VERSION"),
        env!("IPTV_GIT_HASH")
    )));
    // Playlists: a long press on a playlist opens its actions over the
    // settings; a rename there types in the wizard's text sheet. Back
    // closes them, back to the page.
    step(app.open_settings_page("playlists", "Playlists"));
    step(app.long_press("role:checkbox[/^synthetic/]"));
    step(app.press("id:playlist-menu-panel >> text:Rename"));
    let field = input(app);
    step(app.wait_for("text:Playlist name"));
    step(app.clear(&field));
    step(app.type_text(&field, "Renamed list\n"));
    sheet_closed(app);
    step(app.wait_for_gone("id:playlists-task", GONE));
    step(app.wait_for("role:checkbox[/^Renamed list/]"));
    // Menu on the row opens them too.
    step(app.press_key("right"));
    step(app.press_remote(nsh_tv::RemoteKey::Menu));
    step(app.wait_for("id:playlist-menu-panel >> text:Hide"));
    step(app.back());
    step(app.wait_for_gone("id:playlists-task", GONE));
    step(app.wait_for("text:Add a playlist"));
    // The keyboard's shortcuts (a desktop's keys): their editor opens over
    // the settings (its own test, tests/app/library_management.rs, edits
    // them); Back closes it.
    step(app.open_settings_page("remote", "Keyboard"));
    step(app.press_settings_row("remote.customize", "Edit keyboard shortcuts", "button"));
    step(app.wait_for("text:Keyboard shortcuts"));
    step(app.back());
    step(app.wait_for_gone("id:remote-editor-screen", GONE));
    // Pages by keys: Page Down and Up move five.
    step(app.press_key("left"));
    step(app.press_key("pagedown"));
    step(app.press_key("pageup"));
    step(app.wait_for(PAGES_HINT));
}

/// Back at the top level is the platform's (#277): the app registers no
/// Back handler there, so Android leaves at once and its predictive back
/// shows; no second press is asked for, and the settings offer no
/// "Press Back twice to leave". A Backspace standing in for Back changes
/// nothing there.
fn leaving(app: &mut Headless) {
    step(app.open_guide_groups());
    step(app.press_key("left"));
    step(app.press_key("left"));
    let handed = app
        .back()
        .expect_err("Back at the top level is the platform's");
    assert!(handed.contains("nothing to go back from"), "{handed}");
    step(app.press_key("backspace"));
    app.assert_quiet(Duration::from_millis(100));
    assert!(!app.screen().matches("role:alert").unwrap());
    assert!(!app.shows("Press Back again to leave"));

    step(app.press_key("right"));
    step(app.press_key("right"));
    open_menu(app);
    step(app.press(MENU_SETTINGS));
    step(app.wait_for_settings_renderer());
    step(app.open_settings_page("general", "General"));
    let label = "Play the last channel on start";
    let resume_row = crate::headless::settings_row_selector("general.resume_last_channel", label);
    step(app.wait_for_settings_row("general.resume_last_channel", label, "switch"));
    assert!(!app.shows("Press Back twice to leave"));
    assert!(!app.shows("Time for the second Back"));
    // A switch tells its state (`settings` above turned this one off).
    let switch = |app: &mut Headless| {
        app.screen()
            .accessibility_state(&format!("role:switch[/{label}/]"))
            .unwrap()
    };
    assert_eq!(switch(app).checked, Some(Checked::False));
    step(app.press(&resume_row));
    row_value(app, label, "On");
    let on = switch(app);
    assert_eq!(on.checked, Some(Checked::True));
    assert!(!on.selected);
    // A key the screen has no use for changes nothing.
    step(app.press_key("space"));
    row_value(app, label, "On");
    // A tap on the dimmed guide beside the panel closes the screen.
    let beside = app
        .screen()
        .layout_nodes()
        .into_iter()
        .find(|n| {
            n.text.is_none()
                && n.bounds.origin.x.0 == 0.0
                && n.bounds.origin.y.0 == 0.0
                && (n.bounds.size.height.0 - 1080.0).abs() < 1.0
                && (n.bounds.size.width.0 - (1920.0 - 860.0)).abs() < 1.0
        })
        .expect("the dimmed guide beside the settings");
    step(app.press(&format!("view:{}", beside.id)));
    step(app.wait_for_gone(&format!("text:{label}"), GONE));
    if crate::headless::mixed_settings_active() {
        step(app.wait_for_gone("id:tsx-settings", GONE));
    }
}

/// Negative control: when the native Rust `App` boots without `MixedRoot` /
/// `renderSettings`, the TSX Settings renderer assertion must reject the
/// native fallback while the native control assertion accepts it.
#[test]
fn settings_renderer_assertion_rejects_native_fallback_when_tsx_expected() {
    let Some(home) = isolated!() else { return };
    let mut fixture = crate::personalization::focus_guide(crate::personalization::launch(
        home,
        iptv_settings::Settings::default(),
        |config| {
            config.app = Root::of::<iptv_app::App>().into();
            config.ui_sets.clear();
        },
        |_| {},
    ));
    let app = &mut fixture.app;
    step(app.open_guide_groups());
    step(app.press("id:navigation-rail >> role:tab[Settings]"));
    step(app.wait_for_settings_renderer_mode(false));
    let rejected = app
        .wait_for_settings_renderer_mode(true)
        .expect_err("TSX Settings assertion must reject native fallback");
    assert!(
        rejected.contains("id:tsx-settings"),
        "expected TSX rejection diagnostic, got: {rejected}"
    );
}

#[test]
fn favorites_bulk_removal_keeps_other_lists() {
    let Some(home) = isolated!() else { return };
    let mut fixture = crate::personalization::focus_guide(crate::personalization::launch(
        home,
        iptv_settings::Settings::default(),
        crate::headless::configure_mobile_editor,
        |_| {},
    ));
    let app = &mut fixture.app;
    let mixed = cfg!(feature = "mixed-pilot") && std::env::var_os("PATINA_LAB_SLOTS").is_some();
    let header = "id:favorites-editor";
    let modal = "id:favorites-clear-confirmation";
    let cancel = "id:favorites-clear-confirmation >> role:button[/^Cancel$/]";
    let confirm = "id:favorites-clear-confirmation >> role:button[/^Remove all$/]";
    // Wait for the initial startup refresh to finish publishing on the UI
    // thread so it cannot land mid-test and close the favorites editor
    // (docs/test-stability.md category 1).
    step(app.open_settings_playlists());
    step(app.wait_for_import("text:/ · Updated /"));
    step(app.close_settings());
    crate::personalization::menu(app, "Manage favorites…");
    step(app.wait_for("text:/ · 3 of 3$/"));
    if mixed {
        step(app.wait_for("id:favorites-editor >> id:tsx-favorites-header"));
    }
    step(app.wait_for(&format!(
        "{header} >> id:favorites-native-rows >> role:checkbox[/Local C/]"
    )));
    step(app.press(&format!("{header} >> role:button[/^Remove all$/]")));
    step(app.wait_for(cancel));
    if mixed {
        step(app.wait_for(&format!("{modal} >> id:tsx-favorites-menu")));
    }
    step(app.press(cancel));
    step(app.wait_for_gone(modal, GONE));
    step(app.back());
    crate::personalization::group(app, "News");
    crate::personalization::menu(app, "Manage favorites…");
    step(app.wait_for("text:/ · 2 of 2$/"));
    step(app.press_key("left"));
    step(app.wait_for("text:/ · 2 of 2$/"));
    // Up from the first row reaches Add all, then Right reaches Remove all and Done.
    step(app.press_key("up"));
    let toolbar_focus = "id:tsx-favorites-header >> id:tsx-favorites-focused";
    if mixed {
        crate::personalization::wait_for_editor_focus(app, toolbar_focus, "Add all");
    }
    step(app.press_key("right"));
    if mixed {
        crate::personalization::wait_for_editor_focus(app, toolbar_focus, "Remove all");
    }
    step(app.press_key("right"));
    if mixed {
        crate::personalization::wait_for_editor_focus(app, toolbar_focus, "Done");
    }
    step(app.press_key("left"));
    step(app.press_key("enter"));
    step(app.wait_for(cancel));
    if mixed {
        crate::personalization::wait_for_editor_focus(
            app,
            "id:tsx-favorites-menu >> id:tsx-favorites-focused",
            "Cancel",
        );
    }
    // The modal blocks touches on channels and toolbar actions behind it.
    step(app.press("id:favorites-editor >> text:Local A"));
    step(app.press("id:favorites-editor >> text:Add all"));
    step(app.wait_for("id:favorites-clear-confirmation"));
    step(app.wait_for("text:/ · 2 of 2$/"));
    // Default OK cancels, without modifying either list.
    step(app.press_key("enter"));
    step(app.wait_for_gone("id:favorites-clear-confirmation", GONE));
    step(app.wait_for("text:/ · 2 of 2$/"));
    step(app.press_key("enter"));
    step(app.wait_for(cancel));
    step(app.press(cancel));
    step(app.wait_for_gone(modal, GONE));
    step(app.wait_for("text:/ · 2 of 2$/"));
    step(app.press(&format!("{header} >> role:button[/^Remove all$/]")));
    step(app.wait_for(confirm));
    step(app.press_key("down"));
    if mixed {
        crate::personalization::wait_for_editor_focus(
            app,
            "id:tsx-favorites-menu >> id:tsx-favorites-focused",
            "Remove all",
        );
    }
    step(app.press(confirm));
    step(app.wait_for_gone("id:favorites-clear-confirmation", GONE));
    step(app.wait_for("text:/ · 0 of 2$/"));
    step(app.back());
    crate::personalization::group(app, "All channels");
    crate::personalization::menu(app, "Manage favorites…");
    step(app.wait_for("text:/ · 1 of 3$/"));
    step(app.press("text:Done"));
    crate::personalization::group(app, "Favorites");
    step(app.wait_for("text:Local C"));
    assert!(!app.screen().matches("text:Local A").unwrap());
    assert!(!app.screen().matches("text:Local B").unwrap());
}

#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_settings_editors_preserve_text_focus_validation_and_parity() {
    if std::env::var_os("PATINA_MIXED_BUNDLE").is_none() {
        return;
    }
    let Some(home) = isolated!() else { return };
    let mut fixture = crate::personalization::start(home, iptv_settings::Settings::default());
    let home_path = fixture.path.parent().unwrap().to_path_buf();
    let app = &mut fixture.app;
    step(app.set_viewport(Size::new(px(1280.0), px(720.0))));

    if crate::personalization::experience_home().is_some() {
        crate::desktop_workflows::open_window_rail_item(app, "id:app-ui", "Settings");
    } else {
        step(app.open_guide_groups());
        step(app.press("id:navigation-rail >> role:tab[Settings]"));
    }
    step(app.wait_for("id:tsx-settings >> id:settings-content"));

    // 1. Text editor (Sports -> Channel mappings -> All channels -> Search):
    //    settings-editor + editor-backdrop, real autoFocus on open, continuous single Input node
    //    across keystrokes, Enter submit filtering the list, Cancel button, and backdrop dismiss.
    step(app.press("id:tsx-settings >> id:page-sports"));
    let mappings_row = "id:tsx-settings >> id:row-sports.mappings";
    step(app.wait_for(mappings_row));
    step(app.press(mappings_row));
    step(app.wait_for("id:tsx-settings >> text:All channels"));
    step(app.press("id:tsx-settings >> text:All channels"));
    step(app.wait_for("id:tsx-settings >> text:Search"));
    step(app.wait_for("id:tsx-settings >> text:Local A"));
    step(app.wait_for("id:tsx-settings >> text:Local B"));
    step(app.press("id:tsx-settings >> text:Search"));
    step(app.wait_for("id:tsx-settings >> id:settings-editor"));
    step(app.wait_for("id:tsx-settings >> id:editor-backdrop"));
    let edit_sel = "id:tsx-settings >> id:edit";
    step(app.wait_for(edit_sel));
    let edit_id = field_id(app.screen()).expect("mixed text editor input mounted");

    // Real auto-focus check: typing a raw key without clicking the input must land in it.
    step(app.press_key("l"));
    assert_eq!(
        app.screen().input_field_text(edit_sel).unwrap(),
        Some("l"),
        "opening a mixed text editor must auto-focus its Input so raw keys type immediately"
    );
    assert_eq!(
        field_id(app.screen()),
        Some(edit_id),
        "typing in a mixed text editor must not remount the Input node"
    );

    // Continuous typing keeps the same Input node mounted; Enter submits and filters rows.
    step(app.type_text(edit_sel, "ocal b"));
    assert_eq!(
        app.screen().input_field_text(edit_sel).unwrap(),
        Some("local b")
    );
    assert_eq!(
        field_id(app.screen()),
        Some(edit_id),
        "continuous typing in a mixed text editor must keep the same Input node"
    );
    step(app.type_text(edit_sel, "\n"));
    step(app.wait_for_gone("id:tsx-settings >> id:settings-editor", GONE));
    step(app.wait_for("id:tsx-settings >> text:Local B"));
    assert!(
        !app.screen()
            .matches("id:tsx-settings >> text:Local A")
            .unwrap()
    );

    // Cancel button discards edits and preserves the committed filter.
    step(app.press("id:tsx-settings >> text:Search"));
    step(app.wait_for(edit_sel));
    assert_eq!(
        app.screen().input_field_text(edit_sel).unwrap(),
        Some("local b")
    );
    step(app.clear(edit_sel));
    step(app.type_text(edit_sel, "Local C"));
    step(app.press("id:tsx-settings >> id:cancel"));
    step(app.wait_for_gone("id:tsx-settings >> id:settings-editor", GONE));
    step(app.wait_for("id:tsx-settings >> text:Local B"));
    assert!(
        !app.screen()
            .matches("id:tsx-settings >> text:Local C")
            .unwrap()
    );

    // Backdrop press also dismisses the text editor without changing the filter.
    step(app.press("id:tsx-settings >> text:Search"));
    step(app.wait_for("id:tsx-settings >> id:editor-backdrop"));
    step(app.press_at(
        "id:tsx-settings >> id:editor-backdrop",
        Point::new(px(12.0), px(12.0)),
    ));
    step(app.wait_for_gone("id:tsx-settings >> id:settings-editor", GONE));
    step(app.wait_for("id:tsx-settings >> text:Local B"));

    // Leave the mappings sub-view back to normal Settings pages.
    step(app.press("id:tsx-settings >> text:Back"));
    step(app.wait_for("id:tsx-settings >> text:Review mappings"));
    step(app.press("id:tsx-settings >> text:Back"));
    step(app.wait_for(mappings_row));

    // 2. Choice editor (Appearance -> Accent color): role:option checked+selected parity,
    //    swatch, backdrop cancel, and pick persistence.
    step(app.press("id:tsx-settings >> id:page-appearance"));
    let accent_row = "id:tsx-settings >> id:row-appearance.accent";
    step(app.wait_for(accent_row));
    step(app.press(accent_row));
    step(app.wait_for("id:tsx-settings >> id:settings-editor"));
    step(app.wait_for("id:tsx-settings >> id:swatch-option-0"));
    let active_state = app
        .screen()
        .accessibility_state("id:tsx-settings >> id:option-2")
        .unwrap();
    assert!(active_state.selected);
    assert_eq!(active_state.checked, Some(Checked::True));
    let inactive_state = app
        .screen()
        .accessibility_state("id:tsx-settings >> id:option-0")
        .unwrap();
    assert!(!inactive_state.selected);
    assert_eq!(inactive_state.checked, Some(Checked::False));
    step(app.press("id:tsx-settings >> id:editor-backdrop"));
    step(app.wait_for_gone("id:tsx-settings >> id:settings-editor", GONE));
    row_value(app, "Accent color", "Blue");
    step(app.press(accent_row));
    step(app.wait_for("id:tsx-settings >> id:option-0"));
    step(app.press("id:tsx-settings >> id:option-0"));
    step(app.wait_for_gone("id:tsx-settings >> id:settings-editor", GONE));
    row_value(app, "Accent color", "Amber");
    crate::personalization::saved_settings(app, &home_path.join("settings.json"), |s| {
        s.stored("appearance.accent", &iptv_settings::Target::Global)
            == Some(&Value::color("amber"))
    });

    // 3. Number editor (Appearance -> Video showing through screens):
    //    range + stepper buttons, backdrop cancel, and Keep persistence.
    let trans_row = "id:tsx-settings >> id:row-appearance.ui_transparency";
    step(app.wait_for(trans_row));
    step(app.press(trans_row));
    step(app.wait_for("id:tsx-settings >> id:settings-editor"));
    step(app.wait_for("id:tsx-settings >> text:From 0 % to 80 %, in steps of 5 %"));
    step(app.wait_for("id:tsx-settings >> text:◀  20 %  ▶"));
    step(app.press("id:tsx-settings >> role:button[+]"));
    step(app.wait_for("id:tsx-settings >> text:◀  25 %  ▶"));
    step(app.press_at(
        "id:tsx-settings >> id:editor-backdrop",
        Point::new(px(12.0), px(12.0)),
    ));
    step(app.wait_for_gone("id:tsx-settings >> id:settings-editor", GONE));
    row_value(app, "Video showing through screens", "20 %");
    step(app.press(trans_row));
    step(app.wait_for("id:tsx-settings >> role:button[−]"));
    step(app.press("id:tsx-settings >> role:button[−]"));
    step(app.wait_for("id:tsx-settings >> text:◀  15 %  ▶"));
    step(app.press("id:tsx-settings >> role:button[Keep]"));
    step(app.wait_for_gone("id:tsx-settings >> id:settings-editor", GONE));
    row_value(app, "Video showing through screens", "15 %");
    crate::personalization::saved_settings(app, &home_path.join("settings.json"), |s| {
        s.stored("appearance.ui_transparency", &iptv_settings::Target::Global)
            == Some(&Value::Int(15))
    });

    // 4. Confirmation editor (Other -> Clear recent searches):
    //    question heading with trailing "?", Cancel, backdrop cancel, and Confirm action.
    step(app.press("id:tsx-settings >> id:page-other"));
    let clear_row = "id:tsx-settings >> id:row-search.clear_history";
    step(app.wait_for(clear_row));
    step(app.press(clear_row));
    step(app.wait_for("id:tsx-settings >> id:settings-editor"));
    step(app.wait_for("id:tsx-settings >> text:Clear recent searches?"));
    step(app.wait_for("id:tsx-settings >> role:button[Clear recent searches]"));
    step(app.press("id:tsx-settings >> id:cancel"));
    step(app.wait_for_gone("id:tsx-settings >> id:settings-editor", GONE));
    step(app.press(clear_row));
    step(app.wait_for("id:tsx-settings >> id:editor-backdrop"));
    step(app.press_at(
        "id:tsx-settings >> id:editor-backdrop",
        Point::new(px(12.0), px(12.0)),
    ));
    step(app.wait_for_gone("id:tsx-settings >> id:settings-editor", GONE));
    step(app.press(clear_row));
    step(app.wait_for("id:tsx-settings >> id:save"));
    step(app.press("id:tsx-settings >> id:save"));
    step(app.wait_for_gone("id:tsx-settings >> id:settings-editor", GONE));
}

#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_text_editor_hardware_ok_commits_live_draft_across_focus_keyboard_and_remote() {
    if std::env::var_os("PATINA_MIXED_BUNDLE").is_none() {
        return;
    }
    let Some(home) = isolated!() else { return };
    let mut fixture = crate::personalization::start(home, iptv_settings::Settings::default());
    let app = &mut fixture.app;
    step(app.set_viewport(Size::new(px(1280.0), px(720.0))));

    step(app.open_guide_groups());
    step(app.press("id:navigation-rail >> role:tab[Settings]"));
    step(app.wait_for("id:tsx-settings >> id:settings-content"));

    // Navigate to Sports -> Channel mappings -> All channels and seed an initial search filter.
    step(app.press("id:tsx-settings >> id:page-sports"));
    let mappings_row = "id:tsx-settings >> id:row-sports.mappings";
    step(app.wait_for(mappings_row));
    step(app.press(mappings_row));
    step(app.wait_for("id:tsx-settings >> text:All channels"));
    step(app.press("id:tsx-settings >> text:All channels"));
    step(app.wait_for("id:tsx-settings >> text:Search"));
    step(app.wait_for("id:tsx-settings >> text:Local A"));
    step(app.wait_for("id:tsx-settings >> text:Local B"));
    step(app.wait_for("id:tsx-settings >> text:Local C"));

    let edit_sel = "id:tsx-settings >> id:edit";

    // Seed initial committed filter "local b" via focused Enter.
    step(app.press("id:tsx-settings >> text:Search"));
    step(app.wait_for(edit_sel));
    step(app.type_text(edit_sel, "local b\n"));
    step(app.wait_for_gone("id:tsx-settings >> id:settings-editor", GONE));
    step(app.wait_for("id:tsx-settings >> text:Local B"));
    assert!(
        !app.screen()
            .matches("id:tsx-settings >> text:Local C")
            .unwrap()
    );

    // 1. Focus leaves TSX text input (pointer click on the card outside the Input), then
    //    keyboard Enter must commit live draft "local c", not Rust's stale "local b".
    step(app.press("id:tsx-settings >> text:Search"));
    step(app.wait_for(edit_sel));
    assert_eq!(
        app.screen().input_field_text(edit_sel).unwrap(),
        Some("local b")
    );
    step(app.clear(edit_sel));
    step(app.type_text(edit_sel, "local c"));
    assert_eq!(
        app.screen().input_field_text(edit_sel).unwrap(),
        Some("local c")
    );
    step(app.press_at(
        "id:tsx-settings >> id:text-editor-card",
        Point::new(px(12.0), px(12.0)),
    ));
    step(app.press_key("x"));
    assert_eq!(
        app.screen().input_field_text(edit_sel).unwrap(),
        Some("local c"),
        "focus must have left the Input before pressing hardware Enter"
    );
    step(app.press_key("enter"));
    step(app.wait_for_gone("id:tsx-settings >> id:settings-editor", GONE));
    step(app.wait_for("id:tsx-settings >> text:Local C"));
    assert!(
        !app.screen()
            .matches("id:tsx-settings >> text:Local B")
            .unwrap(),
        "hardware Enter after blur must not commit stale draft 'local b'"
    );

    // 2. Negative control: reopening after hardware Enter does not replay the prior commit
    //    request, and Back after blur discards the unsaved draft.
    step(app.press("id:tsx-settings >> text:Search"));
    step(app.wait_for(edit_sel));
    assert_eq!(
        app.screen().input_field_text(edit_sel).unwrap(),
        Some("local c")
    );
    step(app.clear(edit_sel));
    step(app.type_text(edit_sel, "local a"));
    step(app.press_at(
        "id:tsx-settings >> id:text-editor-card",
        Point::new(px(12.0), px(12.0)),
    ));
    step(app.back());
    step(app.wait_for_gone("id:tsx-settings >> id:settings-editor", GONE));
    step(app.wait_for("id:tsx-settings >> text:Local C"));
    assert!(
        !app.screen()
            .matches("id:tsx-settings >> text:Local A")
            .unwrap()
    );
}

#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_text_editor_remote_ok_commits_live_draft_without_stale_submission() {
    if std::env::var_os("PATINA_MIXED_BUNDLE").is_none() {
        return;
    }
    let Some(home) = isolated!() else { return };
    iptv_app::use_remote_key_phases();
    let mut fixture = crate::personalization::start(home, iptv_settings::Settings::default());
    let app = &mut fixture.app;
    step(app.set_viewport(Size::new(px(1280.0), px(720.0))));

    step(app.open_guide_groups());
    step(app.press("id:navigation-rail >> role:tab[Settings]"));
    step(app.wait_for("id:tsx-settings >> id:settings-content"));

    step(app.press("id:tsx-settings >> id:page-sports"));
    let mappings_row = "id:tsx-settings >> id:row-sports.mappings";
    step(app.wait_for(mappings_row));
    step(app.press(mappings_row));
    step(app.wait_for("id:tsx-settings >> text:All channels"));
    step(app.press("id:tsx-settings >> text:All channels"));
    step(app.wait_for("id:tsx-settings >> text:Search"));

    let edit_sel = "id:tsx-settings >> id:edit";

    // Seed initial committed filter "local b".
    step(app.press("id:tsx-settings >> text:Search"));
    step(app.wait_for(edit_sel));
    step(app.type_text(edit_sel, "local b\n"));
    step(app.wait_for_gone("id:tsx-settings >> id:settings-editor", GONE));
    step(app.wait_for("id:tsx-settings >> text:Local B"));

    // 1. Hardware TV Remote OK while Input is focused commits live draft "local a", not stale "local b".
    step(app.press("id:tsx-settings >> text:Search"));
    step(app.wait_for(edit_sel));
    step(app.clear(edit_sel));
    step(app.type_text(edit_sel, "local a"));
    step(app.remote_tap(nsh_tv::RemoteKey::Ok));
    step(app.wait_for_gone("id:tsx-settings >> id:settings-editor", GONE));
    step(app.wait_for("id:tsx-settings >> text:Local A"));
    assert!(
        !app.screen()
            .matches("id:tsx-settings >> text:Local B")
            .unwrap(),
        "RemoteKey::Ok while focused must commit live draft 'local a', not stale 'local b'"
    );

    // 2. Focus leaves Input, then hardware TV Remote OK commits live draft "local c", not stale "local a".
    step(app.press("id:tsx-settings >> text:Search"));
    step(app.wait_for(edit_sel));
    step(app.clear(edit_sel));
    step(app.type_text(edit_sel, "local c"));
    step(app.press_at(
        "id:tsx-settings >> id:text-editor-card",
        Point::new(px(12.0), px(12.0)),
    ));
    step(app.press_key("z"));
    assert_eq!(
        app.screen().input_field_text(edit_sel).unwrap(),
        Some("local c"),
        "focus must have left the Input before pressing RemoteKey::Ok"
    );
    step(app.remote_tap(nsh_tv::RemoteKey::Ok));
    step(app.wait_for_gone("id:tsx-settings >> id:settings-editor", GONE));
    step(app.wait_for("id:tsx-settings >> text:Local C"));
    assert!(
        !app.screen()
            .matches("id:tsx-settings >> text:Local A")
            .unwrap(),
        "RemoteKey::Ok after blur must commit live draft 'local c', not stale 'local a'"
    );
}

#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_tablet_touch_settings_rotation_draft_keyboard_and_stale_mount_safety() {
    if std::env::var_os("PATINA_MIXED_BUNDLE").is_none() {
        return;
    }
    fn here() {}
    let Some(home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[("IPTV_TEST_DEVICE_SIGNALS", "1")],
    ) else {
        return;
    };
    let mut fixture = crate::personalization::start(home, iptv_settings::Settings::default());
    let settings_path = fixture.path.with_file_name("settings.json");
    let app = &mut fixture.app;

    let landscape = Size::new(px(1280.0), px(800.0));
    let portrait = Size::new(px(800.0), px(1280.0));
    crate::device_signals::report(app, "tablet", false, false);
    step(app.set_viewport(landscape));

    // Open Settings via touch on the navigation rail.
    step(app.open_guide_groups());
    step(app.press("id:navigation-rail >> role:tab[Settings]"));
    step(app.wait_for("id:tsx-settings >> id:settings-content"));
    assert!(
        !app.screen()
            .matches("id:tsx-settings >> role:tab[Keyboard]")
            .unwrap(),
        "touch-only tablet must not show Keyboard settings before a keyboard is attached"
    );

    // 1. Rotate during an active number draft: Back/cancel discards, Keep commits across rotation.
    step(app.press("id:tsx-settings >> id:page-appearance"));
    let trans_row = "id:tsx-settings >> id:row-appearance.ui_transparency";
    step(app.wait_for(trans_row));
    row_value(app, "Video showing through screens", "20 %");
    step(app.press(trans_row));
    step(app.wait_for("id:tsx-settings >> id:settings-editor"));
    step(app.wait_for("id:tsx-settings >> text:◀  20 %  ▶"));
    step(app.press("id:tsx-settings >> role:button[+]"));
    step(app.wait_for("id:tsx-settings >> text:◀  25 %  ▶"));

    // Rotate landscape -> portrait mid-draft: editor and stepped draft value must survive.
    step(app.set_viewport(portrait));
    step(app.wait_for("id:tsx-settings >> id:settings-editor"));
    step(app.wait_for("id:tsx-settings >> text:◀  25 %  ▶"));
    step(app.press("id:tsx-settings >> role:button[+]"));
    step(app.wait_for("id:tsx-settings >> text:◀  30 %  ▶"));

    // Back cancels in portrait and leaves the saved value at 20 %.
    step(app.back());
    step(app.wait_for_gone("id:tsx-settings >> id:settings-editor", GONE));
    row_value(app, "Video showing through screens", "20 %");

    // Reopen in portrait, step down to 15 %, rotate back to landscape, then commit with Keep.
    step(app.press(trans_row));
    step(app.wait_for("id:tsx-settings >> role:button[−]"));
    step(app.press("id:tsx-settings >> role:button[−]"));
    step(app.wait_for("id:tsx-settings >> text:◀  15 %  ▶"));
    step(app.set_viewport(landscape));
    step(app.wait_for("id:tsx-settings >> id:settings-editor"));
    step(app.wait_for("id:tsx-settings >> text:◀  15 %  ▶"));
    step(app.press("id:tsx-settings >> id:save"));
    step(app.wait_for_gone("id:tsx-settings >> id:settings-editor", GONE));
    row_value(app, "Video showing through screens", "15 %");
    crate::personalization::saved_settings(app, &settings_path, |s| {
        s.stored("appearance.ui_transparency", &iptv_settings::Target::Global)
            == Some(&Value::Int(15))
    });

    // 2. Rotate during an active text draft: Input node and typed text survive rotation,
    //    and Done commits the live draft.
    step(app.press("id:tsx-settings >> id:page-sports"));
    let mappings_row = "id:tsx-settings >> id:row-sports.mappings";
    step(app.wait_for(mappings_row));
    step(app.press(mappings_row));
    step(app.wait_for("id:tsx-settings >> text:All channels"));
    step(app.press("id:tsx-settings >> text:All channels"));
    step(app.wait_for("id:tsx-settings >> text:Search"));
    step(app.press("id:tsx-settings >> text:Search"));
    let edit_sel = "id:tsx-settings >> id:edit";
    step(app.wait_for(edit_sel));
    let edit_id = field_id(app.screen()).expect("tablet mixed text input mounted");
    step(app.type_text(edit_sel, "local b"));
    assert_eq!(
        app.screen().input_field_text(edit_sel).unwrap(),
        Some("local b")
    );
    step(app.set_viewport(portrait));
    step(app.wait_for(edit_sel));
    assert_eq!(
        field_id(app.screen()),
        Some(edit_id),
        "rotating a tablet mid-text-draft must keep the same Input node mounted"
    );
    assert_eq!(
        app.screen().input_field_text(edit_sel).unwrap(),
        Some("local b"),
        "rotating a tablet mid-text-draft must preserve the typed draft"
    );
    step(app.press("id:tsx-settings >> id:save"));
    step(app.wait_for_gone("id:tsx-settings >> id:settings-editor", GONE));
    step(app.wait_for("id:tsx-settings >> text:Local B"));
    assert!(
        !app.screen()
            .matches("id:tsx-settings >> text:Local A")
            .unwrap(),
        "committing the rotated text draft must filter out Local A"
    );
    step(app.press("id:tsx-settings >> text:Back"));
    step(app.wait_for("id:tsx-settings >> text:Review mappings"));
    step(app.press("id:tsx-settings >> text:Back"));
    step(app.wait_for(mappings_row));

    // 3. Keyboard attach/detach on tablet while Settings is open preserves later tab identity.
    step(app.set_viewport(landscape));
    let parental_node = |screen: &Screen| {
        screen
            .layout_nodes()
            .into_iter()
            .find(|n| {
                n.text
                    .as_ref()
                    .is_some_and(|t| t.text.text == "Parental control")
            })
            .expect("Parental control tab mounted")
            .id
    };
    let parental_before = parental_node(app.screen());
    crate::device_signals::report(app, "tablet", true, false);
    step(app.wait_for("id:tsx-settings >> role:tab[Keyboard]"));
    assert_eq!(
        parental_node(app.screen()),
        parental_before,
        "attaching a keyboard on tablet must preserve the identity of tabs after Keyboard"
    );
    step(app.press("id:tsx-settings >> role:tab[Keyboard]"));
    step(app.wait_for("id:tsx-settings >> text:Edit keyboard shortcuts"));
    crate::device_signals::report(app, "tablet", false, false);
    step(app.wait_for_gone("id:tsx-settings >> role:tab[Keyboard]", GONE));
    step(app.wait_for("id:tsx-settings >> role:tab[Parental control]"));

    // 4. Stale mount safety across close, rotation, and reopen (active under PATINA_STALE_PROBE=1).
    let probing = std::env::var_os("PATINA_STALE_PROBE").is_some();
    if probing {
        step(app.press("id:tsx-settings >> id:probe"));
        step(app.wait_for("id:tsx-settings >> id:probed"));
        step(app.wait_for("id:tsx-settings >> id:settings-content"));
    }
    step(app.press("id:tsx-settings >> role:button[Close]"));
    step(app.wait_for_gone("id:tsx-settings >> id:settings-content", GONE));
    step(app.set_viewport(portrait));
    step(app.open_guide_groups());
    step(app.press("id:navigation-rail >> role:tab[Settings]"));
    step(app.wait_for("id:tsx-settings >> id:settings-content"));
    if probing {
        // Replays the previous mount's Close command plus stale version/mount/action commands;
        // Settings must remain open on the fresh binding.
        step(app.press("id:tsx-settings >> id:probe"));
        step(app.wait_for("id:tsx-settings >> id:probed"));
        step(app.wait_for("id:tsx-settings >> id:settings-content"));
    }
    step(app.press("id:tsx-settings >> id:page-appearance"));
    row_value(app, "Video showing through screens", "15 %");
}

/// Drive the launcher preference through real Settings. The parent keeps the
/// temp directory alive for the child, which reads the inherited destination.
#[cfg(debug_assertions)]
#[test]
fn sports_layout_for_next_launch() {
    fn here() {}
    let dir = tempfile::tempdir().unwrap();
    let choice = dir.path().join("view");
    let Some(home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[
            ("PATINA_VIEW_CHOICE_FILE", choice.to_str().unwrap()),
            ("PATINA_SPORTS_HUB", "1"),
            ("PATINA_TEST_SPORTS_FIXTURES", "1"),
        ],
    ) else {
        return;
    };
    let path = std::path::PathBuf::from(std::env::var_os("PATINA_VIEW_CHOICE_FILE").unwrap());
    std::fs::write(&path, "spotlight\n").unwrap();
    let mut fixture = open_sports_settings(home);
    let app = &mut fixture.app;
    row_value(app, "Sports layout", "Spotlight");
    step(app.wait_for("id:settings-content >> text:Applies on next launch"));
    step(app.press_settings_row("sports.layout", "Sports layout", "button"));
    step(app.wait_for("text:✓  Spotlight"));
    step(app.press_key("down"));
    step(app.press_key("enter"));
    step(app.wait_for_gone("text:✓  Spotlight", GONE));
    row_value(app, "Sports layout", "Matchday");
    step(app.wait_outside("exact Matchday preference", GONE, || {
        std::fs::read(&path).is_ok_and(|bytes| bytes == b"matchday\n")
    }));

    step(app.press_settings_row("sports.layout", "Sports layout", "button"));
    step(app.wait_for("text:✓  Matchday"));
    let timeline = if crate::headless::mixed_settings_active() {
        "id:tsx-settings >> role:option[Timeline]"
    } else {
        "text:Timeline"
    };
    step(app.press(timeline));
    step(app.wait_for_gone("text:✓  Matchday", GONE));
    row_value(app, "Sports layout", "Timeline");
    step(app.wait_outside("exact Timeline preference", GONE, || {
        std::fs::read(&path).is_ok_and(|bytes| bytes == b"timeline\n")
    }));
}

/// A synthetic library with Settings open on Sports.
#[cfg(debug_assertions)]
fn open_sports_settings(home: crate::isolated::Home) -> crate::personalization::Fixture {
    let mut settings = iptv_settings::Settings::new();
    for key in ["general.resume_last_channel", "guide.autoplay"] {
        settings.set(key, Value::Bool(false)).unwrap();
    }
    let mut fixture = crate::personalization::start_with_playlist(
        home,
        settings,
        "#EXTM3U\n#EXTINF:-1,Local A\nhttp://127.0.0.1:1/generated.ts\n",
    );
    let app = &mut fixture.app;
    crate::browse_fixture::open_rail_item(app, "Settings");
    step(app.open_settings_page("sports", "Sports"));
    step(app.wait_for_settings_row("sports.layout", "Sports layout", "button"));
    fixture
}

/// Runs in its own process, which reads the launcher's catalog once.
#[cfg(debug_assertions)]
fn with_layout_catalog(
    here: &str,
    catalog: &str,
    saved: &str,
    journey: impl FnOnce(&mut Headless, &Path),
) {
    let dir = tempfile::tempdir().unwrap();
    let choice = dir.path().join("view");
    let layouts = dir.path().join("layouts.tsv");
    let Some(home) = crate::isolated::run_with_env(
        here,
        &[
            ("PATINA_VIEW_CHOICE_FILE", choice.to_str().unwrap()),
            ("PATINA_VIEW_CATALOG_FILE", layouts.to_str().unwrap()),
            ("PATINA_SPORTS_HUB", "1"),
            ("PATINA_TEST_SPORTS_FIXTURES", "1"),
        ],
    ) else {
        return;
    };
    let file = |name| std::path::PathBuf::from(std::env::var_os(name).unwrap());
    let choice = file("PATINA_VIEW_CHOICE_FILE");
    std::fs::write(&choice, saved).unwrap();
    std::fs::write(file("PATINA_VIEW_CATALOG_FILE"), catalog).unwrap();
    let mut fixture = open_sports_settings(home);
    journey(&mut fixture.app, &choice);
}

/// L2. The new ID comes from the synthetic catalog alone. A picker still on
/// the compiled list shows Classic, and one that keeps both lists shows
/// Spotlight. The checked entry proves the list is open before a key or a
/// look for what is absent, and the file proves the save.
#[cfg(debug_assertions)]
#[test]
fn sports_layout_catalog_offers_a_layout_patina_was_not_built_with() {
    fn here() {}
    with_layout_catalog(
        std::any::type_name_of_val(&here),
        "fan-wall\tFan Wall\nplanner_2\tWatch Planner\n",
        "fan-wall\n",
        |app, choice| {
            row_value(app, "Sports layout", "Fan Wall");
            step(app.press_settings_row("sports.layout", "Sports layout", "button"));
            step(app.wait_for("text:✓  Fan Wall"));
            let entries = app.screen().texts();
            assert!(entries.iter().any(|text| text.trim() == "Classic"));
            assert!(!entries.iter().any(|text| text.trim() == "Spotlight"));
            step(app.press_key("down"));
            step(app.press_key("enter"));
            step(app.wait_for_gone("text:✓  Fan Wall", GONE));
            row_value(app, "Sports layout", "Watch Planner");
            step(app.wait_outside("the new layout's preference", GONE, || {
                std::fs::read(choice).is_ok_and(|bytes| bytes == b"planner_2\n")
            }));
        },
    );
}

/// L2. A launcher that lost the saved layout. Showing it as a chosen Classic
/// fails on the row's value, and a repair on opening or on Back fails on the
/// file: the row is read back after each, and only a pick writes.
#[cfg(debug_assertions)]
#[test]
fn sports_layout_missing_from_the_catalog_keeps_the_saved_choice() {
    fn here() {}
    with_layout_catalog(
        std::any::type_name_of_val(&here),
        "planner\tWatch Planner\n",
        "fan-wall\n",
        |app, choice| {
            let kept = || std::fs::read(choice).unwrap() == b"fan-wall\n";
            let note = "id:settings-content >> text:fan-wall is not available. Classic will open on next launch.";
            row_value(app, "Sports layout", "Unavailable");
            step(app.wait_for(note));
            step(app.press_settings_row("sports.layout", "Sports layout", "button"));
            step(app.wait_for("text:✓  Classic"));
            step(app.press_key("backspace"));
            step(app.wait_for_gone("text:✓  Classic", GONE));
            row_value(app, "Sports layout", "Unavailable");
            assert!(kept());

            step(app.press_settings_row("sports.layout", "Sports layout", "button"));
            step(app.wait_for("text:✓  Classic"));
            assert!(kept());
            step(app.press_key("enter"));
            step(app.wait_for_gone("text:✓  Classic", GONE));
            row_value(app, "Sports layout", "Classic");
            step(app.wait_for("id:settings-content >> text:Applies on next launch"));
            step(app.wait_outside("the picked Classic", GONE, || {
                std::fs::read(choice).is_ok_and(|bytes| bytes == b"classic\n")
            }));
        },
    );
}
