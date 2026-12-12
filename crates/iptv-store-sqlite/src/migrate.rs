//! Forward-only numbered migrations, applied at open.
//!
//! Each migration is a SQL file under `migrations/` that is never edited once
//! shipped. `schema_migrations` records every applied version; all pending
//! migrations run in one `BEGIN IMMEDIATE` transaction, so a failure leaves
//! the file at its previous version and two processes opening the same file
//! serialize instead of racing. Users skip releases, so opening any older
//! file applies every missing step in order (tested from each historical
//! schema in `tests/fixtures/`).
//!
//! Rules for new migrations: add `000N_name.sql`, append it to
//! `MIGRATIONS`, snapshot the resulting schema into
//! `tests/fixtures/schema_vN.sql` with
//! `cargo test -p iptv-store-sqlite --lib -- --ignored write_missing_schema_snapshots`,
//! and add a seed-data fixture for the previous version (see
//! `tests/it/migrations.rs`). A migration that rebuilds a
//! table must not rely on `PRAGMA foreign_keys` (it cannot change inside a
//! transaction): copy rows explicitly and keep ids stable.

use rusqlite::{Connection, OptionalExtension, TransactionBehavior};

use crate::error::{Result, StoreError};

pub(crate) struct Migration {
    pub version: u32,
    pub name: &'static str,
    pub sql: &'static str,
}

pub(crate) const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        name: "provider_data",
        sql: include_str!("../migrations/0001_provider_data.sql"),
    },
    Migration {
        version: 2,
        name: "overlays",
        sql: include_str!("../migrations/0002_overlays.sql"),
    },
    Migration {
        version: 3,
        name: "organisation",
        sql: include_str!("../migrations/0003_organisation.sql"),
    },
    Migration {
        version: 4,
        name: "epg",
        sql: include_str!("../migrations/0004_epg.sql"),
    },
    Migration {
        version: 5,
        name: "source_settings",
        sql: include_str!("../migrations/0005_source_settings.sql"),
    },
    Migration {
        version: 6,
        name: "guide_sources",
        sql: include_str!("../migrations/0006_guide_sources.sql"),
    },
    Migration {
        version: 7,
        name: "library_preferences",
        sql: include_str!("../migrations/0007_library_preferences.sql"),
    },
    Migration {
        version: 8,
        name: "content_url_policy",
        sql: include_str!("../migrations/0008_content_url_policy.sql"),
    },
    Migration {
        version: 9,
        name: "search_history",
        sql: include_str!("../migrations/0009_search_history.sql"),
    },
    Migration {
        version: 10,
        name: "guide_revisions",
        sql: include_str!("../migrations/0010_guide_revisions.sql"),
    },
    Migration {
        version: 11,
        name: "recordings",
        sql: include_str!("../migrations/0011_recordings.sql"),
    },
    Migration {
        version: 12,
        name: "recording_progress",
        sql: include_str!("../migrations/0012_recording_progress.sql"),
    },
    Migration {
        version: 13,
        name: "parental",
        sql: include_str!("../migrations/0013_parental.sql"),
    },
    Migration {
        version: 14,
        name: "vod_progress",
        sql: include_str!("../migrations/0014_vod_progress.sql"),
    },
    Migration {
        version: 15,
        name: "recording_rules",
        sql: include_str!("../migrations/0015_recording_rules.sql"),
    },
    Migration {
        version: 16,
        name: "recording_rule_padding",
        sql: include_str!("../migrations/0016_recording_rule_padding.sql"),
    },
    Migration {
        version: 17,
        name: "vod_resume_episode",
        sql: include_str!("../migrations/0017_vod_resume_episode.sql"),
    },
    Migration {
        version: 18,
        name: "recording_rule_occurrences",
        sql: include_str!("../migrations/0018_recording_rule_occurrences.sql"),
    },
    Migration {
        version: 19,
        name: "vod_episode_parent",
        sql: include_str!("../migrations/0019_vod_episode_parent.sql"),
    },
    Migration {
        version: 20,
        name: "recording_completion",
        sql: include_str!("../migrations/0020_recording_completion.sql"),
    },
    Migration {
        version: 21,
        name: "guide_preferences",
        sql: include_str!("../migrations/0021_guide_preferences.sql"),
    },
    Migration {
        version: 22,
        name: "channel_watch_time",
        sql: include_str!("../migrations/0022_channel_watch_time.sql"),
    },
    Migration {
        version: 23,
        name: "custom_group_sequence",
        sql: include_str!("../migrations/0023_custom_group_sequence.sql"),
    },
    Migration {
        version: 24,
        name: "on_demand_errors",
        sql: include_str!("../migrations/0024_on_demand_errors.sql"),
    },
    Migration {
        version: 25,
        name: "us_spelling",
        sql: include_str!("../migrations/0025_us_spelling.sql"),
    },
    Migration {
        version: 26,
        name: "group_context_preferences",
        sql: include_str!("../migrations/0026_group_context_preferences.sql"),
    },
    Migration {
        version: 27,
        name: "neutral_m3u_labels",
        sql: include_str!("../migrations/0027_neutral_m3u_labels.sql"),
    },
    Migration {
        version: 28,
        name: "retire_scheduled_recordings",
        sql: include_str!("../migrations/0028_retire_scheduled_recordings.sql"),
    },
    Migration {
        version: 29,
        name: "one_favorites_order",
        sql: include_str!("../migrations/0029_one_favorites_order.sql"),
    },
    Migration {
        version: 30,
        name: "emby_source",
        sql: include_str!("../migrations/0030_emby_source.sql"),
    },
    Migration {
        version: 31,
        name: "sports_preferences",
        sql: include_str!("../migrations/0031_sports_preferences.sql"),
    },
    Migration {
        version: 32,
        name: "sports_reminders",
        sql: include_str!("../migrations/0032_sports_reminders.sql"),
    },
    Migration {
        version: 33,
        name: "sports_fixture_approvals",
        sql: include_str!("../migrations/0033_sports_fixture_approvals.sql"),
    },
    Migration {
        version: 34,
        name: "catalog_group_order",
        sql: include_str!("../migrations/0034_catalog_group_order.sql"),
    },
    Migration {
        version: 35,
        name: "sports_reminder_projection",
        sql: include_str!("../migrations/0035_sports_reminder_projection.sql"),
    },
];

