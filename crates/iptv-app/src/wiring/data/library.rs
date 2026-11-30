/// What the data layer tells the screens about the stored playlists.
#[derive(Clone, Copy)]
pub struct Library {
    /// The stored playlist on screen; `None` before one is (first run).
    pub shown: Signal<Option<SourceId>>,
    pub all: Signal<bool>,
    /// A catalog read from the store (or imported) is on screen. Until
    /// then the guide shows the built-in placeholder, which nothing may
    /// tune by itself (preview autoplay, #453).
    pub catalog_shown: Signal<bool>,
    /// Refreshes of stored playlists since the app started.
    pub activity: Signal<BTreeMap<SourceId, Activity>>,
    /// Bumped when what is stored about the playlists changed.
    pub version: Signal<u64>,
}

impl Library {
    pub fn new() -> Self {
        Self {
            shown: signal(None),
            all: signal(false),
            catalog_shown: signal(false),
            activity: signal(BTreeMap::new()),
            version: signal(0),
        }
    }
}

use iptv_library::SourceId;
pub use iptv_runtime::model::Activity;
use nsh_core::prelude::*;
use std::collections::BTreeMap;
