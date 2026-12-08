//! Deterministic bidirectional merge for [`SyncState`].
//!
//! Each entity collection merges idempotently using stable keys (`source_uid`,
//! `channel_id`, `content_id`) and timestamps so manual syncs in either
//! direction converge cleanly without overwriting unrelated changes.

use std::collections::{BTreeMap, BTreeSet};

use crate::model::{
    SYNC_SCHEMA_VERSION, SyncMergeSummary, SyncScope, SyncState, SyncedChannelOverlay,
    SyncedCustomGroup, SyncedFavorite, SyncedGuideSource, SyncedSource, SyncedVodProgress,
    SyncedWatchHistory, SyncedWatchTime,
};

/// Merges `remote` into `local` for the categories enabled in `scope`.
///
/// Categories disabled in `scope` are preserved verbatim from `local`.
#[must_use]
pub fn merge_states(
    local: &SyncState,
    remote: &SyncState,
    scope: SyncScope,
) -> (SyncState, SyncMergeSummary) {
    let mut summary = SyncMergeSummary::default();

    let (sources, guide_sources) = if scope.playlists {
        (
            merge_sources(&local.sources, &remote.sources, &mut summary),
            merge_guide_sources(&local.guide_sources, &remote.guide_sources),
        )
    } else {
        (local.sources.clone(), local.guide_sources.clone())
    };

    let (favorites, channel_overlays, custom_groups) = if scope.favorites_and_organization {
        (
            merge_favorites(&local.favorites, &remote.favorites, &mut summary),
            merge_overlays(
                &local.channel_overlays,
                &remote.channel_overlays,
                &mut summary,
            ),
            merge_custom_groups(&local.custom_groups, &remote.custom_groups, &mut summary),
        )
    } else {
        (
            local.favorites.clone(),
            local.channel_overlays.clone(),
            local.custom_groups.clone(),
        )
    };

    let (watch_history, channel_watch_time, vod_progress) = if scope.watch_history {
        (
            merge_watch_history(&local.watch_history, &remote.watch_history, &mut summary),
            merge_watch_time(&local.channel_watch_time, &remote.channel_watch_time),
            merge_vod_progress(&local.vod_progress, &remote.vod_progress, &mut summary),
        )
    } else {
        (
            local.watch_history.clone(),
            local.channel_watch_time.clone(),
            local.vod_progress.clone(),
        )
    };

    let merged = SyncState {
        version: SYNC_SCHEMA_VERSION,
        sources,
        guide_sources,
        favorites,
        channel_overlays,
        custom_groups,
        watch_history,
        channel_watch_time,
        vod_progress,
        // Applying only adds to the local locks, so they need no merging.
        parental: remote.parental.clone(),
    };

    (merged, summary)
}

fn merge_sources(
    local: &[SyncedSource],
    remote: &[SyncedSource],
    summary: &mut SyncMergeSummary,
) -> Vec<SyncedSource> {
    let mut by_uid: BTreeMap<String, SyncedSource> = BTreeMap::new();
    let mut order: Vec<String> = Vec::with_capacity(local.len() + remote.len());

    let mut local_sorted: Vec<&SyncedSource> = local.iter().collect();
    local_sorted.sort_by_key(|s| (s.position, s.created_at, s.uid.as_str()));
    for src in local_sorted {
        order.push(src.uid.clone());
        by_uid.insert(src.uid.clone(), src.clone());
    }

    let mut remote_sorted: Vec<&SyncedSource> = remote.iter().collect();
    remote_sorted.sort_by_key(|s| (s.position, s.created_at, s.uid.as_str()));
    for src in remote_sorted {
        match by_uid.get_mut(&src.uid) {
            Some(existing) => {
                let mut changed = false;
                let (best_epg_url, best_epg_updated) =
                    if src.epg_url_updated_at > existing.epg_url_updated_at {
                        changed = true;
                        (src.epg_url.clone(), src.epg_url_updated_at)
                    } else {
                        (existing.epg_url.clone(), existing.epg_url_updated_at)
                    };
                if src.updated_at > existing.updated_at {
                    let preserved_position = existing.position;
                    *existing = src.clone();
                    existing.position = preserved_position;
                    changed = true;
                }
                existing.epg_url = best_epg_url;
                existing.epg_url_updated_at = best_epg_updated;
                if changed {
                    summary.sources_updated += 1;
                }
            }
            None => {
                order.push(src.uid.clone());
                by_uid.insert(src.uid.clone(), src.clone());
                summary.sources_added += 1;
            }
        }
    }

    order
        .into_iter()
        .enumerate()
        .filter_map(|(idx, uid)| {
            by_uid.remove(&uid).map(|mut src| {
                src.position = idx as i64;
                src
            })
        })
        .collect()
}

