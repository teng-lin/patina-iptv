//! Keyboard and Remote settings (#280), run headless with Android's
//! device observer simulated (`device.rs`): the page exists while keys are
//! connected, not after one was used. A touch-only phone has no page; a
//! tablet shows Keyboard settings as soon as a keyboard is attached, with
//! its shortcuts remappable without a key press first; a D-pad makes them
//! Remote settings; a desktop has Keyboard settings without the keys only
//! a remote has, and a TV keeps Remote settings. Guide autoplay and its
//! delay go with the keys on a handheld and to Advanced on a desktop or a
//! TV.
//!
//! Synthetic data only: the personalization playlist (M3U).

use crate::AppHeadlessExt;
use std::time::Duration;

use crate::headless::Headless;
use crate::{device_signals, personalization};
use iptv_settings::{Settings, Value};
use nsh_core::Size;
use nsh_core::prelude::px;
#[cfg(feature = "mixed-pilot")]
use nsh_core::{Bounds, Points};
use personalization::step;

const WAIT: Duration = Duration::from_secs(5);
const KEYBOARD: &str = "role:tab[Keyboard]";
const REMOTE: &str = "role:tab[Remote control]";
const ADVANCED: &str = "role:tab[Advanced]";
/// Guide autoplay's row.
const AUTOPLAY: &str = "text:Play the focused channel by itself";
/// The keys that seek in replays, now with the keys' settings.
const SEEK_KEYS: &str = "text:Seek in replays with";

fn fixture(here: &str, settings: Settings) -> Option<personalization::Fixture> {
    let home = crate::isolated::run_with_env(here, &[("IPTV_TEST_DEVICE_SIGNALS", "1")])?;
    let mut fixture = personalization::focus_guide(personalization::launch(
        home,
        settings,
        crate::headless::configure_mobile_editor,
        |_| {},
    ));
    step(fixture.app.set_viewport(Size::new(px(1280.0), px(720.0))));
    fixture.app.settle();
    Some(fixture)
}

/// Settings from the navigation rail, by touch.
fn open_settings(app: &mut Headless) {
    step(app.open_guide_groups());
    step(app.press("id:navigation-rail >> role:tab[Settings]"));
    step(app.wait_for_settings_renderer());
    step(app.wait_for_within("role:tab[General]", WAIT));
}

fn shows(app: &Headless, selector: &str) -> bool {
    app.screen().matches(selector).unwrap()
}

/// The pages listed now.
fn pages(app: &Headless) -> Vec<String> {
    app.screen()
        .texts()
        .into_iter()
        .skip_while(|t| *t != "General")
        .take_while(|t| *t != "About")
        .map(str::to_owned)
        .collect()
}

#[track_caller]
fn page_gone(app: &mut Headless, selector: &str) {
    step(app.wait_for_gone(selector, WAIT));
}

/// The view showing the page name `name` in the pages list.
fn page_node(app: &Headless, name: &str) -> nsh_core::NodeId {
    app.screen()
        .layout_nodes()
        .into_iter()
        .find(|node| node.text.as_ref().is_some_and(|t| t.text.text == name))
        .unwrap_or_else(|| panic!("no page {name}"))
        .id
}

/// The keys' page, tapped: its rows, and the bindings editor's row with
/// the changed keys summed up (no row of their own).
fn keys_page(app: &mut Headless, page: &str, edit: &str) {
    let tab = if crate::headless::mixed_settings_active() {
        "id:tsx-settings >> id:page-remote"
    } else {
        page
    };
    step(app.wait_for_within(page, WAIT));
    step(app.wait_for_within(tab, WAIT));
    step(app.press(tab));
    if crate::headless::mixed_settings_active() {
        step(app.wait_for_within("id:tsx-settings >> id:active-page-remote", WAIT));
    }
    step(app.wait_for_settings_row("remote.customize", edit, "button"));
    assert!(shows(app, SEEK_KEYS), "the seek keys are here");
    assert!(shows(app, "text:Channel number pause"));
    assert!(!shows(app, "text:Changed keys"), "summed up by the editor");
    // No keys changed yet.
    step(app.wait_for(&format!("role:button[/^{edit}/] >> text:None")));
}

fn mixed_remote_editor() -> bool {
    cfg!(feature = "mixed-screens")
        && std::env::var_os("PATINA_LAB_SLOTS").is_some()
        && std::env::var_os("PATINA_MIXED_BUNDLE").is_some()
}

/// The keys the bindings editor, opened by a tap, offers: a tap on its
/// key row moves to the next one.
fn editor_keys(app: &mut Headless, edit: &str, title: &str) -> Vec<String> {
    step(app.press(&format!("text:{edit}")));
    step(app.wait_for_within(&format!("text:{title}"), WAIT));
    if mixed_remote_editor() {
        step(app.wait_for("id:tsx-remote-editor"));
    }
    let key = || "id:remote-Key";
    step(app.wait_for(key()));
    if std::env::var_os("PATINA_LAB_SLOTS").is_none() {
        assert!(!shows(app, "id:tsx-remote-editor"));
    }
    // Once round: a remote's every key, its digits and a keyboard's own.
    let mut seen: Vec<String> = Vec::new();
    for _ in 0..50 {
        let label = app
            .screen()
            .texts()
            .into_iter()
            .find(|t| t.starts_with("Key: "))
            .map(str::to_owned)
            .expect("the key row");
        if !seen.contains(&label) {
            seen.push(label);
        }
        step(app.press(key()));
    }
    step(app.press("id:remote-editor-screen >> role:button[Close]"));
    step(app.wait_for_gone("id:remote-editor-screen", WAIT));
    seen
}

