//! SQLCipher database encryption. Keys belong to a platform credential broker.
use std::fs::{File, OpenOptions};
use std::io::Read;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags, params};
use zeroize::Zeroizing;

use crate::{OpenOptions as StoreOptions, Result, Store, StoreError};

#[cfg(all(test, not(target_family = "wasm")))]
#[path = "../tests/initialization_support/mod.rs"]
pub(crate) mod initialization_support;

/// A random database key. Copies erase their bytes on drop; Debug never reveals it.
#[derive(Clone)]
pub struct DatabaseKey(Zeroizing<[u8; 32]>);
impl DatabaseKey {
    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(Zeroizing::new(bytes))
    }
    fn sql_key(&self) -> Zeroizing<String> {
        use std::fmt::Write;
        let mut value = Zeroizing::new(String::with_capacity(67));
        value.push_str("x'");
        for byte in self.0.iter() {
            write!(&mut *value, "{byte:02x}").expect("writing to String");
        }
        value.push('\'');
        value
    }
    pub(super) fn apply(&self, conn: &Connection) -> Result<()> {
        crate::initialize_sqlite()?;
        let version: String = conn
            .pragma_query_value(None, "cipher_version", |r| r.get(0))
            .map_err(|_| StoreError::Unavailable("SQLCipher is not available"))?;
        if version.is_empty() {
            return Err(StoreError::Unavailable("SQLCipher is not available"));
        }
        conn.pragma_update(None, "key", &*self.sql_key())
            .map_err(|_| StoreError::Unavailable("could not initialize database encryption"))?;
        // Temporary sort/index pages must not spill unencrypted data to disk.
        conn.pragma_update(None, "temp_store", "MEMORY")?;
        Ok(())
    }
}
impl std::fmt::Debug for DatabaseKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DatabaseKey([REDACTED])")
    }
}
fn io_error(_: std::io::Error) -> StoreError {
    StoreError::Unavailable("encrypted database filesystem operation failed")
}
fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}
fn private_file(path: &Path, exclusive: bool) -> Result<File> {
    let mut options = OpenOptions::new();
    options.read(true).write(true);
    if exclusive {
        options.create_new(true);
    } else {
        options.create(true);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path).map_err(io_error)
}

#[cfg(not(target_family = "wasm"))]
struct VerifyScratch {
    dir: PathBuf,
    db: PathBuf,
}

#[cfg(not(target_family = "wasm"))]
impl VerifyScratch {
    fn copy_from(path: &Path) -> Result<Self> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let pid = std::process::id();
        let make_dir = |base: &Path| -> std::io::Result<PathBuf> {
            for _ in 0..256 {
                let seq = NEXT.fetch_add(1, Ordering::Relaxed);
                let candidate = base.join(format!(".iptv-verify-{pid}-{seq}"));
                #[cfg_attr(not(unix), allow(unused_mut))]
                let mut builder = std::fs::DirBuilder::new();
                #[cfg(unix)]
                {
                    use std::os::unix::fs::DirBuilderExt;
                    builder.mode(0o700);
                }
                match builder.create(&candidate) {
                    Ok(()) => return Ok(candidate),
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    Err(e) => return Err(e),
                }
            }
            Err(std::io::Error::from(std::io::ErrorKind::AlreadyExists))
        };
        // Prefer the parent of `path`'s directory (app container outside the
        // live data directory, writable inside mobile sandboxes), falling back
        // to the OS temp directory when unavailable.
        let container = path
            .parent()
            .and_then(Path::parent)
            .filter(|p| !p.as_os_str().is_empty());
        let dir = match container.map(make_dir) {
            Some(Ok(dir)) => dir,
            _ => make_dir(&std::env::temp_dir()).map_err(io_error)?,
        };
        let db = dir.join("iptv.sqlite");
        let scratch = Self { dir, db };
        let mut src = File::open(path).map_err(io_error)?;
        let mut dst = private_file(&scratch.db, true)?;
        std::io::copy(&mut src, &mut dst).map_err(io_error)?;
        drop(dst);
        for suffix in ["-wal", "-journal"] {
            match File::open(sibling(path, suffix)) {
                Ok(mut sidecar) => {
                    let mut out = private_file(&sibling(&scratch.db, suffix), true)?;
                    std::io::copy(&mut sidecar, &mut out).map_err(io_error)?;
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(io_error(e)),
            }
        }
        Ok(scratch)
    }
}

