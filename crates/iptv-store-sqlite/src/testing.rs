//! What test code in several crates shares about stored playlists, behind
//! `test-support`: the one way to say "a playlist with a streams-at-once
//! limit".
//!
//! It is here, as `iptv-net`'s `testing` module is for the wait scale,
//! because every crate whose tests need it reaches this crate without a
//! cycle: `iptv-runtime`'s recordings tests, and `iptv-app`'s library tests
//! and app scenarios. Only dev-dependencies enable the feature.

use iptv_providers::Secret;
use iptv_providers::model::{Source, SourceConfig, XtreamCredentials};

use crate::{Result, SourceId, Store, StoreError};

/// Where every converted playlist's account lives: the discard port on
/// loopback, which nothing in a test listens on, so a refresh or an account
/// check is refused at once and the stored channels stay as they are.
pub const ACCOUNT_SERVER: &str = "http://127.0.0.1:9";

/// Makes stored playlist `source` an account (Xtream Codes) playlist and
/// keeps its name, channels and guide.
///
/// Use it wherever a test's premise is a connection limit. An `.m3u` has no
/// limit (#1278), so Settings' streams at once, the provider's allowance and
/// the fallback of two bind only an account playlist. An account playlist
/// also offers Movies and Shows.
///
/// Each playlist gets an account of its own (`generated-<id>` at
/// [`ACCOUNT_SERVER`]), so two converted playlists never share one budget.
/// Changing the kind gives the playlist a new incarnation: convert it before
/// the app or runtime loads it, or load it again afterwards.
pub fn as_account_playlist(store: &mut Store, source: SourceId) -> Result<()> {
    as_playlist_of_account(store, source, &format!("generated-{}", source.0))
}

/// [`as_account_playlist`] with the account named: playlists converted with
/// the same `username` are one account and share its streams at once.
pub fn as_playlist_of_account(store: &mut Store, source: SourceId, username: &str) -> Result<()> {
    let name = store
        .source(source)?
        .ok_or(StoreError::SourceNotFound(source))?
        .source
        .name;
    store.update_source(
        source,
        &Source {
            name,
            config: SourceConfig::Xtream(XtreamCredentials {
                server_url: ACCOUNT_SERVER.into(),
                username: Secret::new(username),
                password: Secret::new("generated-secret"),
                user_agent: None,
            }),
        },
    )
}