#[test]
fn a_touch_only_phone_has_no_keys_page() {
    fn here() {}
    let mut settings = Settings::new();
    settings.set("guide.autoplay", Value::Bool(true)).unwrap();
    let Some(mut fixture) = fixture(std::any::type_name_of_val(&here), settings) else {
        return;
    };
    let app = &mut fixture.app;
    device_signals::report(app, "phone", false, false);
    // The stored autoplay is off while its row is hidden: moving the
    // guide's focus to another channel tunes nothing even past switch_delay.
    step(app.run_for(Duration::from_millis(600)));
    let requests = iptv_app::main_tune_requests();
    let opens = iptv_app::player_opens(0);
    step(app.press_key("down"));
    step(app.run_for(Duration::from_millis(600)));
    // A slow preparation could still be cancelled by the next key before it opens.
    assert_eq!(iptv_app::main_tune_requests(), requests, "autoplay is off");
    assert_eq!(iptv_app::player_opens(0), opens, "autoplay is off");
    // With a keyboard attached the stored value applies again.
    device_signals::report(app, "phone", true, false);
    step(app.press_key("down"));
    step(app.run_for(Duration::from_millis(500)));
    step(
        app.wait_outside("autoplay tunes the next channel", WAIT, || {
            iptv_app::player_opens(0) > opens
        }),
    );
    assert_eq!(iptv_app::main_tune_requests(), requests + 1);

    device_signals::report(app, "phone", false, false);
    open_settings(app);
    let listed = pages(app);
    assert!(!shows(app, KEYBOARD) && !shows(app, REMOTE), "{listed:?}");
    // Replay jumps remain available under Advanced without connected keys.
    assert!(shows(app, ADVANCED), "{listed:?}");
    step(app.open_settings_page("advanced", "Advanced"));
    step(app.wait_for_settings_row("catchup.forward_step", "Fast-forward jumps", "button"));
    assert!(!shows(app, AUTOPLAY));
    assert!(!shows(app, "text:Wait before tuning"));
}

#[test]
fn handheld_replay_jumps_are_editable_in_advanced_without_connected_keys() {
    fn here() {}
    let Some(mut fixture) = fixture(std::any::type_name_of_val(&here), Settings::new()) else {
        return;
    };
    let path = fixture.path.with_file_name("settings.json");
    let app = &mut fixture.app;
    let editor = crate::headless::settings_editor_selector();
    device_signals::report(app, "phone", false, false);
    open_settings(app);
    for (form, size, forward_ms, rewind_ms) in [
        ("phone", (480.0, 900.0), 35_000, 15_000),
        ("tablet", (1280.0, 720.0), 40_000, 20_000),
    ] {
        device_signals::report(app, form, false, false);
        step(app.set_viewport(Size::new(px(size.0), px(size.1))));
        step(app.open_settings_page("playback", "Playback"));
        step(app.wait_for("text:Time bar jumps"));
        for label in ["Fast-forward jumps", "Rewind jumps"] {
            assert!(!shows(app, &format!("text:{label}")), "{form}: {label}");
        }
        step(app.open_settings_page("advanced", "Advanced"));
        step(app.wait_for_settings_row("catchup.forward_step", "Fast-forward jumps", "button"));
        step(app.wait_for_settings_row("catchup.rewind_step", "Rewind jumps", "button"));
        assert!(!shows(app, "text:Time bar jumps"), "{form}");
        assert!(!shows(app, AUTOPLAY), "{form}");
        for (key, label) in [
            ("catchup.forward_step", "Fast-forward jumps"),
            ("catchup.rewind_step", "Rewind jumps"),
        ] {
            step(app.press_settings_row(key, label, "button"));
            step(app.wait_for(editor));
            step(app.press_settings_editor_button("plus", "+"));
            step(app.press_settings_editor_button("save", "Keep"));
            step(app.wait_for_gone(editor, WAIT));
        }
        personalization::saved_settings(app, &path, |s| {
            let at = &iptv_settings::Target::Global;
            s.duration_ms(iptv_settings::keys::FORWARD_STEP, at) == forward_ms
                && s.duration_ms(iptv_settings::keys::REWIND_STEP, at) == rewind_ms
        });
    }
}

#[test]
fn a_keyboard_attached_to_a_tablet_shows_keyboard_settings_at_once() {
    fn here() {}
    let Some(mut fixture) = fixture(std::any::type_name_of_val(&here), Settings::new()) else {
        return;
    };
    let settings_dir = fixture.home.data_dir();
    let app = &mut fixture.app;
    device_signals::report(app, "tablet", false, false);
    open_settings(app);
    assert!(!shows(app, KEYBOARD), "{:?}", pages(app));
    let parental = page_node(app, "Parental control");
    // Attached while Settings is open, before any key is pressed: the
    // page comes, after Playback, and the page shown stays chosen.
    device_signals::report(app, "tablet", true, false);
    step(app.wait_for_within(KEYBOARD, WAIT));
    // The pages after it keep their entries (a screen reader's place).
    assert_eq!(page_node(app, "Parental control"), parental);
    let listed = pages(app);
    let at = |name: &str| listed.iter().position(|p| p == name);
    assert_eq!(at("Keyboard"), at("Playback").map(|p| p + 1), "{listed:?}");
    assert!(shows(app, ADVANCED), "{listed:?}");
    step(app.wait_for("text:Play the last channel on start"));
    // Its shortcuts can be remapped, by touch.
    keys_page(app, KEYBOARD, "Edit keyboard shortcuts");
    let keys = editor_keys(app, "Edit keyboard shortcuts", "Keyboard shortcuts");
    assert!(keys.iter().any(|k| k.starts_with("Key: Menu")), "{keys:?}");
    for remote_only in ["Key: Red", "Key: Green", "Key: Record", "Key: Stop"] {
        assert!(!keys.contains(&remote_only.to_owned()), "{keys:?}");
    }
    // Save and clear a binding through the existing shortcuts editor.
    step(app.press("text:Edit keyboard shortcuts"));
    step(app.wait_for_within("id:remote-editor-screen", WAIT));
    step(app.press("id:remote-Action"));
    step(app.press("id:remote-Save"));
    step(app.wait_for("text:/^Currently: .* · custom binding$/"));
    crate::library_management::saved_bindings(app, &settings_dir, |bindings| bindings.len() == 1);
    step(app.press("id:remote-Clear"));
    step(app.wait_for("text:/^Currently: .* · default binding$/"));
    crate::library_management::saved_bindings(app, &settings_dir, |bindings| bindings.is_empty());
    // Detaching the keyboard closes the active editor and its settings page.
    device_signals::report(app, "tablet", false, false);
    step(app.wait_for_gone("id:remote-editor-screen", WAIT));
    page_gone(app, KEYBOARD);
    assert!(!shows(app, SEEK_KEYS));
    assert!(shows(app, "role:tab[Parental control]"));
}