fn merge_guide_sources(
    local: &[SyncedGuideSource],
    remote: &[SyncedGuideSource],
) -> Vec<SyncedGuideSource> {
    let mut by_key: BTreeMap<(String, String), SyncedGuideSource> = BTreeMap::new();
    for item in local {
        by_key.insert((item.source_uid.clone(), item.url.clone()), item.clone());
    }
    for item in remote {
        let key = (item.source_uid.clone(), item.url.clone());
        match by_key.get_mut(&key) {
            Some(existing) => {
                if item.updated_at > existing.updated_at {
                    *existing = item.clone();
                }
            }
            None => {
                by_key.insert(key, item.clone());
            }
        }
    }
    let mut result: Vec<SyncedGuideSource> = by_key.into_values().collect();
    result.sort_by(|a, b| {
        a.source_uid
            .cmp(&b.source_uid)
            .then_with(|| a.position.cmp(&b.position))
            .then_with(|| a.added_at.cmp(&b.added_at))
            .then_with(|| a.url.cmp(&b.url))
    });
    result
}

fn merge_favorites(
    local: &[SyncedFavorite],
    remote: &[SyncedFavorite],
    summary: &mut SyncMergeSummary,
) -> Vec<SyncedFavorite> {
    let mut by_key: BTreeMap<(String, String), SyncedFavorite> = BTreeMap::new();
    let mut order: Vec<(String, String)> = Vec::with_capacity(local.len() + remote.len());

    let mut local_sorted: Vec<&SyncedFavorite> = local.iter().collect();
    local_sorted.sort_by(|a, b| {
        a.position
            .cmp(&b.position)
            .then_with(|| a.added_at.cmp(&b.added_at))
            .then_with(|| a.source_uid.cmp(&b.source_uid))
            .then_with(|| a.channel_id.cmp(&b.channel_id))
    });
    for fav in local_sorted {
        let key = (fav.source_uid.clone(), fav.channel_id.clone());
        if let std::collections::btree_map::Entry::Vacant(slot) = by_key.entry(key) {
            order.push(slot.key().clone());
            slot.insert(fav.clone());
        }
    }

    let mut remote_sorted: Vec<&SyncedFavorite> = remote.iter().collect();
    remote_sorted.sort_by(|a, b| {
        a.position
            .cmp(&b.position)
            .then_with(|| a.added_at.cmp(&b.added_at))
            .then_with(|| a.source_uid.cmp(&b.source_uid))
            .then_with(|| a.channel_id.cmp(&b.channel_id))
    });
    for fav in remote_sorted {
        let key = (fav.source_uid.clone(), fav.channel_id.clone());
        match by_key.get_mut(&key) {
            Some(existing) => {
                existing.added_at = existing.added_at.min(fav.added_at);
            }
            None => {
                order.push(key.clone());
                by_key.insert(key, fav.clone());
                summary.favorites_added += 1;
            }
        }
    }

    order
        .into_iter()
        .enumerate()
        .filter_map(|(rank, key)| {
            by_key.remove(&key).map(|mut fav| {
                fav.position = rank as i64;
                fav
            })
        })
        .collect()
}

