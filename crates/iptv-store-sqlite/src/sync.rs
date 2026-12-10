//! Export and transactional merge of portable [`iptv_sync::SyncState`].

use std::collections::{BTreeMap, HashMap, HashSet};

use iptv_sync::{
    SYNC_SCHEMA_VERSION, SyncMergeSummary, SyncScope, SyncState, SyncedChannelOverlay,
    SyncedCustomGroup, SyncedFavorite, SyncedGuideSource, SyncedLock, SyncedSource,
    SyncedVodProgress, SyncedWatchHistory, SyncedWatchTime, merge_states,
};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};

use crate::error::{Result, StoreError};
use crate::{SourceId, Store};

const MAX_SYNC_SOURCES: usize = 500;
const MAX_SYNC_ITEMS: usize = 50_000;

/// Result of applying a merged [`SyncState`] to the local SQLite database.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SyncApplyResult {
    /// Local IDs of sources newly inserted by this sync (callers should import them).
    pub added_source_ids: Vec<SourceId>,
    /// Local IDs of existing sources whose config/credentials/EPG URL changed.
    pub updated_source_ids: Vec<SourceId>,
    /// Whether any favorites, overlays, custom groups, or watch history rows changed.
    pub user_data_changed: bool,
}

impl Store {
    /// Exports portable user-authored state (playlists, favorites, overlays,
    /// custom groups, and watch history) for peer-to-peer sync.
    ///
    /// Device-local M3U playlists (anything other than `http://` / `https://`)
    /// are skipped because their paths are unreachable from another device.
    pub fn export_sync_state(&self, scope: SyncScope) -> Result<SyncState> {
        export_sync_state_in(&self.conn, scope)
    }

    /// Transactionally merges a remote peer's [`SyncState`] against the current
    /// local database snapshot inside a single `IMMEDIATE` transaction, so local
    /// deletions made while the network exchange was in flight are never
    /// resurrected from a stale pre-sync snapshot.
    pub fn merge_and_apply_sync_state(
        &mut self,
        peer_state: &SyncState,
        scope: SyncScope,
    ) -> Result<(SyncApplyResult, SyncMergeSummary)> {
        validate_sync_limits(peer_state)?;
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let fresh_local = export_sync_state_in(&tx, scope)?;
        let (merged, mut summary) = merge_states(&fresh_local, peer_state, scope);
        validate_sync_limits(&merged)?;
        let result = apply_sync_state_in(&tx, &merged, scope)?;
        summary.sources_added = result.added_source_ids.len();
        summary.sources_updated = result.updated_source_ids.len();
        tx.commit()?;
        Ok((result, summary))
    }

    /// Transactionally applies a merged [`SyncState`] into the local database.
    pub fn apply_sync_state(
        &mut self,
        merged: &SyncState,
        scope: SyncScope,
    ) -> Result<SyncApplyResult> {
        validate_sync_limits(merged)?;
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let result = apply_sync_state_in(&tx, merged, scope)?;
        tx.commit()?;
        Ok(result)
    }
}

fn validate_sync_limits(state: &SyncState) -> Result<()> {
    if state.sources.len() > MAX_SYNC_SOURCES
        || state.guide_sources.len() > MAX_SYNC_ITEMS
        || state.favorites.len() > MAX_SYNC_ITEMS
        || state.channel_overlays.len() > MAX_SYNC_ITEMS
        || state.custom_groups.len() > MAX_SYNC_ITEMS
        || state.watch_history.len() > MAX_SYNC_ITEMS
        || state.channel_watch_time.len() > MAX_SYNC_ITEMS
        || state.vod_progress.len() > MAX_SYNC_ITEMS
        || state.parental.locks.len() > MAX_SYNC_ITEMS
    {
        return Err(StoreError::Unavailable("sync_limit_exceeded"));
    }
    Ok(())
}