#[test]
fn a_d_pad_shows_remote_settings_with_every_key() {
    fn here() {}
    let Some(mut fixture) = fixture(std::any::type_name_of_val(&here), Settings::new()) else {
        return;
    };
    let app = &mut fixture.app;
    device_signals::report(app, "phone", false, true);
    open_settings(app);
    assert!(!shows(app, KEYBOARD));
    keys_page(app, REMOTE, "Edit remote bindings");
    let keys = editor_keys(app, "Edit remote bindings", "Remote bindings");
    for key in ["Key: Red", "Key: Green", "Key: Record"] {
        assert!(keys.contains(&key.to_owned()), "{keys:?}");
    }
    assert!(shows(app, ADVANCED));

    let close = "id:remote-editor-screen >> label:Close";
    let key = "id:remote-Key";
    let reset = "id:remote-Reset";
    let question = "id:remote-editor-screen >> text:Restore all defaults?";
    let cancel = "id:remote-editor-screen >> role:button[Cancel]";
    let confirm = "id:remote-editor-screen >> role:button[Confirm]";
    step(app.press("text:Edit remote bindings"));
    step(app.wait_for(reset));
    for control in [close, key, reset] {
        assert!(app.screen().accessibility(Some(control)).unwrap().is_some());
    }
    step(app.press(reset));
    step(app.wait_for(question));
    for control in [close, key, reset] {
        assert!(shows(app, control), "{control} stays mounted");
        assert!(
            app.screen().accessibility(Some(control)).unwrap().is_none(),
            "{control} must be hidden from accessibility while confirmation is open"
        );
    }
    for control in [cancel, confirm] {
        assert!(app.screen().accessibility(Some(control)).unwrap().is_some());
    }
    let focus_paint = if mixed_remote_editor() {
        0xFFFFFF44
    } else {
        (iptv_app::theme::FOCUSED_CELL << 8) | 0xff
    };
    let check_focus = |app: &mut Headless, focused: &str, resting: &str| {
        step(app.wait_until(focused, WAIT, |screen| {
            let fill = |control| {
                screen
                    .view_style(control)
                    .ok()
                    .flatten()
                    .and_then(|style| style.background_color)
            };
            fill(focused) == Some(focus_paint) && fill(resting) != Some(focus_paint)
        }));
    };
    if mixed_remote_editor() {
        check_focus(app, cancel, confirm);
    }
    // Keyboard input reveals focus paint in the native renderer after the tap.
    step(app.press_key("down"));
    check_focus(app, confirm, cancel);
    step(app.press_key("up"));
    check_focus(app, cancel, confirm);
    step(app.press(cancel));
    step(app.wait_for_gone(question, WAIT));
    for control in [close, key, reset] {
        assert!(app.screen().accessibility(Some(control)).unwrap().is_some());
    }
    step(app.press(close));
    step(app.wait_for_gone("id:remote-editor-screen", WAIT));
}

#[test]
fn a_desktop_keeps_keyboard_settings_and_puts_zapping_in_advanced() {
    fn here() {}
    let Some(mut fixture) = fixture(std::any::type_name_of_val(&here), Settings::new()) else {
        return;
    };
    let app = &mut fixture.app;
    // A desktop build, unreported: a desktop with a keyboard.
    open_settings(app);
    assert!(!shows(app, REMOTE));
    keys_page(app, KEYBOARD, "Edit keyboard shortcuts");
    // Named with the key that stands in for a remote's; without a hold,
    // which a desktop's keys cannot report.
    step(app.press("text:Edit keyboard shortcuts"));
    step(app.wait_for_within("text:Keyboard shortcuts", WAIT));
    assert!(!shows(app, "id:remote-Press"), "no hold on a desktop");
    step(app.press("id:remote-editor-screen >> role:button[Close]"));
    step(app.wait_for_gone("id:remote-editor-screen", WAIT));
    let keys = editor_keys(app, "Edit keyboard shortcuts", "Keyboard shortcuts");
    assert!(keys.contains(&"Key: Menu (M)".to_owned()), "{keys:?}");
    assert!(keys.contains(&"Key: Channel + (=)".to_owned()), "{keys:?}");
    assert!(!keys.contains(&"Key: Blue".to_owned()), "{keys:?}");
    // Autoplay and its delay are advanced settings.
    step(app.open_settings_page("advanced", "Advanced"));
    step(app.wait_for_within(AUTOPLAY, WAIT));
    step(app.wait_for("text:Wait before tuning"));
}

#[test]
fn a_tv_keeps_remote_settings_and_puts_zapping_in_advanced() {
    fn here() {}
    let Some(mut fixture) = fixture(std::any::type_name_of_val(&here), Settings::new()) else {
        return;
    };
    let app = &mut fixture.app;
    device_signals::report(app, "tv", false, true);
    open_settings(app);
    assert!(!shows(app, KEYBOARD));
    keys_page(app, REMOTE, "Edit remote bindings");
    step(app.open_settings_page("advanced", "Advanced"));
    step(app.wait_for_within(AUTOPLAY, WAIT));
}

