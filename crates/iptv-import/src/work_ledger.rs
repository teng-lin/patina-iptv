//! A test-only ledger of the off-engine work that is in flight.
//!
//! The scenario harness cannot see work outside the UI engine: database
//! jobs, the import pool, the file-writer queue, `NetClient` requests,
//! background threads and Tokio tasks. Each of those takes a [`Token`] when
//! the work is QUEUED or SPAWNED, and gives it back when the result has been
//! delivered to its consumer (the spawned job or future ended, which includes
//! posting its result) or when the work is dropped. A panic or a drop
//! releases the token too, because the token is an RAII guard. A token is
//! not tied to a single I/O call: the gaps between calls (parsing during an
//! import) would otherwise read as idle.
//!
//! The ledger is report-only. Nothing waits on it and nothing fails because
//! of it; `iptv-test-headless` reads [`held`] at every scenario action and
//! logs the names.
//!
//! **Compiled out.** Without the `work-ledger` feature every function here
//! is empty and a [`Token`] is a zero-sized value, so production code that
//! takes tokens pays nothing and behaves exactly as before. Only the test
//! harness enables the feature (through `iptv-test-headless/boundary-audit`).
//!
//! **Names.** A token carries a stable name made of an operation and a site
//! (`tasks.spawn@crates/iptv-app/src/stores/guide_repair.rs:245`). A name
//! never holds data such as a URL, a path or text.
//!
//! **Holds take no token.** A job parked on `hold_next`, `hold_writer` or a
//! `TestGate` is held on purpose, because tests read the screen during a
//! hold. A gate calls [`hold`] while it waits: that suspends the tokens of
//! the job (or task poll) the gate is parked in, and gives them back when
//! the gate opens.
//!
//! **Parked work.** A token suspended by a hold is parked: [`held`] leaves it
//! out and [`parked_names`] lists it. So is work that cannot run because of
//! a hold, and nothing else:
//! - work queued on a [`Queue`] (a store lane, the refresh pool) and not
//!   started, while every thread serving that queue is in a hold. One free
//!   thread makes it runnable;
//! - a request awaiting a test server that withholds its replies on purpose
//!   ([`hold_server`], [`awaiting_server`]), with the work it runs in.
//!
//! A hold that another thread releases lives in a [`Parking`], which ends it
//! at the release, before the parked thread wakes. When a rule is in doubt
//! it parks less: work wrongly held makes a step wait to its bound and name
//! the token; work wrongly parked would let the step end too early.
//!
//! **Opt-outs.** A long-lived producer (the playback relay, recording
//! capture, share and receive sessions, the VPN handoff loop, the AirPlay
//! poll, the casting relay, guide downloads) would hold its token for the
//! life of the app. It wraps its start in [`long_lived`], which names it and
//! withholds the tokens that start would take. Where practical it takes a
//! token per message it posts instead ([`begin`]).

use std::future::Future;
use std::panic::Location;
use std::pin::Pin;
use std::task::{Context, Poll};

/// What a token is called: an operation and, where it is known, the site
/// that started the work. Static, so it can never carry data.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Name {
    /// An operation with one site, such as `file_writer.write`.
    Op(&'static str),
    /// An operation and the caller that started it.
    Site(&'static str, &'static Location<'static>),
}

impl std::fmt::Display for Name {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Op(op) => out.write_str(op),
            // One spelling on every host: `Location::file` uses the host's
            // separator, backslashes on Windows, and names are matched as
            // repository paths (`crates/...`).
            Self::Site(op, at) => {
                write!(out, "{op}@{}:{}", at.file().replace('\\', "/"), at.line())
            }
        }
    }
}

/// The work a started token stands for. Dropping it ends the work in the
/// ledger, whether it was delivered or dropped.
#[must_use = "a token that is dropped at once holds nothing"]
pub struct Token {
    _held: imp::Held,
}

impl Token {
    /// The result reached its consumer: the same as dropping the token, and
    /// clearer at the site that does it.
    pub fn delivered(self) {}

    /// Marks this token's work as running on this thread until the guard is
    /// dropped, so a gate that parks the thread ([`hold`]) can suspend it.
    pub fn running(&self) -> Running {
        Running {
            _entered: imp::enter(&self._held),
        }
    }
}

/// See [`Token::running`].
pub struct Running {
    _entered: imp::Entered,
}

/// Parks the work running on this thread outside the ledger until dropped:
/// a gate holds one while it waits. Holds nothing when no tokened work is
/// running on this thread.
pub fn hold() -> Hold {
    Hold {
        _suspended: imp::hold(),
    }
}

/// See [`hold`].
#[must_use = "the hold ends when it is dropped"]
pub struct Hold {
    _suspended: imp::Suspended,
}

/// The work running on this thread now, to be marked running on another
/// thread: a task that awaits a blocking job it spawned hands its own work to
/// that job, so a gate that parks the job ([`hold`]) parks the task waiting on
/// it too, and the ledger does not count a task that cannot end.
pub fn running_here() -> Inherited {
    Inherited {
        _running: imp::running_here(),
    }
}

/// See [`running_here`].
pub struct Inherited {
    _running: imp::Inherited,
}

impl Inherited {
    /// Marks the inherited work running on this thread until the guard drops.
    pub fn enter(&self) -> Inheriting {
        Inheriting {
            _entered: imp::enter_inherited(&self._running),
        }
    }
}

/// See [`Inherited::enter`].
pub struct Inheriting {
    _entered: imp::EnteredMany,
}

/// Takes a token for work queued or spawned now, named `name`. With the
/// feature off, or inside [`long_lived`], it holds nothing.
pub fn begin(name: Name) -> Token {
    Token {
        _held: imp::begin(name),
    }
}

/// [`begin`] for the operation `op`, at the caller's site. Without the
/// feature the name is not kept, so the caller's site is not tracked either.
#[cfg_attr(feature = "work-ledger", track_caller)]
pub fn begin_here(op: &'static str) -> Token {
    begin(Name::Site(op, Location::caller()))
}

/// Runs `start`, which starts long-lived work named `name`, without taking
/// tokens: such work would hold one for the life of the app. The opt-out is
/// counted by name, so the report can show what was left out. It covers the
/// tokens `start` takes on this thread, not work that `start` spawns.
pub fn long_lived<R>(name: &'static str, start: impl FnOnce() -> R) -> R {
    let _opted_out = long_lived_scope(name);
    start()
}

/// [`long_lived`] for a start that is not worth a closure: the opt-out lasts
/// until the guard is dropped, and covers the tokens taken on this thread
/// meanwhile.
pub fn long_lived_scope(name: &'static str) -> LongLived {
    LongLived {
        _opted_out: imp::long_lived(name),
    }
}

