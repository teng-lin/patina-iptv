//! Private, bounded catalog staging. Downloads never hold the live writer lock.
//! A stage is published in one transaction only after the complete import passes.
use crate::{
    CatalogCounts, CatalogReplacement, Result, SourceId, StagePublication, Store, StoreError,
    catalog, codec, sources,
};
use iptv_import::{CatalogRow, CatalogSink, SinkError};
use iptv_providers::model::{Channel, Group, Series, VodItem};
use rusqlite::Connection;
use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicU32, Ordering},
};

const ROWS: usize = 512;
const TEXT: usize = 1 << 20;
const SOURCE: SourceId = SourceId(1);
/// The stage tables a publication copies, in order.
pub(crate) const STAGE_TABLES: &[&str] = &[
    "groups",
    "channels",
    "channel_groups",
    "vod",
    "vod_groups",
    "series",
    "series_groups",
];
#[derive(Default)]
struct Batch {
    groups: Vec<Group>,
    channels: Vec<Channel>,
    vod: Vec<VodItem>,
    series: Vec<Series>,
    bytes: usize,
}
impl Batch {
    fn len(&self) -> usize {
        self.groups.len() + self.channels.len() + self.vod.len() + self.series.len()
    }
}

pub struct CatalogStage {
    pub(crate) path: PathBuf,
    /// The file SQLite opened for it: in the browser, which store's files
    /// it belongs to.
    pub(crate) file: Option<String>,
    conn: Option<Connection>,
    batch: Batch,
    positions: [i64; 4],
    checkpoint: Option<[i64; 4]>,
    pub(crate) ready: bool,
    pub(crate) counts: CatalogCounts,
    pub(crate) provider_progress_at: Option<i64>,
    pub(crate) on_demand_errors: sources::OnDemandErrors,
}
fn invalid(s: &str) -> StoreError {
    StoreError::InvalidData(s.into())
}
fn sink_error(_: StoreError) -> SinkError {
    SinkError("could not write the catalog stage".into())
}
/// The staged channels in playlist order, in the column order
/// `channels::decode` reads: the stage has no overlay columns, so those
/// are constants.
const STAGED_CHANNELS: &str = "SELECT source_id,id,provider_id,name,number,logo,group_ids,stream,\
     epg_id,epg_name,epg_shift_minutes,catch_up,radio,NULL,NULL,0,0,0,NULL,NULL,NULL \
     FROM channels ORDER BY position";