#[cfg(not(target_family = "wasm"))]
impl Drop for VerifyScratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
impl Store {
    /// Opens an encrypted database, converting a legacy plaintext file atomically.
    /// The original remains usable if export, validation, or migration fails.
    pub fn open_encrypted(path: impl AsRef<Path>, key: &DatabaseKey) -> Result<Self> {
        crate::files_available()?;
        let path = path.as_ref();
        let lock = private_file(&sibling(path, ".encryption-lock"), false)?;
        lock.lock().map_err(io_error)?;
        let mut header = [0; 16];
        let legacy = match File::open(path) {
            Ok(mut file) => file.read_exact(&mut header).is_ok() && &header == b"SQLite format 3\0",
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
            Err(e) => return Err(io_error(e)),
        };
        let encrypted_marker = sibling(path, ".encrypted");
        if legacy {
            if encrypted_marker.exists() {
                return Err(StoreError::Unavailable(
                    "refusing plaintext database in place of encrypted installation",
                ));
            }
            Self::encrypt_legacy(path, key)?;
        }
        // Create with private permissions before SQLite opens a new file.
        drop(private_file(path, false)?);
        crate::initialize_sqlite()?;
        let conn = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        key.apply(&conn)?;
        let mut store = Self::init(conn, &StoreOptions::default())?;
        store.key = Some(key.clone());
        if !encrypted_marker.exists() {
            private_file(&encrypted_marker, false)?
                .sync_all()
                .map_err(io_error)?;
            #[cfg(unix)]
            if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
                File::open(parent)
                    .and_then(|dir| dir.sync_all())
                    .map_err(io_error)?;
            }
        }
        Ok(store)
    }
    /// Re-verifies positive corruption evidence before moving a library aside.
    /// Wrong keys (`SQLITE_NOTADB`), newer schemas, missing or healthy files,
    /// and I/O or lock errors return `Err` and never establish corruption.
    /// Probes an isolated scratch copy so verification never creates `-wal` or
    /// `-shm` sidecars in the live directory.
    pub fn verify_corrupt_encrypted(path: impl AsRef<Path>, key: &DatabaseKey) -> Result<()> {
        crate::files_available()?;
        #[cfg(target_family = "wasm")]
        {
            let _ = (path, key);
            Err(StoreError::Unavailable(crate::error::LIBRARY_NOT_CORRUPT))
        }
        #[cfg(not(target_family = "wasm"))]
        {
            Self::verify_corrupt_encrypted_native(path.as_ref(), key)
        }
    }
    #[cfg(not(target_family = "wasm"))]
    fn verify_corrupt_encrypted_native(path: &Path, key: &DatabaseKey) -> Result<()> {
        let metadata = match std::fs::symlink_metadata(path) {
            Ok(metadata) => metadata,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err(StoreError::Unavailable(crate::error::LIBRARY_NOT_CORRUPT));
            }
            Err(e) => return Err(io_error(e)),
        };
        if !metadata.file_type().is_file() || metadata.len() == 0 {
            return Err(StoreError::Unavailable(crate::error::LIBRARY_NOT_CORRUPT));
        }
        let mut header = [0; 16];
        let legacy = match File::open(path) {
            Ok(mut file) => file.read_exact(&mut header).is_ok() && &header == b"SQLite format 3\0",
            Err(e) => return Err(io_error(e)),
        };
        if legacy && sibling(path, ".encrypted").exists() {
            return Err(StoreError::Unavailable(
                "refusing plaintext database in place of encrypted installation",
            ));
        }
        let scratch = VerifyScratch::copy_from(path)?;
        crate::initialize_sqlite()?;
        let conn = Connection::open_with_flags(
            &scratch.db,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        let _ = conn.set_db_config(
            rusqlite::config::DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE,
            true,
        );
        if !legacy {
            key.apply(&conn)?;
        }
        conn.busy_timeout(StoreOptions::default().busy_timeout)?;
        conn.pragma_update(None, "trusted_schema", false)?;
        match crate::migrate::current_version(&conn) {
            Err(error) if error.is_corrupt_database() => return Ok(()),
            Err(error) => return Err(error),
            Ok(version) if version > crate::SCHEMA_VERSION => {
                return Err(StoreError::SchemaTooNew {
                    found: version,
                    supported: crate::SCHEMA_VERSION,
                });
            }
            Ok(_) => {}
        }
        let check: std::result::Result<Vec<String>, rusqlite::Error> = conn
            .prepare("PRAGMA integrity_check(1)")
            .and_then(|mut stmt| stmt.query_map([], |r| r.get(0))?.collect());
        match check {
            Ok(rows) if rows.as_slice() != ["ok"] => return Ok(()),
            Ok(_) => {}
            Err(error) => {
                let store_error = StoreError::from(error);
                return if store_error.is_corrupt_database() {
                    Ok(())
                } else {
                    Err(store_error)
                };
            }
        }
        let has_wal =
            std::fs::metadata(sibling(&scratch.db, "-wal")).is_ok_and(|meta| meta.len() > 0);
        if !legacy && !has_wal {
            let mut cipher_check = conn.prepare("PRAGMA cipher_integrity_check")?;
            let mut rows = cipher_check.query([])?;
            if let Some(row) = rows.next()? {
                let detail: String = row.get(0)?;
                let raw = detail.as_bytes();
                let is_cipher_corrupt = raw.starts_with(b"HMAC verification failed")
                    || raw
                        .windows(b"invalid size".len())
                        .any(|part| part == b"invalid size");
                return if is_cipher_corrupt {
                    Ok(())
                } else {
                    Err(StoreError::Unavailable(
                        "encrypted database filesystem operation failed",
                    ))
                };
            }
        }
        Err(StoreError::Unavailable(crate::error::LIBRARY_NOT_CORRUPT))
    }
    /// Opens scratch storage with exactly the live store's encryption policy.
    /// Plaintext is possible only for an explicitly plaintext/test Store.
    ///
    /// A browser store has no files: the stage is a scratch file among its
    /// memory files, named by `path`, gone when its last connection closes.
    /// Every store of the browser build is a browser store.
    pub fn open_staging_connection(&self, path: &Path) -> Result<Connection> {
        #[cfg(target_family = "wasm")]
        {
            let link = self.browser.as_ref().ok_or(StoreError::Unavailable(
                "the browser build stages only through a browser store",
            ))?;
            let conn = link.files().open_scratch(path)?;
            conn.pragma_update(None, "temp_store", "MEMORY")?;
            Ok(conn)
        }
        #[cfg(not(target_family = "wasm"))]
        {
            drop(private_file(path, false)?);
            crate::initialize_sqlite()?;
            let conn = Connection::open(path)?;
            if let Some(key) = &self.key {
                key.apply(&conn)?;
            }
            conn.pragma_update(None, "temp_store", "MEMORY")?;
            Ok(conn)
        }
    }
    /// Attaches a stage for a publication. In the browser the stage must be
    /// one of this store's files, by the file its connection opened, not by
    /// a path another store's files might also hold.
    pub(crate) fn attach_stage(&self, path: &Path, file: Option<&str>, schema: &str) -> Result<()> {
        #[cfg(target_family = "wasm")]
        {
            let owned = self
                .browser
                .as_ref()
                .zip(file)
                .is_some_and(|(link, file)| link.files().owns(file));
            if !owned {
                return Err(StoreError::Unavailable(
                    "the stage is not among the browser store's files",
                ));
            }
        }
        let _ = file;
        self.attach_staging_database(path, schema)
    }
    /// Attaches a scratch database created by this store. SQLCipher must receive
    /// the raw key again: inheriting a main database codec also inherits its salt.
    pub fn attach_staging_database(&self, path: &Path, schema: &str) -> Result<()> {
        if schema.is_empty()
            || !schema
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            return Err(StoreError::Unavailable(
                "invalid scratch database schema name",
            ));
        }
        // ATTACH creates a missing file: a stage made outside this store's
        // memory files would be published as an empty catalog. Browser
        // files are attached by their VFS path.
        #[cfg(target_family = "wasm")]
        let target = self
            .browser
            .as_ref()
            .and_then(|link| link.files().attachable(path))
            .ok_or(StoreError::Unavailable(
                "the stage is not among the browser store's files",
            ))?;
        #[cfg(not(target_family = "wasm"))]
        let target = path
            .to_str()
            .ok_or(StoreError::Unavailable(
                "scratch database path is not UTF-8",
            ))?
            .to_owned();
        let key = self
            .key
            .as_ref()
            .map(DatabaseKey::sql_key)
            .unwrap_or_default();
        self.conn
            .execute(
                &format!("ATTACH DATABASE ?1 AS \"{schema}\" KEY ?2"),
                params![target, &*key],
            )
            .map_err(|_| StoreError::Unavailable("could not attach scratch database"))?;
        Ok(())
    }
    fn encrypt_legacy(path: &Path, key: &DatabaseKey) -> Result<()> {
        let destination = sibling(path, ".encrypting");
        // A prior crash may leave an encrypted, incomplete scratch copy. Never
        // treat it as authoritative: the original path is the commit marker.
        for stale in [
            destination.clone(),
            sibling(&destination, "-wal"),
            sibling(&destination, "-shm"),
            sibling(&destination, "-journal"),
        ] {
            match std::fs::remove_file(stale) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(io_error(e)),
            }
        }
        drop(private_file(&destination, true)?);
        let result = (|| {
            crate::initialize_sqlite()?;
            let original = Connection::open_with_flags(
                path,
                OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
            )?;
            original.busy_timeout(std::time::Duration::from_secs(5))?;
            original.pragma_update(None, "locking_mode", "EXCLUSIVE")?;
            // Checkpoint committed legacy WAL pages before removing its sidecars.
            original.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
            let mode: String =
                original.pragma_update_and_check(None, "journal_mode", "DELETE", |r| r.get(0))?;
            if !mode.eq_ignore_ascii_case("delete") {
                return Err(StoreError::Unavailable("legacy database is in use"));
            }
            original.execute_batch("BEGIN EXCLUSIVE;")?;
            let version: i64 = original.pragma_query_value(None, "user_version", |r| r.get(0))?;
            original
                .execute(
                    "ATTACH DATABASE ?1 AS encrypted KEY ?2",
                    params![
                        destination
                            .to_str()
                            .ok_or(StoreError::Unavailable("database path is not UTF-8"))?,
                        &*key.sql_key()
                    ],
                )
                .map_err(|_| {
                    StoreError::Unavailable("could not attach encrypted migration database")
                })?;
            original.query_row("SELECT sqlcipher_export('encrypted')", [], |_| Ok(()))?;
            original.pragma_update(Some("encrypted"), "user_version", version)?;
            original.execute_batch("COMMIT; DETACH DATABASE encrypted;")?;
            // Run every pending schema migration on the encrypted copy before
            // replacing the legacy database. An unsupported schema keeps the old file.
            crate::initialize_sqlite()?;
            let conn = Connection::open(&destination)?;
            key.apply(&conn)?;
            let checked = Self::init(conn, &StoreOptions::default())?;
            let integrity: String = checked
                .conn
                .query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
            if integrity != "ok" {
                return Err(StoreError::Unavailable(
                    "encrypted database integrity check failed",
                ));
            }
            checked
                .conn
                .execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
            checked.conn.pragma_update(None, "journal_mode", "DELETE")?;
            drop(checked);
            std::fs::OpenOptions::new()
                .write(true)
                .open(&destination)
                .and_then(|file| file.sync_all())
                .map_err(io_error)?;
            #[cfg(windows)]
            drop(original);
            std::fs::rename(&destination, path).map_err(io_error)?;
            #[cfg(unix)]
            if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
                File::open(parent)
                    .and_then(|dir| dir.sync_all())
                    .map_err(io_error)?;
            }
            #[cfg(not(windows))]
            drop(original);
            Ok(())
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(&destination);
        }
        result
    }
}