/// See [`long_lived_scope`].
#[must_use = "the opt-out ends when the guard is dropped"]
pub struct LongLived {
    _opted_out: imp::OptedOut,
}

/// A job that holds `token` until it has run or is dropped unrun.
pub fn track_job<R>(token: Token, job: impl FnOnce() -> R) -> impl FnOnce() -> R {
    move || {
        let _running = token.running();
        job()
    }
}

/// A task that holds `token` until it ends or is dropped, and marks the
/// token running during each poll.
pub fn track_task<T: Future + Unpin>(
    token: Token,
    task: T,
) -> impl Future<Output = T::Output> + Unpin {
    Tracked { token, task }
}

struct Tracked<T> {
    token: Token,
    task: T,
}

impl<T: Future + Unpin> Future for Tracked<T> {
    type Output = T::Output;

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<T::Output> {
        let this = self.get_mut();
        let _running = this.token.running();
        Pin::new(&mut this.task).poll(context)
    }
}

/// Awaits `future` with `token` marked running during each poll, so a gate
/// that parks inside it ([`hold`]) suspends the token as it would for a
/// tracked task.
pub async fn marking<F: Future>(token: &Token, future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    std::future::poll_fn(move |context| {
        let _running = token.running();
        future.as_mut().poll(context)
    })
    .await
}

/// How many tokens are held now: started or queued work that can run. A
/// parked token ([`parked_names`]) is not held.
pub fn held() -> usize {
    imp::held()
}

/// The names of the tokens held now, each with how many are held, in name
/// order.
pub fn held_names() -> Vec<(String, usize)> {
    imp::held_names()
}

/// The names of the tokens parked now, each with how many, in name order:
/// work suspended by a [`hold`], and work queued behind a [`Queue`] whose
/// every thread is in a hold.
pub fn parked_names() -> Vec<(String, usize)> {
    imp::parked_names()
}

/// How many holds were released since the process began: a [`Parking`]
/// released, or a [`ServerHold`] ended. A release lets parked work run, so
/// the harness waits after one as it does after an action.
pub fn releases() -> usize {
    imp::releases()
}

/// A coherent reading of the ledger taken under one lock: the runnable tokens
/// held, a monotonic activity generation, and the hold-release count.
///
/// The generation advances whenever a token is created, ended, or unparked, or
/// when a hold is released. Comparing two snapshots around an engine drive
/// detects work that started (or was unparked), posted its result, and ended
/// during that drive even when [`Snapshot::is_empty`] is `true` at both ends.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    held_names: Vec<(String, usize)>,
    generation: u64,
    releases: usize,
}

impl Snapshot {
    /// Whether no runnable token was held when this snapshot was taken.
    pub fn is_empty(&self) -> bool {
        self.held_names.is_empty()
    }

    /// The names and counts of runnable tokens held when this snapshot was
    /// taken, in name order.
    pub fn held_names(&self) -> &[(String, usize)] {
        &self.held_names
    }

    /// Consumes this snapshot and returns its held token names and counts.
    pub fn into_held_names(self) -> Vec<(String, usize)> {
        self.held_names
    }

    /// Monotonic counter of ledger activity (token creation, completion,
    /// unparking, and hold releases) at the time of this snapshot.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Hold releases counted up to the time of this snapshot ([`releases`]).
    pub fn releases(&self) -> usize {
        self.releases
    }
}

/// Takes a coherent [`Snapshot`] of the ledger under a single lock.
pub fn snapshot() -> Snapshot {
    imp::snapshot()
}

/// How often each long-lived producer opted out since the process began, in
/// name order.
pub fn opted_out() -> Vec<(&'static str, usize)> {
    imp::opted_out()
}

impl Token {
    /// The work is queued on `queue` and has not started: it is parked while
    /// every thread of `queue` is in a [`hold`], because none can start it.
    /// The mark ends when the token first runs ([`Token::running`]).
    pub fn queue_in(&self, queue: &Queue) {
        imp::queue_in(&self._held, &queue.0);
    }
}

/// A queue of work and the threads that take from it (a store lane, the
/// refresh pool). The queue only says which threads serve it
/// ([`Queue::serve`]); the ledger sees which of them are in a [`hold`].
pub struct Queue(imp::QueueId);

impl Queue {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Self(imp::QueueId::new())
    }

    /// This thread serves the queue until the guard is dropped (a worker
    /// calls it as it starts). A hold on this thread then counts towards
    /// "every thread of the queue is held".
    pub fn serve(&self) -> Serving {
        Serving {
            _serving: imp::serve(&self.0),
        }
    }
}

/// See [`Queue::serve`].
#[must_use = "the thread serves the queue until the guard is dropped"]
pub struct Serving {
    _serving: imp::Serving,
}

