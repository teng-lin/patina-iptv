use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::task::{Context, Poll, Waker};

use iptv_core::on_demand::Progress;
use iptv_core::recording::Request;
use iptv_presentation::sports::score_privacy::without_sports_context;
use nsh_core::element::{Runtime, create_root};

use super::*;

type Reply = Rc<RefCell<Option<Titles>>>;
type PendingPlayback = (Media, Box<dyn Fn() -> bool>);

/// The runtime's rule: a new catalog read, or a cancel, fails the one before.
#[derive(Default)]
struct Host {
    blocked: RefCell<BTreeSet<Target>>,
    revision: Cell<u64>,
    /// Blocks that the app learns of with its next read of them.
    stored: RefCell<BTreeSet<Target>>,
    hold: Cell<bool>,
    broken: Cell<bool>,
    refreshes: Cell<u32>,
    playlists: RefCell<Vec<Playlist>>,
    playlist_reads: Cell<u32>,
    reads: RefCell<Vec<(Kind, u32, Reply)>>,
    pauses: RefCell<Vec<Rc<Cell<bool>>>>,
    tasks: RefCell<Vec<Option<BoxFuture<()>>>>,
    played: RefCell<Vec<PendingPlayback>>,
    playable: Cell<bool>,
    /// Whether the session shows scores.
    scores: Cell<bool>,
}

impl Host {
    /// Runs what is ready, in turns, until nothing moves.
    fn settle(&self) {
        let mut cx = Context::from_waker(Waker::noop());
        for _ in 0..8 {
            let count = self.tasks.borrow().len();
            for at in 0..count {
                let Some(mut task) = self.tasks.borrow_mut()[at].take() else {
                    continue;
                };
                if task.as_mut().poll(&mut cx).is_pending() {
                    self.tasks.borrow_mut()[at] = Some(task);
                }
            }
        }
    }

    /// The app starts or cancels a catalog read of its own.
    fn cancel(&self) {
        for (_, _, reply) in self.reads.borrow().iter() {
            reply.borrow_mut().get_or_insert(Err(()));
        }
    }

    fn reply(&self, at: usize, cards: Vec<Card>, more: bool) {
        *self.reads.borrow()[at].2.borrow_mut() = Some(Ok((cards, more)));
        self.settle();
    }

    fn asked(&self) -> Vec<(Kind, u32)> {
        self.reads.borrow().iter().map(|r| (r.0, r.1)).collect()
    }

    fn block(&self, target: Target) {
        self.blocked.borrow_mut().insert(target);
        self.revision.set(self.revision.get() + 1);
    }

    /// One second passes for the access watch.
    fn second(&self) {
        self.pauses.borrow().iter().for_each(|p| p.set(true));
        self.settle();
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.root.dispose();
    }
}

struct Port(Rc<Host>);
struct Tasks(Rc<Host>);

impl TaskPort for Tasks {
    fn spawn(&self, task: BoxFuture<()>) {
        self.0.tasks.borrow_mut().push(Some(task));
    }
}

