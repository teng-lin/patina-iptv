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
        let (wanted, library, settings, jobs, open) = (
            self.wanted,
            self.library,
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
                library: Rc::new(move || library.get()),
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
        let tasks = f.host.tasks.borrow().len();
        f.library.set(1);
        f.settings.set(1);
        f.host.settle();
        assert!(f.host.reads.borrow().is_empty());
        assert_eq!(f.host.playlist_reads.get(), playlists);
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
        f.library.set(1);
        f.settings.set(1);
        f.host.settle();
        assert_eq!(f.host.asked().len(), 1, "nothing starts beside it");
        assert_eq!(f.host.tasks.borrow().len(), tasks, "nothing even queues");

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
fn a_failed_read_waits_for_retry_and_keeps_its_titles() {
    run(|| {
        let f = Fixture::loaded(vec![movie("1", "Film")], false, vec![]);
        f.library.set(1);
        f.host.settle();
        f.host.cancel();
        f.host.settle();
        let failed = frame().movies;
        assert_eq!(failed.state, "unavailable");
        assert_eq!(titles(&failed), ["Film"]);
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