/// A remote whose keys report their release (Android's raw key phases)
/// is offered a hold: the long-press time, and a hold in the bindings
/// editor.
#[test]
fn a_hold_is_offered_where_keys_report_their_release() {
    fn here() {}
    let Some(home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[("IPTV_TEST_DEVICE_SIGNALS", "1")],
    ) else {
        return;
    };
    iptv_app::use_remote_key_phases();
    let mut settings = Settings::new();
    settings.set("guide.autoplay", Value::Bool(false)).unwrap();
    let mut fixture = personalization::launch(
        home,
        settings,
        |config| config.viewport = Size::new(px(1280.0), px(720.0)),
        |_| {},
    );
    let app = &mut fixture.app;
    device_signals::report(app, "tv", false, true);
    open_settings(app);
    keys_page(app, REMOTE, "Edit remote bindings");
    assert!(shows(app, "text:Long press after"));
    step(app.press("text:Edit remote bindings"));
    step(app.wait_for_within("id:remote-Press", WAIT));
    step(app.wait_for("text:Press: Short"));
    step(app.press("id:remote-Press"));
    step(app.wait_for("text:Press: Hold"));
}

fn visible_in_viewport(app: &Headless, selector: &str) -> bool {
    app.screen()
        .layout(selector)
        .ok()
        .flatten()
        .is_some_and(|item| !item.hidden && !item.clipped && item.bounds.size.height.0 > 0.0)
}

fn repeat_remote(app: &mut Headless, key: nsh_tv::RemoteKey, repeats: usize) {
    use crate::headless::KeyPhase;
    step(app.remote_phase(key, KeyPhase::Down));
    for _ in 0..repeats {
        step(app.run_for(Duration::from_millis(50)));
        step(app.remote_phase(key, KeyPhase::Repeat));
    }
    step(app.remote_phase(key, KeyPhase::Up));
}

