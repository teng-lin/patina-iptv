//! Cross-feature root operations for the playlists screen.

use iptv_library::{Playlist, SourceId};
use iptv_presentation::library::playlists::Only;
use nsh_core::prelude::Owner;

use crate::kit::i18n::tr;
use crate::kit::playlists_words as words;
use crate::stores::window::WindowStores;

pub(crate) fn open(ui: nsh_core::prelude::Owner) {
    if let Some(store) = WindowStores::of(ui).playlists {
        store.open();
    }
}

pub(crate) fn close(owner: Owner) {
    if let Some(store) = WindowStores::of(owner).playlists {
        store.close();
    }
}

pub(crate) fn choose_for_management(owner: Owner) {
    if let Some(store) = WindowStores::of(owner).playlists {
        store.choose_for_management();
    }
}

pub(crate) fn open_only(owner: Owner, id: SourceId, only: Only) {
    if let Some(store) = WindowStores::of(owner).playlists {
        store.open_only(id, only);
    }
}

pub(crate) fn task_open(owner: Owner) -> bool {
    WindowStores::of(owner)
        .playlists
        .is_some_and(|store| store.task_open())
}

pub(crate) fn hint(ui: nsh_core::prelude::Owner) -> &'static str {
    let layer = WindowStores::of(ui)
        .playlists
        .map_or(iptv_presentation::library::playlists::Layer::List, |s| {
            s.layer()
        });
    words::hint(crate::root::chrome::keys_shown(ui), layer)
}

pub(crate) fn summary(ui: nsh_core::prelude::Owner, playlist: &Playlist) -> (String, bool) {
    let store = WindowStores::of(ui).playlists;
    let (activity, shown) = store
        .map(|s| {
            s.read_library(|lib| {
                (
                    lib.activity.get(&playlist.id).copied(),
                    !lib.all && lib.shown == Some(playlist.id),
                )
            })
        })
        .unwrap_or((None, false));
    let now = store.map_or_else(crate::time::wall_unix, |s| s.now_unix());
    let (status, failed) = words::status(playlist, activity, now, |u| {
        store.map_or_else(
            || crate::host::offset_minutes(u),
            |s| s.local_offset_minutes(u),
        )
    });
    let parts = [
        words::summary(playlist),
        status,
        if shown {
            tr("On screen").to_owned()
        } else {
            String::new()
        },
    ];
    let line = parts
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
    (line, failed)
}
