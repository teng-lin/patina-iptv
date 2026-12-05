//! Cross-feature root operations for per-playlist guide sources.

use iptv_library::SourceId;

use crate::stores::window::WindowStores;

pub(crate) fn open(ui: nsh_core::prelude::Owner, playlist: SourceId) {
    if let Some(store) = WindowStores::of(ui).epg_sources {
        store.open(playlist);
    }
}
