//! Read-only movies, shows and recordings for a plugin page, whatever page
//! the viewer has open. It never moves another page's focus or selection.
//! Its only command on content is an explicit resume, which the host's own
//! playback service admits.
//!
//! A title is listed only while the parental policy allows it and nothing
//! blocks it. An unlocked title stays out: a grant to watch it once is not
//! leave to name it to a plugin. Playlist names, content identities, artwork
//! links and watch progress never leave this module. Names pass the filter of
//! the channel catalog, so a plugin learns no more here than there.
//!
//! The runtime holds one cancel token for every catalog read in the app, so a
//! read here would fail the visible library's own read. This service reads
//! only while no window has the library open, one read at a time, and not at
//! all without a plugin that asked for it.

use std::rc::Rc;

use iptv_core::guide::Listing;
use iptv_core::parental::Target;
use iptv_core::recording::{Job, JobId, Status};
use iptv_core::vod::{Card, Key, Kind};
use nsh_core::prelude::*;

use super::catalog::{public, title};
use super::session::{Panel, Sessions, Stamp};
use crate::kit::listing_labels::{self, ScorePrivacy};
use crate::stores::ports::{BoxFuture, TaskPort};

/// Titles read at first and added by each "more".
const PAGE: u32 = 80;
/// The most titles one section reads, however often "more" is sent.
const MOST: u32 = 800;

/// An enabled playlist and its incarnation. A reused id is another playlist.
pub(crate) type Playlist = (i64, String);
pub(crate) type Titles = Result<(Vec<Card>, bool), ()>;

pub(crate) trait MediaPort {
    /// Allowed by the policy now, and not blocked, unlocked or not.
    fn listed(&self, target: &Target) -> bool;
    /// Changes with every block, policy change, grant and lock.
    fn access_revision(&self) -> (u64, u64, u64);
    /// Reads the groups and blocks of all content again.
    fn refresh(&self) -> BoxFuture<Result<(), ()>>;
    /// Playlists in use. Empty when they cannot be read.
    fn playlists(&self) -> Vec<Playlist>;
    /// The catalog from its top, holding at least `at_least` titles if it has
    /// them. Cancels any other catalog read.
    fn titles(&self, kind: Kind, at_least: u32) -> BoxFuture<Titles>;
    /// The wait between two looks at [`Self::access_revision`].
    fn pause(&self) -> BoxFuture<()>;
}

/// The data and library versions.
type Lineup = (u64, u64);
type PlayMedia = Rc<dyn Fn(Media, Box<dyn Fn() -> bool>)>;