fn load_credentials_map_in(conn: &Connection, source_id: i64) -> Result<BTreeMap<String, String>> {
    let mut stmt =
        conn.prepare("SELECT name, value FROM source_credentials WHERE source_id = ?1")?;
    let rows = stmt
        .query_map([source_id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(rows.into_iter().collect())
}

fn export_sync_state_in(conn: &Connection, scope: SyncScope) -> Result<SyncState> {
    let mut state = SyncState {
        version: SYNC_SCHEMA_VERSION,
        ..SyncState::default()
    };

    let mut uid_by_id: HashMap<i64, String> = HashMap::new();
    let mut stmt = conn.prepare(
        "SELECT s.id, s.uid, s.kind, s.name, s.config, s.position, s.created_at, s.updated_at,
                    ss.epg_url, ss.updated_at
             FROM sources s
             LEFT JOIN source_settings ss ON ss.source_id = s.id
             ORDER BY s.position, s.id",
    )?;
    let raw_sources = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, Option<String>>(8)?,
                r.get::<_, Option<i64>>(9)?,
            ))
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    drop(stmt);

    for (id, uid, kind, name, config, position, created_at, updated_at, epg_url, epg_updated) in
        raw_sources
    {
        let Some(uid) = uid else {
            continue;
        };
        let credentials = load_credentials_map_in(conn, id)?;
        // Skip device-local M3U files (`file://`, `/`, `C:\`, `content://`, etc.).
        if kind == "m3u"
            && !credentials
                .get("location")
                .is_some_and(|loc| is_http_url(loc))
        {
            continue;
        }
        let safe_epg_url = epg_url.filter(|u| is_http_url(u));
        uid_by_id.insert(id, uid.clone());
        if scope.playlists {
            state.sources.push(SyncedSource {
                uid,
                kind,
                name,
                config,
                position,
                created_at,
                updated_at,
                epg_url: safe_epg_url,
                epg_url_updated_at: epg_updated,
                credentials,
            });
        }
    }

    state.parental.locks = export_locks(conn, scope, &uid_by_id)?;

    if scope.playlists {
        let mut stmt = conn.prepare(
            "SELECT source_id, url, position, enabled, updated_at
                 FROM guide_sources
                 WHERE provider_index IS NULL
                 ORDER BY source_id, position, feed_id",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)? != 0,
                    r.get::<_, i64>(4)?,
                ))
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        for (source_id, url, position, enabled, updated_at) in rows {
            if !is_http_url(&url) {
                continue;
            }
            if let Some(source_uid) = uid_by_id.get(&source_id) {
                state.guide_sources.push(SyncedGuideSource {
                    source_uid: source_uid.clone(),
                    url,
                    position,
                    enabled,
                    added_at: updated_at,
                    updated_at,
                });
            }
        }
    }

    if scope.favorites_and_organization {
        let mut feed_url_by_key: HashMap<(i64, i64), String> = HashMap::new();
        {
            let mut fstmt = conn.prepare("SELECT source_id, feed_id, url FROM guide_sources")?;
            let frows = fstmt.query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })?;
            for row in frows {
                let (source_id, feed_id, url) = row?;
                if is_http_url(&url) {
                    feed_url_by_key.insert((source_id, feed_id), url);
                }
            }
        }

        let mut stmt = conn.prepare(
            "SELECT source_id, channel_id, position, added_at
                 FROM favorites
                 ORDER BY position, source_id, channel_id",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)?,
                ))
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        for (source_id, channel_id, position, added_at) in rows {
            if let Some(source_uid) = uid_by_id.get(&source_id) {
                state.favorites.push(SyncedFavorite {
                    source_uid: source_uid.clone(),
                    channel_id,
                    position,
                    added_at,
                });
            }
        }

        let mut stmt = conn.prepare(
            "SELECT source_id, channel_id, custom_name, custom_number, hidden, blocked,
                        epg_mode, epg_source, epg_channel, updated_at
                 FROM channel_overlays",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, Option<i64>>(3)?,
                    r.get::<_, i64>(4)? != 0,
                    r.get::<_, i64>(5)? != 0,
                    r.get::<_, Option<String>>(6)?,
                    r.get::<_, Option<String>>(7)?,
                    r.get::<_, Option<String>>(8)?,
                    r.get::<_, i64>(9)?,
                ))
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        for (
            source_id,
            channel_id,
            custom_name,
            custom_number,
            hidden,
            blocked,
            epg_mode,
            epg_source,
            epg_channel,
            updated_at,
        ) in rows
        {
            if let Some(source_uid) = uid_by_id.get(&source_id) {
                let (out_epg_mode, out_epg_source, out_epg_feed_url, out_epg_channel) =
                    match epg_mode.as_deref() {
                        Some("xmltv") => {
                            let feed_id = epg_source
                                .as_deref()
                                .and_then(|s| s.strip_prefix('+').unwrap_or(s).parse::<i64>().ok());
                            if let Some(url) =
                                feed_id.and_then(|fid| feed_url_by_key.get(&(source_id, fid)))
                            {
                                (
                                    Some("xmltv".to_owned()),
                                    None,
                                    Some(url.clone()),
                                    epg_channel,
                                )
                            } else {
                                (None, None, None, None)
                            }
                        }
                        Some("none") => (Some("none".to_owned()), None, None, None),
                        _ => (None, None, None, None),
                    };
                state.channel_overlays.push(SyncedChannelOverlay {
                    source_uid: source_uid.clone(),
                    channel_id,
                    custom_name,
                    custom_number,
                    hidden,
                    blocked,
                    epg_mode: out_epg_mode,
                    epg_source: out_epg_source,
                    epg_feed_url: out_epg_feed_url,
                    epg_channel: out_epg_channel,
                    updated_at,
                });
            }
        }

        let mut stmt = conn.prepare(
            "SELECT id, source_id, name, position, created_at
                 FROM custom_groups
                 ORDER BY source_id, position, id",
        )?;
        let groups = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, i64>(4)?,
                ))
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        drop(stmt);

        let mut member_stmt = conn.prepare(
            "SELECT channel_id FROM custom_group_members
                 WHERE group_id = ?1 ORDER BY position, channel_id",
        )?;
        for (group_id, source_id, name, position, created_at) in groups {
            let Some(source_uid) = uid_by_id.get(&source_id) else {
                continue;
            };
            let members = member_stmt
                .query_map([group_id], |r| r.get::<_, String>(0))?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            state.custom_groups.push(SyncedCustomGroup {
                source_uid: source_uid.clone(),
                name,
                position,
                created_at,
                members,
            });
        }
    }

    if scope.watch_history {
        // Deterministic latest row per (source_id, item_id, kind).
        let mut stmt = conn.prepare(
            "SELECT source_id, item_id, kind, watched_at, position_secs
                 FROM (
                     SELECT source_id, item_id, kind, watched_at, position_secs,
                            ROW_NUMBER() OVER (
                                PARTITION BY source_id, item_id, kind
                                ORDER BY watched_at DESC, id DESC
                            ) AS rn
                     FROM watch_history
                 )
                 WHERE rn = 1
                 ORDER BY watched_at DESC",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, Option<i64>>(4)?,
                ))
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        for (source_id, item_id, kind, watched_at, position_secs) in rows {
            if let Some(source_uid) = uid_by_id.get(&source_id) {
                state.watch_history.push(SyncedWatchHistory {
                    source_uid: source_uid.clone(),
                    item_id,
                    kind,
                    watched_at,
                    position_secs,
                });
            }
        }

        let mut stmt =
            conn.prepare("SELECT source_id, channel_id, watched_ms FROM channel_watch_time")?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        for (source_id, channel_id, watched_ms) in rows {
            if let Some(source_uid) = uid_by_id.get(&source_id) {
                state.channel_watch_time.push(SyncedWatchTime {
                    source_uid: source_uid.clone(),
                    channel_id,
                    watched_ms,
                });
            }
        }

        // Emby synchronizes its own per-account progress. A peer only knows
        // the source slot, which can be reused for a different Emby account.
        let mut stmt = conn.prepare(
            "SELECT p.source_id, p.kind, p.content_id, p.parent_id, p.position_ms, p.duration_ms,
                        p.completed, p.last_episode_id, p.updated_at
                 FROM vod_progress p JOIN sources s ON s.id = p.source_id
                 WHERE s.kind <> 'emby'",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, Option<String>>(3)?,
                    r.get::<_, i64>(4)?,
                    r.get::<_, Option<i64>>(5)?,
                    r.get::<_, i64>(6)? != 0,
                    r.get::<_, Option<String>>(7)?,
                    r.get::<_, i64>(8)?,
                ))
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        for (
            source_id,
            kind,
            content_id,
            parent_id,
            position_ms,
            duration_ms,
            completed,
            last_episode_id,
            updated_at,
        ) in rows
        {
            if let Some(source_uid) = uid_by_id.get(&source_id) {
                state.vod_progress.push(SyncedVodProgress {
                    source_uid: source_uid.clone(),
                    kind,
                    content_id,
                    parent_id,
                    position_ms,
                    duration_ms,
                    completed,
                    last_episode_id,
                    updated_at,
                });
            }
        }
    }

    Ok(state)
}

/// Everything locked by hand. Categories the provider marks as adult lock
/// themselves on every device.
fn export_locks(
    conn: &Connection,
    scope: SyncScope,
    uid_by_id: &HashMap<i64, String>,
) -> Result<Vec<SyncedLock>> {
    // The user's own groups have other IDs on another device, so they go by
    // name. Where the groups stay behind, their channels are locked instead.
    let groups = if scope.favorites_and_organization {
        "SELECT b.source_id, b.kind, 'custom:' || g.name FROM parental_blocks b
         JOIN custom_groups g ON g.source_id = b.source_id AND b.content_id = 'custom:' || g.id
         WHERE b.blocked = 1 AND b.kind = 'group'"
    } else {
        "SELECT b.source_id, 'live', m.channel_id FROM parental_blocks b
         JOIN custom_groups g ON g.source_id = b.source_id AND b.content_id = 'custom:' || g.id
         JOIN custom_group_members m ON m.group_id = g.id
         WHERE b.blocked = 1 AND b.kind = 'group'"
    };
    let mut stmt = conn.prepare(&format!(
        "SELECT source_id, kind, content_id FROM parental_blocks
         WHERE blocked = 1 AND NOT (kind = 'group' AND content_id LIKE 'custom:%')
         UNION SELECT source_id, 'live', channel_id FROM channel_overlays WHERE blocked = 1
         UNION {groups}"
    ))?;
    let rows = stmt.query_map([], |r| {
        Ok((r.get::<_, i64>(0)?, r.get(1)?, r.get::<_, String>(2)?))
    })?;
    let mut locks = Vec::new();
    for row in rows {
        let (source_id, kind, content_id) = row?;
        if let Some(source_uid) = uid_by_id.get(&source_id) {
            locks.push(SyncedLock {
                source_uid: source_uid.clone(),
                kind,
                content_id,
            });
        }
    }
    Ok(locks)
}