// Files, keys and child processes: native only.
#[cfg(all(test, not(target_family = "wasm")))]
mod tests {
    use super::*;
    use crate::{SCHEMA_VERSION, migrate};

    fn key() -> DatabaseKey {
        DatabaseKey::from_bytes([0x54; 32])
    }
    fn no_plaintext(path: &Path) {
        let bytes = std::fs::read(path).unwrap();
        assert!(!bytes.starts_with(b"SQLite format 3"));
        assert!(
            !bytes
                .windows(b"synthetic-secret".len())
                .any(|part| part == b"synthetic-secret")
        );
    }
    /// SQLite's first initialization must finish the cipher provider before
    /// another connection can accept a key, including callers using rusqlite
    /// directly (a legacy database or a scratch connection).
    #[test]
    fn concurrent_first_connections_wait_for_cipher_initialization() {
        const CHILD: &str = "IPTV_SQLCIPHER_CONCURRENT_OPEN_CHILD";
        if std::env::var_os(CHILD).is_none() {
            // Other encryption tests may already have initialized the provider.
            // Each child starts with a genuinely cold SQLite/SQLCipher process.
            for _ in 0..4 {
                let output = initialization_support::child(
                    "encryption::tests::concurrent_first_connections_wait_for_cipher_initialization",
                    CHILD,
                    std::time::Duration::from_secs(20),
                )
                .expect("cold cipher initialization child could not complete");
                assert!(
                    output.status.success(),
                    "cold concurrent cipher initialization failed:\n{}\n{}",
                    String::from_utf8_lossy(&output.stdout),
                    String::from_utf8_lossy(&output.stderr)
                );
            }
            return;
        }

        const CONNECTIONS: usize = 16;
        let directory = tempfile::tempdir().unwrap();
        let begin = std::sync::Barrier::new(CONNECTIONS);
        std::thread::scope(|threads| {
            let mut workers = Vec::new();
            for index in 0..CONNECTIONS {
                let begin = &begin;
                let path = directory.path().join(format!("generated-{index}.sqlite"));
                workers.push(threads.spawn(move || {
                    let key = DatabaseKey::from_bytes([0x60 + index as u8; 32]);
                    begin.wait();
                    if index % 2 == 0 {
                        let mut store = Store::open_encrypted(&path, &key).unwrap();
                        store.set_combined_last_channel("synthetic-secret").unwrap();
                        assert_eq!(
                            store.combined_last_channel().unwrap().as_deref(),
                            Some("synthetic-secret")
                        );
                        no_plaintext(&path);
                        no_plaintext(&sibling(&path, "-wal"));
                    } else {
                        let connection = Connection::open_in_memory().unwrap();
                        key.apply(&connection).unwrap();
                        connection
                            .execute_batch(
                                "CREATE TABLE generated(value); INSERT INTO generated VALUES(1);",
                            )
                            .unwrap();
                        let value: i64 = connection
                            .query_row("SELECT value FROM generated", [], |row| row.get(0))
                            .unwrap();
                        assert_eq!(value, 1);
                    }
                }));
            }
            initialization_support::join_terminated(workers);
        });
    }