fn merge_overlays(
    local: &[SyncedChannelOverlay],
    remote: &[SyncedChannelOverlay],
    summary: &mut SyncMergeSummary,
) -> Vec<SyncedChannelOverlay> {
    let mut by_key: BTreeMap<(String, String), SyncedChannelOverlay> = BTreeMap::new();
    for ov in local {
        by_key.insert((ov.source_uid.clone(), ov.channel_id.clone()), ov.clone());
    }
    for ov in remote {
        let key = (ov.source_uid.clone(), ov.channel_id.clone());
        match by_key.get_mut(&key) {
            Some(existing) => {
                if ov.updated_at > existing.updated_at {
                    *existing = ov.clone();
                    summary.overlays_merged += 1;
                }
            }
            None => {
                by_key.insert(key, ov.clone());
                summary.overlays_merged += 1;
            }
        }
    }
    by_key.into_values().collect()
}

fn merge_custom_groups(
    local: &[SyncedCustomGroup],
    remote: &[SyncedCustomGroup],
    summary: &mut SyncMergeSummary,
) -> Vec<SyncedCustomGroup> {
    let mut by_key: BTreeMap<(String, String), SyncedCustomGroup> = BTreeMap::new();
    for group in local {
        by_key.insert(
            (group.source_uid.clone(), group.name.clone()),
            group.clone(),
        );
    }
    for group in remote {
        let key = (group.source_uid.clone(), group.name.clone());
        match by_key.get_mut(&key) {
            Some(existing) => {
                existing.created_at = existing.created_at.min(group.created_at);
                let mut seen: BTreeSet<String> = existing.members.iter().cloned().collect();
                let mut added_member = false;
                for member in &group.members {
                    if seen.insert(member.clone()) {
                        existing.members.push(member.clone());
                        added_member = true;
                    }
                }
                if added_member {
                    summary.custom_groups_merged += 1;
                }
            }
            None => {
                by_key.insert(key, group.clone());
                summary.custom_groups_merged += 1;
            }
        }
    }

    let mut result: Vec<SyncedCustomGroup> = by_key.into_values().collect();
    result.sort_by(|a, b| {
        a.source_uid
            .cmp(&b.source_uid)
            .then_with(|| a.position.cmp(&b.position))
            .then_with(|| a.created_at.cmp(&b.created_at))
            .then_with(|| a.name.cmp(&b.name))
    });
    result
}

fn merge_watch_history(
    local: &[SyncedWatchHistory],
    remote: &[SyncedWatchHistory],
    summary: &mut SyncMergeSummary,
) -> Vec<SyncedWatchHistory> {
    let mut by_key: BTreeMap<(String, String, String), SyncedWatchHistory> = BTreeMap::new();
    for entry in local {
        let key = (
            entry.source_uid.clone(),
            entry.item_id.clone(),
            entry.kind.clone(),
        );
        match by_key.get_mut(&key) {
            Some(existing) if entry.watched_at > existing.watched_at => {
                *existing = entry.clone();
            }
            None => {
                by_key.insert(key, entry.clone());
            }
            _ => {}
        }
    }
    for entry in remote {
        let key = (
            entry.source_uid.clone(),
            entry.item_id.clone(),
            entry.kind.clone(),
        );
        match by_key.get_mut(&key) {
            Some(existing) => {
                if entry.watched_at > existing.watched_at {
                    *existing = entry.clone();
                    summary.history_merged += 1;
                }
            }
            None => {
                by_key.insert(key, entry.clone());
                summary.history_merged += 1;
            }
        }
    }
    let mut result: Vec<SyncedWatchHistory> = by_key.into_values().collect();
    result.sort_by(|a, b| {
        b.watched_at
            .cmp(&a.watched_at)
            .then_with(|| a.source_uid.cmp(&b.source_uid))
            .then_with(|| a.item_id.cmp(&b.item_id))
    });
    result
}