/// The schema version this build writes.
pub const SCHEMA_VERSION: u32 = MIGRATIONS.len() as u32;

const EMBY_SOURCE_MIGRATION: u32 = 30;

const BOOKKEEPING: &str = "CREATE TABLE IF NOT EXISTS schema_migrations (
    version INTEGER PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    applied_at INTEGER NOT NULL
)";

/// The highest applied version, `0` for a new file. Checks that the
/// recorded versions are exactly `1..=max`.
pub(crate) fn current_version(conn: &Connection) -> Result<u32> {
    let exists: Option<i64> = conn
        .query_row(
            "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'schema_migrations'",
            [],
            |row| row.get(0),
        )
        .optional()?;
    if exists.is_none() {
        return Ok(0);
    }
    let (count, max, min): (i64, i64, i64) = conn.query_row(
        "SELECT COUNT(*), COALESCE(MAX(version), 0), COALESCE(MIN(version), 0) FROM schema_migrations",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    if count != max || max < 0 || (count > 0 && min != 1) {
        return Err(StoreError::SchemaCorrupt(format!(
            "{count} recorded migrations but highest is {max}"
        )));
    }
    let mut names = conn.prepare_cached(
        "SELECT version,name FROM schema_migrations WHERE version<=?1 ORDER BY version",
    )?;
    let rows = names.query_map([SCHEMA_VERSION], |row| {
        Ok((row.get::<_, u32>(0)?, row.get::<_, String>(1)?))
    })?;
    for row in rows {
        let (version, name) = row?;
        if !MIGRATIONS
            .iter()
            .any(|migration| migration.version == version && migration.name == name)
        {
            return Err(StoreError::SchemaCorrupt(format!(
                "migration {version} has an unexpected name"
            )));
        }
    }
    u32::try_from(max).map_err(|_| StoreError::SchemaCorrupt("version overflow".into()))
}

/// Applies every migration up to `target`. Returns the version reached.
/// A no-op (and no write lock) when the file is already current.
pub(crate) fn migrate_to(conn: &mut Connection, target: u32, now: i64) -> Result<u32> {
    let target = target.min(SCHEMA_VERSION);
    let found = current_version(conn)?;
    if found > SCHEMA_VERSION {
        return Err(StoreError::SchemaTooNew {
            found,
            supported: SCHEMA_VERSION,
        });
    }
    if found >= target {
        return Ok(found);
    }
    if found < EMBY_SOURCE_MIGRATION && target >= EMBY_SOURCE_MIGRATION {
        // Replacing the referenced sources table must not cascade deletes.
        // Restore this connection's setting on success or failure.
        let foreign_keys: bool = conn.pragma_query_value(None, "foreign_keys", |row| row.get(0))?;
        conn.pragma_update(None, "foreign_keys", false)?;
        let result = apply(conn, target, now, true);
        conn.pragma_update(None, "foreign_keys", foreign_keys)?;
        return result;
    }
    apply(conn, target, now, false)
}

fn apply(conn: &mut Connection, target: u32, now: i64, check_foreign_keys: bool) -> Result<u32> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute_batch(BOOKKEEPING)?;
    // Another connection may have migrated while we waited for the lock.
    let current = current_version(&tx)?;
    for migration in MIGRATIONS
        .iter()
        .filter(|m| m.version > current && m.version <= target)
    {
        let before = if check_foreign_keys && migration.version == EMBY_SOURCE_MIGRATION {
            Some(foreign_key_violations(&tx)?)
        } else {
            None
        };
        let applied = tx.execute_batch(migration.sql).and_then(|()| {
            if migration.version == 27 {
                neutral_m3u_labels(&tx)?;
            }
            tx.execute(
                "INSERT INTO schema_migrations (version, name, applied_at) VALUES (?1, ?2, ?3)",
                rusqlite::params![migration.version, migration.name, now],
            )
        });
        applied.map_err(|source| StoreError::Migration {
            version: migration.version,
            source,
        })?;
        if let Some(before) = before
            && foreign_key_violations(&tx)? != before
        {
            return Err(StoreError::SchemaCorrupt(
                "source migration changed foreign key references".into(),
            ));
        }
    }
    let reached = current.max(target);
    tx.pragma_update(None, "user_version", reached)?;
    tx.commit()?;
    Ok(reached)
}

