//! VOD, Guide Assign, Settings, and Sync devices mounted independently of the shell.

use std::time::Duration;

use nsh_core::{
    Size,
    platform::{Idiom, Os},
    prelude::px,
};
use nsh_engine::EngineConfig;

use crate::Headless;

fn open(state: &str, marker: &str) -> Headless {
    open_at(state, marker, Idiom::Desktop, 1280.0, 720.0)
}

fn open_at(state: &str, marker: &str, idiom: Idiom, width: f32, height: f32) -> Headless {
    let mut config = EngineConfig {
        viewport: Size::new(px(width), px(height)),
        ..EngineConfig::new(iptv_app::mount_page_state(state).unwrap())
    };
    config.environment.idiom = idiom;
    if idiom == Idiom::Tv {
        config.environment.os = Os::Android;
    }
    let mut app = Headless::start(config).unwrap();
    app.wait_for(marker).unwrap();
    app
}

const GONE: Duration = Duration::from_secs(3);
const VOD_TITLE: &str = "id:vod-title";
const GUIDE_TITLE: &str = "text:Guide data for Pilot Channel";
const CONFIRM_HISTORY: &str = "text:This cannot be undone.";

#[test]
fn vod_empty_offers_a_refresh() {
    let Some(_home) = isolated!() else { return };
    let app = open("vod-empty", "id:vod-empty-action");
    assert_eq!(app.screen().count(VOD_TITLE).unwrap(), 0);
    assert_eq!(app.screen().count("text:Refresh now").unwrap(), 1);
}

#[test]
fn vod_loaded_opens_title_details() {
    let Some(_home) = isolated!() else { return };
    let mut app = open("vod-loaded", VOD_TITLE);
    app.press(VOD_TITLE).unwrap();
    app.wait_for("text:Play from beginning").unwrap();
    app.wait_for("text:A synthetic film for trying the title details view.")
        .unwrap();
}

#[test]
fn vod_error_can_recover() {
    let Some(_home) = isolated!() else { return };
    let mut app = open("vod-error", "id:vod-retry");
    assert_eq!(app.screen().count(VOD_TITLE).unwrap(), 0);
    app.press("id:vod-retry").unwrap();
    app.wait_for(VOD_TITLE).unwrap();
    app.wait_for_gone("id:vod-retry", GONE).unwrap();
}

#[test]
fn guide_assign_matched_can_disable_guide_data() {
    let Some(_home) = isolated!() else { return };
    let mut app = open("guide-assign-matched", GUIDE_TITLE);
    app.wait_for("text:Now: Pilot Channel HD (Pilot Guide, matched automatically)")
        .unwrap();
    app.press("text:No guide data").unwrap();
    app.wait_for_gone(GUIDE_TITLE, GONE).unwrap();
    app.wait_for("id:app-notice >> text:Guide data changed")
        .unwrap();
}

#[test]
fn guide_assign_no_data_can_switch_to_automatic() {
    let Some(_home) = isolated!() else { return };
    let mut app = open("guide-assign-no-data", GUIDE_TITLE);
    app.wait_for("text:Now: no guide data (chosen by you)")
        .unwrap();
    app.press("text:Automatic").unwrap();
    app.wait_for_gone(GUIDE_TITLE, GONE).unwrap();
}

#[test]
fn guide_assign_filter_keeps_only_matching_candidates() {
    let Some(_home) = isolated!() else { return };
    let mut app = open_at(
        "guide-assign-filtered",
        "text:Spare Channel",
        Idiom::Tv,
        960.0,
        540.0,
    );
    assert_eq!(app.screen().count("text:Pilot Channel HD").unwrap(), 0);
    app.press("text:Spare Channel").unwrap();
    app.wait_for_gone(GUIDE_TITLE, GONE).unwrap();
}

#[test]
fn settings_general_can_open_appearance() {
    let Some(_home) = isolated!() else { return };
    let general = "text:Play the last channel on start";
    let mut app = open("settings-general", general);
    let desktop = app.screen().span_style(general).unwrap().font_size.0;
    assert_eq!(app.screen().count("text:Language").unwrap(), 0);
    assert_eq!(app.screen().count("text:Restart the app").unwrap(), 0);
    let appearance = "role:tab[Appearance]";
    app.press(appearance).unwrap();
    app.wait_for("text:Text size").unwrap();
    assert_eq!(app.screen().count("text:Accent color").unwrap(), 0);
    assert!(
        app.screen()
            .accessibility_state(appearance)
            .unwrap()
            .selected
    );
    app.wait_for_gone(general, GONE).unwrap();
    let tv = open_at("settings-general", general, Idiom::Tv, 960.0, 540.0)
        .screen()
        .span_style(general)
        .unwrap()
        .font_size
        .0;
    assert!(
        tv < desktop,
        "Settings scales at the smaller TV viewport: {tv} vs {desktop}"
    );
}

#[test]
fn settings_font_size_updates_in_memory() {
    let Some(_home) = isolated!() else { return };
    let mut app = open("settings-font-size", "id:settings-editor >> text:Large");
    let size = "id:settings-content >> text:Text size";
    let medium = app.screen().span_style(size).unwrap().font_size.0;
    app.press("id:settings-editor >> text:Large").unwrap();
    app.wait_for_gone("id:settings-editor >> text:Large", GONE)
        .unwrap();
    app.wait_for("id:settings-content >> text:Large").unwrap();
    let large = app.screen().span_style(size).unwrap().font_size.0;
    assert!((large / medium - 1.15).abs() < 0.01);
}

#[test]
fn settings_history_can_cancel_confirmation() {
    let Some(_home) = isolated!() else { return };
    let mut app = open("settings-clear-history", CONFIRM_HISTORY);
    app.press("id:settings-editor >> text:Cancel").unwrap();
    app.wait_for_gone(CONFIRM_HISTORY, GONE).unwrap();
    app.wait_for("text:Clear history").unwrap();
}

#[test]
fn sync_start_lists_paired_devices_and_can_switch_to_entering_a_code() {
    let Some(_home) = isolated!() else { return };
    let mut app = open("sync-start", "text:Start sharing");
    assert_eq!(app.screen().count("text:Living room TV").unwrap(), 1);
    assert_eq!(app.screen().count("text:Synthetic tablet").unwrap(), 1);
    assert_eq!(app.screen().count("id:sync-ticket").unwrap(), 0);
    app.press("id:sync-tab-connect").unwrap();
    app.wait_for("id:sync-ticket-input").unwrap();
    app.wait_for("text:Connect and sync").unwrap();
    app.wait_for_gone("text:Start sharing", GONE).unwrap();
}

#[test]
fn sync_code_shows_the_code_being_shared() {
    let Some(_home) = isolated!() else { return };
    let app = open("sync-code", "text:Stop sharing");
    assert_eq!(app.screen().count("id:sync-ticket").unwrap(), 1);
    assert_eq!(app.screen().count("id:sync-copy-code").unwrap(), 1);
    assert_eq!(app.screen().count("id:sync-toggle-qr").unwrap(), 1);
    // This fixture has no camera and no share sheet.
    assert_eq!(app.screen().count("id:sync-share-code").unwrap(), 0);
}