fn merge_watch_time(local: &[SyncedWatchTime], remote: &[SyncedWatchTime]) -> Vec<SyncedWatchTime> {
    let mut by_key: BTreeMap<(String, String), SyncedWatchTime> = BTreeMap::new();
    for entry in local {
        by_key.insert(
            (entry.source_uid.clone(), entry.channel_id.clone()),
            entry.clone(),
        );
    }
    for entry in remote {
        let key = (entry.source_uid.clone(), entry.channel_id.clone());
        match by_key.get_mut(&key) {
            Some(existing) => {
                existing.watched_ms = existing.watched_ms.max(entry.watched_ms);
            }
            None => {
                by_key.insert(key, entry.clone());
            }
        }
    }
    by_key.into_values().collect()
}

fn merge_vod_progress(
    local: &[SyncedVodProgress],
    remote: &[SyncedVodProgress],
    summary: &mut SyncMergeSummary,
) -> Vec<SyncedVodProgress> {
    let mut by_key: BTreeMap<(String, String, String), SyncedVodProgress> = BTreeMap::new();
    for entry in local {
        by_key.insert(
            (
                entry.source_uid.clone(),
                entry.kind.clone(),
                entry.content_id.clone(),
            ),
            entry.clone(),
        );
    }
    for entry in remote {
        let key = (
            entry.source_uid.clone(),
            entry.kind.clone(),
            entry.content_id.clone(),
        );
        match by_key.get_mut(&key) {
            Some(existing) => {
                if entry.updated_at > existing.updated_at {
                    *existing = entry.clone();
                    summary.vod_progress_merged += 1;
                } else if entry.updated_at == existing.updated_at {
                    let next_completed = existing.completed || entry.completed;
                    let next_pos = existing.position_ms.max(entry.position_ms);
                    if next_completed != existing.completed || next_pos != existing.position_ms {
                        existing.completed = next_completed;
                        existing.position_ms = next_pos;
                        summary.vod_progress_merged += 1;
                    }
                }
            }
            None => {
                by_key.insert(key, entry.clone());
                summary.vod_progress_merged += 1;
            }
        }
    }
    by_key.into_values().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_source(uid: &str, name: &str, updated_at: i64, secret: &str) -> SyncedSource {
        let mut credentials = BTreeMap::new();
        credentials.insert("url".to_owned(), secret.to_owned());
        SyncedSource {
            uid: uid.to_owned(),
            kind: "m3u".to_owned(),
            name: name.to_owned(),
            config: "{}".to_owned(),
            position: 0,
            created_at: 100,
            updated_at,
            epg_url: None,
            epg_url_updated_at: None,
            credentials,
        }
    }

    #[test]
    fn merge_combines_playlists_and_history_idempotently() {
        let mut local = SyncState::empty();
        local.sources.push(sample_source(
            "aaa",
            "Local M3U",
            200,
            "https://synthetic.invalid/a.m3u",
        ));
        local.watch_history.push(SyncedWatchHistory {
            source_uid: "aaa".to_owned(),
            item_id: "ch-1".to_owned(),
            kind: "live".to_owned(),
            watched_at: 500,
            position_secs: None,
        });

        let mut remote = SyncState::empty();
        remote.sources.push(sample_source(
            "aaa",
            "Renamed M3U",
            300,
            "https://synthetic.invalid/a-new.m3u",
        ));
        remote.sources.push(sample_source(
            "bbb",
            "Remote M3U",
            250,
            "https://synthetic.invalid/b.m3u",
        ));
        remote.watch_history.push(SyncedWatchHistory {
            source_uid: "aaa".to_owned(),
            item_id: "ch-1".to_owned(),
            kind: "live".to_owned(),
            watched_at: 600,
            position_secs: None,
        });
        remote.watch_history.push(SyncedWatchHistory {
            source_uid: "bbb".to_owned(),
            item_id: "ch-2".to_owned(),
            kind: "live".to_owned(),
            watched_at: 400,
            position_secs: None,
        });

        let (merged, summary) = merge_states(&local, &remote, SyncScope::ALL);
        assert_eq!(summary.sources_added, 1);
        assert_eq!(summary.sources_updated, 1);
        assert_eq!(summary.history_merged, 2);
        assert_eq!(merged.sources.len(), 2);
        assert_eq!(merged.sources[0].name, "Renamed M3U");
        assert_eq!(merged.sources[1].uid, "bbb");
        assert_eq!(merged.watch_history[0].watched_at, 600);

        // Merging again is idempotent with zero new changes.
        let (merged_again, summary_again) = merge_states(&merged, &remote, SyncScope::ALL);
        assert_eq!(merged_again, merged);
        assert_eq!(summary_again, SyncMergeSummary::default());
    }

    #[test]
    fn scope_filters_out_disabled_categories() {
        let local = SyncState::empty();
        let mut remote = SyncState::empty();
        remote.sources.push(sample_source(
            "aaa",
            "Remote",
            200,
            "https://synthetic.invalid/a.m3u",
        ));
        remote.watch_history.push(SyncedWatchHistory {
            source_uid: "aaa".to_owned(),
            item_id: "ch-1".to_owned(),
            kind: "live".to_owned(),
            watched_at: 500,
            position_secs: None,
        });

        let history_only = SyncScope {
            playlists: false,
            favorites_and_organization: false,
            watch_history: true,
        };
        let (merged, summary) = merge_states(&local, &remote, history_only);
        assert!(merged.sources.is_empty());
        assert_eq!(merged.watch_history.len(), 1);
        assert_eq!(summary.sources_added, 0);
        assert_eq!(summary.history_merged, 1);
    }

    #[test]
    fn debug_redacts_source_credentials_and_epg_urls() {
        let mut src = sample_source("aaa", "Demo", 100, "https://synthetic.invalid/secret-token");
        src.epg_url = Some("https://synthetic.invalid/epg-secret.xml".to_owned());
        let formatted = format!("{src:?}");
        assert!(!formatted.contains("secret-token"));
        assert!(!formatted.contains("epg-secret"));
    }

    #[test]
    fn epg_url_merges_independently_of_source_updated_at() {
        let mut local = SyncState::empty();
        let mut a = sample_source("aaa", "Old Name", 100, "https://synthetic.invalid/a.m3u");
        a.epg_url = Some("https://synthetic.invalid/newer-epg.xml".to_owned());
        a.epg_url_updated_at = Some(500);
        local.sources.push(a);

        let mut remote = SyncState::empty();
        let mut b = sample_source("aaa", "New Name", 200, "https://synthetic.invalid/a.m3u");
        b.epg_url = Some("https://synthetic.invalid/older-epg.xml".to_owned());
        b.epg_url_updated_at = Some(150);
        remote.sources.push(b);

        let (merged_ab, _) = merge_states(&local, &remote, SyncScope::ALL);
        let (merged_ba, _) = merge_states(&remote, &local, SyncScope::ALL);

        assert_eq!(merged_ab.sources[0].name, "New Name");
        assert_eq!(
            merged_ab.sources[0].epg_url.as_deref(),
            Some("https://synthetic.invalid/newer-epg.xml")
        );
        assert_eq!(merged_ab.sources[0].epg_url_updated_at, Some(500));
        assert_eq!(merged_ab, merged_ba);
    }

    #[test]
    fn merges_vod_progress_watch_time_overlays_favorites_and_custom_groups_deterministically() {
        let mut a = SyncState::empty();
        a.favorites.push(SyncedFavorite {
            source_uid: "u1".to_owned(),
            channel_id: "ch-1".to_owned(),
            position: 0,
            added_at: 200,
        });
        a.channel_overlays.push(SyncedChannelOverlay {
            source_uid: "u1".to_owned(),
            channel_id: "ch-1".to_owned(),
            custom_name: Some("Old Name".to_owned()),
            custom_number: Some(1),
            hidden: false,
            blocked: false,
            epg_mode: None,
            epg_source: None,
            epg_feed_url: None,
            epg_channel: None,
            updated_at: 100,
        });
        a.custom_groups.push(SyncedCustomGroup {
            source_uid: "u1".to_owned(),
            name: "Sports".to_owned(),
            position: 0,
            created_at: 300,
            members: vec!["ch-1".to_owned(), "ch-2".to_owned()],
        });
        a.channel_watch_time.push(SyncedWatchTime {
            source_uid: "u1".to_owned(),
            channel_id: "ch-1".to_owned(),
            watched_ms: 5_000,
        });
        a.vod_progress.push(SyncedVodProgress {
            source_uid: "u1".to_owned(),
            kind: "movie".to_owned(),
            content_id: "m1".to_owned(),
            parent_id: None,
            position_ms: 120_000,
            duration_ms: Some(300_000),
            completed: false,
            last_episode_id: None,
            updated_at: 500,
        });

        let mut b = SyncState::empty();
        b.favorites.push(SyncedFavorite {
            source_uid: "u1".to_owned(),
            channel_id: "ch-1".to_owned(),
            position: 5,
            added_at: 100,
        });
        b.favorites.push(SyncedFavorite {
            source_uid: "u1".to_owned(),
            channel_id: "ch-2".to_owned(),
            position: 1,
            added_at: 150,
        });
        b.channel_overlays.push(SyncedChannelOverlay {
            source_uid: "u1".to_owned(),
            channel_id: "ch-1".to_owned(),
            custom_name: Some("New Name".to_owned()),
            custom_number: Some(7),
            hidden: true,
            blocked: false,
            epg_mode: Some("none".to_owned()),
            epg_source: None,
            epg_feed_url: None,
            epg_channel: None,
            updated_at: 200,
        });
        b.custom_groups.push(SyncedCustomGroup {
            source_uid: "u1".to_owned(),
            name: "Sports".to_owned(),
            position: 0,
            created_at: 150,
            members: vec!["ch-2".to_owned(), "ch-3".to_owned()],
        });
        b.channel_watch_time.push(SyncedWatchTime {
            source_uid: "u1".to_owned(),
            channel_id: "ch-1".to_owned(),
            watched_ms: 9_000,
        });
        // Equal updated_at tie-break: keep higher position_ms and completed = a || b.
        b.vod_progress.push(SyncedVodProgress {
            source_uid: "u1".to_owned(),
            kind: "movie".to_owned(),
            content_id: "m1".to_owned(),
            parent_id: None,
            position_ms: 90_000,
            duration_ms: Some(300_000),
            completed: true,
            last_episode_id: None,
            updated_at: 500,
        });

        let (merged, summary) = merge_states(&a, &b, SyncScope::ALL);
        assert_eq!(summary.favorites_added, 1);
        assert_eq!(summary.overlays_merged, 1);
        assert_eq!(summary.custom_groups_merged, 1);
        assert_eq!(summary.vod_progress_merged, 1);

        assert_eq!(merged.favorites.len(), 2);
        assert_eq!(merged.favorites[0].channel_id, "ch-1");
        assert_eq!(merged.favorites[0].added_at, 100);
        assert_eq!(merged.favorites[1].channel_id, "ch-2");
        assert_eq!(
            merged.channel_overlays[0].custom_name.as_deref(),
            Some("New Name")
        );
        assert_eq!(
            merged.custom_groups[0].members,
            vec!["ch-1", "ch-2", "ch-3"]
        );
        assert_eq!(merged.custom_groups[0].created_at, 150);
        assert_eq!(merged.channel_watch_time[0].watched_ms, 9_000);
        assert_eq!(merged.vod_progress[0].position_ms, 120_000);
        assert!(merged.vod_progress[0].completed);

        // Repeated merge is strictly idempotent.
        let (again, summary_again) = merge_states(&merged, &b, SyncScope::ALL);
        assert_eq!(again, merged);
        assert_eq!(summary_again, SyncMergeSummary::default());
    }
}
