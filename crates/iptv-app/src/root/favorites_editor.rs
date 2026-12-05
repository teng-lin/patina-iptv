//! Root wiring for [`FavoritesEditorStore`].

use std::rc::Rc;

use iptv_runtime::Runtime;

use crate::Ui;
use crate::shell::ports::favorites_editor::LiveFavoritesEditorPort;
use crate::stores::favorites_editor::{FavoritesEditorHooks, FavoritesEditorStore};
use crate::stores::window::WindowStores;

/// Creates the main-window [`FavoritesEditorStore`] with its live port and hooks.
pub(crate) fn build_favorites_editor_store(ui: Ui, rt: Rc<Runtime>) -> FavoritesEditorStore {
    let hooks = FavoritesEditorHooks {
        current_guide_list: Rc::new(move || crate::root::guide::list_rc_untracked(ui.owner)),
        with_favorites: Rc::new(move |f| f(&crate::root::shared::favorites(ui.owner))),
    };
    FavoritesEditorStore::new(LiveFavoritesEditorPort::new(rt), hooks)
}

/// Closes the favorites editor when the underlying catalog changes.
pub(crate) fn close(ui: Ui) {
    if let Some(store) = WindowStores::of(ui.owner).favorites_editor {
        store.close();
    }
}
