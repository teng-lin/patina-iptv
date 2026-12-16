//! Host glue: what differs by platform, behind one facade the screens call.
//! Platform `cfg` belongs here; the few files outside that still have one
//! are listed, to shrink, in `tests/app/architecture.rs`.
//!
//! Each host builds the runtime's [`Ports`](iptv_runtime::Ports) for its
//! platform (private directory, key broker, network, execution, entropy,
//! backup exclusion, recording schedule) and answers the platform questions
//! the screens ask: where storage lives, how background work runs, the
//! local time zone, the process clock.
//!
//! - `native`: the desktops, the iPad and Android, over `iptv-net`,
//!   threads, the OS key stores and the OS schedulers.
//! - `web`: a browser TV, over `iptv-web`'s adapters and the cooperative
//!   executor.
pub mod backup_documents;
pub mod diagnostics;
pub mod library_key;
#[cfg(not(target_family = "wasm"))]
mod native;
pub mod playlist_files;
pub mod qr_scan;
pub mod updates;
pub mod vpn;
pub mod vpn_handoff;
#[cfg(not(target_family = "wasm"))]
pub use native::*;

#[cfg(target_family = "wasm")]
mod web;
#[cfg(target_family = "wasm")]
pub use web::*;

use iptv_core::capabilities::{Host, Platform};

pub async fn open_notification_settings() {
    #[cfg(target_os = "android")]
    if native::notification_settings::open() {
        return;
    }
    // Hosts with an app settings page can always offer it as a fallback.
    let _ = nsh_core::prelude::open_app_settings().await;
}

pub fn sports_supported() -> bool {
    !is_tui_mode() && (DESKTOP || ANDROID || IPAD)
}

pub fn sports_enabled(settings: &iptv_settings::Settings) -> bool {
    settings.sports_enabled(sports_supported())
}

/// The firewall CLI detected on Linux desktops for AirPlay setup hints.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinuxFirewall {
    Ufw,
    Firewalld,
    /// Neither CLI was found; the dialog names the ports instead of a command.
    Unknown,
}

/// The host as its build describes it, before the device reports its form
/// factor and input: for the facilities that follow the operating system
/// alone (background recording, login registration, the alarm
/// permission), and for work off the UI thread or before the root mounts.
pub const BUILT: Host = Host::of(PLATFORM);

/// What an image's header says about its size, before anything decodes it.
pub enum Extent {
    /// A raster of this many pixels across and down.
    Pixels(u32, u32),
    /// A vector image (SVG), drawn by NSH's bounded rasterizer.
    Vector,
    /// Not an image this host decodes.
    Unknown,
}

const fn on(platform: Platform) -> bool {
    PLATFORM as u8 == platform as u8
}

/// Android (a TV box or a tablet).
pub const ANDROID: bool = on(Platform::Android);
/// An iPad.
pub const IPAD: bool = on(Platform::Ipad);
/// The Linux desktop.
pub const LINUX: bool = on(Platform::Linux);
/// The macOS desktop.
pub const MACOS: bool = on(Platform::Macos);
/// The Windows desktop.
pub const WINDOWS: bool = on(Platform::Windows);
/// The desktop backends, where the app owns the window and the sound:
/// Linux, macOS and Windows.
pub const DESKTOP: bool = LINUX || MACOS || WINDOWS;

/// The video plane is under the whole page (a browser TV package: Tizen's
/// AVPlay), not a view among the app's layers: everything over a playing
/// video, the backdrops below the video layer included, must stay
/// transparent for the picture to show.
pub fn video_under_page() -> bool {
    #[cfg(all(not(target_family = "wasm"), feature = "test-support"))]
    {
        // Let an isolated native test render the browser host's backdrop.
        std::env::var_os("IPTV_TEST_VIDEO_UNDER_PAGE").as_deref() == Some("1".as_ref())
    }
    #[cfg(not(all(not(target_family = "wasm"), feature = "test-support")))]
    {
        cfg!(all(target_family = "wasm", feature = "browser-package"))
    }
}