/// Adds locks. One that was lifted on this device stays lifted.
fn apply_locks(
    tx: &Transaction<'_>,
    locks: &[SyncedLock],
    id_by_uid: &HashMap<String, i64>,
) -> Result<bool> {
    let mut changed = false;
    for lock in locks {
        let Some(&source_id) = id_by_uid.get(&lock.source_uid) else {
            continue;
        };
        if lock.content_id.is_empty() || crate::parental::kind(&lock.kind).is_none() {
            continue;
        }
        let name = lock.content_id.strip_prefix("custom:");
        let content_id = match name.filter(|_| lock.kind == "group") {
            Some(name) => {
                let group: Option<String> = tx
                    .query_row(
                        "SELECT 'custom:' || id FROM custom_groups WHERE source_id = ?1 AND name = ?2",
                        params![source_id, name],
                        |r| r.get(0),
                    )
                    .optional()?;
                let Some(group) = group else { continue };
                group
            }
            None => lock.content_id.clone(),
        };
        changed |= tx.execute(
            "INSERT INTO parental_blocks (source_id, kind, content_id, blocked)
             VALUES (?1, ?2, ?3, 1) ON CONFLICT (source_id, kind, content_id) DO NOTHING",
            params![source_id, lock.kind, content_id],
        )? > 0;
    }
    Ok(changed)
}

fn apply_sync_state_in(
    tx: &Transaction<'_>,
    merged: &SyncState,
    scope: SyncScope,
) -> Result<SyncApplyResult> {
    let mut result = SyncApplyResult::default();

    let mut id_by_uid: HashMap<String, i64> = HashMap::new();
    {
        let mut stmt = tx.prepare("SELECT id, uid FROM sources WHERE uid IS NOT NULL")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
        for row in rows {
            let (id, uid) = row?;
            id_by_uid.insert(uid, id);
        }
    }

    if scope.playlists {
        apply_sources(tx, &merged.sources, &mut id_by_uid, &mut result)?;
        apply_guide_sources(tx, &merged.guide_sources, &id_by_uid)?;
    }

    if scope.favorites_and_organization {
        if apply_favorites(tx, &merged.favorites, &id_by_uid)? {
            result.user_data_changed = true;
        }
        if apply_overlays(tx, &merged.channel_overlays, &id_by_uid)? {
            result.user_data_changed = true;
        }
        if apply_custom_groups(tx, &merged.custom_groups, &id_by_uid)? {
            result.user_data_changed = true;
        }
    }

    // After the groups they may name.
    if apply_locks(tx, &merged.parental.locks, &id_by_uid)? {
        result.user_data_changed = true;
    }

    if scope.watch_history {
        if apply_watch_history(tx, &merged.watch_history, &id_by_uid)? {
            result.user_data_changed = true;
        }
        if apply_watch_time(tx, &merged.channel_watch_time, &id_by_uid)? {
            result.user_data_changed = true;
        }
        if apply_vod_progress(tx, &merged.vod_progress, &id_by_uid)? {
            result.user_data_changed = true;
        }
    }

    Ok(result)
}

fn is_http_url(url: &str) -> bool {
    let trimmed = url.trim();
    let lower = trimmed.to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix("https://") {
        !rest.is_empty() && !rest.starts_with('/')
    } else if let Some(rest) = lower.strip_prefix("http://") {
        !rest.is_empty() && !rest.starts_with('/')
    } else {
        false
    }
}

fn validate_synced_source(src: &SyncedSource) -> bool {
    if src.uid.trim().is_empty() || src.name.trim().is_empty() {
        return false;
    }
    let Ok(config) = serde_json::from_str::<serde_json::Value>(&src.config) else {
        return false;
    };
    let Some(obj) = config.as_object() else {
        return false;
    };
    if let Some(epg) = &src.epg_url
        && !is_http_url(epg)
    {
        return false;
    }
    match src.kind.as_str() {
        "m3u" => {
            let Some(loc) = src.credentials.get("location") else {
                return false;
            };
            if !is_http_url(loc) {
                return false;
            }
            if let Some(origin) = src.credentials.get("origin")
                && !is_http_url(origin)
            {
                return false;
            }
            true
        }
        "xtream" => {
            let server_ok = obj
                .get("server_url")
                .and_then(|v| v.as_str())
                .is_some_and(is_http_url);
            server_ok
                && src.credentials.contains_key("username")
                && src.credentials.contains_key("password")
        }
        "emby" => {
            let valid_api = obj
                .get("server_url")
                .and_then(|v| v.as_str())
                .is_some_and(|url| iptv_providers::emby::Client::new(url, "").is_ok());
            valid_api
                && ["user_id", "server_id", "device_id"].iter().all(|name| {
                    obj.get(*name)
                        .and_then(|v| v.as_str())
                        .is_some_and(|id| !id.is_empty())
                })
                && ["username", "token"].iter().all(|name| {
                    src.credentials
                        .get(*name)
                        .is_some_and(|value| !value.is_empty())
                })
        }
        "stalker" => {
            let portal_ok = obj
                .get("portal_url")
                .and_then(|v| v.as_str())
                .is_some_and(is_http_url);
            portal_ok && src.credentials.contains_key("mac")
        }
        _ => false,
    }
}

fn apply_sources(
    tx: &Transaction<'_>,
    sources: &[SyncedSource],
    id_by_uid: &mut HashMap<String, i64>,
    result: &mut SyncApplyResult,
) -> Result<()> {
    for src in sources.iter().take(MAX_SYNC_SOURCES) {
        if !validate_synced_source(src) {
            continue;
        }
        let created_at = src.created_at.max(0);
        let updated_at = src.updated_at.max(0);

        if let Some(&existing_id) = id_by_uid.get(&src.uid) {
            let (old_kind, old_config, local_updated): (String, String, i64) = tx.query_row(
                "SELECT kind, config, updated_at FROM sources WHERE id = ?1",
                [existing_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?;
            if updated_at > local_updated {
                let old_credentials = load_credentials_map_in(tx, existing_id)?;
                let identity_changed = old_kind != src.kind
                    || old_config != src.config
                    || old_credentials != src.credentials;
                if old_kind == "emby" || src.kind == "emby" {
                    crate::sources::reset_emby_progress(
                        tx,
                        SourceId(existing_id),
                        (&old_kind, &serde_json::from_str(&old_config)?),
                        (&src.kind, &serde_json::from_str(&src.config)?),
                    )?;
                }
                tx.execute(
                    "UPDATE sources SET kind = ?1, name = ?2, config = ?3, updated_at = ?4
                     WHERE id = ?5",
                    params![src.kind, src.name, src.config, updated_at, existing_id],
                )?;
                tx.execute(
                    "DELETE FROM source_credentials WHERE source_id = ?1",
                    [existing_id],
                )?;
                for (name, value) in &src.credentials {
                    tx.execute(
                        "INSERT INTO source_credentials (source_id, name, value)
                         VALUES (?1, ?2, ?3)",
                        params![existing_id, name, value],
                    )?;
                }
                if identity_changed {
                    tx.execute(
                        "UPDATE guide_revisions SET incarnation=lower(hex(randomblob(16))),
                         configuration_revision=configuration_revision+1 WHERE source_id=?1",
                        [existing_id],
                    )?;
                    tx.execute(
                        "UPDATE guide_feed_incarnations SET incarnation=lower(hex(randomblob(16)))
                         WHERE source_id=?1",
                        [existing_id],
                    )?;
                }
                result.updated_source_ids.push(SourceId(existing_id));
            }
            if let Some(epg_updated) = src.epg_url_updated_at.map(|t| t.max(0)) {
                let local_epg_updated: Option<i64> = tx
                    .query_row(
                        "SELECT updated_at FROM source_settings WHERE source_id = ?1",
                        [existing_id],
                        |r| r.get(0),
                    )
                    .optional()?;
                if local_epg_updated.is_none_or(|local| epg_updated > local) {
                    tx.execute(
                        "INSERT INTO source_settings (source_id, epg_url, updated_at)
                         VALUES (?1, ?2, ?3)
                         ON CONFLICT(source_id) DO UPDATE SET
                             epg_url = excluded.epg_url,
                             updated_at = excluded.updated_at",
                        params![existing_id, src.epg_url, epg_updated],
                    )?;
                    if !result.updated_source_ids.contains(&SourceId(existing_id)) {
                        result.updated_source_ids.push(SourceId(existing_id));
                    }
                }
            }
        } else {
            let next_pos: i64 = tx.query_row(
                "SELECT COALESCE(MAX(position) + 1, 0) FROM sources",
                [],
                |r| r.get(0),
            )?;
            tx.execute(
                "INSERT INTO sources (kind, name, config, position, created_at, updated_at, uid)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    src.kind, src.name, src.config, next_pos, created_at, updated_at, src.uid
                ],
            )?;
            let new_id = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO source_imports (source_id) VALUES (?1)",
                [new_id],
            )?;
            for (name, value) in &src.credentials {
                tx.execute(
                    "INSERT INTO source_credentials (source_id, name, value)
                     VALUES (?1, ?2, ?3)",
                    params![new_id, name, value],
                )?;
            }
            if let Some(epg_updated) = src.epg_url_updated_at.map(|t| t.max(0)) {
                tx.execute(
                    "INSERT INTO source_settings (source_id, epg_url, updated_at)
                     VALUES (?1, ?2, ?3)",
                    params![new_id, src.epg_url, epg_updated],
                )?;
            }
            id_by_uid.insert(src.uid.clone(), new_id);
            result.added_source_ids.push(SourceId(new_id));
        }
    }
    Ok(())
}