/// Holds taken by threads that wait for a release which another thread
/// gives: a gate, the report hook. [`Parking::park`] takes a [`hold`] on the
/// waiting thread and keeps it here; [`Parking::release`] ends every such
/// hold at once, before the waiting threads wake, so the work counts as
/// held again the moment it may run. A parking is released once: a park
/// after the release holds nothing, so work never stays parked behind a
/// release that came first.
#[derive(Clone, Default)]
pub struct Parking(#[cfg(feature = "work-ledger")] std::sync::Arc<std::sync::Mutex<Parked>>);

#[cfg(feature = "work-ledger")]
#[derive(Default)]
struct Parked {
    released: bool,
    holds: Vec<Hold>,
    /// How often this parking counted a release ([`releases`]): at most once.
    /// Tests read it instead of the process-wide counter, which any other
    /// release in the binary moves.
    counted: usize,
}

impl Parking {
    pub fn new() -> Self {
        Self::default()
    }

    /// Parks the work running on this thread until [`Parking::release`],
    /// unless that came already.
    pub fn park(&self) {
        #[cfg(feature = "work-ledger")]
        {
            let mut parked = self.lock();
            if !parked.released {
                parked.holds.push(hold());
            }
        }
    }

    /// Parks like [`Parking::park`], and ends the parking when the guard is
    /// dropped: a waiting future owns it, so one dropped before the release
    /// (the losing arm of a `select!`) does not leave its work parked.
    pub fn park_guard(&self) -> ParkGuard {
        self.park();
        ParkGuard(self.clone())
    }

    /// Whether [`Parking::release`] came.
    pub fn is_released(&self) -> bool {
        #[cfg(feature = "work-ledger")]
        {
            self.lock().released
        }
        #[cfg(not(feature = "work-ledger"))]
        {
            true
        }
    }

    /// Ends the holds parked here and counts a release ([`releases`]), once:
    /// a later release does nothing.
    pub fn release(&self) {
        #[cfg(feature = "work-ledger")]
        {
            let holds = {
                let mut parked = self.lock();
                if parked.released {
                    return;
                }
                parked.released = true;
                parked.counted += 1;
                std::mem::take(&mut parked.holds)
            };
            drop(holds);
            imp::released();
        }
    }

    /// Ends the holds ([`Parking::release`]), and only then runs `wake`,
    /// the call that lets the waiting threads run: the work counts as held
    /// again before it can do anything. A release from another thread with
    /// nothing else to order it (no lock the waiter needs) takes this form.
    pub fn release_then(&self, wake: impl FnOnce()) {
        self.release();
        wake();
    }

    /// How often this parking counted a release (test hook).
    #[cfg(all(test, feature = "work-ledger"))]
    fn counted(&self) -> usize {
        self.lock().counted
    }

    #[cfg(feature = "work-ledger")]
    fn lock(&self) -> std::sync::MutexGuard<'_, Parked> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// See [`Parking::park_guard`]: ends the parking when dropped.
#[must_use = "the work is parked only while the guard lives"]
pub struct ParkGuard(Parking);

impl Drop for ParkGuard {
    fn drop(&mut self) {
        self.0.release();
    }
}

/// A test server withholds its replies to `target` until the guard is
/// dropped: `host:port` for every request to it, or `host:port/path` for the
/// requests under that path. Meanwhile a request to it that awaits the
/// server ([`awaiting_server`]) is parked. Dropping the guard counts a
/// release.
pub fn hold_server(target: impl Into<String>) -> ServerHold {
    ServerHold {
        _hold: imp::hold_server(target.into()),
    }
}

/// See [`hold_server`].
#[must_use = "the server is held until the guard is dropped"]
pub struct ServerHold {
    _hold: imp::ServerHold,
}

/// What `url` asks for, as [`hold_server`] names it: `host:port` and the
/// path, without the scheme or any user name.
pub fn server_target(url: &str) -> Option<String> {
    let rest = url.split_once("://")?.1;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, path) = rest.split_at(end);
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    Some(format!("{host}{path}"))
}

/// Whether the server hold `held` covers a request for `target`: the same
/// server, and the held path or below it.
#[cfg(feature = "work-ledger")]
fn covers(held: &str, target: &str) -> bool {
    target.strip_prefix(held).is_some_and(|rest| {
        held.ends_with('/') || rest.is_empty() || rest.starts_with(['/', '?', '#'])
    })
}

/// Awaits `future`, a request for `target` ([`server_target`]), holding `token`
/// until it ends or is dropped and marking it running during each poll.
/// While the request waits and its server is held ([`hold_server`]), the
/// work it runs in is parked, as a gate parks it.
pub fn awaiting_server<F: Future>(
    token: Token,
    target: Option<String>,
    future: F,
) -> impl Future<Output = F::Output> {
    AwaitingServer {
        token,
        target,
        parked: None,
        future: Box::pin(future),
    }
}

struct AwaitingServer<F> {
    token: Token,
    target: Option<String>,
    parked: Option<imp::ParkedAtServer>,
    future: Pin<Box<F>>,
}

impl<F: Future> Future for AwaitingServer<F> {
    type Output = F::Output;

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<F::Output> {
        let this = self.get_mut();
        // Polled again: the request may run. It parks again below if it
        // still waits for a held server.
        this.parked = None;
        let _running = this.token.running();
        let poll = this.future.as_mut().poll(context);
        if poll.is_pending()
            && let Some(target) = &this.target
        {
            this.parked = imp::park_at_server(target);
        }
        poll
    }
}

// Without the feature every handle here is zero-sized, so production code
// that takes one pays nothing. A field added to the inert `imp` types fails
// this at compile time; the shipped app build (CI's `app-build` step) builds
// this crate without the feature.
#[cfg(not(feature = "work-ledger"))]
const _: () = assert!(
    std::mem::size_of::<Token>() == 0
        && std::mem::size_of::<Running>() == 0
        && std::mem::size_of::<Hold>() == 0
        && std::mem::size_of::<LongLived>() == 0
        && std::mem::size_of::<Parking>() == 0
        && std::mem::size_of::<Inherited>() == 0
        && std::mem::size_of::<Inheriting>() == 0,
    "a work-ledger handle is not zero-sized without the `work-ledger` feature"
);

#[cfg(feature = "work-ledger")]
mod imp {
    use std::cell::{Cell, RefCell};
    use std::collections::BTreeMap;
    use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
    use std::thread::ThreadId;

    use super::Name;

    /// The ledger. Every count is read and written under this lock.
    static STATE: Mutex<State> = Mutex::new(State {
        names: BTreeMap::new(),
        suspended: BTreeMap::new(),
        queued: BTreeMap::new(),
        queues: BTreeMap::new(),
        generation: 0,
        releases: 0,
    });
    static OPT_OUTS: Mutex<BTreeMap<&'static str, usize>> = Mutex::new(BTreeMap::new());
    /// The held test servers. Taken before `STATE`, never after it.
    static SERVERS: Mutex<BTreeMap<u64, Server>> = Mutex::new(BTreeMap::new());
    static NEXT: AtomicU64 = AtomicU64::new(1);

    thread_local! {
        static OPTED_OUT: Cell<usize> = const { Cell::new(0) };
        /// The tokens of the work running on this thread, innermost last.
        static RUNNING: RefCell<Vec<Arc<Entry>>> = const { RefCell::new(Vec::new()) };
        /// The queue this thread serves, if any.
        static SERVING: Cell<Option<u64>> = const { Cell::new(None) };
    }

    struct State {
        /// Tokens that are neither ended nor suspended, by name. Queued ones
        /// are among them; [`State::counted`] takes out those that are parked.
        names: BTreeMap<Name, usize>,
        /// Tokens suspended by a hold, by name.
        suspended: BTreeMap<Name, usize>,
        /// Tokens queued and not started, by entry, with their queue.
        queued: BTreeMap<usize, (Arc<Entry>, u64)>,
        queues: BTreeMap<u64, Threads>,
        generation: u64,
        releases: usize,
    }

    /// The threads of one queue: how many serve it, and which of them are in
    /// a hold (and how many holds deep).
    #[derive(Default)]
    struct Threads {
        serving: usize,
        held: Vec<(ThreadId, usize)>,
    }

    impl Threads {
        /// No thread of the queue can start its queued work.
        fn parked(&self) -> bool {
            self.serving > 0 && self.held.len() >= self.serving
        }
    }

    impl State {
        /// The queued tokens no thread can start, by name.
        fn parked_queued(&self) -> BTreeMap<Name, usize> {
            let mut parked = BTreeMap::new();
            for (entry, queue) in self.queued.values() {
                if entry.counted()
                    && !entry.ended.load(Ordering::Acquire)
                    && self.queues.get(queue).is_some_and(Threads::parked)
                {
                    *parked.entry(entry.name).or_default() += 1;
                }
            }
            parked
        }

        /// The tokens held: those counted, less the queued ones that are
        /// parked.
        fn counted(&self) -> BTreeMap<Name, usize> {
            let mut names = self.names.clone();
            for (name, count) in self.parked_queued() {
                if let Some(held) = names.get_mut(&name) {
                    *held -= count;
                    if *held == 0 {
                        names.remove(&name);
                    }
                }
            }
            names
        }
    }

    fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
        // Only counting runs under the lock, so a panic cannot leave it
        // half-updated.
        mutex.lock().unwrap_or_else(PoisonError::into_inner)
    }

    struct Entry {
        name: Name,
        /// How many holds have this token suspended (under the `STATE` lock).
        suspended: AtomicUsize,
        /// The token ended; a hold that ends later must not count it again.
        ended: AtomicBool,
        /// The token is in `State::queued`.
        queued: AtomicBool,
    }

    impl Entry {
        fn counted(&self) -> bool {
            self.suspended.load(Ordering::Acquire) == 0
        }

        fn key(self: &Arc<Self>) -> usize {
            Arc::as_ptr(self) as usize
        }
    }

    fn add(names: &mut BTreeMap<Name, usize>, name: Name) {
        *names.entry(name).or_default() += 1;
    }

    fn remove(names: &mut BTreeMap<Name, usize>, name: Name) {
        if let Some(count) = names.get_mut(&name) {
            *count -= 1;
            if *count == 0 {
                names.remove(&name);
            }
        }
    }

    pub(super) struct Held(Option<Arc<Entry>>);

    impl Drop for Held {
        fn drop(&mut self) {
            let Some(entry) = self.0.take() else { return };
            let mut state = lock(&STATE);
            entry.ended.store(true, Ordering::Release);
            if entry.counted() {
                remove(&mut state.names, entry.name);
            } else {
                remove(&mut state.suspended, entry.name);
            }
            if entry.queued.swap(false, Ordering::AcqRel) {
                state.queued.remove(&entry.key());
            }
            state.generation = state.generation.wrapping_add(1);
        }
    }

    pub(super) fn begin(name: Name) -> Held {
        if OPTED_OUT.with(Cell::get) > 0 {
            return Held(None);
        }
        let mut state = lock(&STATE);
        add(&mut state.names, name);
        state.generation = state.generation.wrapping_add(1);
        drop(state);
        Held(Some(Arc::new(Entry {
            name,
            suspended: AtomicUsize::new(0),
            ended: AtomicBool::new(false),
            queued: AtomicBool::new(false),
        })))
    }

    #[derive(Clone)]
    pub(super) struct Inherited(Vec<Arc<Entry>>);

    pub(super) fn running_here() -> Inherited {
        Inherited(RUNNING.with(|running| running.borrow().clone()))
    }

    pub(super) struct EnteredMany(usize);

    pub(super) fn enter_inherited(inherited: &Inherited) -> EnteredMany {
        RUNNING.with(|running| running.borrow_mut().extend(inherited.0.iter().cloned()));
        EnteredMany(inherited.0.len())
    }

    impl Drop for EnteredMany {
        fn drop(&mut self) {
            RUNNING.with(|running| {
                let mut running = running.borrow_mut();
                let keep = running.len().saturating_sub(self.0);
                running.truncate(keep);
            });
        }
    }

    pub(super) struct Entered(bool);

    pub(super) fn enter(held: &Held) -> Entered {
        match &held.0 {
            Some(entry) => {
                // Started: no longer waiting in a queue.
                if entry.queued.load(Ordering::Acquire) {
                    let mut state = lock(&STATE);
                    if entry.queued.swap(false, Ordering::AcqRel) {
                        state.queued.remove(&entry.key());
                    }
                }
                RUNNING.with(|running| running.borrow_mut().push(entry.clone()));
                Entered(true)
            }
            None => Entered(false),
        }
    }

    impl Drop for Entered {
        fn drop(&mut self) {
            if self.0 {
                RUNNING.with(|running| running.borrow_mut().pop());
            }
        }
    }

    pub(super) fn queue_in(held: &Held, queue: &QueueId) {
        let Some(entry) = &held.0 else { return };
        let mut state = lock(&STATE);
        if !entry.ended.load(Ordering::Acquire) && !entry.queued.swap(true, Ordering::AcqRel) {
            state.queued.insert(entry.key(), (entry.clone(), queue.0));
        }
    }

    pub(super) struct Suspended {
        entries: Vec<Arc<Entry>>,
        /// The queue this thread serves, and the thread, while it is held.
        thread: Option<(u64, ThreadId)>,
    }

    pub(super) fn hold() -> Suspended {
        let entries: Vec<_> = RUNNING.with(|running| running.borrow().clone());
        let thread = SERVING
            .with(Cell::get)
            .map(|queue| (queue, std::thread::current().id()));
        let mut state = lock(&STATE);
        for entry in &entries {
            if entry.suspended.fetch_add(1, Ordering::AcqRel) == 0
                && !entry.ended.load(Ordering::Acquire)
            {
                remove(&mut state.names, entry.name);
                add(&mut state.suspended, entry.name);
            }
        }
        if let Some((queue, thread)) = thread {
            let held = &mut state.queues.entry(queue).or_default().held;
            match held.iter_mut().find(|(held, _)| *held == thread) {
                Some((_, depth)) => *depth += 1,
                None => held.push((thread, 1)),
            }
        }
        Suspended { entries, thread }
    }

    impl Drop for Suspended {
        fn drop(&mut self) {
            let mut state = lock(&STATE);
            let mut unparked = false;
            for entry in &self.entries {
                if entry.suspended.fetch_sub(1, Ordering::AcqRel) == 1
                    && !entry.ended.load(Ordering::Acquire)
                {
                    remove(&mut state.suspended, entry.name);
                    add(&mut state.names, entry.name);
                    unparked = true;
                }
            }
            if let Some((queue, thread)) = self.thread
                && let Some(threads) = state.queues.get_mut(&queue)
                && let Some(at) = threads.held.iter().position(|(held, _)| *held == thread)
            {
                threads.held[at].1 -= 1;
                if threads.held[at].1 == 0 {
                    threads.held.swap_remove(at);
                    unparked = true;
                }
            }
            if unparked {
                state.generation = state.generation.wrapping_add(1);
            }
        }
    }

    pub(super) struct QueueId(u64);

    impl QueueId {
        pub(super) fn new() -> Self {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            lock(&STATE).queues.insert(id, Threads::default());
            Self(id)
        }
    }

    impl Drop for QueueId {
        fn drop(&mut self) {
            lock(&STATE).queues.remove(&self.0);
        }
    }

    pub(super) struct Serving {
        queue: u64,
        previous: Option<u64>,
    }

    pub(super) fn serve(queue: &QueueId) -> Serving {
        lock(&STATE).queues.entry(queue.0).or_default().serving += 1;
        let previous = SERVING.with(|serving| serving.replace(Some(queue.0)));
        Serving {
            queue: queue.0,
            previous,
        }
    }

    impl Drop for Serving {
        fn drop(&mut self) {
            SERVING.with(|serving| serving.set(self.previous));
            if let Some(threads) = lock(&STATE).queues.get_mut(&self.queue) {
                threads.serving = threads.serving.saturating_sub(1);
            }
        }
    }

    struct Server {
        target: String,
        /// The holds of the requests waiting for it, by request.
        parked: Vec<(u64, super::Hold)>,
    }

    pub(super) struct ServerHold(u64);

    pub(super) fn hold_server(target: String) -> ServerHold {
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        lock(&SERVERS).insert(
            id,
            Server {
                target,
                parked: Vec::new(),
            },
        );
        ServerHold(id)
    }

    impl Drop for ServerHold {
        fn drop(&mut self) {
            let server = lock(&SERVERS).remove(&self.0);
            // The waiting requests may run from now: they count again before
            // their server answers them.
            drop(server);
            released();
        }
    }

    /// A request parked at a held server; dropping it ends the hold.
    pub(super) struct ParkedAtServer(u64);

    pub(super) fn park_at_server(target: &str) -> Option<ParkedAtServer> {
        let mut servers = lock(&SERVERS);
        let server = servers
            .values_mut()
            .find(|server| super::covers(&server.target, target))?;
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        server.parked.push((id, super::hold()));
        Some(ParkedAtServer(id))
    }

    impl Drop for ParkedAtServer {
        fn drop(&mut self) {
            let hold = {
                let mut servers = lock(&SERVERS);
                servers.values_mut().find_map(|server| {
                    let at = server.parked.iter().position(|(id, _)| *id == self.0)?;
                    Some(server.parked.remove(at))
                })
            };
            drop(hold);
        }
    }

    pub(super) fn released() {
        let mut state = lock(&STATE);
        state.releases += 1;
        state.generation = state.generation.wrapping_add(1);
    }

    pub(super) fn releases() -> usize {
        lock(&STATE).releases
    }

    pub(super) fn snapshot() -> super::Snapshot {
        let state = lock(&STATE);
        let held_names = state
            .counted()
            .iter()
            .map(|(name, count)| (name.to_string(), *count))
            .collect();
        super::Snapshot {
            held_names,
            generation: state.generation,
            releases: state.releases,
        }
    }

    pub(super) struct OptedOut;

    impl Drop for OptedOut {
        fn drop(&mut self) {
            OPTED_OUT.with(|depth| depth.set(depth.get() - 1));
        }
    }

    pub(super) fn long_lived(name: &'static str) -> OptedOut {
        *lock(&OPT_OUTS).entry(name).or_default() += 1;
        OPTED_OUT.with(|depth| depth.set(depth.get() + 1));
        OptedOut
    }

    pub(super) fn held() -> usize {
        lock(&STATE).counted().values().sum()
    }

    pub(super) fn held_names() -> Vec<(String, usize)> {
        lock(&STATE)
            .counted()
            .iter()
            .map(|(name, count)| (name.to_string(), *count))
            .collect()
    }

    pub(super) fn parked_names() -> Vec<(String, usize)> {
        let state = lock(&STATE);
        let mut parked = state.suspended.clone();
        for (name, count) in state.parked_queued() {
            *parked.entry(name).or_default() += count;
        }
        parked
            .iter()
            .map(|(name, count)| (name.to_string(), *count))
            .collect()
    }

    pub(super) fn opted_out() -> Vec<(&'static str, usize)> {
        lock(&OPT_OUTS).iter().map(|(n, c)| (*n, *c)).collect()
    }
}

