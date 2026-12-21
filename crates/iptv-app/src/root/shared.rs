//! Root coordinator for [`SharedStore`].

use std::collections::BTreeSet;

use iptv_library::SourceId;
use iptv_presentation::player_options::PictureSize;
use nsh_core::prelude::Owner;

use crate::kit::facts::{SettingsFacts, ThemeFacts};

pub(crate) use crate::stores::shared::{SharedCommand, SharedStore};
use crate::stores::window::WindowSet;

pub(crate) fn build_shared_store() -> SharedStore {
    SharedStore::new()
}

pub(crate) fn share_from(parent: Owner) -> SharedStore {
    store(parent).unwrap_or_else(SharedStore::new)
}

fn store(owner: Owner) -> Option<SharedStore> {
    owner.run(WindowSet::lookup).shared()
}

pub(crate) fn theme_facts(owner: Owner) -> Option<ThemeFacts> {
    store(owner).map(|s| s.theme_facts())
}

pub(crate) fn settings_facts(owner: Owner) -> Option<SettingsFacts> {
    store(owner).map(|s| s.settings_facts())
}

pub(crate) fn settings_version(owner: Owner) -> u64 {
    store(owner).map_or(0, |s| s.settings_version())
}

pub(crate) fn list_version(owner: Owner) -> u64 {
    store(owner).map_or(0, |s| s.list_version())
}

pub(crate) fn data_version(owner: Owner) -> u64 {
    store(owner).map_or(0, |s| s.data_version())
}

pub(crate) fn guide_pages(owner: Owner) -> u64 {
    store(owner).map_or(0, |s| s.guide_pages())
}

pub(crate) fn guide_data(owner: Owner) -> u64 {
    store(owner).map_or(0, |s| s.guide_data())
}

/// Subscribes to guide data changes and returns the shown library source id
/// (`None` when showing all sources or when no shared store is installed).
pub(crate) fn guide_source(owner: Owner) -> Option<i64> {
    let store = store(owner)?;
    let _ = store.guide_data();
    store.library_shown().map(|s| s.0)
}

pub(crate) fn now_ms(owner: Owner) -> u64 {
    store(owner).map_or(0, |s| s.now_ms())
}

pub(crate) fn favorites(owner: Owner) -> BTreeSet<usize> {
    store(owner).map(|s| s.favorites()).unwrap_or_default()
}

pub(crate) fn with_favorites<R>(owner: Owner, f: impl FnOnce(&BTreeSet<usize>) -> R) -> R {
    match store(owner) {
        Some(s) => s.favorites_facts().with(f),
        None => f(&BTreeSet::new()),
    }
}

pub(crate) fn favorites_contains(owner: Owner, channel: usize) -> bool {
    store(owner).is_some_and(|s| s.favorites_contains(channel))
}

pub(crate) fn has_vod(owner: Owner) -> bool {
    store(owner).is_some_and(|s| s.has_vod())
}

pub(crate) fn any_vod(owner: Owner) -> bool {
    store(owner).is_some_and(|s| s.any_vod())
}

pub(crate) fn picture_for_channel(owner: Owner, channel: Option<&str>) -> PictureSize {
    store(owner)
        .map(|s| s.picture_for_channel(channel))
        .unwrap_or_default()
}

pub(crate) fn account_streams(owner: Owner) -> Option<u32> {
    store(owner).and_then(|s| s.account_streams())
}

pub(crate) fn library_shown(owner: Owner) -> Option<SourceId> {
    store(owner).and_then(|s| s.library_shown())
}

pub(crate) fn library_shown_untracked(owner: Owner) -> Option<SourceId> {
    store(owner).and_then(|s| s.library_shown_untracked())
}

pub(crate) fn library_catalog_shown(owner: Owner) -> bool {
    store(owner).is_some_and(|s| s.library_catalog_shown())
}

pub(crate) fn library_catalog_shown_untracked(owner: Owner) -> bool {
    store(owner).is_some_and(|s| s.library_catalog_shown_untracked())
}

pub(crate) fn library_version(owner: Owner) -> u64 {
    store(owner).map_or(0, |s| s.library_version())
}

pub(crate) fn apply(owner: Owner, cmd: SharedCommand) {
    if let Some(store) = store(owner) {
        store.apply(cmd);
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use nsh_core::element::{Runtime, create_root};
    use nsh_core::prelude::computed;

    use super::*;
    use crate::stores::window::FixtureStores;

    #[test]
    fn guide_source_tracks_guide_data_and_library_shown_with_absent_fallback() {
        let rt = Runtime::default();
        let _entered = rt.enter();

        let (absent, ()) = create_root(|| {
            FixtureStores::default().provide();
        });
        assert_eq!(guide_source(absent), None);
        absent.dispose();

        let (owner, ()) = create_root(|| {
            let ui = Owner::current();
            let shared = build_shared_store();
            FixtureStores::default().with(shared).provide();

            let runs = Rc::new(Cell::new(0usize));
            let runs_fx = Rc::clone(&runs);
            let source = computed(move || {
                runs_fx.set(runs_fx.get() + 1);
                guide_source(ui)
            });
            assert_eq!(source.get(), None);
            assert_eq!(runs.get(), 1);

            apply(ui, SharedCommand::BumpDataVersion);
            assert_eq!(source.get(), None);
            assert_eq!(runs.get(), 2, "must subscribe to guide_data");

            apply(ui, SharedCommand::SetLibraryShown(Some(SourceId(7))));
            assert_eq!(source.get(), Some(7));
            assert_eq!(runs.get(), 3, "must subscribe to library_shown");

            apply(ui, SharedCommand::SetLibraryShown(None));
            assert_eq!(source.get(), None);
            assert_eq!(runs.get(), 4);
        });
        owner.dispose();
    }
}
