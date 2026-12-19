//! #1278: each playlist's connection limit counts only that playlist's own
//! streams. Playlist A is an Xtream account that allows two connections;
//! playlist B is a plain `.m3u`, which reports no limit.

use super::tests::{automatic_streams, owner};
use super::*;
use iptv_providers::{
    SecretUrl,
    model::{M3uSourceConfig, Source, XtreamCredentials},
};

/// An owner on Automatic with A (Xtream, two connections reported) and B
/// (`.m3u`, nothing reported), both synthetic.
async fn two_playlists(directory: &Path) -> (Runtime, SourceId, SourceId) {
    let owner = owner(&directory.join("generated-app"));
    automatic_streams(&owner);
    let (a, b) = owner
        .services()
        .call(|store| {
            let a = store.add_source(&Source {
                name: "Generated account".into(),
                config: SourceConfig::Xtream(XtreamCredentials {
                    server_url: "https://example.test".into(),
                    username: iptv_providers::Secret::new("generated-user"),
                    password: iptv_providers::Secret::new("generated-secret"),
                    user_agent: None,
                }),
            })?;
            let b = store.add_source(&Source {
                name: "Generated list".into(),
                config: SourceConfig::M3u(M3uSourceConfig {
                    location: SecretUrl::new("https://example.test/generated.m3u"),
                    user_agent: None,
                    referrer: None,
                    origin: None,
                }),
            })?;
            Ok((a, b))
        })
        .await
        .unwrap();
    owner
        .recordings
        .shared()
        .lock()
        .provider_limits
        .insert(a.0, 2);
    refresh_accounts(&owner.services(), owner.recordings.shared())
        .await
        .unwrap();
    (owner, a, b)
}

/// The desktop New window (`player_windows::can_open` asks
/// `live_viewing_fits`): with two streams open from the account playlist, a
/// New window on an `.m3u` channel is admitted, and a third stream of the
/// account is refused. This is the bug the owner hit.
#[tokio::test]
async fn a_new_window_on_an_m3u_channel_is_admitted_beside_a_full_account() {
    let directory = tempfile::tempdir().unwrap();
    let (owner, a, b) = two_playlists(directory.path()).await;
    assert!(owner.reserve_live_viewing(0, a, "generated-one"));
    assert!(owner.reserve_live_viewing(1, a, "generated-two"));
    assert!(
        owner.live_viewing_fits(None, b, "generated-list"),
        "the account's two streams are not the list's"
    );
    assert!(owner.reserve_live_viewing(2, b, "generated-list"));
    assert!(
        !owner.live_viewing_fits(None, a, "generated-three"),
        "the account still allows two"
    );
    assert!(!owner.reserve_live_viewing(3, a, "generated-three"));
    assert!(owner.drain_services());
}

/// An `.m3u` reports nothing and is not capped by the fallback of two.
#[tokio::test]
async fn an_m3u_playlist_without_a_reported_limit_is_not_capped() {
    let directory = tempfile::tempdir().unwrap();
    let (owner, _, b) = two_playlists(directory.path()).await;
    for surface in 0..5 {
        assert!(
            owner.reserve_live_viewing(surface, b, &format!("generated-{surface}")),
            "stream {surface} of the list"
        );
    }
    assert!(owner.live_viewing_fits(None, b, "generated-more"));
    assert!(owner.drain_services());
}

/// Settings' number is not an `.m3u`'s limit: with one stream at once the
/// list still plays three, and a New window on it fits.
#[tokio::test]
async fn an_m3u_playlist_is_admitted_with_streams_at_once_set_to_one() {
    let directory = tempfile::tempdir().unwrap();
    let (owner, _, b) = two_playlists(directory.path()).await;
    super::tests::set_streams_at_once(&owner, 1);
    refresh_accounts(&owner.services(), owner.recordings.shared())
        .await
        .unwrap();
    for surface in 0..3 {
        assert!(owner.reserve_live_viewing(surface, b, &format!("generated-{surface}")));
    }
    assert!(owner.live_viewing_fits(None, b, "generated-window"));
    assert!(owner.drain_services());
}