#[cfg(not(feature = "work-ledger"))]
mod imp {
    use super::Name;

    pub(super) struct Held;
    pub(super) struct Entered;
    pub(super) struct Suspended;
    pub(super) struct QueueId;
    pub(super) struct Serving;
    pub(super) struct ServerHold;
    pub(super) struct ParkedAtServer;

    impl QueueId {
        pub(super) fn new() -> Self {
            Self
        }
    }

    pub(super) fn begin(_: Name) -> Held {
        Held
    }

    pub(super) struct Inherited;
    pub(super) struct EnteredMany;

    pub(super) fn running_here() -> Inherited {
        Inherited
    }

    pub(super) fn enter_inherited(_: &Inherited) -> EnteredMany {
        EnteredMany
    }

    pub(super) fn enter(_: &Held) -> Entered {
        Entered
    }

    pub(super) fn hold() -> Suspended {
        Suspended
    }

    pub(super) fn queue_in(_: &Held, _: &QueueId) {}

    pub(super) fn serve(_: &QueueId) -> Serving {
        Serving
    }

    pub(super) fn hold_server(_: String) -> ServerHold {
        ServerHold
    }

    pub(super) fn park_at_server(_: &str) -> Option<ParkedAtServer> {
        None
    }

    pub(super) fn releases() -> usize {
        0
    }