/// Wave 34 TV remote compatibility in Settings at 960×540 TV layout:
/// exercises real synthetic D-pad navigation, key-repeat scrolling, visible
/// focus vs active choice distinction, Back cancel vs Back-to-pages vs
/// Back-to-close, and persisted choice commit on both the native Rust
/// reference and the TSX Settings bundle (`PATINA_MIXED_BUNDLE`).
#[test]
fn tv_remote_dpad_repeat_focus_choice_and_back_in_settings() {
    use nsh_core::platform::{Idiom, Os};
    use nsh_tv::RemoteKey;

    fn here() {}
    let Some(home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[("IPTV_TEST_DEVICE_SIGNALS", "1")],
    ) else {
        return;
    };
    let mixed = crate::headless::mixed_settings_active();
    iptv_app::use_remote_key_phases();
    let mut settings = Settings::new();
    settings.set("guide.autoplay", Value::Bool(false)).unwrap();
    let mut fixture = personalization::launch(
        home,
        settings,
        |config| {
            config.environment.idiom = Idiom::Tv;
            config.environment.os = Os::Android;
            config.viewport = Size::new(px(960.0), px(540.0));
        },
        |_| {},
    );
    let path = fixture.path.with_file_name("settings.json");
    let app = &mut fixture.app;
    device_signals::report(app, "tv", false, true);

    // Open Settings via the navigation rail, then drive every step inside
    // Settings purely by synthetic TV remote D-pad, key-repeat, OK and Back.
    open_settings(app);
    if mixed {
        step(app.wait_for_within("id:tsx-settings >> id:settings-content", WAIT));
    } else {
        step(app.wait_for_within("id:settings-content", WAIT));
    }
    assert!(
        !shows(app, KEYBOARD),
        "TV keeps Remote control, not Keyboard"
    );
    assert!(shows(app, REMOTE), "TV shows Remote control tab");

    // 1. D-pad Down + key-repeat across page tabs:
    //    General (0) -> Playlists (1) -> TV guide data (2) -> Appearance (3)
    //    via 1 Down + 2 Repeats; then repeat Down x1 (2 steps) -> Remote control (5),
    //    then repeat Up x1 (2 steps) back to Appearance (3).
    repeat_remote(app, RemoteKey::Down, 2);
    step(app.wait_for_within("text:Accent color", WAIT));
    if mixed {
        step(app.wait_for_within("id:tsx-settings >> id:active-page-appearance", WAIT));
    }
    repeat_remote(app, RemoteKey::Down, 1);
    step(app.wait_for_within("text:Edit remote bindings", WAIT));
    if mixed {
        step(app.wait_for_within("id:tsx-settings >> id:active-page-remote", WAIT));
    }
    repeat_remote(app, RemoteKey::Up, 1);
    step(app.wait_for_within("text:Accent color", WAIT));
    assert!(
        visible_in_viewport(app, "role:tab[Appearance]"),
        "Appearance tab must stay visible in TV viewport"
    );

    // 2. D-pad Right enters the Rows pane (Accent color focused), OK opens
    //    the 16-option Accent color choice editor.
    step(app.remote_tap(RemoteKey::Right));
    // Holding OK must not also confirm the option in the new editor.
    repeat_remote(app, RemoteKey::Ok, 3);
    if mixed {
        step(app.wait_for_within("id:tsx-settings >> id:active-option-2", WAIT));
        step(app.wait_for_within("id:tsx-settings >> id:focused-option-2", WAIT));
        step(app.wait_for_within(
            "id:tsx-settings >> id:settings-editor >> role:option[Blue]",
            WAIT,
        ));
    } else {
        step(app.wait_for_within("id:settings-editor >> text:/Blue/", WAIT));
    }

    // 3. Key-repeat Down through all 13 remaining accents to the last option
    //    (Yellow, index 15): focus must visibly reveal inside the 540px TV
    //    viewport while active saved choice remains Blue (index 2).
    repeat_remote(app, RemoteKey::Down, 12);
    if mixed {
        step(app.wait_until(
            "last TV accent option visibly revealed after D-pad repeat",
            WAIT,
            |screen| {
                screen
                    .layout("id:tsx-settings >> id:focused-option-15 >> text:/Yellow/")
                    .ok()
                    .flatten()
                    .is_some_and(|item| {
                        !item.hidden && !item.clipped && item.bounds.size.height.0 > 0.0
                    })
            },
        ));
        assert!(
            shows(app, "id:tsx-settings >> id:active-option-2"),
            "active saved choice must stay Blue while Yellow is focused"
        );
    } else {
        step(app.wait_until(
            "last TV accent option visibly revealed in native editor",
            WAIT,
            |screen| {
                screen
                    .layout("id:settings-editor >> text:/Yellow/")
                    .ok()
                    .flatten()
                    .is_some_and(|item| {
                        !item.hidden && !item.clipped && item.bounds.size.height.0 > 0.0
                    })
            },
        ));
    }

    // 4. Back cancels the choice editor without saving; Settings stays open
    //    on Appearance with Accent color still Blue.
    step(app.back());
    if mixed {
        step(app.wait_for_gone("id:tsx-settings >> id:settings-editor", WAIT));
        step(app.wait_for_gone("id:tsx-settings >> id:option-0", WAIT));
        step(app.wait_for_within(
            "id:tsx-settings >> id:row-appearance.accent >> text:Blue",
            WAIT,
        ));
    } else {
        step(app.wait_for_gone("id:settings-editor", WAIT));
        step(app.wait_for_within("text:Accent color", WAIT));
    }
    assert!(
        shows(app, "id:settings-content"),
        "Back from editor keeps Settings open"
    );

    // 5. Re-open Accent color with OK, move Up twice to Amber (index 0), and
    //    commit with OK. Verify visible update and persisted settings.json.
    step(app.remote_tap(RemoteKey::Ok));
    if mixed {
        step(app.wait_for_within("id:tsx-settings >> id:active-option-2", WAIT));
        step(app.wait_for_within(
            "id:tsx-settings >> id:settings-editor >> role:option[Blue]",
            WAIT,
        ));
    } else {
        step(app.wait_for_within("id:settings-editor >> text:/Blue/", WAIT));
    }
    repeat_remote(app, RemoteKey::Up, 1);
    if mixed {
        step(app.wait_for_within("id:tsx-settings >> id:focused-option-0", WAIT));
        step(app.wait_for_within(
            "id:tsx-settings >> id:settings-editor >> role:option[Amber]",
            WAIT,
        ));
        assert!(
            visible_in_viewport(
                app,
                "id:tsx-settings >> id:focused-option-0 >> text:/Amber/"
            ),
            "Amber option must be visible in TV viewport"
        );
    }
    step(app.remote_tap(RemoteKey::Ok));
    if mixed {
        step(app.wait_for_gone("id:tsx-settings >> id:settings-editor", WAIT));
        step(app.wait_for_gone("id:tsx-settings >> id:option-0", WAIT));
        step(app.wait_for_within(
            "id:tsx-settings >> id:row-appearance.accent >> text:Amber",
            WAIT,
        ));
    } else {
        step(app.wait_for_gone("id:settings-editor", WAIT));
    }
    personalization::saved_settings(app, &path, |s| {
        s.get(iptv_settings::keys::ACCENT.as_str()).ok() == Some(Value::Color("amber".into()))
    });

    // 6. Back from Rows returns focus to Pages (Settings remains open);
    //    second Back closes Settings cleanly.
    step(app.back());
    assert!(
        shows(app, "id:settings-content"),
        "Back from Rows returns to Pages without closing Settings"
    );
    if mixed {
        // Confirm Back moved focus to the Pages pane by stepping Down to Playback.
        step(app.remote_tap(RemoteKey::Down));
        step(app.wait_for_within("id:tsx-settings >> id:active-page-playback", WAIT));
    }
    step(app.back());
    step(app.wait_for_gone("id:settings-content", WAIT));
}

#[cfg(feature = "mixed-pilot")]
const UPDATES_REST: &str = "id:tsx-settings >> id:plain-ui-updates-check";
#[cfg(feature = "mixed-pilot")]
const UPDATES_FOCUSED: &str = "id:tsx-settings >> id:focused-ui-updates-check";

/// Counts update requests and answers each with 404. Opens no socket.
#[cfg(feature = "mixed-pilot")]
#[derive(Clone, Default)]
struct MissingFeed(std::sync::Arc<std::sync::atomic::AtomicUsize>);

#[cfg(feature = "mixed-pilot")]
impl MissingFeed {
    fn requests(&self) -> usize {
        self.0.load(std::sync::atomic::Ordering::SeqCst)
    }
}

#[cfg(feature = "mixed-pilot")]
impl nsh_engine::Network for MissingFeed {
    fn fetch(
        &self,
        request: nsh_engine::HttpRequest,
        mut events: nsh_engine::FetchEvents,
    ) -> Box<dyn nsh_engine::FetchTask> {
        struct Answered;
        impl nsh_engine::FetchTask for Answered {
            fn send(&mut self, _: Vec<u8>) {}
            fn finish(&mut self) {}
            fn pause(&mut self, _: bool) {}
            fn cancel(self: Box<Self>) {}
        }
        assert_eq!(request.url, "https://example.invalid/latest.json");
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        // A definite answer. NSH would retry a lost connection.
        let head = nsh_core::platform::HttpHead {
            status: 404,
            status_text: "Not Found".to_owned(),
            headers: Vec::new(),
            url: request.url,
            redirected: false,
        };
        events(nsh_engine::FetchEvent::Head(head));
        Box::new(Answered)
    }
}

