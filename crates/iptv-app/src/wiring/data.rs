//! Data operations exposed to the app's library and guide views.
//! Import, library, combined-browser and guide work live in `iptv_runtime::data`.

pub(crate) mod pages;
pub(crate) mod stored;
pub use iptv_runtime::data::combined;
pub use iptv_runtime::data::{Activity, Playlist, toggle_playlist};
use std::path::PathBuf;

/// Where the app keeps its files: the Android app's files directory,
/// `~/Library/Application Support/iptv-rs` on macOS and in the iOS app's
/// container, or
/// `~/.local/share/iptv-rs` on the other desktops.
pub fn data_dir() -> PathBuf {
    crate::wiring::runtime_owner::runtime()
        .data_dir()
        .to_owned()
}
