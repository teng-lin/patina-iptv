//! VOD, Sports, Guide Assign, Settings, and Sync devices mounted independently of the shell.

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
    let settings = state.starts_with("settings-");
    let tsx = settings && mount_settings_preview(state, &mut config);
    let mut app = Headless::start_controlled(config).unwrap();
    app.wait_for(marker).unwrap();
    if settings {
        // An open editor replaces the TSX page, so check the renderer's root.
        let shown = |id| app.screen().count(id).unwrap();
        assert_eq!(shown("id:tsx-settings"), usize::from(tsx));
        assert_eq!(shown("id:settings-layer"), usize::from(!tsx));
    }
    app
}

/// With a Screens bundle, start Settings states the way `page_state` does:
/// the strict registry and a configured preview. The Rust root is replaced.
#[cfg(feature = "mixed-pilot")]
fn mount_settings_preview(state: &str, config: &mut EngineConfig) -> bool {
    if !crate::headless::mount_mixed_bundle(config) {
        return false;
    }
    config.ui_sets = vec![nsh_base::registry(), iptv_app::mixed::screens_registry()];
    iptv_app::mixed::configure_settings_preview(state).unwrap();
    true
}

#[cfg(not(feature = "mixed-pilot"))]
fn mount_settings_preview(_: &str, _: &mut EngineConfig) -> bool {
    false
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
fn vod_trailer_button_opens_the_link_and_reports_a_missing_handler() {
    let Some(_home) = isolated!() else { return };
    let mut app = open("vod-trailer", "text:Trailer");
    app.wait_for("text:Play from beginning").unwrap();
    // No handler takes the link on this fixture: the failure is reported.
    app.press("text:Trailer").unwrap();
    app.wait_for("text:No app on this device can open the trailer link.")
        .unwrap();
    app.press("id:vod-screen >> role:button[Close]").unwrap();
    app.wait_for_gone("text:Trailer", GONE).unwrap();
    app.press(VOD_TITLE).unwrap();
    app.wait_for("text:Trailer").unwrap();
}

#[test]
fn vod_details_without_a_trailer_do_not_offer_the_button() {
    let Some(_home) = isolated!() else { return };
    let mut app = open("vod-loaded", VOD_TITLE);
    app.press(VOD_TITLE).unwrap();
    app.wait_for("text:Play from beginning").unwrap();
    assert_eq!(app.screen().count("text:Trailer").unwrap(), 0);
}

#[test]
fn vod_sports_shows_the_sports_destination_and_movie_catalog() {
    let Some(_home) = isolated!() else { return };
    let mut app = open("vod-sports", "id:vod-screen >> role:tab[Sports hub]");
    app.wait_for(VOD_TITLE).unwrap();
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
fn sports_guide_scores_displays_the_live_score_on_mount() {
    let Some(_home) = isolated!() else { return };
    let mut app = open("sports-guide-scores", "id:sports-screen >> text:/68–64/");
    app.wait_for("role:button[Hide scores]").unwrap();
}

#[test]
fn sports_guide_details_opens_the_game_panel_on_mount() {
    let Some(_home) = isolated!() else { return };
    let mut app = open(
        "sports-guide-details",
        "id:menu-panel >> text:Northport – Lake City",
    );
    app.wait_for("id:menu-panel >> role:menuitem[Arena 1 · Verified]")
        .unwrap();
}

#[test]
fn sports_guide_bye_keeps_the_saved_teams_row_first_with_its_next_game() {
    let Some(_home) = isolated!() else { return };
    let mut app = open("sports-guide-bye", "id:sports-bye >> text:Bye week");
    app.wait_for("id:sports-bye >> text:/^Next: Bayview · /")
        .unwrap();
    let first = app
        .screen()
        .layout_nodes()
        .into_iter()
        .filter(|node| node.test_id.as_deref() == Some("sports-team-name"))
        .filter_map(|node| node.text.map(|text| text.text.text.clone()))
        .next();
    assert_eq!(
        first.as_deref(),
        Some("Harbor City"),
        "the saved team comes first"
    );
    app.press("id:sports-bye").unwrap();
    let title = "id:menu-panel >> text:Harbor City";
    app.wait_for(title).unwrap();
    assert_eq!(app.screen().count(title).unwrap(), 1);
    app.wait_for("id:menu-panel >> text:Bye week").unwrap();
    app.wait_for("id:menu-panel >> text:/^Next: Bayview · /")
        .unwrap();
    app.wait_for("id:menu-panel >> text:Arena 9").unwrap();
}

#[test]
fn sports_compact_agenda_opens_an_empty_teams_next_game() {
    let Some(_home) = isolated!() else { return };
    let row = "id:sports-agenda-absence >> text:Bye week";
    let mut app = open_at("sports-guide-bye", row, Idiom::Phone, 430.0, 800.0);
    app.wait_for("id:sports-agenda-absence >> text:/^Next: Bayview · /")
        .unwrap();
    app.press("id:sports-agenda-absence").unwrap();
    let title = "id:menu-panel >> text:Harbor City";
    app.wait_for(title).unwrap();
    assert_eq!(app.screen().count(title).unwrap(), 1);
    app.wait_for("id:menu-panel >> text:Bye week").unwrap();
    app.wait_for("id:menu-panel >> text:/^Next: Bayview · /")
        .unwrap();
    app.wait_for("id:menu-panel >> text:Arena 9").unwrap();
    app.press("id:menu-panel >> role:menuitem[More options for Harbor City]")
        .unwrap();
    app.wait_for("id:menu-panel >> role:menuitem[Hide team]")
        .unwrap();
}

#[test]
fn settings_sports_mappings_loads_provider_lists() {
    let Some(_home) = isolated!() else { return };
    let mut app = open("settings-sports-mappings", "text:Review mappings");
    app.press("text:All channels").unwrap();
    app.wait_for("text:City TV").unwrap();
}

#[test]
fn settings_general_can_open_appearance() {
    let Some(_home) = isolated!() else { return };
    let general = "text:Play the last channel on start";
    let mut app = open("settings-general", general);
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
}

/// Rust only: TSX Settings scales with the text size setting, not with the
/// smaller TV viewport (mixed/retirement-inventory.json records the gap).
#[test]
fn native_settings_scales_at_the_smaller_tv_viewport() {
    let Some(_home) = isolated!() else { return };
    let general = "text:Play the last channel on start";
    let font_size = |idiom, os, width, height| {
        let mut config = EngineConfig {
            viewport: Size::new(px(width), px(height)),
            ..EngineConfig::new(iptv_app::mount_page_state("settings-general").unwrap())
        };
        config.environment.idiom = idiom;
        if let Some(os) = os {
            config.environment.os = os;
        }
        let mut app = Headless::start_controlled(config).unwrap();
        app.wait_for(general).unwrap();
        app.screen().span_style(general).unwrap().font_size.0
    };
    let desktop = font_size(Idiom::Desktop, None, 1280.0, 720.0);
    let tv = font_size(Idiom::Tv, Some(Os::Android), 960.0, 540.0);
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
    // Keep the current choice first: TSX shows the page only without an editor.
    app.press("id:settings-editor >> text:/Medium$/").unwrap();
    app.wait_for_gone("id:settings-editor", GONE).unwrap();
    app.wait_for(size).unwrap();
    let medium = app.screen().span_style(size).unwrap().font_size.0;
    app.press(size).unwrap();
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
fn settings_advanced_opens_on_its_page() {
    let Some(_home) = isolated!() else { return };
    let app = open("settings-advanced", "role:tab[Advanced]");
    assert!(selected(&app, "role:tab[Advanced]"));
}

#[test]
fn settings_sports_opens_on_its_page() {
    let Some(_home) = isolated!() else { return };
    let app = open("settings-sports", "role:tab[Sports]");
    assert!(selected(&app, "role:tab[Sports]"));
}

#[test]
fn settings_play_bar_opens_on_playback() {
    let Some(_home) = isolated!() else { return };
    let app = open("settings-play-bar", "role:tab[Playback]");
    assert!(selected(&app, "role:tab[Playback]"));
}

fn selected(app: &Headless, tab: &str) -> bool {
    app.screen().accessibility_state(tab).unwrap().selected
}

#[test]
fn sync_share_shows_the_code_and_can_copy_it() {
    let Some(_home) = isolated!() else { return };
    let mut app = open("sync-share", "id:sync-qr-code");
    app.wait_for("id:sync-nearby-device >> text:Living room TV")
        .unwrap();
    // This fixture has no camera to scan the other device's code with.
    assert_eq!(app.screen().count("id:sync-scan-code").unwrap(), 0);
    app.press("id:sync-send-code").unwrap();
    app.wait_for("id:sync-send-code >> text:Copied").unwrap();
}

#[test]
fn sync_import_shows_its_number_and_the_devices_nearby() {
    let Some(_home) = isolated!() else { return };
    let mut app = open("sync-import", "id:sync-qr-code");
    app.wait_for("text:/123 456/").unwrap();
    app.wait_for("id:sync-paste-code").unwrap();
    assert_eq!(app.screen().count("id:sync-nearby-device").unwrap(), 2);
    assert_eq!(app.screen().count("id:sync-viewfinder").unwrap(), 0);
}

#[test]
fn recent_strip_plays_a_channel_watched_before_and_clears() {
    let Some(_home) = isolated!() else { return };
    const CHANNEL: &str = "id:recent-strip-channel";
    const THIRTEEN: &str = "id:recent-strip >> label:/^13  Channel 13$/";
    const FOUR: &str = "id:recent-strip >> label:/^4  Channel 4$/";
    let mut app = open("recent-strip", THIRTEEN);
    // TV Guide first, Clear last; sixteen watched before the one on screen:
    // the strip stops at its limit.
    assert_eq!(app.screen().count("id:recent-strip-guide").unwrap(), 1);
    assert_eq!(app.screen().count("id:recent-strip-clear").unwrap(), 1);
    assert_eq!(app.screen().count(CHANNEL).unwrap(), 15);
    assert_eq!(
        app.screen().count(FOUR).unwrap(),
        0,
        "the channel on screen is not in the strip"
    );
    app.press(THIRTEEN).unwrap();
    app.wait_for_gone(THIRTEEN, GONE).unwrap();
    // The channel it replaced comes first, so another press goes back.
    app.wait_for(FOUR).unwrap();
    assert_eq!(app.screen().count(CHANNEL).unwrap(), 15);
    app.press("id:recent-strip-clear").unwrap();
    app.wait_for_gone(FOUR, GONE).unwrap();
    assert_eq!(app.screen().count(CHANNEL).unwrap(), 0);
    assert_eq!(app.screen().count("id:recent-strip-guide").unwrap(), 1);
}