/// A first AirPlay cast shows this computer's firewall commands before it
/// connects: on the Linux desktop. Windows asks with its own firewall prompt.
pub fn airplay_firewall_notice() -> bool {
    #[cfg(all(not(target_family = "wasm"), feature = "test-support"))]
    {
        // Let an isolated native test see the notice on any desktop.
        std::env::var_os("IPTV_TEST_AIRPLAY_FIREWALL").as_deref() == Some("1".as_ref())
    }
    #[cfg(not(all(not(target_family = "wasm"), feature = "test-support")))]
    {
        LINUX
    }
}

/// Keys come from a TV remote that reports each key's press and release
/// (Android's, and a browser TV's through its NSH platform), not from a
/// keyboard whose bindings NSH's keymap fires.
pub const REMOTE_KEYS: bool = ANDROID || REMOTE_ONLY;

/// Ask for Android's optional notification permission after accepting a capture.
pub async fn request_recording_notification_permission() {
    #[cfg(target_os = "android")]
    let _ = nsh_core::prelude::request_notification_permission().await;
}

/// The font files the app registers itself, WOFF2. A browser package's
/// page loads them instead (feature `browser-package`, `hosts/tizen-nsh`),
/// which keeps them out of the module.
#[cfg(not(all(target_family = "wasm", feature = "browser-package")))]
pub const FONT_FILES: &[(&str, &[u8])] = &[
    (
        "Roboto",
        include_bytes!("../../iptv-app/fonts/Roboto-Regular.woff2").as_slice(),
    ),
    (
        "Roboto",
        include_bytes!("../../iptv-app/fonts/Roboto-Medium.woff2").as_slice(),
    ),
    (
        "Roboto Condensed",
        include_bytes!("../../iptv-app/fonts/RobotoCondensed-Regular.woff2").as_slice(),
    ),
];
/// The font files the app registers itself: none, the page loads them.
#[cfg(all(target_family = "wasm", feature = "browser-package"))]
pub const FONT_FILES: &[(&str, &[u8])] = &[];

/// The startup splash's artwork: Patina's TV wordmark (`art/icon/splash.svg`),
/// a vector drawn on the window's own background, embedded so startup needs
/// no file or network access.
pub fn splash_artwork() -> nsh_core::element::ImageSrc {
    nsh_core::element::ImageSrc::svg_markup(include_str!("../../../art/icon/splash.svg"))
}

/// The host's public entry points, re-exported at the crate root (a
/// platform's native components).
#[cfg(not(target_family = "wasm"))]
pub use native::{configure_allocator, exports};
// NSH checks that `#[native_components]` makes its entry at the crate's
// root (`native::exports::components`); iptv-app re-exports it at its own.
#[cfg(not(target_family = "wasm"))]
pub use native::exports::*;
#[cfg(target_family = "wasm")]
pub use web::{configure_allocator, exports};

static TUI_MODE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Enables TUI-host layout adjustments (such as bypassing desktop horizontal
/// `StickyCells` wrappers that `nsh-platform-tui` does not implement).
pub fn set_tui_mode(enabled: bool) {
    TUI_MODE.store(enabled, std::sync::atomic::Ordering::Relaxed);
}

pub fn is_tui_mode() -> bool {
    TUI_MODE.load(std::sync::atomic::Ordering::Relaxed)
}

/// The local mock server (`tools/mock-server.py`) as the player reaches it:
/// through the Android emulator's host alias, or on this machine. Debug
/// builds only: the synthetic guide's channels have no streams in a release.
#[cfg(all(debug_assertions, target_os = "android"))]
pub const MOCK_SERVER: &str = "http://10.0.2.2:8089";
#[cfg(all(debug_assertions, not(target_os = "android")))]
pub const MOCK_SERVER: &str = "http://127.0.0.1:8089";

/// Native players on these desktops can be routed to auxiliary windows.
pub const PLAYER_POPUPS: bool = LINUX || MACOS || WINDOWS;