/// Settings' number still caps an account playlist: with one stream at once
/// its second stream is refused.
#[tokio::test]
async fn an_account_playlist_is_capped_by_streams_at_once() {
    let directory = tempfile::tempdir().unwrap();
    let (owner, a, _) = two_playlists(directory.path()).await;
    super::tests::set_streams_at_once(&owner, 1);
    refresh_accounts(&owner.services(), owner.recordings.shared())
        .await
        .unwrap();
    assert!(owner.reserve_live_viewing(0, a, "generated-one"));
    assert!(!owner.live_viewing_fits(None, a, "generated-two"));
    assert!(!owner.reserve_live_viewing(1, a, "generated-two"));
    assert!(owner.drain_services());
}

/// The main player's tune has the same flaw while a recording holds a
/// connection of the account (only then is the main surface counted): it
/// plays an `.m3u` channel beside the account's two streams.
#[tokio::test]
async fn the_main_players_tune_of_an_m3u_channel_is_admitted_beside_the_account() {
    let directory = tempfile::tempdir().unwrap();
    let (owner, a, b) = two_playlists(directory.path()).await;
    assert!(owner.reserve_live_viewing(1, a, "generated-one"));
    let mut recording = owner.recordings.shared().lock().lease(a.0);
    recording.pending = Some(900);
    owner
        .recordings
        .shared()
        .lock()
        .active
        .insert(JobId(1), (recording, CancelToken::new()));
    assert!(
        owner.reserve_live_viewing(0, b, "generated-list"),
        "the list's tune is not counted with the account's streams"
    );
    assert!(owner.drain_services());
}

/// A recording, a Cast session and the external player each hold a stream of
/// the account playlist A (limit 2, one viewer beside the claim, so A is
/// full): none counts against the `.m3u` B, and each still counts against A.
#[tokio::test]
async fn claims_on_one_playlist_do_not_count_against_the_other() {
    for claim in ["recording", "cast", "external player"] {
        let directory = tempfile::tempdir().unwrap();
        let (owner, a, b) = two_playlists(directory.path()).await;
        assert!(owner.reserve_live_viewing(1, a, "generated-one"));
        let _held = match claim {
            "recording" => {
                let mut recording = owner.recordings.shared().lock().lease(a.0);
                recording.pending = Some(900);
                owner
                    .recordings
                    .shared()
                    .lock()
                    .active
                    .insert(JobId(1), (recording, CancelToken::new()));
                None
            }
            "cast" => Some(owner.reserve_cast_viewing(a).expect("cast of A")),
            _ => Some(owner.reserve_external_viewing(a).expect("external of A")),
        };
        assert!(
            !owner.live_viewing_fits(None, a, "generated-two"),
            "{claim}: still counts against A"
        );
        assert!(
            owner.live_viewing_fits(None, b, "generated-list"),
            "{claim}: does not count against the list"
        );
        assert!(
            owner.reserve_live_viewing(2, b, "generated-list"),
            "{claim}: the list plays beside it"
        );
        assert!(owner.drain_services());
    }
}

/// The value the multiview offer and warning read: an `.m3u` is unlimited
/// whatever Settings says, and the account playlist is capped.
#[tokio::test]
async fn streams_at_once_is_unlimited_for_an_m3u_playlist() {
    let directory = tempfile::tempdir().unwrap();
    let (owner, a, b) = two_playlists(directory.path()).await;
    assert_eq!(owner.streams_at_once(b), u32::MAX);
    assert_eq!(owner.streams_at_once(a), 2);
    super::tests::set_streams_at_once(&owner, 1);
    assert_eq!(owner.streams_at_once(b), u32::MAX, "not Settings' number");
    assert_eq!(owner.streams_at_once(a), 1);
    assert!(owner.drain_services());
}