/// The shipped bundle in a host that takes signed UI packages from `feed`.
#[cfg(feature = "mixed-pilot")]
fn offer_ui_updates(
    config: &mut nsh_engine::EngineConfig,
    feed: &MissingFeed,
    data: std::path::PathBuf,
) {
    // Without a data directory NSH reports no update and asks nobody.
    config.data_dir = Some(data);
    config.network = Some(std::sync::Arc::new(feed.clone()));
    const KEY: &str = "SJl1kuuXiy0WqZM03S0Q16OIGNX7e+RTI8H5Flk8JLo=";
    let nsh_engine::App::Js(bundle) = &mut config.app else {
        panic!("UI updates need the TSX bundle");
    };
    let shipped = format!(
        r#"{{"id":"test.patina.ui","version":"1.0.0","build":1,"url":"https://example.invalid/latest.json","publicKey":"{KEY}","packages":{{"roots":["{KEY}"]}}}}"#
    );
    bundle.updater_config = Some(shipped.into_bytes().into());
}

/// Walks to the update control from the pages and from the rows, runs a
/// check with OK, then leaves with Back.
#[cfg(feature = "mixed-pilot")]
fn reach_ui_updates(
    app: &mut Headless,
    feed: &MissingFeed,
    mut tap: impl FnMut(&mut Headless, &str),
) {
    step(app.wait_for_within("id:tsx-settings >> id:ui-updates-check", WAIT));
    let pages = app
        .screen()
        .layout_nodes()
        .iter()
        .filter(|n| {
            n.test_id
                .as_deref()
                .is_some_and(|id| id.starts_with("page-"))
        })
        .count();
    assert!(pages > 1, "expected the Settings pages, found {pages}");
    // Settings opens on the first page: this ends on the last one.
    for _ in 1..pages {
        tap(app, "down");
    }
    assert!(!shows(app, UPDATES_FOCUSED), "the last page comes first");
    tap(app, "down");
    step(app.wait_for_within(UPDATES_FOCUSED, WAIT));
    tap(app, "up");
    step(app.wait_for_within(UPDATES_REST, WAIT));

    // The last page has rows. Down stops on its last one, then the control.
    tap(app, "right");
    for _ in 0..200 {
        if shows(app, UPDATES_FOCUSED) {
            break;
        }
        tap(app, "down");
        app.settle();
    }
    step(app.wait_for_within(UPDATES_FOCUSED, WAIT));
    assert!(shows(app, "text:Not checked yet."));
    assert_eq!(feed.requests(), 0, "focus alone must not check");
    tap(app, "ok");
    step(app.wait_for_within("text:Could not check for UI updates. Try again.", WAIT));
    assert_eq!(feed.requests(), 1);
    // The replacement button keeps the focus for another try.
    step(app.wait_for_within(UPDATES_FOCUSED, WAIT));
    step(app.back());
    step(app.wait_for_within(UPDATES_REST, WAIT));
    assert!(shows(app, "id:settings-content"));
    step(app.back());
    step(app.wait_for_gone("id:settings-content", WAIT));
}

#[cfg(feature = "mixed-pilot")]
#[test]
fn tv_remote_reaches_and_runs_the_ui_update_check() {
    use nsh_core::platform::{Idiom, Os};
    use nsh_tv::RemoteKey;
    fn here() {}
    if !crate::headless::mixed_settings_active() {
        return;
    }
    let Some(home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[("IPTV_TEST_DEVICE_SIGNALS", "1")],
    ) else {
        return;
    };
    iptv_app::use_remote_key_phases();
    let feed = MissingFeed::default();
    let data = home.data_dir().join("ui");
    let mut settings = Settings::new();
    settings.set("guide.autoplay", Value::Bool(false)).unwrap();
    let mut fixture = personalization::launch(
        home,
        settings,
        |config| {
            config.environment.idiom = Idiom::Tv;
            config.environment.os = Os::Android;
            config.viewport = Size::new(px(960.0), px(540.0));
            offer_ui_updates(config, &feed, data);
        },
        |_| {},
    );
    let app = &mut fixture.app;
    device_signals::report(app, "tv", false, true);
    open_settings(app);
    reach_ui_updates(app, &feed, |app, key| {
        let key = match key {
            "up" => RemoteKey::Up,
            "down" => RemoteKey::Down,
            "right" => RemoteKey::Right,
            // Held, as remotes report a slow press. It must check only once.
            "ok" => return repeat_remote(app, RemoteKey::Ok, 3),
            other => panic!("unexpected key {other}"),
        };
        step(app.remote_tap(key));
    });
}

#[cfg(feature = "mixed-pilot")]
#[test]
fn desktop_keys_reach_and_run_the_ui_update_check() {
    fn here() {}
    if !crate::headless::mixed_settings_active() {
        return;
    }
    let Some(home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[("IPTV_TEST_DEVICE_SIGNALS", "1")],
    ) else {
        return;
    };
    let feed = MissingFeed::default();
    let data = home.data_dir().join("ui");
    let mut fixture = personalization::focus_guide(personalization::launch(
        home,
        Settings::new(),
        |config| offer_ui_updates(config, &feed, data),
        |_| {},
    ));
    let app = &mut fixture.app;
    device_signals::report(app, "desktop", true, false);
    open_settings(app);
    reach_ui_updates(app, &feed, |app, key| {
        step(app.press_key(if key == "ok" { "enter" } else { key }));
    });
}

#[cfg(feature = "mixed-pilot")]
const LAYOUT_ROW: &str = "id:tsx-settings >> id:row-general.layout";

