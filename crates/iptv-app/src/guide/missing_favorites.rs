//! Favorites missing from their playlists' latest updates (#509): a provider
//! dropped the channel, or changed its identity. They are kept, in their
//! places, and come back if the channel does; this tells the person, and
//! removes them when the person confirms.
//!
//! The guide's Favorites view shows a one-line banner above its channels
//! (never a row: focus, zapping and the draft order never see it), or, when
//! every favorite it would show is missing, says so in its empty state with
//! a button that works with a remote. The Favorites group menu offers the
//! removal too. The confirmation removes exactly the favorites it named.
use crate::kit::i18n::{tr, trf};
use iptv_presentation::lists::ListId;
use iptv_runtime::model::SourceId;
use nsh_core::prelude::*;

type Key = (SourceId, String);

/// The playlist all of `missing` belongs to, by name, if they share one.
fn one_playlist(missing: &[Key]) -> Option<String> {
    let source = missing.first()?.0;
    if missing.iter().any(|(other, _)| *other != source) {
        return None;
    }
    crate::wiring::runtime_owner::runtime()
        .playlists()
        .ok()?
        .into_iter()
        .find(|playlist| playlist.id == source)
        .map(|playlist| playlist.name)
}

fn count(missing: &[Key]) -> u64 {
    missing.len() as u64
}

/// "2 favorites aren't in Alpha's latest update".
pub(crate) fn summary(missing: &[Key]) -> String {
    match one_playlist(missing) {
        Some(playlist) => trf(
            "{count, plural, one {# favorite isn't in {playlist}'s latest update} other {# favorites aren't in {playlist}'s latest update}}",
            &[
                ("count", count(missing).into()),
                ("playlist", playlist.as_str().into()),
            ],
        ),
        None => trf(
            "{count, plural, one {# favorite isn't in its playlist's latest update} other {# favorites aren't in their playlists' latest updates}}",
            &[("count", count(missing).into())],
        ),
    }
}

/// The empty Favorites view's text when every favorite it would show is
/// missing.
pub(crate) fn empty_text(missing: &[Key]) -> String {
    match one_playlist(missing) {
        Some(playlist) => trf(
            "{count, plural, one {Your favorite from {playlist} isn't in its latest update.} other {Your # favorites from {playlist} aren't in its latest update.}}",
            &[
                ("count", count(missing).into()),
                ("playlist", playlist.as_str().into()),
            ],
        ),
        None => trf(
            "{count, plural, one {Your favorite isn't in its playlist's latest update.} other {Your # favorites from your playlists aren't in their latest updates.}}",
            &[("count", count(missing).into())],
        ),
    }
}

/// The question before removing `missing`.
pub(crate) fn question(missing: &[Key]) -> String {
    match one_playlist(missing) {
        Some(playlist) => trf(
            "{count, plural, \
             one {Remove # favorite that isn't in {playlist}'s latest update? \
             If the provider brings it back, it won't be a favorite.} \
             other {Remove # favorites that aren't in {playlist}'s latest update? \
             If the provider brings these channels back, they won't be favorites.}}",
            &[
                ("count", count(missing).into()),
                ("playlist", playlist.as_str().into()),
            ],
        ),
        None => trf(
            "{count, plural, \
             one {Remove # favorite that isn't in its playlist's latest update? \
             If the provider brings it back, it won't be a favorite.} \
             other {Remove # favorites that aren't in their playlists' latest updates? \
             If the provider brings these channels back, they won't be favorites.}}",
            &[("count", count(missing).into())],
        ),
    }
}

/// The confirmation's entries: Keep (focused), then the removal.
pub(crate) fn choices(missing: &[Key]) -> Vec<String> {
    vec![
        tr("Keep favorites").to_owned(),
        trf("Remove {count}", &[("count", count(missing).into())]),
    ]
}

/// Asks before removing the favorites missing from the view on screen:
/// Keep is focused.
pub fn confirm_removal(owner: Owner) {
    let missing = crate::guide::favorites::missing();
    if missing.is_empty() {
        return;
    }
    crate::wiring::navigation::open_remove_missing(
        owner,
        question(&missing),
        choices(&missing),
        missing,
    );
}

/// The Favorites view is on screen in the guide.
fn favorites_shown(owner: Owner) -> bool {
    ListId::of(
        crate::root::guide::list_entry(owner),
        &*crate::wiring::runtime_owner::schedule(),
    ) == ListId::Favorites
}

/// The missing favorites the Favorites view on screen tells about.
fn shown_missing(owner: Owner) -> Vec<Key> {
    crate::root::shared::list_version(owner);
    crate::root::shared::guide_data(owner);
    if !favorites_shown(owner) {
        return Vec::new();
    }
    crate::guide::favorites::missing()
}

/// Whether the empty Favorites view offers the removal.
pub(crate) fn empty_offers_removal(owner: Owner) -> bool {
    crate::root::guide::list_len(owner) == 0 && !shown_missing(owner).is_empty()
}

/// OK on the empty Favorites view: the removal it offers.
pub(crate) fn open_from_empty(owner: Owner) -> bool {
    if !untracked(|| empty_offers_removal(owner)) {
        return false;
    }
    confirm_removal(owner);
    true
}

/// The missing favorites the banner tells about now: none while a draft
/// is open, the view is empty (its empty state says it) or the person
/// dismissed this set.
pub(crate) fn banner_missing(owner: Owner, _screens: crate::ScreensUi) -> Option<Vec<Key>> {
    let missing = shown_missing(owner);
    let draft = crate::root::organization::guide_order_open(owner);
    let empty = crate::root::guide::list_len(owner) == 0;
    let dismissed = crate::wiring::runtime_owner::runtime().missing_favorites_dismissed();
    (!missing.is_empty() && !draft && !empty && !dismissed).then_some(missing)
}

/// Whether the banner shows (the Favorites group menu offers to dismiss it).
pub(crate) fn banner_shown(owner: Owner, screens: crate::ScreensUi) -> bool {
    untracked(|| banner_missing(owner, screens)).is_some()
}

/// Hides the banner until the set of missing favorites changes.
pub(crate) fn dismiss(owner: Owner) {
    crate::wiring::runtime_owner::runtime().dismiss_missing_favorites();
    crate::root::shared::apply(owner, crate::root::shared::SharedCommand::BumpListVersion);
}

/// The empty Favorites list of the player's channel list or the multiview
/// picker: what it says when every favorite it would show is missing.
pub(crate) fn empty_list_text() -> Option<String> {
    let missing = crate::guide::favorites::missing();
    (!missing.is_empty()).then(|| empty_text(&missing))
}