/// Tracked facts of the window that hosts the service.
#[derive(Clone)]
pub(crate) struct Window {
    /// A mounted plugin asked for the service and nothing protective covers it.
    pub(crate) wanted: Rc<dyn Fn() -> bool>,
    /// Moves when a playlist or its catalog changes, as in the channel catalog.
    /// An import moves its two parts one after the other.
    pub(crate) lineup: Rc<dyn Fn() -> Lineup>,
    /// Moves when a setting changes, such as a playlist's use.
    pub(crate) settings: Rc<dyn Fn() -> u64>,
    /// The recordings library, or `None` where there is none.
    pub(crate) recordings: Rc<dyn Fn() -> Option<Vec<Job>>>,
    /// Whether scores are hidden in this window.
    pub(crate) privacy: Rc<dyn Fn() -> ScorePrivacy>,
    /// Whether the host's playback would take this now.
    pub(crate) can_play: Rc<dyn Fn(&Media) -> bool>,
    /// Plays from the saved place, if any. Asks the last argument again after
    /// every wait.
    pub(crate) play: PlayMedia,
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct MediaTitle {
    pub title: String,
    pub year: Option<u32>,
    pub rating_x10: Option<u32>,
    pub duration_secs: Option<u32>,
    /// Plays a movie. Always zero for a show, which needs an episode.
    pub resume: u32,
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct MediaSection {
    /// `loading`, `ready` or `unavailable`.
    pub state: String,
    pub items: Vec<MediaTitle>,
    /// Zero without more titles.
    pub more: u32,
    /// Zero unless the last read failed.
    pub retry: u32,
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct MediaRecording {
    pub title: String,
    pub channel: String,
    pub start_unix: f64,
    pub end_unix: f64,
    pub status: String,
    /// Plays the recording. Zero while it cannot be played.
    pub resume: u32,
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct MediaRecordings {
    /// `ready` or `unavailable`.
    pub state: String,
    pub items: Vec<MediaRecording>,
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct MediaCatalogFrame {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    /// False in the empty frame of a service that is off.
    pub visible: bool,
    pub movies: MediaSection,
    pub shows: MediaSection,
    pub recordings: MediaRecordings,
}

#[derive(JsObject)]
pub struct MediaCatalogCommand {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub action: u32,
}

/// What an offer stands for. Host only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Media {
    Movie(Key),
    Show(Key),
    /// With what its block is judged by.
    Recording(JobId, Target),
}

impl Media {
    fn title(key: &Key) -> Self {
        match key.kind {
            Kind::Movie => Self::Movie(key.clone()),
            Kind::Series | Kind::Episode => Self::Show(key.clone()),
        }
    }
}

/// A listed row's private identity: the content, whose block applies to it,
/// and the playlist it was read from.
#[derive(Clone, Debug, PartialEq)]
struct Row {
    media: Media,
    target: Target,
    playlist: Playlist,
}

/// What a read answered for. Another one is due when any of it moves.
#[derive(Clone, Debug, PartialEq)]
struct Need {
    lineup: Option<Lineup>,
    playlists: Vec<Playlist>,
    at_least: u32,
}

#[derive(Clone, PartialEq)]
struct Shelf {
    rows: Vec<(Card, String)>,
    /// The lineup the rows were read from. Under another one a title may have
    /// gone or moved to a blocked category, so none of them is listed.
    lineup: Option<Lineup>,
    more: bool,
    failed: bool,
    at_least: u32,
    answered: Option<Need>,
}

impl Default for Shelf {
    fn default() -> Self {
        Self {
            rows: Vec::new(),
            lineup: None,
            more: false,
            failed: false,
            at_least: PAGE,
            answered: None,
        }
    }
}

struct Deps {
    port: Rc<dyn MediaPort>,
    tasks: Rc<dyn TaskPort>,
    window: Window,
}

#[derive(Clone, Copy)]
pub(crate) struct Model {
    owner: Owner,
    deps: Stored<Rc<Deps>>,
    movies: Signal<Shelf>,
    shows: Signal<Shelf>,
    playlists: Signal<Vec<Playlist>>,
    access: Signal<(u64, u64, u64)>,
    reading: Signal<bool>,
    /// The lineup whose groups and blocks have been read since it arrived. A
    /// recording is judged by its channel, and the channel of a blocked group
    /// counts as allowed until then. Titles need no such wait: the read that
    /// brings them also reads their groups and blocks.
    checked: Signal<Option<Lineup>>,
    checking: Signal<bool>,
    /// Times a library opened: a read that spans one may have been canceled.
    opened: Stored<u64>,
    /// Counts each time the service is asked for or let go. The access watch
    /// and a play in progress belong to one count.
    grant: Stored<u64>,
}

/// Every window's library, as its catalog reads share one cancel token.
#[derive(Clone, Default, PartialEq)]
struct Libraries(Vec<(u64, Memo<bool>)>);

/// Tells the service when this window's library is open.
pub(crate) fn watch_library(open: impl Fn() -> bool + 'static) {
    let all = global::<Libraries>();
    let next = global::<LibraryIds>();
    let id = next.with_untracked(|n| n.0) + 1;
    next.set(LibraryIds(id));
    let open = computed(open);
    all.update(|l| l.0.push((id, open)));
    cleanup(move || all.update(|l| l.0.retain(|(other, _)| *other != id)));
}

#[derive(Clone, Copy, Default, PartialEq)]
struct LibraryIds(u64);

fn library_open() -> bool {
    global::<Libraries>()
        .get()
        .0
        .iter()
        // Read every one, so each is tracked.
        .fold(false, |any, (_, open)| open.get() || any)
}

impl Model {
    pub(crate) fn new(
        port: impl MediaPort + 'static,
        tasks: impl TaskPort + 'static,
        window: Window,
    ) -> Self {
        let model = Self {
            owner: Owner::current(),
            deps: stored(Rc::new(Deps {
                port: Rc::new(port),
                tasks: Rc::new(tasks),
                window,
            })),
            movies: signal(Shelf::default()),
            shows: signal(Shelf::default()),
            playlists: signal(Vec::new()),
            access: signal((0, 0, 0)),
            reading: signal(false),
            checked: signal(None),
            checking: signal(false),
            opened: stored(0),
            grant: stored(0),
        };
        model.start();
        model
    }

    fn deps(self) -> Option<Rc<Deps>> {
        self.deps.try_with(|d| Rc::clone(d))
    }

    fn wanted(self) -> bool {
        self.deps().is_some_and(|d| (d.window.wanted)())
    }

    fn shelf(self, kind: Kind) -> Signal<Shelf> {
        if kind == Kind::Movie {
            self.movies
        } else {
            self.shows
        }
    }

    fn start(self) {
        let wanted = computed(move || self.wanted());
        // Playlists first: a title of one no longer in use goes at once,
        // without waiting for a read.
        effect(move || {
            let Some(deps) = self.deps().filter(|_| wanted.get()) else {
                return;
            };
            (deps.window.lineup)();
            (deps.window.settings)();
            let now = untracked(|| deps.port.playlists());
            if self.playlists.with_untracked(|p| *p != now) {
                self.playlists.set(now);
            }
        });
        effect(move || {
            let current = self.grant.with(|w| {
                *w += 1;
                *w
            });
            if wanted.get() {
                untracked(|| self.look_at_access());
                self.keep_watch(current);
            }
        });
        effect(move || {
            if wanted.get() && !self.checking.get() && !self.lineup_checked() {
                untracked(|| self.check());
            }
        });
        effect(move || {
            if library_open() {
                self.opened.with(|n| *n += 1);
                return;
            }
            if wanted.get() && !self.reading.get() {
                for kind in [Kind::Movie, Kind::Series] {
                    let need = self.need(kind);
                    if self
                        .shelf(kind)
                        .with(|s| s.answered.as_ref() != Some(&need))
                    {
                        untracked(|| self.read(kind, need));
                        return;
                    }
                }
            }
        });
    }

    fn need(self, kind: Kind) -> Need {
        Need {
            lineup: self.lineup(),
            playlists: self.playlists.get(),
            at_least: self.shelf(kind).with(|s| s.at_least),
        }
    }

    fn lineup(self) -> Option<Lineup> {
        self.deps().map(|d| (d.window.lineup)())
    }

    fn lineup_checked(self) -> bool {
        let now = self.lineup();
        now.is_some() && self.checked.get() == now
    }

    fn check(self) {
        let (Some(deps), Some(lineup)) = (self.deps(), self.lineup()) else {
            return;
        };
        self.checking.set(true);
        let port = Rc::clone(&deps.port);
        deps.tasks.spawn(Box::pin(async move {
            let read = port.refresh().await;
            if !self.owner.is_live() {
                return;
            }
            if read.is_err() {
                // List no recordings, and read again after a while.
                port.pause().await;
                if self.owner.is_live() {
                    self.checking.set(false);
                }
                return;
            }
            batch(|| {
                self.look_at_access();
                self.checked.set(Some(lineup));
                self.checking.set(false);
            });
        }));
    }

    fn look_at_access(self) {
        if let Some(deps) = self.deps() {
            let now = deps.port.access_revision();
            if self.access.get_untracked() != now {
                self.access.set(now);
            }
        }
    }

    /// Blocks and locks raise no signal, so look for them.
    fn keep_watch(self, mine: u64) {
        let Some(deps) = self.deps() else { return };
        let port = Rc::clone(&deps.port);
        deps.tasks.spawn(Box::pin(async move {
            loop {
                port.pause().await;
                if !self.owner.is_live() || self.grant.with(|w| *w) != mine {
                    return;
                }
                self.look_at_access();
            }
        }));
    }

    fn read(self, kind: Kind, need: Need) {
        let Some(deps) = self.deps() else { return };
        self.reading.set(true);
        let opened = self.opened.with(|n| *n);
        let tasks = Rc::clone(&deps.tasks);
        tasks.spawn(Box::pin(async move {
            if !self.owner.is_live() {
                return;
            }
            // Start on this later turn: a closing library cancels its reads
            // after it reports closed. It may also have opened again.
            if untracked(library_open) || !untracked(|| self.wanted()) {
                self.reading.set(false);
                return;
            }
            let result = deps.port.titles(kind, need.at_least).await;
            if !self.owner.is_live() {
                return;
            }
            let interrupted = self.opened.with(|n| *n) != opened || !untracked(|| self.wanted());
            batch(|| {
                // A reply for a library that has moved on, or a read the
                // viewer's own library or playback canceled, is simply due
                // again.
                let current = untracked(|| self.need(kind)) == need;
                if current && !(result.is_err() && interrupted) {
                    self.shelf(kind).update(|s| s.answer(need, result));
                }
                self.reading.set(false);
            });
        }));
    }

    fn extend(self, kind: Kind) {
        self.shelf(kind).update(|s| {
            if s.more && s.at_least < MOST {
                s.at_least = (s.at_least + PAGE).min(MOST);
            }
        });
    }

    fn retry(self, kind: Kind) {
        self.shelf(kind).update(|s| {
            if s.failed {
                s.answered = None;
            }
        });
    }

    fn section(self, kind: Kind, out: &mut Projection) -> MediaSection {
        let playlists = self.playlists.get();
        let need = self.need(kind);
        let settled = self
            .shelf(kind)
            .with(|s| s.answered.as_ref() == Some(&need));
        let Some(deps) = self.deps() else {
            return MediaSection::default();
        };
        self.shelf(kind).with(|s| {
            let mut items = Vec::new();
            // More titles of the same lineup keep the first ones in place, also
            // when that read fails.
            let fresh = s.lineup.is_some() && s.lineup == need.lineup;
            for (card, incarnation) in s.rows.iter().filter(|_| fresh) {
                let current = playlists
                    .iter()
                    .any(|(id, now)| *id == card.key.source && now == incarnation);
                // A card is nothing without its name.
                let name = public(card.name.clone());
                if current && !name.is_empty() && deps.port.listed(&Target::vod(&card.key)) {
                    let media = Media::title(&card.key);
                    let playable = matches!(media, Media::Movie(_));
                    items.push(MediaTitle {
                        resume: out.row(
                            Row {
                                media,
                                target: Target::vod(&card.key),
                                playlist: (card.key.source, incarnation.clone()),
                            },
                            |media| playable && (deps.window.can_play)(media),
                        ),
                        title: name,
                        year: card.year.map(u32::from),
                        rating_x10: card.rating_x10.map(u32::from),
                        duration_secs: card.duration_secs,
                    });
                }
            }
            let failed = settled && s.failed;
            let more = settled && !s.failed && s.more && s.at_least < MOST;
            MediaSection {
                state: match (settled, failed) {
                    (false, _) => "loading",
                    (true, true) => "unavailable",
                    (true, false) => "ready",
                }
                .into(),
                items,
                more: if more { action(MORE, kind) } else { 0 },
                retry: if failed { action(RETRY, kind) } else { 0 },
            }
        })
    }

    fn recordings(self, out: &mut Projection) -> MediaRecordings {
        let playlists = self.playlists.get();
        let Some((deps, jobs)) = self
            .deps()
            .filter(|_| self.lineup_checked())
            .and_then(|d| (d.window.recordings)().map(|jobs| (d, jobs)))
        else {
            return MediaRecordings {
                state: "unavailable".into(),
                items: Vec::new(),
            };
        };
        let privacy = (deps.window.privacy)();
        let items = jobs
            .into_iter()
            // A playlist that is gone took its blocks with it, so nothing
            // can say whether its recordings were blocked.
            .filter(|job| job.source_current)
            .filter_map(|job| {
                let playlist = playlists.iter().find(|(id, _)| *id == job.request.source)?;
                let target = Target::recording(&job.request);
                deps.port.listed(&target).then(|| MediaRecording {
                    resume: out.row(
                        Row {
                            media: Media::Recording(job.id, target.clone()),
                            target,
                            playlist: playlist.clone(),
                        },
                        |media| (deps.window.can_play)(media),
                    ),
                    // Its channel and times still tell it apart without one.
                    title: title(Some(Listing::Title(job.request.title)), privacy).1,
                    channel: public(listing_labels::list_channel_label(
                        &job.request.channel_name,
                        None,
                        true,
                        privacy,
                    )),
                    start_unix: job.request.start as f64,
                    end_unix: job.request.end as f64,
                    status: status(job.status).into(),
                })
            })
            .collect();
        MediaRecordings {
            state: "ready".into(),
            items,
        }
    }

    fn resume(self, row: Row) {
        let Some(deps) = self.deps() else { return };
        let grant = self.grant.with(|g| *g);
        let media = row.media.clone();
        let current = move || self.holds(grant, &row);
        if current() && (deps.window.can_play)(&media) {
            (deps.window.play)(media, Box::new(current));
        }
    }

    /// Whether the plugin that asked for `row` still may. Later versions of
    /// the frame count: another recording ending is no reason to stop a
    /// movie from starting. Another grant, a block, or the same id in
    /// another playlist does not.
    fn holds(self, grant: u64, row: &Row) -> bool {
        self.owner.is_live()
            && untracked(|| {
                self.wanted()
                    && self.grant.with(|g| *g) == grant
                    && self.deps().is_some_and(|d| d.port.playlists().contains(&row.playlist))
                    // Asks the policy again for every row.
                    && self.project().rows.contains(row)
            })
    }
}

impl Shelf {
    fn answer(&mut self, need: Need, result: Titles) {
        self.failed = result.is_err();
        if let Ok((cards, more)) = result {
            // A card of a playlist not in use at the request has no
            // incarnation to stand on.
            self.rows = cards
                .into_iter()
                .filter_map(|card| {
                    let (_, incarnation) = need
                        .playlists
                        .iter()
                        .find(|(id, _)| *id == card.key.source)?;
                    Some((card, incarnation.clone()))
                })
                .collect();
            self.lineup = need.lineup;
            self.more = more;
        }
        self.answered = Some(need);
    }
}

fn status(status: Status) -> &'static str {
    match status {
        Status::Scheduled => "scheduled",
        Status::Recording => "recording",
        Status::Completed => "completed",
        Status::Partial => "partial",
        Status::Failed => "failed",
        Status::Canceled => "canceled",
        Status::Missed => "missed",
    }
}

const MORE: u32 = 1;
const RETRY: u32 = 3;
/// Rows follow the section commands.
const ROW: u32 = 5;

fn action(what: u32, kind: Kind) -> u32 {
    what + u32::from(kind != Kind::Movie)
}

#[derive(Clone, Default, PartialEq)]
pub(crate) struct Projection {
    frame: MediaCatalogFrame,
    /// Every listed row, so two that read the same are still told apart.
    rows: Vec<Row>,
}

impl Projection {
    /// Adds a row and returns its resume command, or zero without one.
    fn row(&mut self, row: Row, playable: impl FnOnce(&Media) -> bool) -> u32 {
        let command = playable(&row.media).then_some(ROW + self.rows.len() as u32);
        self.rows.push(row);
        command.unwrap_or(0)
    }

    fn resolve(&self, code: u32) -> Option<Box<dyn FnOnce(Model)>> {
        let f = &self.frame;
        if code == 0 {
            None
        } else if code == f.movies.more {
            Some(Box::new(|m| m.extend(Kind::Movie)))
        } else if code == f.shows.more {
            Some(Box::new(|m| m.extend(Kind::Series)))
        } else if code == f.movies.retry {
            Some(Box::new(|m| m.retry(Kind::Movie)))
        } else if code == f.shows.retry {
            Some(Box::new(|m| m.retry(Kind::Series)))
        } else {
            // Only a row that offered it. A bare number finds no show.
            let offered = f.movies.items.iter().any(|t| t.resume == code)
                || f.recordings.items.iter().any(|r| r.resume == code);
            let row = self.rows.get(code.checked_sub(ROW)? as usize)?.clone();
            offered.then(|| Box::new(move |m: Model| m.resume(row)) as Box<dyn FnOnce(Model)>)
        }
    }
}

impl Panel for Model {
    type Projection = Projection;
    type Frame = MediaCatalogFrame;

    fn visible(self) -> bool {
        self.wanted()
    }

    fn project(self) -> Projection {
        self.access.get();
        let mut out = Projection::default();
        let movies = self.section(Kind::Movie, &mut out);
        let shows = self.section(Kind::Series, &mut out);
        let recordings = self.recordings(&mut out);
        out.frame = MediaCatalogFrame {
            visible: true,
            movies,
            shows,
            recordings,
            ..MediaCatalogFrame::default()
        };
        out
    }

    fn frame(p: &Projection, stamp: Stamp) -> MediaCatalogFrame {
        MediaCatalogFrame {
            surface: stamp.surface,
            mount: stamp.mount,
            version: stamp.version,
            ..p.frame.clone()
        }
    }
}

pub(crate) fn bind(surface: usize, model: Model) {
    Sessions::bind(surface, model, None);
}

pub(in crate::shell) fn dispatch(command: MediaCatalogCommand) {
    Sessions::<Model>::send(
        Stamp {
            surface: command.surface,
            mount: command.mount,
            version: command.version,
        },
        |p| p.resolve(command.action),
    )
}

pub(in crate::shell) fn frame(surface: u32) -> Memo<MediaCatalogFrame> {
    Sessions::<Model>::frame(surface)
}

#[cfg(test)]
mod tests;