/// Waits for the Layout row to name the layout in use.
#[cfg(feature = "mixed-pilot")]
fn layout_is(app: &mut Headless, name: &str) {
    step(app.wait_for_within(&format!("{LAYOUT_ROW} >> text:{name}"), WAIT));
}

/// Finds General → Layout with keys alone, switches to both other layouts and
/// back, then leaves with Back.
#[cfg(feature = "mixed-pilot")]
fn switch_layout(app: &mut Headless, mut tap: impl FnMut(&mut Headless, &str)) {
    let editor = crate::headless::settings_editor_selector();
    layout_is(app, "Built-in");
    tap(app, "right");
    // OK on the row opens its choices. Down passes only General's rows.
    let on_row = |app: &Headless| {
        shows(
            app,
            "text:Choose how Patina looks. Your channels and settings stay the same.",
        )
    };
    for _ in 0..60 {
        if on_row(app) {
            break;
        }
        tap(app, "down");
        app.settle();
    }
    assert!(on_row(app), "the keys reach the Layout row");
    for (from, key, to) in [
        ("Built-in", "down", "Cinema"),
        ("Cinema", "down", "UHF"),
        ("UHF", "up", "Cinema"),
        ("Cinema", "up", "Built-in"),
    ] {
        tap(app, "ok");
        step(app.wait_for_within(&format!("{editor} >> text:✓  {from}"), WAIT));
        tap(app, key);
        tap(app, "ok");
        step(app.wait_for_gone(editor, WAIT));
        layout_is(app, to);
    }
    assert!(
        !shows(app, "id:guide-plugins"),
        "no separate button is left"
    );
    step(app.back_until("Settings closed", 2, |s| {
        !s.matches("id:settings-content").unwrap()
    }));
}

/// Settings → General is drawn, and offers no Layout.
#[track_caller]
fn general_without_layout(app: &mut Headless) {
    open_settings(app);
    let panel = if crate::headless::mixed_settings_active() {
        "id:tsx-settings"
    } else {
        "id:settings-content"
    };
    // The Layout row would stand right above this heading.
    step(app.wait_for_within(&format!("{panel} >> text:Starting and leaving"), WAIT));
    assert_eq!(
        app.screen()
            .count(&format!("{panel} >> text:Layout"))
            .unwrap(),
        0,
        "a TV offers no Layout"
    );
}

#[test]
fn native_settings_on_a_tv_offer_no_layout() {
    use nsh_core::platform::{Idiom, Os};
    fn here() {}
    let Some(home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[
            ("IPTV_TEST_DEVICE_SIGNALS", "1"),
            ("PATINA_NATIVE_SETTINGS", "1"),
        ],
    ) else {
        return;
    };
    let mut fixture = personalization::launch(
        home,
        Settings::new(),
        |config| {
            // Not the TSX application this fixture mounts when a bundle is set.
            config.app = nsh_core::element::Root::of::<iptv_app::App>().into();
            config.environment.idiom = Idiom::Tv;
            config.environment.os = Os::Android;
        },
        |_| {},
    );
    general_without_layout(&mut fixture.app);
}

/// The device the saved layout is opened on.
#[cfg(feature = "mixed-pilot")]
#[derive(Clone, Copy, Debug, PartialEq)]
enum Device {
    Tv,
    Tablet,
    Desktop,
}

/// Makes the library once, for the launches of [`start_with_saved_layout`].
#[cfg(feature = "mixed-pilot")]
fn layout_library(here: &str, env: &[(&str, &str)]) -> Option<crate::isolated::Home> {
    if !crate::headless::mixed_settings_active() {
        return None;
    }
    let mut all = vec![("IPTV_TEST_DEVICE_SIGNALS", "1")];
    all.extend_from_slice(env);
    let home = crate::isolated::run_with_env(here, &all)?;
    let mut settings = Settings::new();
    settings.set("guide.autoplay", Value::Bool(false)).unwrap();
    let fixture = personalization::launch(home, settings, |_| {}, |_| {});
    let personalization::Fixture { home, app, .. } = fixture;
    drop(app);
    Some(home)
}

/// What the bundle keeps on this device, as a restored profile brings it.
#[cfg(feature = "mixed-pilot")]
fn saved_layout(id: &str) -> String {
    format!(r#"{{"patina.guide-gallery.v1":"{id}"}}"#)
}

#[cfg(feature = "mixed-pilot")]
fn start_with_saved_layout(storage: &std::path::Path, device: Device) -> Headless {
    use nsh_core::platform::{Idiom, Os};
    let mut config = nsh_engine::EngineConfig {
        viewport: Size::new(px(1280.0), px(800.0)),
        ..nsh_engine::EngineConfig::new(nsh_core::element::Root::of::<iptv_app::App>())
    };
    assert!(crate::headless::mount_mixed_bundle(&mut config));
    if device != Device::Desktop {
        config.environment.os = Os::Android;
        config.environment.idiom = if device == Device::Tv {
            Idiom::Tv
        } else {
            Idiom::Pad
        };
    }
    config.storage = Some(nsh_engine::FileStorage::open(storage) as _);
    Headless::start_controlled(config).unwrap()
}

#[cfg(feature = "mixed-pilot")]
fn wait_for_builtin(app: &mut Headless) {
    step(app.wait_for_within(
        "id:guide-row >> text:/Local A/ >> nth=0",
        Duration::from_secs(20),
    ));
}

#[cfg(feature = "mixed-pilot")]
const CINEMA: &str = "id:cinema-top-navigation";
#[cfg(feature = "mixed-pilot")]
const UHF: &str = "id:uhf-home-primary";

#[cfg(feature = "mixed-pilot")]
fn no_other_layout(app: &Headless) {
    for layout in [CINEMA, UHF] {
        assert_eq!(app.screen().count(layout).unwrap(), 0, "{layout}");
    }
}

#[cfg(feature = "mixed-pilot")]
#[test]
fn a_tv_loads_the_builtin_layout_and_keeps_the_saved_one() {
    fn here() {}
    let Some(home) = layout_library(std::any::type_name_of_val(&here), &[]) else {
        return;
    };
    let storage = home.path().join("bundle-storage");
    std::fs::create_dir_all(&storage).unwrap();
    let file = storage.join("storage.json");
    for (id, shown) in [("cinema", CINEMA), ("uhf", UHF)] {
        std::fs::write(&file, saved_layout(id)).unwrap();
        let mut app = start_with_saved_layout(&storage, Device::Tv);
        wait_for_builtin(&mut app);
        no_other_layout(&app);
        general_without_layout(&mut app);
        no_other_layout(&app);
        // Closing the app also ends its storage writes.
        drop(app);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), saved_layout(id));

        // The same saved choice still opens everywhere else.
        for device in [Device::Tablet, Device::Desktop] {
            let mut app = start_with_saved_layout(&storage, device);
            step(app.wait_for_within(shown, Duration::from_secs(20)));
            drop(app);
        }
    }
}