    pub(super) fn snapshot() -> super::Snapshot {
        super::Snapshot::default()
    }

    pub(super) struct OptedOut;

    pub(super) fn long_lived(_: &'static str) -> OptedOut {
        OptedOut
    }

    pub(super) fn held() -> usize {
        0
    }

    pub(super) fn held_names() -> Vec<(String, usize)> {
        Vec::new()
    }

    pub(super) fn parked_names() -> Vec<(String, usize)> {
        Vec::new()
    }

    pub(super) fn opted_out() -> Vec<(&'static str, usize)> {
        Vec::new()
    }
}

#[cfg(all(test, feature = "work-ledger"))]
mod tests {
    use super::*;

    // The ledger is process-wide and tests share the process, so each test
    // looks only at the names it made itself.
    fn count(name: &'static str) -> usize {
        held_names()
            .iter()
            .filter(|(held, _)| held == name)
            .map(|(_, count)| *count)
            .sum()
    }

    #[test]
    fn a_token_is_held_from_the_start_until_the_result_is_delivered() {
        let token = begin(Name::Op("test.held_until_delivery"));
        assert_eq!(count("test.held_until_delivery"), 1);
        assert!(held() >= 1);
        // The work's I/O having returned is not delivery.
        let result = 42;
        assert_eq!(count("test.held_until_delivery"), 1, "{result}");
        token.delivered();
        assert_eq!(count("test.held_until_delivery"), 0);
    }

