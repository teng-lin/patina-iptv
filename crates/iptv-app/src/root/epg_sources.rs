//! Cross-feature root operations for per-playlist guide sources.

use iptv_library::SourceId;

use crate::stores::window::WindowSet;

pub(crate) fn open(ui: nsh_core::prelude::Owner, playlist: SourceId) {
    if let Some(store) = ui.run(WindowSet::lookup).regular(|main| main.epg_sources) {
        store.open(playlist);
    }
}