/// An Android TV box whose UI mode is not television is known as a TV only
/// once its host reports, after the bundle has started.
#[cfg(feature = "mixed-pilot")]
#[test]
fn a_saved_layout_waits_for_android_to_report_its_form() {
    fn here() {}
    let Some(home) = layout_library(
        std::any::type_name_of_val(&here),
        &[("IPTV_TEST_PLATFORM", "android")],
    ) else {
        return;
    };
    let storage = home.path().join("bundle-storage");
    std::fs::create_dir_all(&storage).unwrap();
    let file = storage.join("storage.json");
    std::fs::write(&file, saved_layout("cinema")).unwrap();
    for form in ["tv", "tablet"] {
        let mut app = start_with_saved_layout(&storage, Device::Tablet);
        wait_for_builtin(&mut app);
        no_other_layout(&app);
        device_signals::report(&mut app, form, false, form == "tv");
        if form == "tv" {
            general_without_layout(&mut app);
            no_other_layout(&app);
        } else {
            step(app.wait_for_within(CINEMA, WAIT));
        }
        drop(app);
        if form == "tv" {
            assert_eq!(
                std::fs::read_to_string(&file).unwrap(),
                saved_layout("cinema")
            );
        }
    }
}

#[cfg(feature = "mixed-pilot")]
#[test]
fn a_tablet_switches_the_layout() {
    use nsh_core::platform::{Idiom, Os};
    fn here() {}
    if !crate::headless::mixed_settings_active() {
        return;
    }
    let Some(home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[("IPTV_TEST_DEVICE_SIGNALS", "1")],
    ) else {
        return;
    };
    let mut fixture = personalization::launch(
        home,
        Settings::new(),
        |config| {
            config.environment.idiom = Idiom::Pad;
            config.environment.os = Os::Android;
            config.viewport = Size::new(px(1280.0), px(800.0));
        },
        |_| {},
    );
    let app = &mut fixture.app;
    device_signals::report(app, "tablet", false, false);
    open_settings(app);
    layout_is(app, "Built-in");
    for name in ["UHF", "Built-in"] {
        step(app.press_settings_row("general.layout", "Layout", "button"));
        step(app.press(&format!("id:tsx-settings >> role:option[{name}]")));
        layout_is(app, name);
    }
}

#[cfg(feature = "mixed-pilot")]
#[test]
fn desktop_keys_and_pointer_switch_the_layout() {
    fn here() {}
    if !crate::headless::mixed_settings_active() {
        return;
    }
    let Some(home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[("IPTV_TEST_DEVICE_SIGNALS", "1")],
    ) else {
        return;
    };
    let mut fixture = personalization::focus_guide(personalization::launch(
        home,
        Settings::new(),
        |_| {},
        |_| {},
    ));
    let app = &mut fixture.app;
    device_signals::report(app, "desktop", true, false);
    open_settings(app);
    switch_layout(app, |app, key| {
        step(app.press_key(if key == "ok" { "enter" } else { key }));
    });

    // The same row and choices by pointer or finger, and the arrow out.
    open_settings(app);
    // Above the first group's heading, so it does not read as part of a group.
    let row = bounds(app, "id:tsx-settings >> id:row-general.layout");
    let heading = bounds(app, "id:tsx-settings >> text:Starting and leaving");
    assert!(row.origin.y.0 < heading.origin.y.0, "{row:?} {heading:?}");
    for name in ["UHF", "Built-in"] {
        step(app.press_settings_row("general.layout", "Layout", "button"));
        step(app.press(&format!("id:tsx-settings >> role:option[{name}]")));
        layout_is(app, name);
    }
    settings_close_is_the_corner_arrow(app);
}

#[cfg(feature = "mixed-pilot")]
fn bounds(app: &Headless, id: &str) -> Bounds<Points> {
    app.screen().layout(id).unwrap().unwrap().bounds
}

/// Settings has one way out by pointer: an arrow at the panel's top left.
#[cfg(feature = "mixed-pilot")]
fn settings_close_is_the_corner_arrow(app: &mut Headless) {
    let panel = bounds(app, "id:settings-content");
    let arrow = bounds(app, "id:tsx-settings >> id:close");
    assert_eq!(
        (
            (arrow.origin.x - panel.origin.x).0,
            (arrow.origin.y - panel.origin.y).0,
            arrow.size.width.0,
            arrow.size.height.0,
        ),
        (20.0, 16.0, 48.0, 48.0)
    );
    assert!(!shows(app, "id:settings-content >> text:Close"));
    step(app.press("id:settings-content >> role:button[Close]"));
    step(app.wait_for_gone("id:settings-content", WAIT));
}