    #[test]
    fn encrypted_database_and_wal_reject_plaintext_and_wrong_key() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("catalog.sqlite");
        let store = Store::open_encrypted(&path, &key()).unwrap();
        store.conn.execute_batch("CREATE TABLE secret_test(value TEXT); INSERT INTO secret_test VALUES('https://synthetic.invalid/synthetic-secret');").unwrap();
        no_plaintext(&path);
        no_plaintext(&sibling(&path, "-wal"));
        assert!(Store::open(&path).is_err());
        assert!(Store::open_encrypted(&path, &DatabaseKey::from_bytes([0x55; 32])).is_err());
        drop(store);
        let reopened = Store::open_encrypted(&path, &key()).unwrap();
        let value: String = reopened
            .conn
            .query_row("SELECT value FROM secret_test", [], |r| r.get(0))
            .unwrap();
        assert_eq!(value, "https://synthetic.invalid/synthetic-secret");
    }
    #[test]
    fn encrypted_installation_refuses_plaintext_replacement() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("catalog.sqlite");
        let store = Store::open_encrypted(&path, &key()).unwrap();
        drop(store);

        // Replace the encrypted database with a plaintext SQLite database.
        let _ = std::fs::remove_file(&path);
        let plain_conn = Connection::open(&path).unwrap();
        plain_conn
            .execute_batch("CREATE TABLE untrusted(id INTEGER);")
            .unwrap();
        drop(plain_conn);

        // Attempting to reopen as encrypted must refuse the plaintext file.
        let err = Store::open_encrypted(&path, &key()).unwrap_err();
        assert!(matches!(err, StoreError::Unavailable(_)));
        let header = std::fs::read(&path).unwrap();
        assert!(
            header.starts_with(b"SQLite format 3"),
            "file was not adopted or converted"
        );
    }
    #[test]
    fn every_legacy_schema_migrates_without_plaintext_sidecars() {
        let dir = tempfile::tempdir().unwrap();
        for version in 1..=SCHEMA_VERSION {
            let path = dir.path().join(format!("v{version}.sqlite"));
            let mut conn = Connection::open(&path).unwrap();
            conn.pragma_update(None, "journal_mode", "WAL").unwrap();
            // Seeds 1..=24 are written in the names before schema 25 renamed
            // tables (US spelling), so they load into a v24 file that is then
            // upgraded like a user's; newer seeds load after that.
            for seed in 1..=version {
                migrate::migrate_to(&mut conn, version.min(24).max(seed), 0).unwrap();
                let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join(format!("tests/fixtures/data_v{seed}.sql"));
                conn.execute_batch(&std::fs::read_to_string(fixture).unwrap())
                    .unwrap();
            }
            let credentials = |db: &Connection| -> Vec<(i64, String, String)> {
                db.prepare(
                    "SELECT source_id,name,value FROM source_credentials ORDER BY source_id,name",
                )
                .unwrap()
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
                .unwrap()
                .collect::<std::result::Result<_, _>>()
                .unwrap()
            };
            let before = credentials(&conn);
            assert!(!before.is_empty());
            drop(conn);
            let store = Store::open_encrypted(&path, &key()).unwrap();
            assert_eq!(store.schema_version().unwrap(), SCHEMA_VERSION);
            assert_eq!(credentials(&store.conn), before);
            if version >= 26 {
                let prefs = store
                    .guide_group_preferences(crate::SourceId(1), "xt:live-group:1")
                    .unwrap();
                assert!(prefs.favorites_only && prefs.external_player);
                assert_eq!(prefs.epg_offset_minutes, 30);
            }
            if version >= 35 {
                use iptv_core::sports::EventKey;
                assert_eq!(
                    store.sports_reminder_projections().unwrap(),
                    [(
                        EventKey("generated-fixture".into()),
                        EventKey("generated-surviving-fixture".into()),
                    )]
                );
            }
            let bytes = std::fs::read(&path).unwrap();
            assert!(
                !bytes
                    .windows(b"fixture-pass".len())
                    .any(|part| part == b"fixture-pass")
            );
            no_plaintext(&path);
            for suffix in ["-wal", "-journal", ".encrypting"] {
                let side = sibling(&path, suffix);
                if side.exists() {
                    no_plaintext(&side);
                }
            }
        }
    }
    #[test]
    fn newer_legacy_schema_is_not_replaced_on_migration_failure() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("future.sqlite");
        let store = Store::open(&path).unwrap();
        store
            .conn
            .execute(
                "INSERT INTO schema_migrations VALUES(?1, 'future', 0)",
                [SCHEMA_VERSION + 1],
            )
            .unwrap();
        drop(store);
        assert!(Store::open_encrypted(&path, &key()).is_err());
        assert!(
            std::fs::read(&path)
                .unwrap()
                .starts_with(b"SQLite format 3\0")
        );
        assert_eq!(
            migrate::current_version(&Connection::open(&path).unwrap()).unwrap(),
            SCHEMA_VERSION + 1
        );
        assert!(!sibling(&path, ".encrypting").exists());
    }
    #[test]
    fn migration_includes_committed_legacy_wal_pages() {
        let dir = tempfile::tempdir().unwrap();
        let live = dir.path().join("legacy-live.sqlite");
        let path = dir.path().join("legacy-crash.sqlite");
        let source = Store::open(&live).unwrap();
        source.conn.execute_batch("PRAGMA wal_autocheckpoint=0; CREATE TABLE wal_secret(value TEXT); INSERT INTO wal_secret VALUES('synthetic-secret');").unwrap();
        // Simulate an interrupted process by copying a stable main+WAL pair
        // while the source connection remains open (no close checkpoint).
        std::fs::copy(&live, &path).unwrap();
        std::fs::copy(sibling(&live, "-wal"), sibling(&path, "-wal")).unwrap();
        let migrated = Store::open_encrypted(&path, &key()).unwrap();
        let secret: String = migrated
            .conn
            .query_row("SELECT value FROM wal_secret", [], |r| r.get(0))
            .unwrap();
        assert_eq!(secret, "synthetic-secret");
        no_plaintext(&path);
        no_plaintext(&sibling(&path, "-wal"));
    }
    #[test]
    fn encrypted_store_exports_portable_snapshot_and_reencrypts_on_import() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("live.sqlite");
        let archive = dir.path().join("export.sqlite");
        let mut store = Store::open_encrypted(&path, &key()).unwrap();
        store.set_combined_last_channel("synthetic-secret").unwrap();
        store.snapshot_to(&archive).unwrap();
        Store::validate_snapshot(&archive).unwrap();
        assert_eq!(
            Store::open(&archive)
                .unwrap()
                .combined_last_channel()
                .unwrap()
                .as_deref(),
            Some("synthetic-secret")
        );
        let restored =
            Store::open_encrypted(&archive, &DatabaseKey::from_bytes([0x57; 32])).unwrap();
        assert_eq!(
            restored.combined_last_channel().unwrap().as_deref(),
            Some("synthetic-secret")
        );
        no_plaintext(&archive);
    }
    #[test]
    fn encrypted_guide_stage_attaches_with_main_store_key() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_encrypted(dir.path().join("main.sqlite"), &key()).unwrap();
        let mut stage = crate::EpgStage::create_in_store(&store, dir.path()).unwrap();
        stage.flush().unwrap();
        store
            .attach_staging_database(stage.path(), "stage_test")
            .unwrap();
        let count: i64 = store
            .conn
            .query_row("SELECT count(*) FROM stage_test.programs", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 0);
        no_plaintext(stage.path());
        store
            .conn
            .execute("DETACH DATABASE stage_test", [])
            .unwrap();
    }
    #[test]
    fn encrypted_catalog_stage_publishes_through_keyed_attachment() {
        use iptv_import::{CatalogRow, CatalogSink};
        use iptv_providers::model::{M3uSourceConfig, Source, SourceConfig};

        let dir = tempfile::tempdir().unwrap();
        let main = dir.path().join("main.sqlite");
        let mut store = Store::open_encrypted(&main, &key()).unwrap();
        let source = store
            .add_source(&Source {
                name: "Synthetic".into(),
                config: SourceConfig::M3u(M3uSourceConfig {
                    location: iptv_providers::SecretUrl::new("https://synthetic.invalid/list.m3u"),
                    user_agent: None,
                    referrer: None,
                    origin: None,
                }),
            })
            .unwrap();
        let parsed = iptv_providers::m3u::parse_m3u(
            "#EXTM3U\n#EXTINF:-1 group-title=\"Synthetic\",Synthetic channel\nhttps://synthetic.invalid/synthetic-secret.ts\n",
        );
        let channel = parsed.channels.items.into_iter().next().unwrap();
        let mut stage_path = None;
        let mut stage = crate::CatalogStage::create_in_with(dir.path(), |path| {
            stage_path = Some(path.to_owned());
            store.open_staging_connection(path)
        })
        .unwrap();
        for group in parsed.groups {
            stage.push(CatalogRow::Group(group)).unwrap();
        }
        stage.push(CatalogRow::Channel(channel.clone())).unwrap();
        stage.finish().unwrap();
        let stage_path = stage_path.unwrap();
        no_plaintext(&stage_path);
        assert!(
            Connection::open(&stage_path)
                .unwrap()
                .query_row("SELECT count(*) FROM channels", [], |r| r.get::<_, i64>(0))
                .is_err()
        );
        assert_eq!(stage.load_channels().unwrap(), vec![channel.clone()]);
        // Publication must use ATTACH with the live key, not a plaintext connection.
        assert_eq!(
            store.replace_catalog_stage(source, stage).unwrap().channels,
            1
        );
        assert!(!stage_path.exists());
        drop(store);
        let reopened = Store::open_encrypted(&main, &key()).unwrap();
        let rows = reopened
            .load_channels(source, &crate::ChannelQuery::default())
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].channel, channel);
        no_plaintext(&main);
    }
    #[test]
    fn scratch_database_uses_the_same_key() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_encrypted(dir.path().join("main.sqlite"), &key()).unwrap();
        let path = dir.path().join("stage.sqlite");
        let scratch = store.open_staging_connection(&path).unwrap();
        scratch
            .execute_batch(
                "CREATE TABLE secrets(value TEXT); INSERT INTO secrets VALUES('synthetic-secret');",
            )
            .unwrap();
        no_plaintext(&path);
        assert!(
            Connection::open(&path)
                .unwrap()
                .query_row("SELECT count(*) FROM secrets", [], |r| r.get::<_, i64>(0))
                .is_err()
        );
    }
}