    #[test]
    fn a_job_holds_its_token_until_it_has_posted_its_result() {
        let (post, inbox) = std::sync::mpsc::channel();
        let job = track_job(begin(Name::Op("test.job_posts")), move || {
            // While the job runs, and after its I/O, the token is held.
            assert_eq!(count("test.job_posts"), 1);
            post.send(7).unwrap();
            assert_eq!(count("test.job_posts"), 1);
        });
        assert_eq!(count("test.job_posts"), 1, "queued, not yet run");
        job();
        assert_eq!(inbox.recv().unwrap(), 7);
        assert_eq!(count("test.job_posts"), 0);
    }

    #[test]
    fn a_dropped_token_is_released() {
        let token = begin(Name::Op("test.dropped"));
        assert_eq!(count("test.dropped"), 1);
        drop(token);
        assert_eq!(count("test.dropped"), 0);
    }

    #[test]
    fn a_job_dropped_unrun_releases_its_token() {
        let job = track_job(begin(Name::Op("test.unrun")), || ());
        assert_eq!(count("test.unrun"), 1);
        drop(job);
        assert_eq!(count("test.unrun"), 0);
    }

    #[test]
    fn a_panic_releases_the_token() {
        let job = track_job(begin(Name::Op("test.panics")), || {
            panic!("synthetic job failure")
        });
        let ended = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
        assert!(ended.is_err());
        assert_eq!(count("test.panics"), 0);
    }

    #[test]
    fn two_tokens_of_one_name_are_counted_apart() {
        let first = begin(Name::Op("test.twice"));
        let second = begin(Name::Op("test.twice"));
        assert_eq!(count("test.twice"), 2);
        drop(first);
        assert_eq!(count("test.twice"), 1);
        drop(second);
        assert_eq!(count("test.twice"), 0);
    }

    #[test]
    fn an_opt_out_holds_nothing_and_is_counted_by_name() {
        let token = long_lived("test.opt_out", || begin(Name::Op("test.opted_out_work")));
        assert_eq!(count("test.opted_out_work"), 0);
        assert!(
            opted_out()
                .iter()
                .any(|(name, n)| *name == "test.opt_out" && *n >= 1)
        );
        drop(token);
        // After the opt-out, the same site takes tokens again.
        let after = begin(Name::Op("test.opted_out_work"));
        assert_eq!(count("test.opted_out_work"), 1);
        drop(after);
    }

    #[test]
    fn an_opt_out_ends_when_its_start_panics() {
        let ended = std::panic::catch_unwind(|| {
            long_lived("test.opt_out_panics", || panic!("synthetic start failure"))
        });
        assert!(ended.is_err());
        let token = begin(Name::Op("test.after_opt_out_panic"));
        assert_eq!(count("test.after_opt_out_panic"), 1);
        drop(token);
    }

    #[test]
    fn a_hold_suspends_the_running_work_and_gives_it_back() {
        let token = begin(Name::Op("test.parked"));
        let running = token.running();
        {
            let _hold = hold();
            assert_eq!(count("test.parked"), 0, "a parked job holds no token");
        }
        assert_eq!(count("test.parked"), 1);
        drop(running);
        drop(token);
        assert_eq!(count("test.parked"), 0);
    }

    #[test]
    fn a_job_that_inherits_the_running_work_parks_it_while_it_holds() {
        let token = begin(Name::Op("test.inherited"));
        let running = token.running();
        // The task waits for a job it spawned: the job inherits what runs now.
        let inherited = running_here();
        drop(running);
        assert_eq!(count("test.inherited"), 1, "no longer running here");
        std::thread::scope(|scope| {
            scope
                .spawn(|| {
                    let _entered = inherited.enter();
                    {
                        let _hold = hold();
                        assert_eq!(count("test.inherited"), 0, "the waiting task is parked");
                    }
                    assert_eq!(count("test.inherited"), 1, "it counts again after the hold");
                })
                .join()
                .unwrap();
            // Entering ended with the job: a later hold on that thread parks nothing.
            let _hold = hold();
            assert_eq!(count("test.inherited"), 1);
        });
        drop(token);
        assert_eq!(count("test.inherited"), 0);
    }

    #[test]
    fn a_token_dropped_during_a_hold_is_not_released_twice() {
        let token = begin(Name::Op("test.dropped_in_hold"));
        let running = token.running();
        let hold = hold();
        assert_eq!(count("test.dropped_in_hold"), 0);
        drop(running);
        drop(token);
        drop(hold);
        assert_eq!(count("test.dropped_in_hold"), 0);
        assert!(
            held_names()
                .iter()
                .all(|(name, _)| name != "test.dropped_in_hold")
        );
    }

    #[test]
    fn a_hold_outside_any_work_holds_nothing_in_the_ledger() {
        let before = count("test.unrelated");
        let unrelated = begin(Name::Op("test.unrelated"));
        // The token is not running on this thread, so a gate here is not
        // parking it.
        let _hold = hold();
        assert_eq!(count("test.unrelated"), before + 1);
        drop(unrelated);
    }

    #[test]
    fn a_task_holds_its_token_through_every_poll_until_it_ends() {
        use std::future::Future;
        let mut gate = Some(());
        let task = std::future::poll_fn(move |context| {
            if gate.take().is_some() {
                context.waker().wake_by_ref();
                std::task::Poll::Pending
            } else {
                std::task::Poll::Ready(())
            }
        });
        let mut task = Box::pin(track_task(begin(Name::Op("test.task")), Box::pin(task)));
        let waker = std::task::Waker::noop();
        let mut context = Context::from_waker(waker);
        assert!(task.as_mut().poll(&mut context).is_pending());
        assert_eq!(count("test.task"), 1);
        assert!(task.as_mut().poll(&mut context).is_ready());
        // Ended: the token goes with the task.
        drop(task);
        assert_eq!(count("test.task"), 0);
    }