impl MediaPort for Port {
    fn listed(&self, target: &Target) -> bool {
        !self.0.blocked.borrow().contains(target)
    }
    fn access_revision(&self) -> (u64, u64, u64) {
        (0, self.0.revision.get(), 0)
    }
    fn refresh(&self) -> BoxFuture<Result<(), ()>> {
        let host = Rc::clone(&self.0);
        host.refreshes.set(host.refreshes.get() + 1);
        let found = host.stored.borrow().clone();
        Box::pin(std::future::poll_fn(move |_| {
            if host.hold.get() {
                return Poll::Pending;
            }
            if host.broken.get() {
                return Poll::Ready(Err(()));
            }
            found.iter().for_each(|target| host.block(target.clone()));
            Poll::Ready(Ok(()))
        }))
    }
    fn playlists(&self) -> Vec<Playlist> {
        self.0.playlist_reads.set(self.0.playlist_reads.get() + 1);
        self.0.playlists.borrow().clone()
    }
    fn titles(&self, kind: Kind, at_least: u32) -> BoxFuture<Titles> {
        self.0.cancel();
        let reply = Reply::default();
        self.0
            .reads
            .borrow_mut()
            .push((kind, at_least, Rc::clone(&reply)));
        Box::pin(std::future::poll_fn(move |_| {
            reply.borrow_mut().take().map_or(Poll::Pending, Poll::Ready)
        }))
    }
    fn pause(&self) -> BoxFuture<()> {
        let over = Rc::new(Cell::new(false));
        self.0.pauses.borrow_mut().push(Rc::clone(&over));
        Box::pin(std::future::poll_fn(move |_| {
            if over.get() {
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        }))
    }
}

/// A window with the service. Effects run once its root is complete.
struct Fixture {
    root: Owner,
    host: Rc<Host>,
    wanted: Signal<bool>,
    library: Signal<u64>,
    data: Signal<u64>,
    settings: Signal<u64>,
    jobs: Signal<Option<Vec<Job>>>,
    open: Signal<bool>,
}

fn card(source: i64, kind: Kind, id: &str, name: &str) -> Card {
    Card {
        key: key(source, kind, id),
        name: name.into(),
        source_name: "Private Playlist".into(),
        categories: vec!["Private Category".into()],
        poster: Some("http://user:secret@media.example.test/poster".into()),
        plot: Some("Private Plot".into()),
        year: Some(2020),
        rating_x10: Some(71),
        duration_secs: Some(5400),
        progress: Progress::default(),
    }
}

fn key(source: i64, kind: Kind, id: &str) -> Key {
    Key {
        source,
        kind,
        id: id.into(),
    }
}

fn job(id: u64, source: i64, channel: &str, title: &str) -> Job {
    Job {
        id: JobId(id as _),
        source_current: true,
        series_start: None,
        request: Request {
            source,
            channel: channel.into(),
            channel_name: format!("Name {channel}"),
            title: title.into(),
            start: 1_800_000_000,
            end: 1_800_003_600,
        },
        status: Status::Completed,
        bytes: 77,
        message: "Private Message".into(),
    }
}

impl Fixture {
    fn new() -> Self {
        let host = Rc::new(Host::default());
        host.playlists.replace(vec![(1, "a".into())]);
        host.playable.set(true);
        let (root, mut f) = create_root(|| {
            let f = Self {
                root: Owner::current(),
                host,
                wanted: signal(true),
                library: signal(0),
                data: signal(0),
                settings: signal(0),
                jobs: signal(Some(vec![])),
                open: signal(false),
            };
            f.install();
            f
        });
        f.root = root;
        f
    }

    fn install(&self) {
        let (wanted, library, data, settings, jobs, open) = (
            self.wanted,
            self.library,
            self.data,
            self.settings,
            self.jobs,
            self.open,
        );
        watch_library(move || open.get());
        let (can, plays) = (Rc::clone(&self.host), Rc::clone(&self.host));
        let scores = Rc::clone(&self.host);
        let model = Model::new(
            Port(Rc::clone(&self.host)),
            Tasks(Rc::clone(&self.host)),
            Window {
                wanted: Rc::new(move || wanted.get()),
                lineup: Rc::new(move || (data.get(), library.get())),
                settings: Rc::new(move || settings.get()),
                recordings: Rc::new(move || jobs.get()),
                privacy: Rc::new(move || {
                    if scores.scores.get() {
                        crate::root::sports_watch::visible_privacy_for_tests()
                    } else {
                        without_sports_context()
                    }
                }),
                can_play: Rc::new(move |_| can.playable.get()),
                play: Rc::new(move |media, current| {
                    plays.played.borrow_mut().push((media, current));
                }),
            },
        );
        bind(0, model);
    }