type ForeignKeyViolation = (String, Option<i64>, String, i64);

// Preserve legacy orphan rows while detecting broken references introduced
// by replacing the sources table.
fn foreign_key_violations(conn: &Connection) -> rusqlite::Result<Vec<ForeignKeyViolation>> {
    let mut query = conn.prepare("PRAGMA foreign_key_check")?;
    let mut violations = query
        .query_map([], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    violations.sort_unstable();
    Ok(violations)
}

// Old imports did not retain title provenance. A title explicitly equal to
// the URL-derived fallback is indistinguishable from an absent title. Limit
// correction to M3U rows with exactly that legacy label and no tvg-name;
// Retain that historical name as an EPG match alias. IDs and overlays
// remain unchanged.
fn neutral_m3u_labels(conn: &Connection) -> rusqlite::Result<()> {
    let mut query = conn.prepare(
        "SELECT c.rowid, c.name, c.stream FROM channels c
         JOIN sources s ON s.id=c.source_id
         WHERE s.kind='m3u' AND (c.epg_name IS NULL OR c.epg_name='')",
    )?;
    let mut rows = query.query([])?;
    let mut update = conn.prepare("UPDATE channels SET epg_name=name, name=?1 WHERE rowid=?2")?;
    let mut changed = false;
    while let Some(row) = rows.next()? {
        let name: String = row.get(1)?;
        let stream: String = row.get(2)?;
        let Ok(iptv_providers::model::StreamLocator::Url { url, .. }) =
            crate::codec::stream_from_json(&stream)
        else {
            continue;
        };
        if name == iptv_providers::m3u::legacy_fallback_name(&url) {
            update.execute(rusqlite::params![
                iptv_providers::m3u::UNTITLED_CHANNEL_NAME,
                row.get::<_, i64>(0)?,
            ])?;
            changed = true;
        }
    }
    if changed {
        // Name writes ordinarily maintain the derived FTS rows explicitly.
        // Opening rebuilds them after this migration commits, including the
        // provider names behind custom user labels.
        conn.execute("DELETE FROM store_meta WHERE key='channel_fts_version'", [])?;
    }
    Ok(())
}

/// `sqlite_master` DDL in a stable, executable order (tables, then
/// indexes, then the rest), without SQLite internals and the derived search
/// index. Used for the historical snapshots and to compare a migrated file
/// with a fresh one.
pub fn schema_dump(conn: &Connection) -> Result<String> {
    let mut stmt = conn.prepare(
        "SELECT type, name, sql FROM sqlite_master
         WHERE sql IS NOT NULL AND name NOT LIKE 'sqlite_%' AND name NOT LIKE 'channel_fts%'
         ORDER BY CASE type WHEN 'table' THEN 0 WHEN 'index' THEN 1 ELSE 2 END, name",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok(format!(
            "-- {} {}\n{};\n",
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?
        ))
    })?;
    let mut out = String::new();
    for row in rows {
        // SQLite preserves the DDL's line endings. Compare schemas across OS checkouts.
        out.push_str(&row?.replace("\r\n", "\n"));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_sequential() {
        for (i, m) in MIGRATIONS.iter().enumerate() {
            assert_eq!(m.version as usize, i + 1, "{}", m.name);
        }
    }

    fn snapshot_path(version: u32) -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!("tests/fixtures/schema_v{version}.sql"))
    }

    /// The schema a fresh file has after migrating to `version`.
    fn schema_at(version: u32) -> String {
        let mut conn = Connection::open_in_memory().unwrap();
        assert_eq!(migrate_to(&mut conn, version, 0).unwrap(), version);
        schema_dump(&conn).unwrap()
    }

    /// A shipped migration must never change: migrating a fresh file to
    /// version N must reproduce the committed snapshot of version N.
    #[test]
    #[cfg_attr(target_family = "wasm", ignore = "reads the snapshots from files")]
    fn historical_snapshots_match_migrations() {
        for version in 1..=SCHEMA_VERSION {
            let path = snapshot_path(version);
            let snapshot = std::fs::read_to_string(&path).unwrap_or_else(|e| {
                panic!(
                    "{}: {e}; create it with `cargo test -p iptv-store-sqlite --lib \
                     -- --ignored write_missing_schema_snapshots`",
                    path.display()
                )
            });
            assert_eq!(
                schema_at(version).replace("\r\n", "\n"),
                snapshot.replace("\r\n", "\n"),
                "schema v{version} drifted from {}",
                path.display()
            );
        }
    }

    /// Tool: writes `tests/fixtures/schema_vN.sql` for every version that
    /// has no snapshot yet, exactly as migrating a fresh file to N produces
    /// it. Never overwrites a snapshot: those guard shipped migrations.
    #[test]
    #[ignore = "tool: writes missing schema snapshots"]
    fn write_missing_schema_snapshots() {
        for version in 1..=SCHEMA_VERSION {
            let path = snapshot_path(version);
            if !path.exists() {
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(&path, schema_at(version)).unwrap();
                println!("wrote {}", path.display());
            }
        }
    }

    #[test]
    fn rerun_is_a_no_op() {
        let mut conn = Connection::open_in_memory().unwrap();
        assert_eq!(
            migrate_to(&mut conn, SCHEMA_VERSION, 1).unwrap(),
            SCHEMA_VERSION
        );
        assert_eq!(
            migrate_to(&mut conn, SCHEMA_VERSION, 2).unwrap(),
            SCHEMA_VERSION
        );
        let applied: i64 = conn
            .query_row("SELECT COUNT(*) FROM schema_migrations", [], |r| r.get(0))
            .unwrap();
        assert_eq!(applied, i64::from(SCHEMA_VERSION));
    }

    #[test]
    fn newer_schema_is_refused() {
        let mut conn = Connection::open_in_memory().unwrap();
        migrate_to(&mut conn, SCHEMA_VERSION, 0).unwrap();
        conn.execute(
            "INSERT INTO schema_migrations VALUES (?1, 'future', 0)",
            [SCHEMA_VERSION + 1],
        )
        .unwrap();
        assert!(matches!(
            migrate_to(&mut conn, SCHEMA_VERSION, 0),
            Err(StoreError::SchemaTooNew { .. })
        ));
    }

    #[test]
    fn holes_are_reported() {
        let mut conn = Connection::open_in_memory().unwrap();
        migrate_to(&mut conn, SCHEMA_VERSION, 0).unwrap();
        conn.execute("DELETE FROM schema_migrations WHERE version = 1", [])
            .unwrap();
        conn.execute("INSERT INTO schema_migrations VALUES (99, 'x', 0)", [])
            .unwrap();
        assert!(matches!(
            current_version(&conn),
            Err(StoreError::SchemaCorrupt(_))
        ));
    }
    #[test]
    fn replacement_nonpositive_versions_and_wrong_names_are_corrupt() {
        for version in [0, -1] {
            let mut conn = Connection::open_in_memory().unwrap();
            migrate_to(&mut conn, SCHEMA_VERSION, 0).unwrap();
            conn.execute("DELETE FROM schema_migrations WHERE version=1", [])
                .unwrap();
            conn.execute(
                "INSERT INTO schema_migrations VALUES (?1,'synthetic',0)",
                [version],
            )
            .unwrap();
            assert!(matches!(
                current_version(&conn),
                Err(StoreError::SchemaCorrupt(_))
            ));
        }
        let mut conn = Connection::open_in_memory().unwrap();
        migrate_to(&mut conn, SCHEMA_VERSION, 0).unwrap();
        conn.execute(
            "UPDATE schema_migrations SET name='synthetic-wrong' WHERE version=1",
            [],
        )
        .unwrap();
        assert!(matches!(
            current_version(&conn),
            Err(StoreError::SchemaCorrupt(_))
        ));
    }
}
