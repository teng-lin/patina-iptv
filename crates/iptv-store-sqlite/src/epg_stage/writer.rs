//! The stage's writer: it owns the stage connection and writes the batches
//! the import sends, and settles a feed's channels when asked. Natively it
//! runs on its own thread (so parsing and SQLite overlap); in the browser,
//! which has one thread, the import's own calls run it in place.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;

use iptv_epg::{Broadcast, IngestReport, ProgramData, ScheduleRules, Settled, UnixTime};
use rusqlite::{Connection, params};

use super::StagedChannel;
use crate::epg::{
    PROGRAM_EXPLICIT_END, PROGRAM_LIVE, PROGRAM_NEW, PROGRAM_OVERLAP_TRIMMED,
    PROGRAM_PREVIOUSLY_SHOWN,
};
use crate::error::{Result, StoreError};

/// A missing stop, as stored (sorts below every real stop).
const NO_STOP: i64 = i64::MIN;

/// Same start as a staged row: the longer one stays (equal: the first).
const UPSERT: &str = "
    INSERT INTO programs (ch, start, stop, title, sub_title, category, icon, rating,
        catchup_id, season, episode, description, flags)
    VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
    ON CONFLICT (ch, start) DO UPDATE SET stop = excluded.stop, title = excluded.title,
        sub_title = excluded.sub_title, category = excluded.category, icon = excluded.icon,
        rating = excluded.rating, catchup_id = excluded.catchup_id, season = excluded.season,
        episode = excluded.episode, description = excluded.description, flags = excluded.flags
    WHERE excluded.stop > programs.stop";

/// Text fields of a staged row, in [`Batch`] order.
const TEXTS: usize = 7;

/// One staged program; texts are spans of [`Batch::text`].
struct Row {
    ch: i64,
    start: UnixTime,
    stop: i64,
    season: Option<u16>,
    episode: Option<u16>,
    broadcast: Broadcast,
    /// title, sub-title, category, icon, rating, catch-up id, description.
    text: [Option<(u32, u32)>; TEXTS],
}

/// Programs on their way to the writer: one string buffer for all
/// their texts.
#[derive(Default)]
pub(super) struct Batch {
    text: String,
    rows: Vec<Row>,
}

impl Batch {
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn text_bytes(&self) -> usize {
        self.text.len()
    }

    /// Adds `p` (already [`ProgramData::as_stored`]) for stage channel
    /// `ch`.
    pub fn push(&mut self, ch: i64, p: &ProgramData<'_>) {
        let mut span = |t: Option<&str>| {
            t.map(|t| {
                let at = self.text.len() as u32;
                self.text.push_str(t);
                (at, t.len() as u32)
            })
        };
        let text = [
            span(Some(p.title)),
            span(p.sub_title),
            span(p.category),
            span(p.icon),
            span(p.rating),
            span(p.catchup_id),
            span(p.desc),
        ];
        self.rows.push(Row {
            ch,
            start: p.start,
            stop: p.stop.unwrap_or(NO_STOP),
            season: p.season,
            episode: p.episode,
            broadcast: p.broadcast,
            text,
        });
    }

    fn text(&self, row: &Row, i: usize) -> Option<&str> {
        row.text[i].map(|(at, len)| &self.text[at as usize..(at + len) as usize])
    }
}

/// A feed's staged channels: (EPG id, stage channel id, programs
/// admitted).
pub(super) type FeedChannels = Vec<(Box<str>, i64, u64)>;

/// What a settled feed left: its channels and the counters of settling.
pub(super) type SettledFeed = (HashMap<Box<str>, StagedChannel>, IngestReport);

pub(super) enum Cmd {
    Write(Batch),
    Settle {
        channels: FeedChannels,
        rules: ScheduleRules,
        reply: Sender<Result<SettledFeed>>,
    },
    /// Deletes stage channels `first..end`.
    Delete {
        first: i64,
        end: i64,
        reply: Sender<Result<()>>,
    },
    /// Answers once everything sent before is written.
    Sync(Sender<Result<()>>),
}

/// The writer's state: its connection and the first error of a failed
/// write. After a failed write it sets `failed`, writes nothing more and
/// answers the next request with the error.
pub(super) struct Writer {
    conn: Connection,
    failed: Arc<AtomicBool>,
    error: Option<StoreError>,
}

impl Writer {
    pub fn new(conn: Connection, failed: Arc<AtomicBool>) -> Self {
        Self {
            conn,
            failed,
            error: None,
        }
    }

    fn fail(&mut self, e: StoreError) {
        self.failed.store(true, Ordering::Relaxed);
        self.error.get_or_insert(e);
    }

    fn take(&mut self) -> Result<()> {
        match self.error.take() {
            Some(e) => Err(e),
            None if self.failed.load(Ordering::Relaxed) => {
                Err(StoreError::InvalidData("guide stage failed earlier".into()))
            }
            None => Ok(()),
        }
    }

