//! Headless Device Sync UI scenario: opens Device Sync from the first-run
//! wizard, exercises scope toggles, mode switching, sharing with copyable code
//! and QR toggle, invalid pairing code feedback, keyboard navigation, and
//! closing back to the wizard.

use std::time::Duration;

use crate::headless::Headless;
use nsh_core::{Size, element::Root, prelude::*};
use nsh_engine::EngineConfig;

const WAIT: Duration = Duration::from_secs(5);

#[test]
fn first_run_device_sync_screen_handles_scope_invalid_ticket_and_close() {
    let Some(_home) = isolated!() else { return };
    let config = EngineConfig {
        viewport: Size::new(px(1280.0), px(720.0)),
        ..EngineConfig::new(Root::of::<iptv_app::App>())
    };
    let mut app = Headless::start(config).unwrap();

    app.wait_for("id:wizard-welcome").unwrap();
    app.press("text:Sync from another device").unwrap();
    app.wait_for("id:device-sync-screen").unwrap();

    // Toggle all three scope checkboxes off (wait for each checkmark to leave).
    for checked in [
        "text:✓ Playlists and logins",
        "text:✓ Favorites and groups",
        "text:✓ Watch history",
    ] {
        app.press(checked).unwrap();
        app.wait_until("scope checkbox unchecked", WAIT, |s| {
            !s.matches(checked).unwrap_or(false)
        })
        .unwrap();
    }

    // Starting sharing with empty scope shows the localized EmptyScope alert.
    app.press("text:Start sharing").unwrap();
    app.wait_for("text:Select at least one item to sync.")
        .unwrap();

    // Re-enable playlists, start sharing, copy the code, and toggle the QR view.
    app.press("text:Playlists and logins").unwrap();
    app.wait_for("text:✓ Playlists and logins").unwrap();
    app.press("text:Start sharing").unwrap();
    app.wait_for("id:sync-ticket").unwrap();

    app.press("id:sync-copy-code").unwrap();
    app.wait_for("text:Pairing code copied to clipboard.")
        .unwrap();

    app.press("id:sync-toggle-qr").unwrap();
    app.wait_for("id:sync-qr-code").unwrap();
    app.press("id:sync-toggle-qr").unwrap();
    app.wait_until("QR code hidden", WAIT, |s| {
        !s.matches("id:sync-qr-code").unwrap_or(false)
    })
    .unwrap();
    app.press("text:Stop sharing").unwrap();
    app.wait_until("hosting stopped", WAIT, |s| {
        !s.matches("id:sync-ticket").unwrap_or(false)
    })
    .unwrap();

    // Switch to Connect mode and submit an invalid pairing code.
    app.press("id:sync-tab-connect").unwrap();
    app.wait_for("id:sync-ticket-input").unwrap();
    app.type_text("id:sync-ticket-input", "not-a-valid-ticket")
        .unwrap();
    app.press("text:Connect and sync").unwrap();
    app.wait_for("text:That pairing code is not valid.")
        .unwrap();

    // Keyboard navigation moves focus across controls without panicking.
    for key in ["down", "down", "up", "up"] {
        app.press_key(key).unwrap();
    }

    // Close returns cleanly to the first-run welcome wizard.
    app.press("text:Close").unwrap();
    app.wait_until("device sync closed", WAIT, |s| {
        !s.matches("id:device-sync-screen").unwrap_or(false)
    })
    .unwrap();
    assert!(app.screen().matches("id:wizard-welcome").unwrap());
}
