//! Portable data model for accountless peer-to-peer sync.
//!
//! Only user-authored state (playlists, credentials, overlays, favorites,
//! custom groups, and watch history) is represented here. Large provider
//! catalogs, downloaded EPG programs, and host-local recordings are never
//! synced.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};
use zeroize::Zeroize;

/// Current sync payload schema version.
pub const SYNC_SCHEMA_VERSION: u32 = 1;

/// Which categories of user data the sharing device includes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncScope {
    /// Playlist sources, credentials, and per-source EPG settings/sources.
    pub playlists: bool,
    /// Favorites, channel overlays, and custom groups.
    pub favorites_and_organization: bool,
    /// Live channel watch history, watch time, and VOD progress for sources without server-side sync.
    pub watch_history: bool,
}

impl SyncScope {
    /// Every category.
    pub const ALL: Self = Self {
        playlists: true,
        favorites_and_organization: true,
        watch_history: true,
    };

    /// Whether at least one category is enabled.
    #[must_use]
    pub const fn any(self) -> bool {
        self.playlists || self.favorites_and_organization || self.watch_history
    }
}

impl Default for SyncScope {
    fn default() -> Self {
        Self::ALL
    }
}

/// Complete portable sync snapshot of user-authored state.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncState {
    pub version: u32,
    #[serde(default)]
    pub sources: Vec<SyncedSource>,
    #[serde(default)]
    pub guide_sources: Vec<SyncedGuideSource>,
    #[serde(default)]
    pub favorites: Vec<SyncedFavorite>,
    #[serde(default)]
    pub channel_overlays: Vec<SyncedChannelOverlay>,
    #[serde(default)]
    pub custom_groups: Vec<SyncedCustomGroup>,
    #[serde(default)]
    pub watch_history: Vec<SyncedWatchHistory>,
    #[serde(default)]
    pub channel_watch_time: Vec<SyncedWatchTime>,
    #[serde(default)]
    pub vod_progress: Vec<SyncedVodProgress>,
    /// Goes along whatever the scope: leaving something out never unlocks.
    #[serde(default)]
    pub parental: SyncedParental,
}

impl SyncState {
    /// Creates an empty sync state at the current schema version.
    #[must_use]
    pub fn empty() -> Self {
        Self {
            version: SYNC_SCHEMA_VERSION,
            ..Self::default()
        }
    }

    /// Returns a copy containing only the categories allowed by `scope`.
    #[must_use]
    pub fn filtered(&self, scope: SyncScope) -> Self {
        Self {
            version: self.version,
            sources: if scope.playlists {
                self.sources.clone()
            } else {
                Vec::new()
            },
            guide_sources: if scope.playlists {
                self.guide_sources.clone()
            } else {
                Vec::new()
            },
            favorites: if scope.favorites_and_organization {
                self.favorites.clone()
            } else {
                Vec::new()
            },
            channel_overlays: if scope.favorites_and_organization {
                self.channel_overlays
                    .iter()
                    .map(|ov| {
                        let mut ov = ov.clone();
                        if !scope.playlists {
                            ov.epg_feed_url = None;
                            ov.epg_source = None;
                        }
                        ov
                    })
                    .collect()
            } else {
                Vec::new()
            },
            custom_groups: if scope.favorites_and_organization {
                self.custom_groups.clone()
            } else {
                Vec::new()
            },
            watch_history: if scope.watch_history {
                self.watch_history.clone()
            } else {
                Vec::new()
            },
            channel_watch_time: if scope.watch_history {
                self.channel_watch_time.clone()
            } else {
                Vec::new()
            },
            vod_progress: if scope.watch_history {
                self.vod_progress.clone()
            } else {
                Vec::new()
            },
            parental: self.parental.clone(),
        }
    }
}

/// Parental controls without the PIN, which stays on its device.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncedParental {
    /// Whether locked channels, locked movies and series, and settings ask for
    /// the PIN.
    pub live: bool,
    pub vod: bool,
    pub settings: bool,
    pub locks: Vec<SyncedLock>,
}

/// One locked channel, group, movie, series or category.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SyncedLock {
    pub source_uid: String,
    pub kind: String,
    /// The provider's ID; `custom:` and the name for the user's own group.
    pub content_id: String,
}

/// A synced playlist source and its credentials/settings.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncedSource {
    /// Stable 128-bit hex UID (`sources.uid`).
    pub uid: String,
    /// `'m3u'`, `'xtream'`, `'stalker'`, or `'emby'`.
    pub kind: String,
    pub name: String,
    /// Non-secret JSON configuration (`sources.config`).
    pub config: String,
    pub position: i64,
    pub created_at: i64,
    pub updated_at: i64,
    /// Optional user-configured XMLTV guide URL (`source_settings.epg_url`).
    #[serde(default)]
    pub epg_url: Option<String>,
    #[serde(default)]
    pub epg_url_updated_at: Option<i64>,
    /// Credential key-value pairs (`source_credentials`). Redacted in `Debug`.
    #[serde(default)]
    pub credentials: BTreeMap<String, String>,
}

