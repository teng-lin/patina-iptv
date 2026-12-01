//! Typed favorites and watch-history persistence.

use super::{Services, Store, StoreError};
use iptv_core::favorites::RECENT_LIMIT;
use iptv_library::SourceId;
use iptv_providers::{ContentId, model::ContentKind};
use std::future::Future;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

pub(crate) const UNSAVED_EDITS: StoreError =
    StoreError::Unavailable("recent favorite edits are not saved");

/// Keeps a write counted in the unsaved-edit counter until it ran or was dropped.
pub(crate) struct Counted(Arc<AtomicUsize>);

impl Counted {
    pub(crate) fn new(unsaved: Arc<AtomicUsize>) -> Self {
        unsaved.fetch_add(1, Ordering::AcqRel);
        Self(unsaved)
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

#[derive(Clone)]
pub(crate) enum FavoriteWrite {
    ClearHistory,
    Watched {
        source: SourceId,
        key: String,
        at: i64,
    },
    WatchTime {
        source: SourceId,
        key: String,
        elapsed_ms: u64,
    },
}

pub(crate) struct SourceData {
    pub has_vod: bool,
    pub any_vod: Option<bool>,
    pub recent: Vec<String>,
    pub uids: Vec<(SourceId, String)>,
}

pub(crate) struct CombinedData {
    pub sources: Vec<SourceId>,
    pub recent: Vec<(SourceId, String)>,
    pub has_vod: Option<bool>,
    pub uids: Vec<(SourceId, String)>,
}

/// A favorite edit, as the store applies it ([`Store::apply_favorite_ops`]):
/// each names its playlist by id and, when known, by uid, so an edit made
/// for a deleted playlist never reaches a new one given its id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum FavoriteOp {
    /// Adds a favorite at the end of the one list, or removes it.
    Set {
        source: SourceId,
        uid: Option<String>,
        channel: String,
        on: bool,
    },
    /// Place assignment: the named favorites take, in this order, the
    /// places they hold now; every other keeps its own.
    Place {
        view: Vec<(SourceId, Option<String>, String)>,
    },
}

impl FavoriteOp {
    fn stored(self) -> iptv_store_sqlite::FavoriteOp {
        match self {
            FavoriteOp::Set {
                source,
                uid,
                channel,
                on,
            } => iptv_store_sqlite::FavoriteOp::Set {
                source,
                uid,
                channel,
                on,
            },
            FavoriteOp::Place { view } => iptv_store_sqlite::FavoriteOp::Place { view },
        }
    }
}

/// A favorite: its playlist and the channel's stored id.
pub(crate) type FavoriteKey = (SourceId, String);

/// Favorite edits waiting for the store's writer lane, in the order made.
#[derive(Default)]
pub(crate) struct OpQueue {
    pub ops: std::collections::VecDeque<(u64, FavoriteOp)>,
    /// A drain is queued on the writer lane and has not taken the edits yet.
    pub draining: bool,
}

/// What became of the favorite edits a drain took.
pub(crate) enum Settled {
    /// Every edit up to `through` is committed. `skipped` names the
    /// playlists whose edits were no-ops because the playlist is gone or
    /// its uid differs.
    Committed {
        through: u64,
        skipped: Vec<SourceId>,
    },
    /// The edits up to `through` that were not committed are dropped.
    /// `snapshot` is the saved list read right after, on the same lane,
    /// so nothing queued later had committed: `None` if it could not be read.
    Failed {
        through: u64,
        snapshot: Option<Vec<FavoriteKey>>,
    },
}

/// The favorites list and the playlists' uids, read on the writer lane.
pub(crate) struct Loaded {
    pub favorites: Vec<FavoriteKey>,
    pub uids: Vec<(SourceId, String)>,
}

const BUSY_RETRIES: u32 = 4;

pub(crate) struct FavoritesRepo {
    pub(super) services: Services,
}

fn source_has_vod(store: &Store, source: SourceId) -> Result<bool, StoreError> {
    let counts = store.import_status(source)?.counts;
    Ok(counts.vod > 0 || counts.series > 0)
}

fn any_enabled_vod(store: &Store) -> Result<bool, StoreError> {
    for source in store.sources()? {
        if store.source_policy(source.id)?.enabled && source_has_vod(store, source.id)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn persist(store: &mut Store, write: FavoriteWrite) -> Result<(), StoreError> {
    match write {
        FavoriteWrite::ClearHistory => store.clear_history(None).map(|_| ()),
        FavoriteWrite::WatchTime {
            source,
            key,
            elapsed_ms,
        } => store.add_channel_watch_time(source, &ContentId::from_stored(key), elapsed_ms),
        FavoriteWrite::Watched { source, key, at } => store.record_watch(
            source,
            &ContentId::from_stored(key),
            ContentKind::Live,
            at,
            None,
        ),
    }
}

impl FavoritesRepo {
    async fn read<R: Send + 'static>(
        &self,
        after_writes: bool,
        load: impl FnOnce(&Store) -> Result<R, StoreError> + Send + 'static,
    ) -> Result<R, StoreError> {
        if after_writes {
            self.services.call(move |store| load(store)).await
        } else {
            self.services.read(load).await
        }
    }

    pub(crate) async fn source_data(
        self,
        source: SourceId,
        after_writes: bool,
    ) -> Result<SourceData, StoreError> {
        self.read(after_writes, move |store| {
            let has_vod = source_has_vod(store, source).unwrap_or(false);
            let any_vod = if has_vod {
                Some(true)
            } else {
                any_enabled_vod(store).ok()
            };
            Ok(SourceData {
                has_vod,
                any_vod,
                uids: store.source_uids()?,
                recent: store
                    .recent(Some(source), Some(ContentKind::Live), RECENT_LIMIT as u32)?
                    .into_iter()
                    .map(|row| row.item_id.as_str().to_owned())
                    .collect(),
            })
        })
        .await
    }

    pub(crate) async fn combined_data(
        self,
        after_writes: bool,
    ) -> Result<CombinedData, StoreError> {
        self.read(after_writes, |store| {
            let mut sources = Vec::new();
            let mut has_vod = false;
            let mut availability_known = true;
            for source in store.sources()? {
                if store.source_policy(source.id)?.enabled {
                    sources.push(source.id);
                    match source_has_vod(store, source.id) {
                        Ok(available) => has_vod |= available,
                        Err(_) => availability_known = false,
                    }
                }
            }
            let recent = store
                .recent(None, Some(ContentKind::Live), RECENT_LIMIT as u32)?
                .into_iter()
                .map(|row| (row.source_id, row.item_id.as_str().to_owned()))
                .collect();
            Ok(CombinedData {
                sources,
                uids: store.source_uids()?,
                recent,
                has_vod: (has_vod || availability_known).then_some(has_vod),
            })
        })
        .await
    }

    pub(crate) fn any_enabled_vod(self) -> impl Future<Output = Result<bool, StoreError>> + use<> {
        self.services.read(any_enabled_vod)
    }

    pub(crate) fn enqueue_write(
        self,
        write: FavoriteWrite,
        on_result: impl FnOnce(&Result<(), StoreError>) + Send + 'static,
    ) {
        drop(self.services.call(move |store| {
            let result = persist(store, write);
            on_result(&result);
            result
        }));
    }

    /// Reads the whole favorites list on the writer lane, after every
    /// write queued before it.
    pub(crate) fn load(self) -> impl Future<Output = Result<Loaded, StoreError>> + use<> {
        self.services.call(|store| {
            Ok(Loaded {
                favorites: store.all_favorites()?,
                uids: store.source_uids()?,
            })
        })
    }

    /// Commits the favorite edits queued when it runs, in one transaction.
    /// Contention is retried a few times; any other failure drops the
    /// edits, and the saved list is read back at once on the same lane.
    pub(crate) fn drain(
        self,
        queue: Arc<std::sync::Mutex<OpQueue>>,
    ) -> impl Future<Output = Result<Option<Settled>, StoreError>> + use<> {
        self.services.call(move |store| {
            let taken: Vec<_> = {
                let mut queue = queue.lock().unwrap_or_else(|e| e.into_inner());
                queue.draining = false;
                queue.ops.drain(..).collect()
            };
            let Some(&(through, _)) = taken.last() else {
                return Ok(None);
            };
            let ops: Vec<iptv_store_sqlite::FavoriteOp> =
                taken.into_iter().map(|(_, op)| op.stored()).collect();
            let mut attempt = 0;
            loop {
                match store.apply_favorite_ops(&ops) {
                    Ok(skipped) => return Ok(Some(Settled::Committed { through, skipped })),
                    Err(error) if error.retryable_write() && attempt < BUSY_RETRIES => {
                        attempt += 1;
                        #[cfg(not(target_family = "wasm"))]
                        std::thread::sleep(std::time::Duration::from_millis(25 << attempt));
                    }
                    Err(error) => {
                        log::warn!("iptv favorites: could not save ({error})");
                        let snapshot = store.all_favorites().ok();
                        return Ok(Some(Settled::Failed { through, snapshot }));
                    }
                }
            }
        })
    }

    /// The favorites of `sources` missing from each one's last successful
    /// import, on the writer lane after the edits queued before it. A
    /// playlist that has never imported successfully has none.
    pub(crate) fn missing(
        self,
        sources: Vec<SourceId>,
    ) -> impl Future<Output = Result<Vec<FavoriteKey>, StoreError>> + use<> {
        self.services.call(move |store| {
            let mut settled = Vec::with_capacity(sources.len());
            for source in sources {
                match store.import_status(source) {
                    Ok(status) if status.last_success_at.is_some() => settled.push(source),
                    Ok(_) | Err(StoreError::SourceNotFound(_)) => {}
                    Err(error) => return Err(error),
                }
            }
            store.missing_favorites(&settled)
        })
    }

    pub(crate) fn persist_blocking(&self, write: FavoriteWrite) -> Result<(), StoreError> {
        self.services.blocking(move |store| persist(store, write))
    }
}
