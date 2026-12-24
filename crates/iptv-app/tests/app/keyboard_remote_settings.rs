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
    open_keys_page(app, page, edit);
    // No keys changed yet.
    step(app.wait_for(&format!("role:button[/^{edit}/] >> text:None")));
}

fn open_keys_page(app: &mut Headless, page: &str, edit: &str) {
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
    step(app.press("id:remote-editor-screen >> text:Close"));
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

    let close = "id:remote-editor-screen >> text:Close";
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
    step(app.press("id:remote-editor-screen >> text:Close"));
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

/// A held OK opens a command's confirmation and leaves the answer to a
/// fresh press.
#[test]
fn a_held_ok_does_not_answer_the_confirmation_it_opened() {
    use crate::headless::KeyPhase;
    use iptv_settings::{KeyBinding, PressKind, Target, keys};
    use nsh_tv::RemoteKey;

    const COMMAND: &str = "remote.restore_defaults";
    const LABEL: &str = "Restore the original keys";
    const QUESTION: &str = "text:This cannot be undone.";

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
    settings
        .set(
            keys::KEY_OVERRIDES.as_str(),
            Value::KeyBindings(vec![KeyBinding::new(
                Some("guide"),
                "down",
                PressKind::Short,
                "select",
            )]),
        )
        .unwrap();
    let mut fixture = personalization::launch(
        home,
        settings,
        |config| config.viewport = Size::new(px(1280.0), px(720.0)),
        |_| {},
    );
    let path = fixture.path.with_file_name("settings.json");
    let app = &mut fixture.app;
    device_signals::report(app, "tv", false, true);
    open_settings(app);
    open_keys_page(app, REMOTE, "Edit remote bindings");

    // A tap focuses the row and asks; Back keeps the focus on the row.
    step(app.press_settings_row(COMMAND, LABEL, "button"));
    step(app.wait_for_within(QUESTION, WAIT));
    step(app.back());
    step(app.wait_for_gone(QUESTION, WAIT));

    step(app.remote_phase(RemoteKey::Ok, KeyPhase::Down));
    step(app.wait_for_within(QUESTION, WAIT));
    for _ in 0..3 {
        step(app.run_for(Duration::from_millis(50)));
        step(app.remote_phase(RemoteKey::Ok, KeyPhase::Repeat));
        assert!(shows(app, QUESTION), "a repeat must not answer");
    }
    step(app.remote_phase(RemoteKey::Ok, KeyPhase::Up));
    assert!(shows(app, QUESTION), "the release must not answer");

    // A fresh press answers: the command runs.
    step(app.remote_tap(RemoteKey::Ok));
    step(app.wait_for_gone(QUESTION, WAIT));
    personalization::saved_settings(app, &path, |s| {
        s.key_bindings(keys::KEY_OVERRIDES, &Target::Global)
            .is_empty()
    });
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
    step(app.remote_tap(RemoteKey::Ok));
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
