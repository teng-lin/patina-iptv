//! The desktops' compact picture-in-picture window and the pointer, run
//! headless as a desktop app (`playback/pip_window.rs`): its controls show
//! while the pointer moves over the video and hide when it rests there; a
//! single click is no double click, however long after it the next one
//! comes. `pip_control.rs` covers entering and leaving it.
//!
//! Synthetic data only: a two-channel playlist "picked" from a file.

use std::time::Duration;

use crate::headless::Headless;
use iptv_presentation::pip_window::{DOUBLE_CLICK_MS, HIDE_AFTER_MS};
use nsh_core::picker::PickedFile;
use nsh_core::platform::{Idiom, Os};
use nsh_core::{ImageData, Size, element::Root, prelude::*};
use nsh_engine::EngineConfig;

const PLAYLIST: &str = "#EXTM3U
#EXTINF:-1 tvg-id=\"one\" group-title=\"News\",Synthetic One
http://stream.example.test/one.m3u8
#EXTINF:-1 tvg-id=\"two\" group-title=\"News\",Synthetic Two
http://stream.example.test/two.m3u8
";

fn step(r: Result<(), String>) {
    r.unwrap_or_else(|e| panic!("{e}"));
}

/// The main window is the compact window (no other window opens for it).
fn pip_open(app: &mut Headless) -> bool {
    app.window_state("pip").unwrap().is_none() && app.screen().matches("id:pip-video").unwrap()
}

fn controls_selector() -> &'static str {
    if std::env::var_os("PATINA_LAB_SLOTS").is_some() {
        "id:tsx-pip-controls >> id:pip-back"
    } else {
        "id:pip-back"
    }
}

fn shows_controls(app: &Headless) -> bool {
    app.screen().matches(controls_selector()).unwrap()
}

#[test]
fn the_pip_windows_controls_follow_the_pointer() {
    let Some(_home) = isolated!() else { return };
    let mut config = EngineConfig {
        viewport: Size::new(px(960.0), px(540.0)),
        ..EngineConfig::new(Root::of::<iptv_app::App>())
    };
    config.environment.os = if cfg!(target_os = "macos") {
        Os::MacOs
    } else {
        Os::Linux
    };
    #[cfg(feature = "mixed-pilot")]
    let mounted = crate::headless::mount_mixed_bundle(&mut config);
    #[cfg(not(feature = "mixed-pilot"))]
    let mounted = false;
    assert!(
        std::env::var_os("PATINA_LAB_SLOTS").is_none() || mounted,
        "PATINA_LAB_SLOTS=1 requires PATINA_MIXED_BUNDLE"
    );
    let mut app = Headless::start_controlled(config).unwrap();
    app.on_pick(|_| {
        vec![PickedFile::new(
            "synthetic.m3u",
            "audio/x-mpegurl",
            ImageData::new(PLAYLIST.as_bytes().to_vec()),
        )]
    });
    step(app.wait_for("id:wizard-welcome"));
    step(app.press("id:wizard-welcome-add"));
    step(app.press("id:wizard-source-type"));
    step(app.wait_for("text:Playlist file"));
    step(app.press("text:Playlist file"));
    step(app.wait_for("text:Choose a file…"));
    step(app.press("text:Choose a file…"));
    step(app.wait_for("text:synthetic.m3u"));
    step(app.press("text:Add playlist"));
    step(app.wait_for_import("text:Playlist added"));
    step(app.press("text:Watch"));
    step(app.wait_for("text:Synthetic One"));
    step(app.set_environment("a TV", |e| e.idiom = Idiom::Tv));

    // Full screen, then the control strip's Picture in picture.
    step(app.press_key("enter"));
    step(app.run_for(Duration::from_millis(500))); // Guide switch delay.
    step(
        app.wait_outside("preview playing", Duration::from_secs(5), || {
            iptv_app::player_has_source(0)
        }),
    );
    step(app.press_key("enter"));
    step(app.wait_for("id:player-banner"));
    step(app.press_key("m"));
    step(app.wait_for("text:Picture in picture"));
    for _ in 0..4 {
        step(app.press_key("right"));
    }
    step(app.press_key("enter"));
    step(app.wait_for("id:pip-video"));
    assert!(pip_open(&mut app));
    assert!(!shows_controls(&app), "hidden at rest");

    // Over the video: the controls; the pointer resting (on one of them):
    // they hide by themselves.
    let controls = controls_selector();
    let mixed = std::env::var_os("PATINA_LAB_SLOTS").is_some();
    step(app.hover("id:pip-video"));
    step(app.wait_for(controls));
    if mixed {
        for badge in ["id:pip-heard", "id:pip-muted"] {
            assert!(
                !app.screen().matches(badge).unwrap(),
                "one player has no sound choice"
            );
        }
    } else {
        assert!(
            !app.screen().matches("id:tsx-pip-controls").unwrap(),
            "native fallback must not mount TSX PiP controls"
        );
    }
    let background = |app: &Headless| {
        app.screen()
            .view_style(controls)
            .unwrap()
            .unwrap()
            .background_color
    };
    assert_eq!(background(&app), Some(0x00000099));
    step(app.hover(controls));
    assert_eq!(background(&app), Some(0x303030e0));
    step(app.run_for(Duration::from_millis(HIDE_AFTER_MS - 1)));
    assert!(shows_controls(&app));
    step(app.run_until(
        "pointer controls hide on the next frame",
        Duration::from_millis(100),
        |screen| !screen.matches(controls).unwrap(),
    ));
    assert!(pip_open(&mut app));

    // Moving again shows them.
    step(app.hover("id:pip-video"));
    step(app.wait_for(controls));

    // One click, and another well after it: two clicks, not a double
    // click (the window stays); the video drags the window again between.
    // Click clear of the centered playback controls on the PiP overlay.
    let video_spot = point(px(16.0), px(100.0));
    step(app.press_at("id:pip-video", video_spot));
    step(app.run_for(Duration::from_millis(DOUBLE_CLICK_MS + 1)));
    step(app.press_at("id:pip-video", video_spot));
    assert!(pip_open(&mut app), "not a double click");
    step(app.run_for(Duration::from_millis(DOUBLE_CLICK_MS + 1)));
    assert!(pip_open(&mut app));

    // Back button exits PiP cleanly, and re-entering PiP mounts a fresh hover session.
    step(app.hover("id:pip-video"));
    step(app.wait_for(controls));
    step(app.press(controls));
    step(app.wait_for_gone("id:pip-video", Duration::from_secs(5)));
    assert!(!pip_open(&mut app));

    // Re-enter PiP (window replacement / fresh mount) and verify hover controls work again.
    step(app.press_key("m"));
    step(app.wait_for("text:Picture in picture"));
    for _ in 0..4 {
        step(app.press_key("right"));
    }
    step(app.press_key("enter"));
    step(app.wait_for("id:pip-video"));
    assert!(pip_open(&mut app));
    step(app.hover("id:pip-video"));
    step(app.wait_for(controls));
    step(app.press(controls));
    step(app.wait_for_gone("id:pip-video", Duration::from_secs(5)));
}
