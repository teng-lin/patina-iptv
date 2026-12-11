//! Explicit browsing policy for older player journeys. Default delay/close
//! behavior is exercised by the personalization integration tests.
use crate::AppHeadlessExt;
use iptv_settings::{KeyBinding, PressKind, Settings, Value};

pub fn two_step_preview(home: &std::path::Path) {
    two_step_preview_with(home, |_| {});
}

pub fn two_step_preview_with(home: &std::path::Path, adjust: impl FnOnce(&mut Settings)) {
    let mut s = Settings::new();
    s.set("guide.after_choosing", Value::choice("stay"))
        .unwrap();
    s.set("guide.switch_delay", Value::ms(0)).unwrap();
    adjust(&mut s);
    let dir = crate::isolated::data_dir(home);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("settings.json"), s.to_json_string()).unwrap();
}

pub fn bind_ok_to_info_card(settings: &mut Settings) {
    settings
        .set(
            iptv_settings::keys::KEY_OVERRIDES.as_str(),
            Value::KeyBindings(vec![KeyBinding::new(
                Some("player"),
                "ok",
                PressKind::Short,
                "show_panels",
            )]),
        )
        .unwrap();
}

/// Give a navigation scenario a real playlist path through the host dialog.
pub fn pick_playlist(app: &mut crate::Headless, home: &std::path::Path, playlist: &str) {
    let path = home.join("synthetic.m3u");
    std::fs::write(&path, playlist).unwrap();
    app.on_pick_paths(vec![path]).unwrap();
}

/// From the guide, open the rail beside the groups and tap one of its items.
#[track_caller]
pub fn open_rail_item(app: &mut crate::Headless, label: &str) {
    use crate::personalization::step;

    let item = format!("id:navigation-rail >> label:{label}");
    if !app.screen().matches(&item).unwrap() {
        step(app.open_guide_groups());
        step(app.wait_for(&item));
    }
    step(app.press(&item));
}

/// Open the playlist form from Settings → Playlists.
#[track_caller]
pub fn open_add_playlist(app: &mut crate::Headless) {
    use crate::personalization::step;

    step(app.open_settings_playlists());
    let add = "id:settings-content >> text:Add a playlist";
    step(app.wait_for(add));
    step(app.press(add));
}

/// Start the focused live channel in the guide, then expand its preview.
#[track_caller]
pub fn choose_fullscreen(app: &mut crate::Headless) {
    activate_twice(app, |app| app.press_key("enter"));
}

/// Start a live channel by tapping its guide row, then expand its preview.
#[track_caller]
pub fn tap_fullscreen(app: &mut crate::Headless, row: &str) {
    activate_twice(app, |app| app.press(row));
}

#[track_caller]
fn activate_twice(
    app: &mut crate::Headless,
    activate: impl Fn(&mut crate::Headless) -> Result<(), String>,
) {
    use crate::personalization::step;
    use std::time::Duration;

    step(activate(app));
    step(app.run_until(
        "the live channel opens in the preview",
        Duration::from_secs(5),
        |_| iptv_app::player_has_source(0),
    ));
    step(activate(app));
}