impl CatalogStage {
    /// A plain stage file in `dir`. The browser has no files: there a stage
    /// is made through its store ([`Self::create_in_with`] with
    /// `Store::open_staging_connection`), and this refuses.
    pub fn create_in(dir: impl AsRef<Path>) -> Result<Self> {
        #[cfg(target_family = "wasm")]
        {
            let _ = dir;
            Err(StoreError::Unavailable(
                "the browser build stages through its store (create_in_with)",
            ))
        }
        #[cfg(not(target_family = "wasm"))]
        Self::create_in_with(dir, |path| Ok(Connection::open(path)?))
    }
    /// The connection factory may apply the live store's encryption key.
    pub fn create_in_with(
        dir: impl AsRef<Path>,
        open: impl FnOnce(&Path) -> Result<Connection>,
    ) -> Result<Self> {
        crate::initialize_sqlite()?;
        static NEXT: AtomicU32 = AtomicU32::new(0);
        // The browser has no files to reserve the name with: `open` makes
        // the stage among the store's memory files.
        #[cfg(target_family = "wasm")]
        {
            let path = dir.as_ref().join(format!(
                "catalog-stage-{}.sqlite",
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            open(&path).and_then(|conn| Self::from_connection(path, conn))
        }
        #[cfg(not(target_family = "wasm"))]
        {
            let path = loop {
                let path = dir.as_ref().join(format!(
                    "catalog-stage-{}-{}.sqlite",
                    std::process::id(),
                    NEXT.fetch_add(1, Ordering::Relaxed)
                ));
                let mut options = std::fs::OpenOptions::new();
                options.write(true).create_new(true);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::OpenOptionsExt;
                    options.mode(0o600);
                }
                match options.open(&path) {
                    Ok(file) => {
                        drop(file);
                        break path;
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    Err(_) => return Err(invalid("cannot create catalog stage")),
                }
            };
            let result = open(&path).and_then(|conn| Self::from_connection(path.clone(), conn));
            if result.is_err() {
                let _ = std::fs::remove_file(path);
            }
            result
        }
    }
    /// Call once at startup, before import workers start. A killed process
    /// cannot run Drop; remove its stages and SQLite sidecars here.
    pub fn remove_stale(dir: impl AsRef<Path>) {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                if entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("catalog-stage-")
                {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
        }
    }
    pub fn from_connection(path: PathBuf, conn: Connection) -> Result<Self> {
        conn.pragma_update(None, "foreign_keys", false)?;
        conn.pragma_update(None, "journal_mode", "MEMORY")?;
        conn.pragma_update(None, "synchronous", "OFF")?;
        conn.pragma_update(None, "cache_size", -4096)?;
        // Catalog columns are the original stable schema; no user overlays or
        // search index are needed in the private stage.
        conn.execute_batch(include_str!("../migrations/0001_provider_data.sql"))?;
        conn.execute_batch(
            "ALTER TABLE vod ADD COLUMN episode_numbers TEXT NOT NULL DEFAULT '[]';
             CREATE TABLE provider_progress (
                 kind TEXT NOT NULL,
                 content_id TEXT NOT NULL,
                 position_ms INTEGER NOT NULL,
                 duration_ms INTEGER,
                 completed INTEGER NOT NULL,
                 PRIMARY KEY(kind,content_id)
             ) WITHOUT ROWID",
        )?;
        Ok(Self {
            path,
            file: conn.path().map(str::to_owned),
            conn: Some(conn),
            batch: Batch::default(),
            positions: [0; 4],
            checkpoint: None,
            ready: false,
            counts: CatalogCounts::default(),
            provider_progress_at: None,
            on_demand_errors: Default::default(),
        })
    }
    /// Fence server progress against newer local playback checkpoints.
    pub fn set_provider_progress_time(&mut self, started_at: i64) {
        self.provider_progress_at = Some(started_at);
    }

    /// The movie and series lists this import could not download (kind
    /// only), recorded with its publication in the same transaction.
    pub fn set_on_demand_errors(
        &mut self,
        movies: Option<crate::ImportErrorKind>,
        series: Option<crate::ImportErrorKind>,
    ) {
        self.on_demand_errors = sources::OnDemandErrors { movies, series };
    }
    fn db(&self) -> &Connection {
        self.conn
            .as_ref()
            .expect("stage connection is open until drop")
    }
    fn flush(&mut self) -> Result<()> {
        if self.batch.len() == 0 {
            return Ok(());
        }
        self.db().execute_batch("SAVEPOINT catalog_batch")?;
        let result = (|| {
            catalog::insert_groups(self.db(), SOURCE, &self.batch.groups, self.positions[0])?;
            catalog::insert_channels(self.db(), SOURCE, &self.batch.channels, self.positions[1])?;
            catalog::insert_vod(self.db(), SOURCE, &self.batch.vod, self.positions[2])?;
            catalog::insert_series(self.db(), SOURCE, &self.batch.series, self.positions[3])?;
            Ok(())
        })();
        if result.is_ok() {
            self.db().execute_batch("RELEASE catalog_batch")?;
        } else {
            self.db()
                .execute_batch("ROLLBACK TO catalog_batch; RELEASE catalog_batch")?;
            return result;
        }
        for (position, n) in self.positions.iter_mut().zip([
            self.batch.groups.len(),
            self.batch.channels.len(),
            self.batch.vod.len(),
            self.batch.series.len(),
        ]) {
            *position += n as i64;
        }
        self.batch = Batch::default();
        Ok(())
    }
    fn complete(&mut self) -> Result<()> {
        if self.checkpoint.is_some() {
            return Err(invalid("catalog step is unfinished"));
        }
        self.flush()?;
        let count = |table: &str| -> Result<u32> {
            Ok(self
                .db()
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))?)
        };
        let initial = [
            count("groups")?,
            count("channels")?,
            count("vod")?,
            count("series")?,
        ];
        for (members, kind) in [
            ("channel_groups", "live"),
            ("vod_groups", "movie"),
            ("series_groups", "series"),
        ] {
            self.db().execute_batch(&format!("INSERT OR IGNORE INTO groups(source_id,id,kind,position,name,provider_id,adult)
                SELECT 1,group_id,'{kind}',(SELECT COALESCE(MAX(position),-1) FROM groups)+ROW_NUMBER() OVER(ORDER BY MIN(position),group_id),
                    CASE WHEN instr(group_id,'-group:')>0 THEN 'Category '||substr(group_id,instr(group_id,'-group:')+7) ELSE 'Other' END,
                    CASE WHEN instr(group_id,'-group:')>0 THEN substr(group_id,instr(group_id,'-group:')+7) ELSE NULL END,0
                FROM {members} WHERE group_id NOT IN(SELECT id FROM groups) GROUP BY group_id"))?;
        }
        let attempted: u64 = self.positions.iter().map(|n| *n as u64).sum();
        let unique: u64 = initial.iter().map(|n| u64::from(*n)).sum();
        self.counts = CatalogCounts {
            groups: count("groups")?,
            channels: initial[1],
            vod: initial[2],
            series: initial[3],
            duplicates: attempted.saturating_sub(unique).min(u64::from(u32::MAX)) as u32,
        };
        self.ready = true;
        Ok(())
    }
    pub fn counts(&self) -> CatalogCounts {
        self.counts
    }
    pub fn load_channels(&self) -> Result<Vec<Channel>> {
        if !self.ready {
            return Err(invalid("catalog stage is not complete"));
        }
        let mut stmt = self.db().prepare(STAGED_CHANNELS)?;
        let mut rows = stmt.query([])?;
        let mut out = Vec::new();
        while let Some(row) = rows.next()? {
            out.push(crate::channels::decode(row)?.channel);
        }
        Ok(out)
    }
    pub fn load_groups(&self) -> Result<Vec<Group>> {
        let mut stmt = self
            .db()
            .prepare("SELECT id,kind,name,provider_id,adult FROM groups ORDER BY position")?;
        let mut rows = stmt.query([])?;
        let mut out = Vec::new();
        while let Some(r) = rows.next()? {
            out.push(Group {
                id: iptv_providers::GroupId::from_stored(r.get::<_, String>(0)?),
                kind: codec::content_kind_from(&r.get::<_, String>(1)?)?,
                name: r.get(2)?,
                provider_id: r.get(3)?,
                adult: r.get(4)?,
            });
        }
        Ok(out)
    }
}
impl CatalogSink for CatalogStage {
    fn begin_step(&mut self) -> std::result::Result<(), SinkError> {
        if self.checkpoint.is_some() || self.ready {
            return Err(SinkError("invalid catalog stage state".into()));
        }
        self.flush().map_err(sink_error)?;
        self.db()
            .execute_batch("SAVEPOINT catalog_step")
            .map_err(|_| SinkError("could not begin catalog step".into()))?;
        self.checkpoint = Some(self.positions);
        Ok(())
    }
    fn push(&mut self, row: CatalogRow) -> std::result::Result<(), SinkError> {
        if self.ready {
            return Err(SinkError("catalog stage is already complete".into()));
        }
        let bytes = match &row {
            CatalogRow::Group(v) => {
                v.id.as_str().len() + v.name.len() + v.provider_id.as_ref().map_or(0, String::len)
            }
            CatalogRow::Channel(v) => {
                v.id.as_str().len()
                    + v.name.len()
                    + codec::stream_to_json(&v.stream).len()
                    + v.groups.iter().map(|g| g.as_str().len()).sum::<usize>()
                    + v.logo.as_ref().map_or(0, String::len)
                    + v.epg_id.as_ref().map_or(0, String::len)
                    + v.epg_name.as_ref().map_or(0, String::len)
                    + v.catch_up
                        .as_ref()
                        .map_or(0, |c| codec::catch_up_to_json(c).len())
            }
            CatalogRow::Vod(v) => {
                v.name.len()
                    + codec::stream_to_json(&v.stream).len()
                    + v.groups.iter().map(|g| g.as_str().len()).sum::<usize>()
                    + v.plot.as_ref().map_or(0, String::len)
                    + v.poster.as_ref().map_or(0, String::len)
            }
            CatalogRow::Series(v) => {
                v.name.len()
                    + v.groups.iter().map(|g| g.as_str().len()).sum::<usize>()
                    + v.plot.as_ref().map_or(0, String::len)
                    + v.poster.as_ref().map_or(0, String::len)
            }
        };
        self.batch.bytes = self.batch.bytes.saturating_add(bytes);
        match row {
            CatalogRow::Group(v) => self.batch.groups.push(v),
            CatalogRow::Channel(v) => self.batch.channels.push(v),
            CatalogRow::Vod(v) => self.batch.vod.push(v),
            CatalogRow::Series(v) => self.batch.series.push(v),
        }
        if self.batch.len() >= ROWS || self.batch.bytes >= TEXT {
            self.flush().map_err(sink_error)?;
        }
        Ok(())
    }
    fn end_step(&mut self, success: bool) -> std::result::Result<(), SinkError> {
        let checkpoint = self
            .checkpoint
            .ok_or_else(|| SinkError("no active catalog step".into()))?;
        if success {
            self.flush().map_err(sink_error)?;
        } else {
            self.batch = Batch::default();
            self.positions = checkpoint;
            self.db()
                .execute_batch("ROLLBACK TO catalog_step")
                .map_err(|_| SinkError("could not roll back catalog step".into()))?;
        }
        self.db()
            .execute_batch("RELEASE catalog_step")
            .map_err(|_| SinkError("could not finish catalog step".into()))?;
        self.checkpoint = None;
        Ok(())
    }
    fn provider_progress(
        &mut self,
        kind: iptv_core::vod::Kind,
        id: &iptv_providers::ContentId,
        progress: iptv_core::vod::Progress,
    ) -> std::result::Result<(), SinkError> {
        let cap = |ms: u64| ms.min(i64::MAX as u64) as i64;
        self.db()
            .execute(
                "INSERT OR REPLACE INTO provider_progress VALUES (?1,?2,?3,?4,?5)",
                rusqlite::params![
                    kind.name(),
                    id.as_str(),
                    cap(progress.position_ms),
                    progress.duration_ms.map(cap),
                    progress.completed
                ],
            )
            .map_err(|error| sink_error(error.into()))?;
        Ok(())
    }

    fn finish(&mut self) -> std::result::Result<(), SinkError> {
        self.complete().map_err(sink_error)
    }
}
impl Drop for CatalogStage {
    fn drop(&mut self) {
        drop(self.conn.take());
        let _ = std::fs::remove_file(&self.path);
        for suffix in ["-journal", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", self.path.display()));
        }
    }
}

impl Store {
    /// Atomically publish a completed private stage, preserving all overlays.
    pub fn replace_catalog_stage(
        &mut self,
        source: SourceId,
        stage: CatalogStage,
    ) -> Result<CatalogCounts> {
        CatalogReplacement::from_stage(self, source, stage, StagePublication::new())?
            .finish()
            .map(|published| published.counts)
    }

    /// Publish edited source details, guide sources and catalog in one commit.
    /// A failed publication preserves all three, including saved credentials.
    pub fn publish_catalog_stage(
        &mut self,
        source: SourceId,
        stage: CatalogStage,
        details: Option<&iptv_providers::model::Source>,
        guides: &[crate::GuideSource],
    ) -> Result<CatalogCounts> {
        let mut publication = StagePublication::new().guides(guides.to_vec());
        if let Some(details) = details {
            publication = publication.details(details.clone());
        }
        CatalogReplacement::from_stage(self, source, stage, publication)?
            .finish()
            .map(|published| published.counts)
    }

    /// Replan guide identities under the same write reservation as catalog publication.
    /// `initial` seeds only uninitialized guide state: no configured rows and no
    /// reserved feed identities. Otherwise current rows and reservations win,
    /// including a list cleared after earlier edits.
    pub fn publish_catalog_stage_with_provider_guides(
        &mut self,
        source: SourceId,
        stage: CatalogStage,
        details: Option<&iptv_providers::model::Source>,
        urls: &[iptv_providers::SecretUrl],
        initial: Option<&[crate::GuideSource]>,
    ) -> Result<(CatalogCounts, Vec<crate::GuideSource>)> {
        let mut publication =
            StagePublication::new().provider_guides(urls.to_vec(), initial.map(<[_]>::to_vec));
        if let Some(details) = details {
            publication = publication.details(details.clone());
        }
        CatalogReplacement::from_stage(self, source, stage, publication)?
            .finish()
            .map(|published| (published.counts, published.guides.unwrap_or_default()))
    }
}