    /// Answers the first movies and shows reads.
    fn loaded(movies: Vec<Card>, more: bool, shows: Vec<Card>) -> Self {
        let f = Self::new();
        f.host.settle();
        f.host.reply(0, movies, more);
        f.host.reply(1, shows, false);
        assert_eq!(frame().movies.state, "ready");
        assert_eq!(frame().shows.state, "ready");
        f
    }
}

fn frame() -> MediaCatalogFrame {
    Sessions::<Model>::frame(0).get_untracked()
}

fn titles(section: &MediaSection) -> Vec<&str> {
    section.items.iter().map(|t| t.title.as_str()).collect()
}

fn send(from: &MediaCatalogFrame, action: u32) {
    dispatch(MediaCatalogCommand {
        surface: from.surface,
        mount: from.mount,
        version: from.version,
        action,
    });
}

fn run(body: impl FnOnce()) {
    let runtime = Runtime::default();
    let _entered = runtime.enter();
    body();
}

fn movie(id: &str, name: &str) -> Card {
    card(1, Kind::Movie, id, name)
}

#[test]
fn nothing_is_read_or_watched_without_a_consumer() {
    run(|| {
        let f = Fixture::new();
        f.wanted.set(false);
        f.host.settle();
        // The read asked for while wanted never started, and none follows.
        let playlists = f.host.playlist_reads.get();
        let refreshes = f.host.refreshes.get();
        let tasks = f.host.tasks.borrow().len();
        f.library.set(1);
        f.data.set(1);
        f.settings.set(1);
        f.host.settle();
        assert!(f.host.reads.borrow().is_empty());
        assert_eq!(f.host.playlist_reads.get(), playlists);
        assert_eq!(f.host.refreshes.get(), refreshes);
        assert_eq!(f.host.tasks.borrow().len(), tasks);
        assert_eq!(frame(), MediaCatalogFrame::default());
        f.host.second();
        let watches = f.host.pauses.borrow().len();
        f.host.second();
        assert_eq!(f.host.pauses.borrow().len(), watches, "the watch ended");

        f.wanted.set(true);
        f.host.settle();
        assert_eq!(f.host.asked(), [(Kind::Movie, PAGE)]);
    });
}

#[test]
fn a_frame_carries_only_public_fields() {
    run(|| {
        let f = Fixture::loaded(
            vec![movie("id-m", "Film")],
            false,
            vec![card(1, Kind::Series, "id-s", "Show")],
        );
        f.jobs.set(Some(vec![job(1, 1, "id-c", "Match")]));
        let now = frame();
        assert_eq!(titles(&now.movies), ["Film"]);
        assert_eq!(titles(&now.shows), ["Show"]);
        assert_eq!(now.recordings.items[0].channel, "Name id-c");
        assert_eq!(now.recordings.items[0].status, "completed");
        let text = format!("{now:?}").replace("Name id-c", "");
        for private in ["Private", "secret", "id-m", "id-s", "id-c", "77"] {
            assert!(!text.contains(private), "{private} in {text}");
        }
    });
}

/// The channel catalog hides such text, so this service must not name it.
#[test]
fn text_a_plugin_may_not_have_is_left_out() {
    run(|| {
        let link = "http://media.example.test/live?token=synthetic";
        let f = Fixture::loaded(
            vec![movie("1", link), movie("2", " Film ")],
            false,
            vec![
                card(1, Kind::Series, "s", "password=synthetic"),
                card(1, Kind::Series, "t", "Show"),
            ],
        );
        let mut hidden = job(1, 1, "c", link);
        hidden.request.channel_name = "user@example.test".into();
        f.jobs
            .set(Some(vec![hidden, job(2, 1, "d", "Harbor 3-1 Summit")]));
        let now = frame();
        assert_eq!(titles(&now.movies), ["Film"]);
        assert_eq!(titles(&now.shows), ["Show"]);
        // A recording stays, as its times tell it apart. Its command is still
        // for that recording.
        let rows = &now.recordings.items;
        assert_eq!((rows[0].title.as_str(), rows[0].channel.as_str()), ("", ""));
        assert_eq!(
            (rows[1].title.as_str(), rows[1].channel.as_str()),
            ("", "Name d"),
            "scores are hidden"
        );
        send(&now, now.movies.items[0].resume);
        send(&now, rows[1].resume);
        let played: Vec<_> = f.host.played.borrow().iter().map(|p| p.0.clone()).collect();
        assert_eq!(
            played,
            [
                Media::Movie(key(1, Kind::Movie, "2")),
                Media::Recording(JobId(2), Target::live(1, "d"))
            ]
        );
        f.host.scores.set(true);
        f.jobs.set(Some(vec![job(2, 1, "d", "Harbor 3-1 Summit")]));
        assert_eq!(frame().recordings.items[0].title, "Harbor 3-1 Summit");
    });
}

#[test]
fn a_blocked_title_is_left_out_and_a_new_block_removes_it() {
    run(|| {
        let f = Fixture::new();
        f.host.block(Target::vod(&key(1, Kind::Movie, "1")));
        f.jobs
            .set(Some(vec![job(1, 1, "c", "Match"), job(2, 1, "d", "News")]));
        f.host.settle();
        f.host
            .reply(0, vec![movie("1", "Locked"), movie("2", "Film")], false);
        f.host.reply(1, vec![], false);
        let before = frame();
        assert_eq!(titles(&before.movies), ["Film"]);
        assert_eq!(before.recordings.items.len(), 2);

        f.host.block(Target::vod(&key(1, Kind::Movie, "2")));
        f.host.block(Target::live(1, "c"));
        // Refused at once, even before the watch has looked.
        send(&before, before.movies.items[0].resume);
        assert!(f.host.played.borrow().is_empty());
        f.host.second();
        let after = frame();
        assert!(after.movies.items.is_empty());
        assert_eq!(after.recordings.items.len(), 1);
        assert_eq!(after.recordings.items[0].title, "News");
        assert!(after.version > before.version);
    });
}

fn recorded() -> Vec<String> {
    let items = frame().recordings.items;
    items.into_iter().map(|r| r.title).collect()
}

/// An import moves a channel to a blocked group. Its recordings are judged by
/// that channel, and the app learns of the group only with its next read.
#[test]
fn recordings_wait_for_the_blocks_of_a_new_lineup() {
    run(|| {
        let f = Fixture::loaded(vec![movie("1", "Film")], false, vec![]);
        f.jobs
            .set(Some(vec![job(1, 1, "c", "Match"), job(2, 1, "d", "News")]));
        let before = frame();
        assert_eq!(recorded(), ["Match", "News"]);

        for moved in [f.library, f.data] {
            f.host.hold.set(true);
            f.host.stored.borrow_mut().insert(Target::live(1, "c"));
            moved.update(|v| *v += 1);
            f.host.settle();
            let gap = frame();
            assert_eq!(gap.recordings, unavailable());
            assert!(gap.visible && gap.mount == before.mount, "the grant stays");
            send(&before, before.recordings.items[1].resume);
            assert!(f.host.played.borrow().is_empty());

            f.host.hold.set(false);
            f.host.settle();
            assert_eq!(recorded(), ["News"]);
        }
    });
}

fn unavailable() -> MediaRecordings {
    MediaRecordings {
        state: "unavailable".into(),
        items: vec![],
    }
}

#[test]
fn recordings_stay_out_until_a_failed_read_of_blocks_succeeds() {
    run(|| {
        let f = Fixture::loaded(vec![], false, vec![]);
        f.jobs.set(Some(vec![job(1, 1, "c", "Match")]));
        f.host.broken.set(true);
        f.data.set(1);
        f.host.settle();
        let reads = f.host.refreshes.get();
        f.host.settle();
        assert_eq!(f.host.refreshes.get(), reads, "not before the wait ends");
        assert_eq!(frame().recordings, unavailable());
        f.host.broken.set(false);
        f.host.second();
        assert_eq!(f.host.refreshes.get(), reads + 1);
        assert_eq!(recorded(), ["Match"]);
    });
}

#[test]
fn a_lineup_that_arrives_during_a_read_of_blocks_needs_its_own() {
    run(|| {
        let f = Fixture::loaded(vec![], false, vec![]);
        f.jobs
            .set(Some(vec![job(1, 1, "c", "Match"), job(2, 1, "d", "News")]));
        f.host.hold.set(true);
        f.data.set(1);
        f.host.settle();
        f.host.stored.borrow_mut().insert(Target::live(1, "c"));
        f.data.set(2);
        let reads = f.host.refreshes.get();
        // Never both, however the reads fall: the first knew no block.
        let shown = signal(false);
        let _watch = f.root.run(|| {
            effect(move || {
                let now = Sessions::<Model>::frame(0).get();
                if now.recordings.items.iter().any(|r| r.title == "Match") {
                    shown.set(true);
                }
            })
        });
        f.host.hold.set(false);
        f.host.settle();
        assert_eq!(f.host.refreshes.get(), reads + 1);
        assert_eq!(recorded(), ["News"]);
        assert!(!shown.get_untracked());
    });
}

/// The view goes while its window stays, during the read or the wait after it.
#[test]
fn a_view_that_left_drops_a_late_read_of_blocks() {
    for broken in [false, true] {
        run(|| {
            let f = Fixture::loaded(vec![], false, vec![]);
            f.host.hold.set(!broken);
            f.host.broken.set(broken);
            f.data.set(1);
            f.host.settle();
            let reads = f.host.refreshes.get();
            f.root.dispose();
            f.host.hold.set(false);
            f.host.second();
            assert_eq!(f.host.refreshes.get(), reads);
        });
    }
}

#[test]
fn a_recording_of_a_missing_playlist_is_left_out() {
    run(|| {
        let f = Fixture::loaded(vec![], false, vec![]);
        let mut gone = job(1, 1, "c", "Gone");
        gone.source_current = false;
        f.jobs.set(Some(vec![
            gone,
            job(2, 9, "c", "Off"),
            job(3, 1, "c", "Kept"),
        ]));
        let now = frame().recordings;
        assert_eq!(now.items.len(), 1);
        assert_eq!(now.items[0].title, "Kept");
        f.jobs.set(None);
        assert_eq!(frame().recordings.state, "unavailable");
    });
}

#[test]
fn an_open_library_is_never_canceled_and_its_cancel_is_no_failure() {
    run(|| {
        let f = Fixture::new();
        f.host.settle();
        assert_eq!(f.host.asked().len(), 1);
        // The viewer opens the library: its read cancels ours.
        f.open.set(true);
        f.host.cancel();
        f.host.settle();
        assert_eq!(frame().movies.state, "loading", "not a failure");
        assert_eq!(frame().movies.retry, 0);
        let tasks = f.host.tasks.borrow().len();
        let refreshes = f.host.refreshes.get();
        f.library.set(1);
        f.settings.set(1);
        f.host.settle();
        assert_eq!(f.host.asked().len(), 1, "nothing starts beside it");
        // Only the read of blocks queues. It cancels no catalog read.
        assert_eq!(f.host.refreshes.get(), refreshes + 1);
        assert_eq!(f.host.tasks.borrow().len(), tasks + 1);

        // Back reports the library closed, then cancels what is running.
        f.open.set(false);
        f.host.cancel();
        assert_eq!(f.host.asked().len(), 1, "the read waits for a later turn");
        f.host.settle();
        assert_eq!(f.host.asked().len(), 2);
        f.host.reply(1, vec![movie("1", "Film")], false);
        assert_eq!(frame().movies.state, "ready");
    });
}

#[test]
fn a_library_that_opens_before_the_read_starts_keeps_its_lane() {
    run(|| {
        let f = Fixture::new();
        // Queued, not yet started.
        f.open.set(true);
        f.host.settle();
        assert!(f.host.asked().is_empty());
        f.open.set(false);
        f.host.settle();
        assert_eq!(f.host.asked().len(), 1);
    });
}

#[test]
fn any_window_with_its_library_open_holds_reads_until_it_goes() {
    run(|| {
        let f = Fixture::new();
        f.wanted.set(false);
        f.host.settle();
        let (peer, ()) = create_root(|| watch_library(|| true));
        f.wanted.set(true);
        f.host.settle();
        assert!(f.host.asked().is_empty());
        peer.dispose();
        f.host.settle();
        assert_eq!(f.host.asked().len(), 1);
    });
}

#[test]
fn a_failed_read_of_a_new_library_lists_nothing_and_waits_for_retry() {
    run(|| {
        let f = Fixture::loaded(vec![movie("1", "Film")], false, vec![]);
        f.library.set(1);
        f.host.settle();
        f.host.cancel();
        f.host.settle();
        let failed = frame().movies;
        assert_eq!(failed.state, "unavailable");
        assert!(failed.items.is_empty());
        assert_eq!(failed.more, 0);
        // The shows read followed. No other movies read did.
        let asked = f.host.asked().len();
        assert_eq!(asked, 4);
        f.host.reply(3, vec![], false);
        f.host.settle();
        assert_eq!(f.host.asked().len(), asked);
        send(&frame(), failed.retry);
        f.host.settle();
        assert_eq!(f.host.asked()[asked], (Kind::Movie, PAGE));
        assert_eq!(frame().movies.state, "loading");
        assert!(frame().movies.items.is_empty());
        f.host.reply(asked, vec![movie("1", "Film")], false);
        assert_eq!(titles(&frame().movies), ["Film"]);
    });
}

/// An import publishes its schedule first and its library later. A title it
/// moved to a blocked category, or dropped, must not come back in between.
#[test]
fn titles_of_an_older_lineup_are_never_listed() {
    run(|| {
        let f = Fixture::loaded(
            vec![movie("1", "Moved"), movie("2", "Film")],
            false,
            vec![card(1, Kind::Series, "s", "Show")],
        );
        let before = frame();
        send(&before, before.movies.items[0].resume);
        let current = f.host.played.borrow_mut().pop().expect("played").1;
        assert!(current());

        for (moved, at) in [(f.data, 2), (f.library, 4)] {
            moved.update(|v| *v += 1);
            for section in [frame().movies, frame().shows] {
                assert_eq!(
                    (section.state.as_str(), section.items.len()),
                    ("loading", 0)
                );
            }
            assert!(!current(), "a start on an old title ends");
            send(&before, before.movies.items[1].resume);
            assert!(f.host.played.borrow().is_empty());
            // The blocks of everything were read. The titles were not.
            f.host.settle();
            assert!(frame().movies.items.is_empty() && frame().shows.items.is_empty());

            // Each section returns with its own read.
            f.host.block(Target::vod(&key(1, Kind::Movie, "1")));
            f.host
                .reply(at, vec![movie("1", "Moved"), movie("2", "Film")], false);
            assert_eq!(titles(&frame().movies), ["Film"]);
            assert!(frame().shows.items.is_empty());
            f.host
                .reply(at + 1, vec![card(1, Kind::Series, "s", "Show")], false);
            assert_eq!(titles(&frame().shows), ["Show"]);
        }
    });
}

/// More titles of the same library, with the first ones shown throughout. A
/// new library is then read to the same depth.
#[test]
fn the_first_titles_stay_while_more_are_read_or_that_fails() {
    run(|| {
        let f = Fixture::loaded(vec![movie("1", "First")], true, vec![]);
        send(&frame(), frame().movies.more);
        f.host.settle();
        assert_eq!(frame().movies.state, "loading");
        assert_eq!(titles(&frame().movies), ["First"]);
        f.host.cancel();
        f.host.settle();
        let failed = frame().movies;
        assert_eq!(failed.state, "unavailable");
        assert_eq!(titles(&failed), ["First"]);
        send(&frame(), failed.items[0].resume);
        assert_eq!(f.host.played.borrow().len(), 1);
        send(&frame(), failed.retry);
        f.host.settle();
        assert_eq!(titles(&frame().movies), ["First"]);
        let both = || vec![movie("1", "First"), movie("2", "Second")];
        f.host.reply(3, both(), false);
        assert_eq!(titles(&frame().movies), ["First", "Second"]);

        f.library.set(1);
        f.host.settle();
        assert!(frame().movies.items.is_empty());
        assert_eq!(f.host.asked()[4], (Kind::Movie, PAGE * 2));
        f.host.reply(4, both(), false);
        assert_eq!(titles(&frame().movies), ["First", "Second"]);
    });
}

/// Full screen playback cancels catalog reads and covers the page.
#[test]
fn a_read_canceled_as_the_page_goes_is_due_again_not_failed() {
    run(|| {
        let f = Fixture::new();
        f.host.settle();
        f.wanted.set(false);
        f.host.cancel();
        f.host.settle();
        assert_eq!(f.host.asked().len(), 1);
        f.wanted.set(true);
        assert_eq!(frame().movies.state, "loading");
        f.host.settle();
        assert_eq!(f.host.asked().len(), 2);
        f.host.reply(1, vec![movie("1", "Film")], false);
        assert_eq!(titles(&frame().movies), ["Film"]);
    });
}

#[test]
fn a_reply_for_an_older_library_is_dropped_and_read_again() {
    run(|| {
        let f = Fixture::new();
        f.host.settle();
        f.library.set(1);
        f.host.reply(0, vec![movie("1", "Old")], false);
        assert!(frame().movies.items.is_empty());
        assert_eq!(f.host.asked().len(), 2);
        f.host.reply(1, vec![movie("2", "New")], false);
        assert_eq!(titles(&frame().movies), ["New"]);
    });
}

#[test]
fn a_replaced_or_disabled_playlist_loses_its_titles_before_any_read() {
    run(|| {
        for next in [vec![], vec![(1, "b".to_string())]] {
            let f = Fixture::loaded(vec![movie("1", "Film")], false, vec![]);
            let before = frame();
            f.host.playlists.replace(next);
            f.settings.set(1);
            assert!(frame().movies.items.is_empty());
            send(&before, before.movies.items[0].resume);
            assert!(f.host.played.borrow().is_empty());
        }
    });
}

#[test]
fn more_reads_from_the_top_and_stops_at_the_limit() {
    run(|| {
        let f = Fixture::loaded(vec![movie("1", "Film")], true, vec![]);
        let first = frame();
        send(&first, first.movies.more);
        f.host.settle();
        assert_eq!(f.host.asked()[2], (Kind::Movie, PAGE * 2));
        // The same press again is stale: it asks for nothing more.
        send(&first, first.movies.more);
        f.host.settle();
        assert_eq!(f.host.asked().len(), 3);
        for at in 2.. {
            f.host.reply(at, vec![movie("1", "Film")], true);
            let now = frame();
            if now.movies.more == 0 {
                break;
            }
            send(&now, now.movies.more);
            f.host.settle();
        }
        assert_eq!(f.host.asked().last(), Some(&(Kind::Movie, MOST)));
    });
}

#[test]
fn resume_is_explicit_and_only_for_movies_and_recordings() {
    run(|| {
        let f = Fixture::loaded(
            vec![movie("1", "Film")],
            false,
            vec![card(1, Kind::Series, "s", "Show")],
        );
        f.jobs.set(Some(vec![job(4, 1, "c", "Match")]));
        let now = frame();
        assert_eq!(now.shows.items[0].resume, 0);
        // The show is the row between them. Its number is not an offer.
        for action in [0, 1, 2, 3, 4, now.movies.items[0].resume + 1, 99, u32::MAX] {
            send(&now, action);
        }
        assert!(f.host.played.borrow().is_empty());
        send(&now, now.movies.items[0].resume);
        send(&now, now.recordings.items[0].resume);
        let played = f.host.played.borrow();
        assert_eq!(played[0].0, Media::Movie(key(1, Kind::Movie, "1")));
        assert_eq!(
            played[1].0,
            Media::Recording(JobId(4), Target::live(1, "c"))
        );
        assert!(played.iter().all(|(_, current)| current()));
    });
}

#[test]
fn no_resume_is_offered_where_the_host_cannot_play() {
    run(|| {
        let f = Fixture::new();
        f.host.playable.set(false);
        f.host.settle();
        f.host.reply(0, vec![movie("1", "Film")], false);
        assert_eq!(frame().movies.items[0].resume, 0);
    });
}

/// What may end while the host waits for a PIN, a link or the disk.
#[test]
fn a_play_in_progress_ends_with_its_grant_but_not_with_other_news() {
    run(|| {
        let start = || {
            let f = Fixture::loaded(vec![movie("1", "Film")], false, vec![]);
            let now = frame();
            send(&now, now.movies.items[0].resume);
            let current = f.host.played.borrow_mut().pop().expect("played").1;
            assert!(current());
            (f, current)
        };
        {
            let (f, current) = start();
            f.jobs.set(Some(vec![job(1, 1, "c", "Match")]));
            f.open.set(true);
            assert!(current(), "another section changed");
        }
        {
            let (f, current) = start();
            f.wanted.set(false);
            assert!(!current());
            f.wanted.set(true);
            assert_eq!(titles(&frame().movies), ["Film"]);
            assert!(!current(), "the same page asked again");
        }
        {
            let (f, current) = start();
            f.host.block(Target::vod(&key(1, Kind::Movie, "1")));
            assert!(!current(), "before the watch has looked");
        }
        let (f, current) = start();
        f.host.playlists.replace(vec![(1, "b".into())]);
        assert!(!current(), "same id, another playlist");
    });
}

/// Starting a recording marks its own job busy, which withdraws the resume
/// command and makes a new frame. That must not cancel the start.
#[test]
fn a_recording_that_starts_does_not_cancel_itself() {
    run(|| {
        let f = Fixture::loaded(vec![], false, vec![]);
        f.jobs.set(Some(vec![job(4, 1, "c", "Match")]));
        let now = frame();
        send(&now, now.recordings.items[0].resume);
        let current = f.host.played.borrow_mut().pop().expect("played").1;
        f.host.playable.set(false);
        let mut busy = job(4, 1, "c", "Match");
        busy.bytes += 1;
        busy.status = Status::Partial;
        f.jobs.set(Some(vec![busy]));
        assert_eq!(frame().recordings.items[0].resume, 0);
        assert!(current());
        f.jobs.set(Some(vec![]));
        assert!(!current(), "the recording was deleted");
    });
}

#[test]
fn old_commands_die_with_their_version_mount_and_page() {
    run(|| {
        let f = Fixture::loaded(vec![movie("1", "Film")], false, vec![]);
        let old = frame();
        let resume = old.movies.items[0].resume;
        f.jobs.set(Some(vec![job(1, 1, "c", "Match")]));
        send(&old, resume);
        let hidden = frame();
        f.wanted.set(false);
        send(&hidden, resume);
        f.wanted.set(true);
        send(&hidden, resume);
        // Same text, another recording.
        let before = frame();
        f.jobs.set(Some(vec![job(9, 1, "c", "Match")]));
        send(&before, before.recordings.items[0].resume);
        assert_eq!(frame().recordings, before.recordings);
        assert!(frame().version > before.version);
        // Same text, another title.
        let before = frame();
        f.library.set(1);
        f.host.settle();
        let at = f.host.asked().len() - 1;
        f.host.reply(at, vec![movie("2", "Film")], false);
        send(&before, resume);
        assert!(f.host.played.borrow().is_empty());
        let now = frame();
        send(&now, now.movies.items[0].resume);
        assert_eq!(
            f.host.played.borrow()[0].0,
            Media::Movie(key(1, Kind::Movie, "2"))
        );
    });
}

#[test]
fn a_closed_window_drops_late_replies_and_commands() {
    run(|| {
        let f = Fixture::loaded(vec![movie("1", "Film")], false, vec![]);
        let old = frame();
        f.library.set(1);
        f.host.settle();
        let at = f.host.asked().len() - 1;
        f.root.dispose();
        f.host.reply(at, vec![movie("2", "Late")], false);
        f.host.second();
        send(&old, old.movies.items[0].resume);
        assert!(f.host.played.borrow().is_empty());
        assert_eq!(frame(), MediaCatalogFrame::default());
        assert_eq!(f.host.asked().len(), at + 1);
    });
}
