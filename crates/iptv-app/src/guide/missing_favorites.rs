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

/// The favorites a confirmation names, carried in its removal entry's
/// value: a JSON list of [playlist id, channel id] pairs, so any channel id
/// round-trips.
pub(crate) fn encode(missing: &[Key]) -> String {
    let pairs: Vec<(i64, &str)> = missing
        .iter()
        .map(|(source, channel)| (source.0, channel.as_str()))
        .collect();
    serde_json::to_string(&pairs).unwrap_or_default()
}

pub(crate) fn decode(value: &str) -> Vec<Key> {
    serde_json::from_str::<Vec<(i64, String)>>(value)
        .unwrap_or_default()
        .into_iter()
        .map(|(source, channel)| (SourceId(source), channel))
        .collect()
}

/// Asks before removing the favorites missing from the view on screen:
/// Keep is focused.
pub fn confirm_removal(screens: crate::ScreensUi) {
    let missing = crate::guide::favorites::missing();
    if missing.is_empty() {
        return;
    }
    crate::wiring::navigation::open_remove_missing(screens, &missing);
}

/// Removes exactly the confirmed favorites.
pub(crate) fn remove(value: &str) {
    let keys = decode(value);
    if keys.is_empty() {
        return;
    }
    let removed = crate::wiring::runtime_owner::runtime().remove_missing_favorites(keys);
    crate::wiring::tasks::spawn_in_app(async move {
        // A failure says so itself (a notice from the runtime).
        removed.await;
    });
}

/// The Favorites view is on screen in the guide.
fn favorites_shown(guide: crate::GuideUi) -> bool {
    guide.list.with(|list| {
        ListId::of(list.entry(), &*crate::wiring::runtime_owner::schedule()) == ListId::Favorites
    })
}

/// The missing favorites the Favorites view on screen tells about.
fn shown_missing(app: crate::SharedUi, guide: crate::GuideUi) -> Vec<Key> {
    app.list_version.get();
    app.guide_data();
    if !favorites_shown(guide) {
        return Vec::new();
    }
    crate::guide::favorites::missing()
}

/// Whether the empty Favorites view offers the removal.
pub(crate) fn empty_offers_removal(app: crate::SharedUi, guide: crate::GuideUi) -> bool {
    guide.list.with(|list| list.is_empty()) && !shown_missing(app, guide).is_empty()
}

/// OK on the empty Favorites view: the removal it offers.
pub(crate) fn open_from_empty(
    app: crate::SharedUi,
    guide: crate::GuideUi,
    screens: crate::ScreensUi,
) -> bool {
    if !untracked(|| empty_offers_removal(app, guide)) {
        return false;
    }
    confirm_removal(screens);
    true
}

/// The missing favorites the banner tells about now: none while a draft
/// is open, the view is empty (its empty state says it) or the person
/// dismissed this set.
pub(crate) fn banner_missing(
    app: crate::SharedUi,
    guide: crate::GuideUi,
    screens: crate::ScreensUi,
) -> Option<Vec<Key>> {
    let missing = shown_missing(app, guide);
    let draft = crate::library_ui::organization_view::guide_order_open(screens);
    let empty = guide.list.with(|list| list.is_empty());
    let dismissed = crate::wiring::runtime_owner::runtime().missing_favorites_dismissed();
    (!missing.is_empty() && !draft && !empty && !dismissed).then_some(missing)
}

/// Whether the banner shows (the Favorites group menu offers to dismiss it).
pub(crate) fn banner_shown(
    app: crate::SharedUi,
    guide: crate::GuideUi,
    screens: crate::ScreensUi,
) -> bool {
    untracked(|| banner_missing(app, guide, screens)).is_some()
}

/// Hides the banner until the set of missing favorites changes.
pub(crate) fn dismiss(app: crate::SharedUi) {
    crate::wiring::runtime_owner::runtime().dismiss_missing_favorites();
    app.list_version.update(|version| *version += 1);
}

/// The empty Favorites list of the player's channel list or the multiview
/// picker: what it says when every favorite it would show is missing.
pub(crate) fn empty_list_text() -> Option<String> {
    let missing = crate::guide::favorites::missing();
    (!missing.is_empty()).then(|| empty_text(&missing))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_confirmation_carries_exactly_its_favorites() {
        let keys = vec![
            (SourceId(1), "generated:a".to_owned()),
            (SourceId(12), "https://example.invalid/b?x=1".to_owned()),
            (
                SourceId(3),
                "generated\u{1e}with\u{1f}separators\",\"]".to_owned(),
            ),
        ];
        assert_eq!(decode(&encode(&keys)), keys);
        assert!(decode("").is_empty());
    }
}