    /// Carries out one command, on whichever thread owns the writer.
    pub fn handle(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::Write(batch) => {
                if !self.failed.load(Ordering::Relaxed)
                    && let Err(e) = write(&self.conn, &batch)
                {
                    self.fail(e);
                }
            }
            Cmd::Settle {
                channels,
                rules,
                reply,
            } => {
                let r = self
                    .take()
                    .and_then(|()| settle(&self.conn, channels, rules));
                if r.is_err() {
                    self.failed.store(true, Ordering::Relaxed);
                }
                let _ = reply.send(r);
            }
            Cmd::Delete { first, end, reply } => {
                let r = self.take().and_then(|()| {
                    self.conn.execute(
                        "DELETE FROM programs WHERE ch >= ?1 AND ch < ?2",
                        params![first, end],
                    )?;
                    Ok(())
                });
                let _ = reply.send(r);
            }
            Cmd::Sync(reply) => {
                let _ = reply.send(self.take());
            }
        }
    }
}

/// The writer thread's loop; ends when the stage is dropped.
#[cfg(not(target_family = "wasm"))]
pub(super) fn run(mut writer: Writer, rx: std::sync::mpsc::Receiver<Cmd>) {
    for cmd in rx {
        writer.handle(cmd);
    }
}

/// One transaction per batch. Never ROLLBACK: without a journal it is
/// undefined.
fn write(conn: &Connection, batch: &Batch) -> Result<()> {
    conn.execute_batch("BEGIN")?;
    let written = (|| {
        let mut upsert = conn.prepare_cached(UPSERT)?;
        for r in &batch.rows {
            let t = |i| batch.text(r, i);
            let broadcast = match r.broadcast {
                Broadcast::Unknown => 0,
                Broadcast::Live => PROGRAM_LIVE,
                Broadcast::PreviouslyShown => PROGRAM_PREVIOUSLY_SHOWN,
                Broadcast::New => PROGRAM_NEW,
            };
            let explicit_end = if r.stop == NO_STOP {
                0
            } else {
                PROGRAM_EXPLICIT_END
            };
            upsert.execute(params![
                r.ch,
                r.start,
                r.stop,
                t(0).unwrap_or_default(),
                t(1),
                t(2),
                t(3),
                t(4),
                t(5),
                r.season,
                r.episode,
                t(6),
                broadcast | explicit_end,
            ])?;
        }
        Ok(())
    })();
    conn.execute_batch("COMMIT")?;
    written
}

/// Settles every channel of a feed (module docs of `epg_stage`).
fn settle(conn: &Connection, channels: FeedChannels, rules: ScheduleRules) -> Result<SettledFeed> {
    let mut report = IngestReport::default();
    let mut staged = HashMap::with_capacity(channels.len());
    let mut rows: Vec<(UnixTime, Option<UnixTime>)> = Vec::new();
    let mut changes = Vec::new();
    conn.execute_batch("BEGIN")?;
    let settled = (|| {
        let mut select =
            conn.prepare_cached("SELECT start, stop FROM programs WHERE ch = ?1 ORDER BY start")?;
        // Inference and overlap trimming both change the broadcaster's end.
        let mut update = conn.prepare_cached(
            "UPDATE programs SET stop = ?3, flags = (flags & ~?4) | ?5 WHERE ch = ?1 AND start = ?2",
        )?;
        let mut delete =
            conn.prepare_cached("DELETE FROM programs WHERE ch = ?1 AND start = ?2")?;
        for (epg_id, ch, admitted) in channels {
            rows.clear();
            let mut q = select.query([ch])?;
            while let Some(r) = q.next()? {
                let stop: i64 = r.get(1)?;
                rows.push((r.get(0)?, (stop != NO_STOP).then_some(stop)));
            }
            drop(q);
            report.dropped_duplicate += admitted.saturating_sub(rows.len() as u64);
            changes.clear();
            let (mut kept, mut last_stop) = (0, None);
            rules.settle(&rows, &mut report, |i, fate| match fate {
                Settled::Keep { stop } => {
                    kept += 1;
                    last_stop = Some(stop);
                    if rows[i].1 != Some(stop) {
                        let trimmed = rows[i].1.is_some();
                        changes.push((rows[i].0, Some((stop, trimmed))));
                    }
                }
                _ => changes.push((rows[i].0, None)),
            });
            for &(start, stop) in &changes {
                match stop {
                    Some((stop, trimmed)) => update.execute(params![
                        ch,
                        start,
                        stop,
                        PROGRAM_EXPLICIT_END,
                        if trimmed { PROGRAM_OVERLAP_TRIMMED } else { 0 },
                    ])?,
                    None => delete.execute(params![ch, start])?,
                };
            }
            let channel = StagedChannel {
                id: ch,
                kept,
                last_stop,
                described: false,
            };
            staged.insert(epg_id, channel);
        }
        Ok(())
    })();
    conn.execute_batch("COMMIT")?;
    settled.map(|()| (staged, report))
}