fn apply_guide_sources(
    tx: &Transaction<'_>,
    guide_sources: &[SyncedGuideSource],
    id_by_uid: &HashMap<String, i64>,
) -> Result<()> {
    for gs in guide_sources.iter().take(MAX_SYNC_ITEMS) {
        if !is_http_url(&gs.url) {
            continue;
        }
        let Some(&source_id) = id_by_uid.get(&gs.source_uid) else {
            continue;
        };
        let updated_at = gs.updated_at.max(0);
        let existing: Option<(i64, i64)> = tx
            .query_row(
                "SELECT feed_id, updated_at FROM guide_sources
                 WHERE source_id = ?1 AND url = ?2 AND provider_index IS NULL",
                params![source_id, gs.url],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        match existing {
            Some((feed_id, local_updated)) => {
                if updated_at > local_updated {
                    tx.execute(
                        "UPDATE guide_sources SET enabled = ?1, position = ?2, updated_at = ?3
                         WHERE source_id = ?4 AND feed_id = ?5",
                        params![
                            i64::from(gs.enabled),
                            gs.position.max(0),
                            updated_at,
                            source_id,
                            feed_id
                        ],
                    )?;
                }
            }
            None => {
                let sid = SourceId(source_id);
                let highest = crate::guide_repair::feed_high_water_in(tx, sid, updated_at)?;
                let Some(next_feed_id) = highest.checked_add(1) else {
                    continue;
                };
                crate::guide_repair::remember_feed_high_water(tx, sid, next_feed_id)?;
                tx.execute(
                    "INSERT INTO guide_sources
                        (source_id, feed_id, provider_index, url, name, enabled, position, shift_minutes, updated_at)
                     VALUES (?1, ?2, NULL, ?3, NULL, ?4, ?5, 0, ?6)",
                    params![
                        source_id,
                        i64::from(next_feed_id),
                        gs.url,
                        i64::from(gs.enabled),
                        gs.position.max(0),
                        updated_at
                    ],
                )?;
            }
        }
    }
    Ok(())
}

fn apply_favorites(
    tx: &Transaction<'_>,
    favorites: &[SyncedFavorite],
    id_by_uid: &HashMap<String, i64>,
) -> Result<bool> {
    let mut changed = false;
    for fav in favorites.iter().take(MAX_SYNC_ITEMS) {
        if fav.channel_id.is_empty() {
            continue;
        }
        let Some(&source_id) = id_by_uid.get(&fav.source_uid) else {
            continue;
        };
        let existing: Option<i64> = tx
            .query_row(
                "SELECT added_at FROM favorites WHERE source_id = ?1 AND channel_id = ?2",
                params![source_id, fav.channel_id],
                |r| r.get(0),
            )
            .optional()?;
        if existing.is_none() {
            let next_pos: i64 = tx.query_row(
                "SELECT COALESCE(MAX(position) + 1, 0) FROM favorites",
                [],
                |r| r.get(0),
            )?;
            tx.execute(
                "INSERT INTO favorites (source_id, channel_id, position, added_at)
                 VALUES (?1, ?2, ?3, ?4)",
                params![source_id, fav.channel_id, next_pos, fav.added_at.max(0)],
            )?;
            changed = true;
        }
    }
    Ok(changed)
}

fn apply_overlays(
    tx: &Transaction<'_>,
    overlays: &[SyncedChannelOverlay],
    id_by_uid: &HashMap<String, i64>,
) -> Result<bool> {
    let mut changed = false;
    for ov in overlays.iter().take(MAX_SYNC_ITEMS) {
        if ov.channel_id.is_empty() {
            continue;
        }
        let valid_epg_mode = match ov.epg_mode.as_deref() {
            None => None,
            Some("none") => Some("none"),
            Some("xmltv") => Some("xmltv"),
            Some(_) => continue,
        };
        let Some(&source_id) = id_by_uid.get(&ov.source_uid) else {
            continue;
        };
        struct ExistingOverlay {
            updated_at: i64,
            epg_mode: Option<String>,
            epg_source: Option<String>,
            epg_channel: Option<String>,
        }
        let existing: Option<ExistingOverlay> = tx
            .query_row(
                "SELECT updated_at, epg_mode, epg_source, epg_channel
                 FROM channel_overlays WHERE source_id = ?1 AND channel_id = ?2",
                params![source_id, ov.channel_id],
                |r| {
                    Ok(ExistingOverlay {
                        updated_at: r.get(0)?,
                        epg_mode: r.get(1)?,
                        epg_source: r.get(2)?,
                        epg_channel: r.get(3)?,
                    })
                },
            )
            .optional()?;
        let (resolved_epg_mode, resolved_epg_source, resolved_epg_channel) = match valid_epg_mode {
            Some("none") => (Some("none".to_owned()), None, None),
            Some("xmltv") => {
                if let Some(url) = ov.epg_feed_url.as_deref().filter(|u| is_http_url(u)) {
                    let feed_id: Option<i64> = tx
                        .query_row(
                            "SELECT feed_id FROM guide_sources WHERE source_id = ?1 AND url = ?2 LIMIT 1",
                            params![source_id, url],
                            |r| r.get(0),
                        )
                        .optional()?;
                    if let Some(fid) = feed_id {
                        (
                            Some("xmltv".to_owned()),
                            Some(fid.to_string()),
                            ov.epg_channel.clone(),
                        )
                    } else {
                        (None, None, None)
                    }
                } else if let Some(cur) = &existing {
                    // Feed URL was withheld (e.g. playlists scope disabled): keep local mapping.
                    (
                        cur.epg_mode.clone(),
                        cur.epg_source.clone(),
                        cur.epg_channel.clone(),
                    )
                } else {
                    (None, None, None)
                }
            }
            _ => (None, None, None),
        };
        let updated_at = ov.updated_at.max(0);
        if existing
            .as_ref()
            .is_none_or(|cur| updated_at > cur.updated_at)
        {
            tx.execute(
                "INSERT INTO channel_overlays
                    (source_id, channel_id, custom_name, custom_number, hidden, blocked,
                     epg_mode, epg_source, epg_channel, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
                 ON CONFLICT(source_id, channel_id) DO UPDATE SET
                    custom_name = excluded.custom_name,
                    custom_number = excluded.custom_number,
                    hidden = excluded.hidden,
                    blocked = MAX(blocked, excluded.blocked),
                    epg_mode = excluded.epg_mode,
                    epg_source = excluded.epg_source,
                    epg_channel = excluded.epg_channel,
                    updated_at = excluded.updated_at",
                params![
                    source_id,
                    ov.channel_id,
                    ov.custom_name,
                    ov.custom_number,
                    i64::from(ov.hidden),
                    i64::from(ov.blocked),
                    resolved_epg_mode,
                    resolved_epg_source,
                    resolved_epg_channel,
                    updated_at
                ],
            )?;
            changed = true;
        }
    }
    Ok(changed)
}

fn apply_custom_groups(
    tx: &Transaction<'_>,
    groups: &[SyncedCustomGroup],
    id_by_uid: &HashMap<String, i64>,
) -> Result<bool> {
    let mut changed = false;
    for group in groups.iter().take(MAX_SYNC_ITEMS) {
        if group.name.trim().is_empty() {
            continue;
        }
        let Some(&source_id) = id_by_uid.get(&group.source_uid) else {
            continue;
        };
        let existing_id: Option<i64> = tx
            .query_row(
                "SELECT id FROM custom_groups WHERE source_id = ?1 AND name = ?2",
                params![source_id, group.name],
                |r| r.get(0),
            )
            .optional()?;
        let group_id = match existing_id {
            Some(id) => id,
            None => {
                let next_pos: i64 = tx.query_row(
                    "SELECT COALESCE(MAX(position) + 1, 0) FROM custom_groups WHERE source_id = ?1",
                    [source_id],
                    |r| r.get(0),
                )?;
                let id: i64 = tx.query_row(
                    "UPDATE custom_group_sequence
                     SET last_id = MAX(last_id, COALESCE((SELECT MAX(id) FROM custom_groups), 0)) + 1
                     WHERE singleton = 1
                     RETURNING last_id",
                    [],
                    |r| r.get(0),
                )?;
                tx.execute(
                    "INSERT INTO custom_groups (id, source_id, name, position, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![id, source_id, group.name, next_pos, group.created_at.max(0)],
                )?;
                changed = true;
                id
            }
        };
        for channel_id in group.members.iter().take(MAX_SYNC_ITEMS) {
            if channel_id.is_empty() {
                continue;
            }
            let exists: Option<i64> = tx
                .query_row(
                    "SELECT 1 FROM custom_group_members WHERE group_id = ?1 AND channel_id = ?2",
                    params![group_id, channel_id],
                    |r| r.get(0),
                )
                .optional()?;
            if exists.is_none() {
                let next_pos: i64 = tx.query_row(
                    "SELECT COALESCE(MAX(position) + 1, 0) FROM custom_group_members WHERE group_id = ?1",
                    [group_id],
                    |r| r.get(0),
                )?;
                tx.execute(
                    "INSERT INTO custom_group_members (group_id, channel_id, position)
                     VALUES (?1, ?2, ?3)",
                    params![group_id, channel_id, next_pos],
                )?;
                changed = true;
            }
        }
    }
    Ok(changed)
}

fn apply_watch_history(
    tx: &Transaction<'_>,
    entries: &[SyncedWatchHistory],
    id_by_uid: &HashMap<String, i64>,
) -> Result<bool> {
    let mut changed = false;
    for entry in entries.iter().take(MAX_SYNC_ITEMS) {
        if entry.item_id.is_empty()
            || !matches!(entry.kind.as_str(), "live" | "movie" | "series" | "episode")
        {
            continue;
        }
        let Some(&source_id) = id_by_uid.get(&entry.source_uid) else {
            continue;
        };
        let watched_at = entry.watched_at.max(0);
        let position_secs = entry.position_secs.map(|p| p.clamp(0, i64::from(u32::MAX)));
        let local_latest: Option<i64> = tx
            .query_row(
                "SELECT MAX(watched_at) FROM watch_history
                 WHERE source_id = ?1 AND item_id = ?2 AND kind = ?3",
                params![source_id, entry.item_id, entry.kind],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        if local_latest.is_none_or(|latest| watched_at > latest) {
            tx.execute(
                "INSERT INTO watch_history (source_id, item_id, kind, watched_at, position_secs)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    source_id,
                    entry.item_id,
                    entry.kind,
                    watched_at,
                    position_secs
                ],
            )?;
            changed = true;
        }
    }
    Ok(changed)
}

fn apply_watch_time(
    tx: &Transaction<'_>,
    entries: &[SyncedWatchTime],
    id_by_uid: &HashMap<String, i64>,
) -> Result<bool> {
    let mut changed = false;
    for entry in entries.iter().take(MAX_SYNC_ITEMS) {
        if entry.channel_id.is_empty() || entry.watched_ms <= 0 {
            continue;
        }
        let Some(&source_id) = id_by_uid.get(&entry.source_uid) else {
            continue;
        };
        let local: Option<i64> = tx
            .query_row(
                "SELECT watched_ms FROM channel_watch_time
                 WHERE source_id = ?1 AND channel_id = ?2",
                params![source_id, entry.channel_id],
                |r| r.get(0),
            )
            .optional()?;
        if local.is_none_or(|ms| entry.watched_ms > ms) {
            tx.execute(
                "INSERT INTO channel_watch_time (source_id, channel_id, watched_ms)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT(source_id, channel_id) DO UPDATE SET
                     watched_ms = MAX(channel_watch_time.watched_ms, excluded.watched_ms)",
                params![source_id, entry.channel_id, entry.watched_ms],
            )?;
            changed = true;
        }
    }
    Ok(changed)
}

fn apply_vod_progress(
    tx: &Transaction<'_>,
    entries: &[SyncedVodProgress],
    id_by_uid: &HashMap<String, i64>,
) -> Result<bool> {
    if entries.is_empty() {
        return Ok(false);
    }
    let emby_sources = tx
        .prepare("SELECT id FROM sources WHERE kind = 'emby'")?
        .query_map([], |row| row.get::<_, i64>(0))?
        .collect::<rusqlite::Result<HashSet<_>>>()?;
    let mut changed = false;
    for entry in entries.iter().take(MAX_SYNC_ITEMS) {
        if entry.content_id.is_empty()
            || !matches!(entry.kind.as_str(), "movie" | "series" | "episode")
        {
            continue;
        }
        let Some(&source_id) = id_by_uid.get(&entry.source_uid) else {
            continue;
        };
        if emby_sources.contains(&source_id) {
            continue;
        }
        let updated_at = entry.updated_at.max(0);
        let position_ms = entry.position_ms.max(0);
        let duration_ms = entry.duration_ms.map(|d| d.max(0));
        let local: Option<(i64, i64, i64)> = tx
            .query_row(
                "SELECT updated_at, position_ms, completed FROM vod_progress
                 WHERE source_id = ?1 AND kind = ?2 AND content_id = ?3",
                params![source_id, entry.kind, entry.content_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let should_write = match local {
            None => true,
            Some((local_updated, pos_ms, completed)) => {
                updated_at > local_updated
                    || (updated_at == local_updated
                        && (position_ms > pos_ms || (entry.completed && completed == 0)))
            }
        };
        if should_write {
            tx.execute(
                "INSERT INTO vod_progress
                    (source_id, kind, content_id, parent_id, position_ms, duration_ms,
                     completed, last_episode_id, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT(source_id, kind, content_id) DO UPDATE SET
                    parent_id = excluded.parent_id,
                    position_ms = excluded.position_ms,
                    duration_ms = excluded.duration_ms,
                    completed = excluded.completed,
                    last_episode_id = excluded.last_episode_id,
                    updated_at = excluded.updated_at",
                params![
                    source_id,
                    entry.kind,
                    entry.content_id,
                    entry.parent_id,
                    position_ms,
                    duration_ms,
                    i64::from(entry.completed),
                    entry.last_episode_id,
                    updated_at
                ],
            )?;
            changed = true;
        }
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use iptv_providers::model::{ContentKind, M3uSourceConfig, Source, SourceConfig};
    use iptv_providers::{ContentId, SecretUrl};
    use iptv_sync::merge_states;

    #[test]
    fn export_merge_and_apply_syncs_playlists_favorites_and_history_between_stores() {
        let mut device_a = Store::open_in_memory().unwrap();
        let mut device_b = Store::open_in_memory().unwrap();

        let src_a = device_a
            .add_source(&Source {
                name: "Living Room M3U".to_owned(),
                config: SourceConfig::M3u(M3uSourceConfig {
                    location: SecretUrl::new("https://synthetic.invalid/a.m3u"),
                    origin: None,
                    user_agent: None,
                    referrer: None,
                }),
            })
            .unwrap();
        device_a
            .set_favorite(src_a, &ContentId::from_stored("ch-1"), true)
            .unwrap();
        device_a
            .record_watch(
                src_a,
                &ContentId::from_stored("ch-1"),
                ContentKind::Live,
                1500,
                None,
            )
            .unwrap();
        let group_a = device_a.create_custom_group(src_a, "Sports").unwrap();
        device_a
            .add_to_custom_group(group_a, &ContentId::from_stored("ch-1"))
            .unwrap();

        let state_a = device_a.export_sync_state(SyncScope::ALL).unwrap();
        let state_b = device_b.export_sync_state(SyncScope::ALL).unwrap();
        assert_eq!(state_a.sources.len(), 1);
        assert!(state_b.sources.is_empty());

        let (merged, summary) = merge_states(&state_b, &state_a, SyncScope::ALL);
        assert_eq!(summary.sources_added, 1);
        assert_eq!(summary.favorites_added, 1);
        assert_eq!(summary.custom_groups_merged, 1);
        assert_eq!(summary.history_merged, 1);

        let applied = device_b.apply_sync_state(&merged, SyncScope::ALL).unwrap();
        assert_eq!(applied.added_source_ids.len(), 1);
        assert!(applied.user_data_changed);

        // Creating a new local custom group after sync must not collide with synced group IDs.
        let src_b = applied.added_source_ids[0];
        let local_group = device_b.create_custom_group(src_b, "News").unwrap();
        assert!(local_group.0 > 1);

        let b_sources = device_b.sources().unwrap();
        assert_eq!(b_sources.len(), 1);
        assert_eq!(b_sources[0].name, "Living Room M3U");
        let b_export = device_b.export_sync_state(SyncScope::ALL).unwrap();
        assert_eq!(b_export.sources[0].uid, state_a.sources[0].uid);
        assert_eq!(b_export.favorites.len(), 1);
        assert_eq!(b_export.watch_history.len(), 1);
        assert_eq!(b_export.custom_groups.len(), 2);
    }

    #[test]
    fn locks_travel_in_every_scope_and_are_only_ever_added() {
        use iptv_core::parental::{ContentKind as Kind, Target};
        let lock = |source: SourceId, kind, id: &str| Target {
            source: source.0,
            kind,
            id: id.to_owned(),
        };
        let mut from = Store::open_in_memory().unwrap();
        let source = from
            .add_source(&Source {
                name: "Study".to_owned(),
                config: SourceConfig::M3u(M3uSourceConfig {
                    location: SecretUrl::new("https://synthetic.invalid/a.m3u"),
                    origin: None,
                    user_agent: None,
                    referrer: None,
                }),
            })
            .unwrap();
        let late = from.create_custom_group(source, "Late").unwrap();
        from.add_to_custom_group(late, &ContentId::from_stored("ch-2"))
            .unwrap();
        for target in [
            lock(source, Kind::Live, "ch-1"),
            lock(source, Kind::VodCategory, "horror"),
            lock(source, Kind::Group, &format!("custom:{}", late.0)),
        ] {
            from.set_parental_blocked(&target, true).unwrap();
        }

        let playlists_only = SyncScope {
            favorites_and_organization: false,
            watch_history: false,
            ..SyncScope::ALL
        };
        let state = from.export_sync_state(playlists_only).unwrap();
        let mut phone = Store::open_in_memory().unwrap();
        let (applied, _) = phone
            .merge_and_apply_sync_state(&state, playlists_only)
            .unwrap();
        let at = applied.added_source_ids[0];
        let mut blocked = phone.parental_blocks().unwrap();
        blocked.sort();
        let mut expected = vec![
            lock(at, Kind::Live, "ch-1"),
            lock(at, Kind::Live, "ch-2"),
            lock(at, Kind::VodCategory, "horror"),
        ];
        expected.sort();
        assert_eq!(
            blocked, expected,
            "the group stayed behind, its lock did not"
        );

        // Its own locked group stays a group's lock when others come in.
        let mine = phone.create_custom_group(at, "Mine").unwrap();
        phone
            .add_to_custom_group(mine, &ContentId::from_stored("ch-3"))
            .unwrap();
        let own = lock(at, Kind::Group, &format!("custom:{}", mine.0));
        phone.set_parental_blocked(&own, true).unwrap();
        phone
            .merge_and_apply_sync_state(&state, playlists_only)
            .unwrap();
        let alone = lock(at, Kind::Live, "ch-3");
        assert!(!phone.parental_target_blocked(&alone).unwrap());

        // Here, the groups are numbered differently.
        let state = from.export_sync_state(SyncScope::ALL).unwrap();
        phone
            .set_parental_blocked(&lock(at, Kind::Live, "ch-1"), false)
            .unwrap();
        phone
            .merge_and_apply_sync_state(&state, SyncScope::ALL)
            .unwrap();
        let groups = phone.custom_groups(at).unwrap();
        let late = groups.iter().find(|g| g.name == "Late").unwrap().id;
        assert!(phone.parental_custom_group_blocked(late).unwrap());
        let lifted = lock(at, Kind::Live, "ch-1");
        assert!(!phone.parental_target_blocked(&lifted).unwrap());
    }

    #[test]
    fn skips_local_m3u_on_export_and_rejects_malformed_or_local_sources_on_apply() {
        let mut device_a = Store::open_in_memory().unwrap();
        for local_path in [
            "file:///tmp/local.m3u",
            "/tmp/local.m3u",
            "C:\\Users\\demo\\local.m3u",
            "content://com.android.providers/local.m3u",
        ] {
            device_a
                .add_source(&Source {
                    name: "Local".to_owned(),
                    config: SourceConfig::M3u(M3uSourceConfig {
                        location: SecretUrl::new(local_path),
                        origin: None,
                        user_agent: None,
                        referrer: None,
                    }),
                })
                .unwrap();
        }
        assert!(
            device_a
                .export_sync_state(SyncScope::ALL)
                .unwrap()
                .sources
                .is_empty()
        );

        let mut device_b = Store::open_in_memory().unwrap();
        let mut hostile = SyncState::empty();
        hostile.sources.push(SyncedSource {
            uid: "bad-local".to_owned(),
            kind: "m3u".to_owned(),
            name: "Hostile Local".to_owned(),
            config: "{}".to_owned(),
            position: 0,
            created_at: -5,
            updated_at: 100,
            epg_url: None,
            epg_url_updated_at: None,
            credentials: BTreeMap::from([("location".to_owned(), "file:///etc/passwd".to_owned())]),
        });
        hostile.sources.push(SyncedSource {
            uid: "bad-json".to_owned(),
            kind: "m3u".to_owned(),
            name: "Bad JSON".to_owned(),
            config: "not-json".to_owned(),
            position: 1,
            created_at: 10,
            updated_at: 100,
            epg_url: None,
            epg_url_updated_at: None,
            credentials: BTreeMap::from([(
                "location".to_owned(),
                "https://synthetic.invalid/ok.m3u".to_owned(),
            )]),
        });
        hostile.channel_overlays.push(SyncedChannelOverlay {
            source_uid: "bad-local".to_owned(),
            channel_id: "ch-1".to_owned(),
            custom_name: None,
            custom_number: None,
            hidden: false,
            blocked: false,
            epg_mode: Some("invalid-mode".to_owned()),
            epg_source: None,
            epg_feed_url: None,
            epg_channel: None,
            updated_at: 10,
        });

        let applied = device_b.apply_sync_state(&hostile, SyncScope::ALL).unwrap();
        assert!(applied.added_source_ids.is_empty());
        assert!(device_b.sources().unwrap().is_empty());
    }

    #[cfg(not(target_family = "wasm"))]
    #[test]
    fn backup_snapshot_strips_the_sync_identity_of_earlier_betas() {
        let dir = tempfile::tempdir().unwrap();
        let live_path = dir.path().join("live.sqlite");
        let snap_path = dir.path().join("snap.sqlite");

        let store = Store::open(&live_path).unwrap();
        store
            .conn
            .execute(
                "INSERT INTO store_meta (key, value) VALUES
                 ('sync.identity_key', 'synthetic'), ('sync.paired_peers', '[]')",
                [],
            )
            .unwrap();
        store.snapshot_to(&snap_path).unwrap();

        let left: i64 = Store::open(&snap_path)
            .unwrap()
            .conn
            .query_row(
                "SELECT count(*) FROM store_meta WHERE key LIKE 'sync.%'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(left, 0);
    }

    #[test]
    fn emby_progress_stays_with_its_account_across_peer_sync() {
        use iptv_core::vod::{Key, Kind, Progress};

        let mut store = Store::open_in_memory().unwrap();
        let mut incoming = SyncState::empty();
        incoming.sources.push(SyncedSource {
            uid: "generated-emby".into(),
            kind: "emby".into(),
            name: "Generated Cinema".into(),
            config: r#"{"server_url":"http://127.0.0.1:8096","server_id":"generated-server","user_id":"generated-first","device_id":"generated-device"}"#.into(),
            position: 0,
            created_at: 100,
            updated_at: 100,
            epg_url: None,
            epg_url_updated_at: None,
            credentials: BTreeMap::from([
                ("username".into(), "generated-viewer".into()),
                ("token".into(), "generated-token".into()),
            ]),
        });
        let source = store
            .apply_sync_state(&incoming, SyncScope::ALL)
            .unwrap()
            .added_source_ids[0];
        let key = Key {
            source: source.0,
            kind: Kind::Movie,
            id: "generated-movie".into(),
        };
        let progress = Progress::observed(15_000, Some(60_000), false);
        store.save_vod_progress(&key, None, progress).unwrap();
        assert!(
            store
                .export_sync_state(SyncScope::ALL)
                .unwrap()
                .vod_progress
                .is_empty()
        );

        incoming.sources[0].config = incoming.sources[0]
            .config
            .replace("generated-first", "generated-second");
        incoming.sources[0].updated_at = 200;
        incoming.vod_progress.push(SyncedVodProgress {
            source_uid: "generated-emby".into(),
            kind: "movie".into(),
            content_id: key.id.clone(),
            parent_id: None,
            position_ms: 15_000,
            duration_ms: Some(60_000),
            completed: false,
            last_episode_id: None,
            updated_at: i64::MAX,
        });
        store.apply_sync_state(&incoming, SyncScope::ALL).unwrap();
        assert_eq!(store.vod_progress(&key).unwrap(), Progress::default());
        store.save_vod_progress(&key, None, progress).unwrap();
        incoming.vod_progress[0].position_ms = 20_000;
        store
            .apply_sync_state(
                &incoming,
                SyncScope {
                    playlists: false,
                    favorites_and_organization: false,
                    watch_history: true,
                },
            )
            .unwrap();
        assert_eq!(store.vod_progress(&key).unwrap(), progress);
    }

    #[test]
    fn validates_xtream_stalker_guide_high_water_overlays_watch_time_and_vod_progress() {
        let mut store = Store::open_in_memory().unwrap();
        let mut incoming = SyncState::empty();

        // Valid Xtream source.
        incoming.sources.push(SyncedSource {
            uid: "xtream-1".to_owned(),
            kind: "xtream".to_owned(),
            name: "Xtream Synthetic".to_owned(),
            config: r#"{"server_url":"https://xtream.synthetic.invalid","user_agent":null}"#
                .to_owned(),
            position: 0,
            created_at: 100,
            updated_at: 200,
            epg_url: Some("https://epg.synthetic.invalid/guide.xml".to_owned()),
            epg_url_updated_at: Some(250),
            credentials: BTreeMap::from([
                ("username".to_owned(), "demo".to_owned()),
                ("password".to_owned(), "secret".to_owned()),
            ]),
        });
        // Invalid Xtream missing password -> skipped.
        incoming.sources.push(SyncedSource {
            uid: "xtream-bad".to_owned(),
            kind: "xtream".to_owned(),
            name: "Broken Xtream".to_owned(),
            config: r#"{"server_url":"https://xtream.synthetic.invalid"}"#.to_owned(),
            position: 1,
            created_at: 100,
            updated_at: 200,
            epg_url: None,
            epg_url_updated_at: None,
            credentials: BTreeMap::from([("username".to_owned(), "demo".to_owned())]),
        });
        // Invalid Stalker with file:// portal -> skipped.
        incoming.sources.push(SyncedSource {
            uid: "stalker-bad".to_owned(),
            kind: "stalker".to_owned(),
            name: "Local Stalker".to_owned(),
            config: r#"{"portal_url":"file:///etc/passwd"}"#.to_owned(),
            position: 2,
            created_at: 100,
            updated_at: 200,
            epg_url: None,
            epg_url_updated_at: None,
            credentials: BTreeMap::from([("mac".to_owned(), "00:1A:79:00:00:01".to_owned())]),
        });
        incoming.guide_sources.push(SyncedGuideSource {
            source_uid: "xtream-1".to_owned(),
            url: "https://epg.synthetic.invalid/extra.xml".to_owned(),
            position: 0,
            enabled: true,
            added_at: 300,
            updated_at: 300,
        });
        incoming.guide_sources.push(SyncedGuideSource {
            source_uid: "xtream-1".to_owned(),
            url: "file:///local.xml".to_owned(),
            position: 1,
            enabled: true,
            added_at: 300,
            updated_at: 300,
        });
        incoming.channel_overlays.push(SyncedChannelOverlay {
            source_uid: "xtream-1".to_owned(),
            channel_id: "ch-1".to_owned(),
            custom_name: Some("Sports HD".to_owned()),
            custom_number: Some(10),
            hidden: false,
            blocked: false,
            epg_mode: Some("none".to_owned()),
            epg_source: None,
            epg_feed_url: None,
            epg_channel: None,
            updated_at: 400,
        });
        incoming.channel_watch_time.push(SyncedWatchTime {
            source_uid: "xtream-1".to_owned(),
            channel_id: "ch-1".to_owned(),
            watched_ms: 12_000,
        });
        incoming.channel_watch_time.push(SyncedWatchTime {
            source_uid: "xtream-1".to_owned(),
            channel_id: "ch-neg".to_owned(),
            watched_ms: -50,
        });
        incoming.vod_progress.push(SyncedVodProgress {
            source_uid: "xtream-1".to_owned(),
            kind: "movie".to_owned(),
            content_id: "mov-1".to_owned(),
            parent_id: None,
            position_ms: 45_000,
            duration_ms: Some(90_000),
            completed: false,
            last_episode_id: None,
            updated_at: 500,
        });
        incoming.vod_progress.push(SyncedVodProgress {
            source_uid: "xtream-1".to_owned(),
            kind: "invalid-kind".to_owned(),
            content_id: "mov-bad".to_owned(),
            parent_id: None,
            position_ms: 1000,
            duration_ms: None,
            completed: false,
            last_episode_id: None,
            updated_at: 500,
        });

        let applied = store.apply_sync_state(&incoming, SyncScope::ALL).unwrap();
        assert_eq!(applied.added_source_ids.len(), 1);
        assert!(applied.user_data_changed);

        // Store::sources() must decode cleanly with only the valid Xtream source.
        let sources = store.sources().unwrap();
        assert_eq!(sources.len(), 1);
        assert_eq!(sources[0].name, "Xtream Synthetic");

        // Export back and check every sanitized/valid field persisted.
        let exported = store.export_sync_state(SyncScope::ALL).unwrap();
        assert_eq!(exported.sources.len(), 1);
        assert_eq!(
            exported.sources[0].epg_url.as_deref(),
            Some("https://epg.synthetic.invalid/guide.xml")
        );
        assert_eq!(exported.guide_sources.len(), 1);
        assert_eq!(exported.channel_overlays.len(), 1);
        assert_eq!(exported.channel_watch_time.len(), 1);
        assert_eq!(exported.channel_watch_time[0].watched_ms, 12_000);
        assert_eq!(exported.vod_progress.len(), 1);
        assert_eq!(exported.vod_progress[0].position_ms, 45_000);

        // Tie-break update on vod_progress with equal updated_at sets completed=true & higher pos.
        let mut tie_update = SyncState::empty();
        tie_update.vod_progress.push(SyncedVodProgress {
            source_uid: "xtream-1".to_owned(),
            kind: "movie".to_owned(),
            content_id: "mov-1".to_owned(),
            parent_id: None,
            position_ms: 88_000,
            duration_ms: Some(90_000),
            completed: true,
            last_episode_id: None,
            updated_at: 500,
        });
        store.apply_sync_state(&tie_update, SyncScope::ALL).unwrap();
        let after = store.export_sync_state(SyncScope::ALL).unwrap();
        assert_eq!(after.vod_progress[0].position_ms, 88_000);
        assert!(after.vod_progress[0].completed);
    }

    #[test]
    fn merge_and_apply_preserves_local_unfavorite_rotates_incarnation_maps_feeds_and_rejects_oversized()
     {
        let mut device_a = Store::open_in_memory().unwrap();
        let mut device_b = Store::open_in_memory().unwrap();

        let src_a = device_a
            .add_source(&Source {
                name: "Playlist A".to_owned(),
                config: SourceConfig::M3u(M3uSourceConfig {
                    location: SecretUrl::new("https://synthetic.invalid/a.m3u"),
                    origin: None,
                    user_agent: None,
                    referrer: None,
                }),
            })
            .unwrap();
        device_a
            .set_favorite(src_a, &ContentId::from_stored("ch-1"), true)
            .unwrap();

        // Device A unfavorites ch-1 before merge_and_apply runs against peer B (which never had it).
        device_a
            .set_favorite(src_a, &ContentId::from_stored("ch-1"), false)
            .unwrap();
        let peer_b = device_b.export_sync_state(SyncScope::ALL).unwrap();
        device_a
            .merge_and_apply_sync_state(&peer_b, SyncScope::ALL)
            .unwrap();
        let exported_a = device_a.export_sync_state(SyncScope::ALL).unwrap();
        assert!(exported_a.favorites.is_empty());

        // Oversized payload is rejected before writing anything.
        let mut oversized = SyncState::empty();
        for i in 0..=MAX_SYNC_SOURCES {
            oversized.sources.push(SyncedSource {
                uid: format!("src-{i}"),
                kind: "m3u".to_owned(),
                name: format!("P{i}"),
                config: "{}".to_owned(),
                position: i as i64,
                created_at: 1,
                updated_at: 1,
                epg_url: None,
                epg_url_updated_at: None,
                credentials: BTreeMap::from([(
                    "location".to_owned(),
                    format!("https://synthetic.invalid/{i}.m3u"),
                )]),
            });
        }
        assert!(
            device_b
                .apply_sync_state(&oversized, SyncScope::ALL)
                .is_err()
        );
        assert!(device_b.sources().unwrap().is_empty());

        // Portable XMLTV overlay resolves by feed URL even when local feed_ids differ.
        device_b
            .apply_sync_state(&exported_a, SyncScope::ALL)
            .unwrap();
        let src_b = device_b.sources().unwrap()[0].id;
        let uid = exported_a.sources[0].uid.clone();
        // Give device_b two guide sources so target feed gets a different local feed_id.
        let mut feeds = SyncState::empty();
        feeds.guide_sources.push(SyncedGuideSource {
            source_uid: uid.clone(),
            url: "https://epg.synthetic.invalid/other.xml".to_owned(),
            position: 0,
            enabled: true,
            added_at: 10,
            updated_at: 10,
        });
        feeds.guide_sources.push(SyncedGuideSource {
            source_uid: uid.clone(),
            url: "https://epg.synthetic.invalid/target.xml".to_owned(),
            position: 1,
            enabled: true,
            added_at: 10,
            updated_at: 10,
        });
        device_b.apply_sync_state(&feeds, SyncScope::ALL).unwrap();

        let mut ov_state = SyncState::empty();
        ov_state.channel_overlays.push(SyncedChannelOverlay {
            source_uid: uid.clone(),
            channel_id: "ch-1".to_owned(),
            custom_name: Some("News".to_owned()),
            custom_number: None,
            hidden: false,
            blocked: false,
            epg_mode: Some("xmltv".to_owned()),
            epg_source: Some("999".to_owned()),
            epg_feed_url: Some("https://epg.synthetic.invalid/target.xml".to_owned()),
            epg_channel: Some("news.ch".to_owned()),
            updated_at: 500,
        });
        device_b
            .apply_sync_state(&ov_state, SyncScope::ALL)
            .unwrap();
        let (epg_mode, epg_source): (Option<String>, Option<String>) = device_b
            .conn
            .query_row(
                "SELECT epg_mode, epg_source FROM channel_overlays WHERE source_id = ?1 AND channel_id = 'ch-1'",
                [src_b.0],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        let target_feed_id: i64 = device_b
            .conn
            .query_row(
                "SELECT feed_id FROM guide_sources WHERE source_id = ?1 AND url = 'https://epg.synthetic.invalid/target.xml'",
                [src_b.0],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(epg_mode.as_deref(), Some("xmltv"));
        assert_eq!(
            epg_source.as_deref(),
            Some(target_feed_id.to_string().as_str())
        );

        // Name-only source update keeps incarnation; credential/config change rotates it.
        let inc_before: String = device_b
            .conn
            .query_row(
                "SELECT incarnation FROM guide_revisions WHERE source_id = ?1",
                [src_b.0],
                |r| r.get(0),
            )
            .unwrap();
        let mut rename_only = exported_a.clone();
        rename_only.sources[0].name = "Renamed Playlist A".to_owned();
        rename_only.sources[0].updated_at += 10;
        device_b
            .apply_sync_state(&rename_only, SyncScope::ALL)
            .unwrap();
        let inc_after_rename: String = device_b
            .conn
            .query_row(
                "SELECT incarnation FROM guide_revisions WHERE source_id = ?1",
                [src_b.0],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(inc_before, inc_after_rename);

        let mut url_change = rename_only;
        url_change.sources[0].credentials.insert(
            "location".to_owned(),
            "https://synthetic.invalid/a-v2.m3u".to_owned(),
        );
        url_change.sources[0].updated_at += 10;
        device_b
            .apply_sync_state(&url_change, SyncScope::ALL)
            .unwrap();
        let inc_after_url: String = device_b
            .conn
            .query_row(
                "SELECT incarnation FROM guide_revisions WHERE source_id = ?1",
                [src_b.0],
                |r| r.get(0),
            )
            .unwrap();
        assert_ne!(inc_before, inc_after_url);
    }
}