impl fmt::Debug for SyncedSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SyncedSource")
            .field("uid", &self.uid)
            .field("kind", &self.kind)
            .field("name", &self.name)
            .field("position", &self.position)
            .field("created_at", &self.created_at)
            .field("updated_at", &self.updated_at)
            .field("has_epg_url", &self.epg_url.is_some())
            .field(
                "credential_keys",
                &self.credentials.keys().collect::<Vec<_>>(),
            )
            .finish()
    }
}

impl Drop for SyncedSource {
    fn drop(&mut self) {
        if let Some(url) = self.epg_url.as_mut() {
            url.zeroize();
        }
        for value in self.credentials.values_mut() {
            value.zeroize();
        }
    }
}

/// A per-source guide (XMLTV) source URL.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncedGuideSource {
    pub source_uid: String,
    pub url: String,
    pub position: i64,
    pub enabled: bool,
    pub added_at: i64,
    pub updated_at: i64,
}

impl fmt::Debug for SyncedGuideSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SyncedGuideSource")
            .field("source_uid", &self.source_uid)
            .field("url", &"<redacted>")
            .field("position", &self.position)
            .field("enabled", &self.enabled)
            .field("added_at", &self.added_at)
            .field("updated_at", &self.updated_at)
            .finish()
    }
}

impl Drop for SyncedGuideSource {
    fn drop(&mut self) {
        self.url.zeroize();
    }
}

/// A favorited channel keyed by `(source_uid, channel_id)`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncedFavorite {
    pub source_uid: String,
    pub channel_id: String,
    pub position: i64,
    pub added_at: i64,
}

/// Per-channel user overlay keyed by `(source_uid, channel_id)`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncedChannelOverlay {
    pub source_uid: String,
    pub channel_id: String,
    pub custom_name: Option<String>,
    pub custom_number: Option<i64>,
    pub hidden: bool,
    pub blocked: bool,
    pub epg_mode: Option<String>,
    pub epg_source: Option<String>,
    /// Portable guide feed URL corresponding to `epg_source` when `epg_mode == "xmltv"`.
    #[serde(default)]
    pub epg_feed_url: Option<String>,
    pub epg_channel: Option<String>,
    pub updated_at: i64,
}

impl fmt::Debug for SyncedChannelOverlay {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SyncedChannelOverlay")
            .field("source_uid", &self.source_uid)
            .field("channel_id", &self.channel_id)
            .field("custom_name", &self.custom_name)
            .field("custom_number", &self.custom_number)
            .field("hidden", &self.hidden)
            .field("blocked", &self.blocked)
            .field("epg_mode", &self.epg_mode)
            .field("has_epg_feed_url", &self.epg_feed_url.is_some())
            .field("epg_channel", &self.epg_channel)
            .field("updated_at", &self.updated_at)
            .finish()
    }
}

impl Drop for SyncedChannelOverlay {
    fn drop(&mut self) {
        self.epg_feed_url.zeroize();
        self.epg_source.zeroize();
    }
}

/// A user-created custom group and its ordered channel IDs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncedCustomGroup {
    pub source_uid: String,
    pub name: String,
    pub position: i64,
    pub created_at: i64,
    #[serde(default)]
    pub members: Vec<String>,
}

/// Most recent watch history entry per `(source_uid, item_id, kind)`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncedWatchHistory {
    pub source_uid: String,
    pub item_id: String,
    pub kind: String,
    pub watched_at: i64,
    pub position_secs: Option<i64>,
}

/// Cumulative watch time per `(source_uid, channel_id)`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncedWatchTime {
    pub source_uid: String,
    pub channel_id: String,
    pub watched_ms: i64,
}

/// VOD resume progress keyed by `(source_uid, kind, content_id)`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncedVodProgress {
    pub source_uid: String,
    pub kind: String,
    pub content_id: String,
    pub parent_id: Option<String>,
    pub position_ms: i64,
    pub duration_ms: Option<i64>,
    pub completed: bool,
    pub last_episode_id: Option<String>,
    pub updated_at: i64,
}

/// Summary of what changed during a merge.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncMergeSummary {
    pub sources_added: usize,
    pub sources_updated: usize,
    pub favorites_added: usize,
    pub overlays_merged: usize,
    pub custom_groups_merged: usize,
    pub history_merged: usize,
    pub vod_progress_merged: usize,
}

/// How much of each [`SyncScope`] category a transfer carried, for people.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SyncCounts {
    pub playlists: usize,
    pub favorites: usize,
    pub history: usize,
}

impl SyncCounts {
    /// Whether the transfer carried nothing.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.playlists == 0 && self.favorites == 0 && self.history == 0
    }
}

/// What an import added or updated.
impl From<SyncMergeSummary> for SyncCounts {
    fn from(summary: SyncMergeSummary) -> Self {
        Self {
            playlists: summary.sources_added + summary.sources_updated,
            favorites: summary.favorites_added
                + summary.overlays_merged
                + summary.custom_groups_merged,
            history: summary.history_merged + summary.vod_progress_merged,
        }
    }
}

/// What a shared library holds.
impl From<&SyncState> for SyncCounts {
    fn from(state: &SyncState) -> Self {
        Self {
            playlists: state.sources.len(),
            favorites: state.favorites.len()
                + state.channel_overlays.len()
                + state.custom_groups.len(),
            history: state.watch_history.len() + state.vod_progress.len(),
        }
    }
}