    #[test]
    fn a_gate_inside_a_marked_await_suspends_the_token_and_gives_it_back() {
        use std::future::Future;
        let token = begin(Name::Op("test.marked"));
        let mut marked = Box::pin(marking(&token, async {
            let _hold = hold();
            assert_eq!(count("test.marked"), 0, "parked in a gate: not held");
        }));
        let mut context = Context::from_waker(std::task::Waker::noop());
        assert!(marked.as_mut().poll(&mut context).is_ready());
        drop(marked);
        assert_eq!(count("test.marked"), 1, "the gate opened: held again");
        token.delivered();
        assert_eq!(count("test.marked"), 0);
    }

    #[test]
    fn a_task_dropped_unfinished_releases_its_token() {
        let task = track_task(
            begin(Name::Op("test.task_dropped")),
            Box::pin(std::future::pending::<()>()),
        );
        assert_eq!(count("test.task_dropped"), 1);
        drop(task);
        assert_eq!(count("test.task_dropped"), 0);
    }

    fn parked(name: &'static str) -> usize {
        parked_names()
            .iter()
            .filter(|(parked, _)| parked == name)
            .map(|(_, count)| *count)
            .sum()
    }

    #[test]
    fn work_queued_behind_the_only_held_thread_is_parked() {
        let queue = Queue::new();
        let _serving = queue.serve();
        let head = begin(Name::Op("test.queue_head"));
        let queued = begin(Name::Op("test.queued_behind"));
        queued.queue_in(&queue);
        assert_eq!(count("test.queued_behind"), 1, "the thread is free");
        let running = head.running();
        let hold = hold();
        assert_eq!(count("test.queued_behind"), 0, "no thread can start it");
        assert_eq!(parked("test.queued_behind"), 1);
        assert_eq!(parked("test.queue_head"), 1);
        drop(hold);
        assert_eq!(count("test.queued_behind"), 1, "the thread is free again");
        assert_eq!(parked("test.queued_behind"), 0);
        drop(running);
        drop(head);
        drop(queued);
        assert_eq!(count("test.queued_behind"), 0);
    }

    #[test]
    fn work_queued_on_a_pool_with_a_free_thread_is_still_held() {
        let queue = std::sync::Arc::new(Queue::new());
        let (serving, served) = std::sync::mpsc::channel();
        let (end, ended) = std::sync::mpsc::channel::<()>();
        let other = queue.clone();
        // A second thread serves the queue and is not held.
        let free = std::thread::spawn(move || {
            let _serving = other.serve();
            serving.send(()).unwrap();
            ended.recv().unwrap();
        });
        served.recv().unwrap();
        let _serving = queue.serve();
        let head = begin(Name::Op("test.pool_head"));
        let queued = begin(Name::Op("test.pool_queued"));
        queued.queue_in(&queue);
        let running = head.running();
        let hold = hold();
        assert_eq!(count("test.pool_queued"), 1, "the free thread can start it");
        assert_eq!(parked("test.pool_queued"), 0);
        drop(hold);
        drop(running);
        end.send(()).unwrap();
        free.join().unwrap();
    }

    #[test]
    fn queued_work_that_starts_is_no_longer_parked_with_the_queue() {
        let queue = Queue::new();
        let _serving = queue.serve();
        let queued = begin(Name::Op("test.queued_started"));
        queued.queue_in(&queue);
        // It starts, and a gate parks it: suspended like any running work.
        let running = queued.running();
        let hold = hold();
        assert_eq!(count("test.queued_started"), 0);
        assert_eq!(parked("test.queued_started"), 1, "parked once, not twice");
        drop(hold);
        drop(running);
        assert_eq!(count("test.queued_started"), 1, "no longer queued");
        drop(queued);
    }

    #[test]
    fn a_parking_counts_the_work_again_at_its_release() {
        let parking = Parking::new();
        let token = begin(Name::Op("test.parking"));
        let running = token.running();
        parking.park();
        assert_eq!(count("test.parking"), 0);
        assert_eq!(parking.counted(), 0);
        // The release comes from the test, while the work is still parked on
        // its thread: it counts again before it wakes.
        parking.release();
        assert_eq!(count("test.parking"), 1);
        assert_eq!(parking.counted(), 1, "a release is counted");
        drop(running);
        drop(token);
    }

    #[test]
    fn the_holds_end_before_the_wake_runs() {
        let parking = Parking::new();
        let token = begin(Name::Op("test.wake_order"));
        let running = token.running();
        parking.park();
        assert_eq!(count("test.wake_order"), 0);
        let mut counted_at_the_wake = None;
        parking.release_then(|| counted_at_the_wake = Some(count("test.wake_order")));
        assert_eq!(
            counted_at_the_wake,
            Some(1),
            "the work holds its token again before the waiter is woken"
        );
        drop(running);
        drop(token);
    }

    #[test]
    fn a_dropped_park_guard_ends_the_parking_and_a_later_release_adds_nothing() {
        let parking = Parking::new();
        let token = begin(Name::Op("test.guard"));
        let running = token.running();
        let guard = parking.park_guard();
        assert_eq!(count("test.guard"), 0);
        drop(guard);
        assert_eq!(count("test.guard"), 1);
        assert_eq!(parking.counted(), 1, "the drop counted the release");
        // Another parking is released on another thread right here, between
        // the read above and the one below (a handshake, not a sleep). The
        // process-wide `releases()` would move; this parking's count cannot.
        let other = Parking::new();
        let (at_the_point, go) = std::sync::mpsc::channel();
        let (released, done) = std::sync::mpsc::channel();
        let releaser = std::thread::spawn(move || {
            go.recv().unwrap();
            other.release();
            released.send(()).unwrap();
        });
        at_the_point.send(()).unwrap();
        done.recv().unwrap();
        releaser.join().unwrap();
        parking.release();
        assert_eq!(count("test.guard"), 1);
        assert_eq!(
            parking.counted(),
            1,
            "already ended: not counted again, whatever else released meanwhile"
        );
        drop(running);
        drop(token);
    }

    #[test]
    fn a_park_after_the_release_holds_nothing() {
        let parking = Parking::new();
        parking.release();
        let token = begin(Name::Op("test.late_park"));
        let _running = token.running();
        parking.park();
        assert_eq!(count("test.late_park"), 1, "released already: not parked");
    }

    /// A request that waits until `ready` is set.
    fn request(ready: std::sync::Arc<std::sync::atomic::AtomicBool>) -> impl Future<Output = ()> {
        std::future::poll_fn(move |_| {
            if ready.load(std::sync::atomic::Ordering::SeqCst) {
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        })
    }

    #[test]
    fn a_request_to_a_held_server_is_parked_with_its_work_until_the_release() {
        let ready = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let server = hold_server("127.0.0.1:7101");
        let job = begin(Name::Op("test.server_job"));
        let job_running = job.running();
        let mut fetch = Box::pin(awaiting_server(
            begin(Name::Op("test.server_fetch")),
            server_target("http://127.0.0.1:7101/guide.xml"),
            request(ready.clone()),
        ));
        assert_eq!(count("test.server_fetch"), 1, "not polled yet");
        let mut context = Context::from_waker(std::task::Waker::noop());
        assert!(fetch.as_mut().poll(&mut context).is_pending());
        assert_eq!(count("test.server_fetch"), 0, "waits for a held server");
        assert_eq!(count("test.server_job"), 0, "and so does its job");
        let before = releases();
        drop(server);
        // Before the request is polled again: it may run from now.
        assert_eq!(count("test.server_fetch"), 1);
        assert_eq!(count("test.server_job"), 1);
        assert!(releases() > before);
        ready.store(true, std::sync::atomic::Ordering::SeqCst);
        assert!(fetch.as_mut().poll(&mut context).is_ready());
        drop(fetch);
        assert_eq!(count("test.server_fetch"), 0);
        drop(job_running);
        drop(job);
    }

    #[test]
    fn a_request_to_another_server_or_path_is_not_parked() {
        let ready = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let _server = hold_server("127.0.0.1:7202/xmltv.php");
        let mut context = Context::from_waker(std::task::Waker::noop());
        for (name, url) in [
            ("test.other_port", "http://127.0.0.1:72020/xmltv.php"),
            ("test.other_path", "http://127.0.0.1:7202/player_api.php"),
        ] {
            let mut fetch = Box::pin(awaiting_server(
                begin(Name::Op(name)),
                server_target(url),
                request(ready.clone()),
            ));
            assert!(fetch.as_mut().poll(&mut context).is_pending());
            assert_eq!(count(name), 1, "{url} is not held");
        }
        let mut held = Box::pin(awaiting_server(
            begin(Name::Op("test.held_path")),
            server_target("http://user@127.0.0.1:7202/xmltv.php?username=a"),
            request(ready),
        ));
        assert!(held.as_mut().poll(&mut context).is_pending());
        assert_eq!(count("test.held_path"), 0);
    }

    #[test]
    fn a_server_target_has_no_scheme_or_user() {
        assert_eq!(
            server_target("http://user:pw@127.0.0.1:80/a/b?c=d").as_deref(),
            Some("127.0.0.1:80/a/b?c=d")
        );
        assert_eq!(
            server_target("http://127.0.0.1:80").as_deref(),
            Some("127.0.0.1:80")
        );
        assert_eq!(server_target("no scheme"), None);
        assert!(covers("127.0.0.1:80", "127.0.0.1:80/x"));
        assert!(!covers("127.0.0.1:80", "127.0.0.1:8080/x"));
        assert!(covers("127.0.0.1:80/x", "127.0.0.1:80/x?y"));
        assert!(!covers("127.0.0.1:80/x", "127.0.0.1:80/xy"));
    }

    #[test]
    fn a_site_name_shows_the_operation_and_where_it_started_but_no_data() {
        let token = begin_here("test.site");
        let name = held_names()
            .into_iter()
            .map(|(name, _)| name)
            .find(|name| name.starts_with("test.site@"))
            .expect("the site's token is held");
        assert!(name.contains("work_ledger.rs:"), "{name}");
        drop(token);
    }

    #[test]
    fn snapshot_generation_advances_on_begin_drop_unpark_and_release() {
        let s0 = snapshot();
        let token = begin(Name::Op("test.snap_lifecycle"));
        let s1 = snapshot();
        assert!(s1.generation() > s0.generation());
        assert!(
            s1.held_names()
                .iter()
                .any(|(name, n)| name == "test.snap_lifecycle" && *n == 1)
        );

        let running = token.running();
        // Bare Hold unpark (without Parking::release) advances generation.
        let bare_hold = hold();
        let s_bare_parked = snapshot();
        assert!(
            s_bare_parked
                .held_names()
                .iter()
                .all(|(name, _)| name != "test.snap_lifecycle"),
            "held token is excluded from snapshot held_names"
        );
        drop(bare_hold);
        let s_bare_unparked = snapshot();
        assert!(s_bare_unparked.generation() > s_bare_parked.generation());
        assert!(
            s_bare_unparked
                .held_names()
                .iter()
                .any(|(name, n)| name == "test.snap_lifecycle" && *n == 1)
        );

        // Queue-thread unpark (without Parking::release) advances generation.
        let queue = Queue::new();
        let _serving = queue.serve();
        let queue_hold = hold();
        let s_queue_parked = snapshot();
        drop(queue_hold);
        let s_queue_unparked = snapshot();
        assert!(s_queue_unparked.generation() > s_queue_parked.generation());

        let parking = Parking::new();
        parking.park();
        let s2 = snapshot();
        assert!(
            s2.held_names()
                .iter()
                .all(|(name, _)| name != "test.snap_lifecycle"),
            "parked token is excluded from snapshot held_names"
        );

        parking.release();
        let s3 = snapshot();
        assert!(s3.generation() > s2.generation());
        assert!(s3.releases() > s2.releases());
        assert!(
            s3.held_names()
                .iter()
                .any(|(name, n)| name == "test.snap_lifecycle" && *n == 1)
        );

        drop(running);
        token.delivered();
        let s4 = snapshot();
        assert!(s4.generation() > s3.generation());
        assert!(
            s4.held_names()
                .iter()
                .all(|(name, _)| name != "test.snap_lifecycle")
        );
    }
}

#[cfg(all(test, not(feature = "work-ledger")))]
mod inert_tests {
    use super::*;

    #[test]
    fn without_the_feature_nothing_is_ever_held() {
        let token = begin_here("test.inert");
        let _running = token.running();
        let _hold = hold();
        assert_eq!(held(), 0);
        assert!(held_names().is_empty());
        let snap = snapshot();
        assert!(snap.is_empty());
        assert_eq!(snap.generation(), 0);
        assert_eq!(snap.releases(), 0);
        long_lived("test.inert_opt_out", || ());
        assert!(opted_out().is_empty());
    }

    #[test]
    fn a_token_without_the_feature_takes_no_space() {
        assert_eq!(std::mem::size_of::<Token>(), 0);
    }
}
