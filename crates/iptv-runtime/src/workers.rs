//! Bounded refresh execution. Work for the visible source precedes background work.
//!
//! The workers come from the owner's execution port. A host without workers
//! (a cooperative browser executor) gets a pool that refuses work, which
//! imports report as busy.
use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex};

use iptv_import::work_ledger;

pub(crate) type Work = Box<dyn FnOnce() + Send>;
const PARALLEL: usize = 2;
const WAITING: usize = 32;

#[derive(Default)]
struct State {
    visible: VecDeque<Work>,
    background: VecDeque<Work>,
    active: usize,
    closed: bool,
}

struct Shared {
    state: Mutex<State>,
    ready: Condvar,
    finished: Condvar,
    /// The pool's queue in the work ledger: its workers serve it, so queued
    /// work is parked only while every worker is parked.
    queue: work_ledger::Queue,
}

impl Default for Shared {
    fn default() -> Self {
        Self {
            state: Mutex::default(),
            ready: Condvar::new(),
            finished: Condvar::new(),
            queue: work_ledger::Queue::new(),
        }
    }
}

pub(crate) struct Pool {
    shared: Arc<Shared>,
    /// Workers that started; with none, work is refused.
    workers: usize,
    capacity: usize,
}
impl Pool {
    fn new(execution: &dyn crate::execution::Execution, parallel: usize, capacity: usize) -> Self {
        let shared = Arc::new(Shared::default());
        let mut workers = 0;
        for index in 0..parallel {
            let shared = shared.clone();
            match execution.worker(
                format!("iptv-refresh-{index}"),
                Box::new(move || work(&shared)),
            ) {
                Ok(()) => workers += 1,
                Err(error) => log::error!("iptv refresh: cannot start a worker: {error}"),
            }
        }
        Self {
            shared,
            workers,
            capacity,
        }
    }
    /// The production pool: two refreshes at once, a bounded queue behind.
    pub(crate) fn standard(execution: &dyn crate::execution::Execution) -> Self {
        Self::new(execution, PARALLEL, WAITING)
    }
    #[cfg_attr(feature = "work-ledger", track_caller)]
    pub(crate) fn submit(&self, visible: bool, work: Work) -> bool {
        // Held from the queue until the work has run, or until it is
        // dropped unrun (a full queue or a closed pool).
        let token = work_ledger::begin_here("workers.submit");
        token.queue_in(&self.shared.queue);
        let work = crate::ledger::tracked_job(token, work);
        let mut state = self
            .shared
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if self.workers == 0
            || state.closed
            || state.visible.len() + state.background.len() >= self.capacity
        {
            drop(state);
            return false;
        }
        if visible {
            state.visible.push_back(work);
        } else {
            state.background.push_back(work);
        }
        self.shared.ready.notify_one();
        true
    }
}
impl Pool {
    pub(crate) fn close(&self) {
        let (dropped_visible, dropped_background) = {
            let mut state = self
                .shared
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            state.closed = true;
            let visible = std::mem::take(&mut state.visible);
            let background = std::mem::take(&mut state.background);
            self.shared.ready.notify_all();
            (visible, background)
        };
        drop((dropped_visible, dropped_background));
    }

    pub(crate) fn is_drained(&self) -> bool {
        let state = self
            .shared
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        state.closed && state.active == 0
    }

    /// Stops accepting or starting queued work and waits up to `limit` for
    /// active workers to finish and release any open staging connections.
    pub(crate) fn close_and_drain(&self, limit: std::time::Duration) -> bool {
        let start = crate::time::Instant::now();
        self.close();
        let remaining = limit.saturating_sub(start.elapsed());
        let state = self
            .shared
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (state, _) = self
            .shared
            .finished
            .wait_timeout_while(state, remaining, |state| state.active != 0)
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        state.active == 0
    }
}
impl Drop for Pool {
    fn drop(&mut self) {
        self.close();
    }
}

struct ActiveJob<'a>(&'a Shared);

impl Drop for ActiveJob<'_> {
    fn drop(&mut self) {
        let mut state = self
            .0
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        state.active = state.active.saturating_sub(1);
        if state.active == 0 {
            self.0.finished.notify_all();
        }
    }
}

/// One worker: runs queued work, the visible source's first, until the
/// pool closes.
fn work(shared: &Shared) {
    let _serving = shared.queue.serve();
    loop {
        let work = {
            let mut state = shared
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            loop {
                if state.closed {
                    return;
                }
                if let Some(work) = state
                    .visible
                    .pop_front()
                    .or_else(|| state.background.pop_front())
                {
                    state.active += 1;
                    break work;
                }
                state = shared
                    .ready
                    .wait(state)
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
            }
        };
        let _active = ActiveJob(shared);
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).is_err() {
            log::error!("iptv refresh: task panicked; worker remains available");
        }
    }
}

/// One hold of the report hook. A waiter keeps its own parking so a
/// subsequent hold cannot capture it again before it wakes.
#[cfg(feature = "test-support")]
#[derive(Default)]
struct Reports {
    held: bool,
    waiting: usize,
    parking: work_ledger::Parking,
}

#[cfg(feature = "test-support")]
impl Reports {
    fn park(&mut self) -> Option<work_ledger::Parking> {
        if !self.held {
            return None;
        }
        self.parking.park();
        self.waiting += 1;
        Some(self.parking.clone())
    }

    fn still_waiting(&self, parking: &work_ledger::Parking) -> bool {
        !parking.is_released()
    }
}

/// Synthetic conditions of one owner's workers, for the headless tests: a
/// queue that refuses work, and an import held just before it reports.
#[cfg(feature = "test-support")]
#[derive(Default)]
pub(crate) struct Hooks {
    refusals: std::sync::atomic::AtomicUsize,
    reports: Mutex<Reports>,
    pub(crate) wizard_reports_delivered: std::sync::atomic::AtomicUsize,
    /// How many of the next Sports guide reads get no time at all.
    expired_reads: std::sync::atomic::AtomicU32,
    truncated_reads: std::sync::atomic::AtomicU32,
    /// A gate that parks one Sports guide read's answer, after `skip` more reads.
    read_gate: Mutex<(u32, Option<Arc<crate::testing::GateState>>)>,
    released: Condvar,
    publication: Mutex<Option<Arc<crate::testing::GateState>>>,
    source_preparation: Mutex<Option<Arc<crate::testing::GateState>>>,
    drained: Mutex<Option<Arc<crate::testing::GateState>>>,
    admission_closed: Mutex<Option<Arc<crate::testing::GateState>>>,
    drain_limit: Mutex<Option<std::time::Duration>>,
    ui_callbacks: Arc<std::sync::atomic::AtomicU64>,
}
#[cfg(feature = "test-support")]
impl Hooks {
    pub(crate) fn hold_read_after(&self, skip: u32) -> crate::TestGate {
        let gate = crate::TestGate::new();
        *self.read_gate.lock().unwrap() = (skip, Some(gate.0.clone()));
        gate
    }
    /// The gate for this read, once `skip` reads have gone by.
    pub(crate) fn take_read_gate(&self) -> Option<Arc<crate::testing::GateState>> {
        let mut held = self.read_gate.lock().unwrap();
        if held.0 > 0 {
            held.0 -= 1;
            return None;
        }
        held.1.take()
    }
    pub(crate) fn expire_next_reads(&self, count: u32) {
        self.expired_reads
            .store(count, std::sync::atomic::Ordering::SeqCst);
    }
    /// Whether this read is one of those that get no time.
    pub(crate) fn take_read_expiry(&self) -> bool {
        self.expired_reads
            .try_update(
                std::sync::atomic::Ordering::SeqCst,
                std::sync::atomic::Ordering::SeqCst,
                |left| left.checked_sub(1),
            )
            .is_ok()
    }
    pub(crate) fn truncate_next_reads(&self, count: u32) {
        self.truncated_reads
            .store(count, std::sync::atomic::Ordering::SeqCst);
    }
    /// Whether this read stops its channel scan after reading one channel.
    pub(crate) fn take_read_truncation(&self) -> bool {
        self.truncated_reads
            .try_update(
                std::sync::atomic::Ordering::SeqCst,
                std::sync::atomic::Ordering::SeqCst,
                |left| left.checked_sub(1),
            )
            .is_ok()
    }
    pub(crate) fn hold_source_preparation(&self) -> crate::TestGate {
        let gate = crate::TestGate::new();
        *self.source_preparation.lock().unwrap() = Some(gate.0.clone());
        gate
    }
    #[cfg(feature = "native")]
    pub(crate) fn take_source_preparation(&self) -> Option<Arc<crate::testing::GateState>> {
        self.source_preparation.lock().unwrap().take()
    }
    pub(crate) fn observe_admission_close(&self) -> crate::TestGate {
        let gate = crate::TestGate::new();
        *self.admission_closed.lock().unwrap() = Some(gate.0.clone());
        gate
    }
    pub(crate) fn admission_closed(&self) {
        if let Some(gate) = self.admission_closed.lock().unwrap().take() {
            gate.acknowledge();
        }
    }
    #[cfg(test)]
    pub(crate) fn set_drain_limit(&self, limit: Option<std::time::Duration>) {
        *self.drain_limit.lock().unwrap() = limit;
    }
    pub(crate) fn drain_limit(&self) -> Option<std::time::Duration> {
        *self.drain_limit.lock().unwrap()
    }
    pub(crate) fn observe_drain(&self) -> crate::TestGate {
        let gate = crate::TestGate::new();
        *self.drained.lock().unwrap() = Some(gate.0.clone());
        gate
    }
    pub(crate) fn drained(&self) {
        if let Some(gate) = self.drained.lock().unwrap().take() {
            gate.acknowledge();
        }
    }
    pub(crate) fn hold_publication(&self) -> crate::TestGate {
        let gate = crate::TestGate::new();
        *self.publication.lock().unwrap() = Some(gate.0.clone());
        gate
    }
    pub(crate) fn before_publication(&self) {
        let pause = self.publication.lock().unwrap().take();
        if let Some(pause) = pause {
            pause.pause();
        }
    }
    pub(crate) fn refuse(&self) -> bool {
        use std::sync::atomic::Ordering::SeqCst;
        self.refusals
            .try_update(SeqCst, SeqCst, |left| left.checked_sub(1))
            .is_ok()
    }
    fn reports(&self) -> std::sync::MutexGuard<'_, Reports> {
        self.reports
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    pub(crate) fn refuse_work(&self, count: usize) {
        self.refusals
            .store(count, std::sync::atomic::Ordering::SeqCst);
    }
    pub(crate) fn hold_reports(&self, held: bool) {
        if held {
            let mut reports = self.reports();
            if !reports.held {
                reports.held = true;
                reports.parking = work_ledger::Parking::new();
            }
        } else {
            self.release();
        }
    }
    pub(crate) fn reports_waiting(&self) -> usize {
        self.reports().waiting
    }
    pub(crate) fn before_report(&self) {
        let mut reports = self.reports();
        let Some(parking) = reports.park() else {
            return;
        };
        while reports.still_waiting(&parking) {
            reports = self
                .released
                .wait(reports)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
    }
    pub(crate) fn release(&self) {
        let mut reports = self.reports();
        reports.held = false;
        // Retire the whole group before another hold can begin. Old waiters
        // must never decrement the new group's count as they wake.
        reports.waiting = 0;
        reports.parking.release();
        drop(reports);
        self.released.notify_all();
    }
    pub(crate) fn record_ui_callback(&self) {
        self.ui_callbacks
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
    pub(crate) fn ui_callback_counter(&self) -> Arc<std::sync::atomic::AtomicU64> {
        Arc::clone(&self.ui_callbacks)
    }
}

/// The pool's queue in the work ledger: queued work is parked only while
/// every worker is.
#[cfg(all(test, feature = "native", feature = "work-ledger"))]
mod ledger_tests {
    use std::sync::mpsc;

    use iptv_import::work_ledger::{self, Parking};

    use super::Pool;

    #[cfg(feature = "test-support")]
    #[test]
    fn duplicate_report_hold_keeps_the_waiting_worker_parked() {
        let hooks = super::Hooks::default();
        hooks.hold_reports(true);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let token = work_ledger::begin(work_ledger::Name::Op("report.duplicate"));
                let _running = token.running();
                hooks.before_report();
            });
            let deadline = std::time::Instant::now()
                + iptv_net::testing::scaled_duration(std::time::Duration::from_secs(5));
            while hooks.reports_waiting() == 0 {
                if std::time::Instant::now() >= deadline {
                    hooks.release();
                    panic!("worker never parked");
                }
                std::thread::yield_now();
            }
            hooks.hold_reports(true);
            let still_parked = work_ledger::parked_names()
                .iter()
                .any(|(name, count)| name == "report.duplicate" && *count == 1);
            hooks.release();
            assert!(still_parked, "duplicate hold lost the waiting worker");
        });
        assert_eq!(hooks.reports_waiting(), 0);
    }

    #[cfg(feature = "test-support")]
    #[test]
    fn rearming_a_report_hold_before_wake_keeps_the_previous_release() {
        let hooks = super::Hooks::default();
        hooks.hold_reports(true);
        // Pause at the condvar handoff, then rearm before the waiter
        // gets the mutex back. Only the next worker belongs to this hold.
        let first = hooks.reports().park().unwrap();
        assert_eq!(hooks.reports_waiting(), 1);
        hooks.release();
        hooks.hold_reports(true);
        assert_eq!(hooks.reports_waiting(), 0);
        let second = hooks.reports().park().unwrap();
        assert!(first.is_released());
        assert!(!second.is_released());
        assert_eq!(hooks.reports_waiting(), 1);
        hooks.release();
        assert!(second.is_released());
        assert_eq!(hooks.reports_waiting(), 0);
    }

    #[cfg(feature = "test-support")]
    #[test]
    fn report_hold_traces_match_shared_contract() {
        const TRACES: &str = include_str!("../../../contracts/stability/report-traces.tsv");
        assert_eq!(TRACES.lines().count(), 1 + 3 + 9 + 27 + 81);
        for line in TRACES.lines() {
            let (trace, expected) = line
                .split_once('\t')
                .expect("report trace and expected state");
            // Start at the condvar handoff. A wake checks the same predicate
            // as before_report, even if another hold intervened.
            let hooks = super::Hooks::default();
            hooks.hold_reports(true);
            let token = work_ledger::begin(work_ledger::Name::Op("report.contract_trace"));
            let running = token.running();
            let parking = hooks
                .reports()
                .park()
                .expect("initial hold must park original worker");
            let mut waiting = true;

            if trace != "-" {
                for event in trace.chars() {
                    match event {
                        'H' => hooks.hold_reports(true),
                        'R' => hooks.release(),
                        'W' => waiting = waiting && hooks.reports().still_waiting(&parking),
                        other => panic!("unknown event `{other}` in trace `{trace}`"),
                    }
                }
            }

            let parked = work_ledger::parked_names()
                .iter()
                .any(|(name, count)| name == "report.contract_trace" && *count == 1);
            let observed = [hooks.reports().held, parked, parking.is_released(), waiting]
                .map(|bit| if bit { "1" } else { "0" })
                .join("\t");
            hooks.release();
            drop(running);
            token.delivered();

            assert_eq!(
                observed, expected,
                "trace {trace}: closed, parked, releasedOnce, waiting"
            );
        }
    }

    fn count(names: Vec<(String, usize)>, line: u32) -> usize {
        let name = format!("workers.submit@crates/iptv-runtime/src/workers.rs:{line}");
        names
            .iter()
            .filter(|(held, _)| *held == name)
            .map(|(_, count)| *count)
            .sum()
    }

    /// Work that parks on `parking` until it is released, then waits for
    /// `end`. It says when it is parked.
    fn parked_job(
        parking: Parking,
        parked: mpsc::Sender<()>,
        end: mpsc::Receiver<()>,
    ) -> super::Work {
        Box::new(move || {
            parking.park();
            parked.send(()).unwrap();
            end.recv().unwrap();
        })
    }

    #[test]
    fn a_free_workers_job_is_held_and_queued_work_parks_only_when_both_are_held() {
        let pool = Pool::new(&crate::native::execution::NativeExecution, 2, 4);
        let first = Parking::new();
        let (first_parked, first_is_parked) = mpsc::channel();
        let (end_first, first_ends) = mpsc::channel();
        assert!(pool.submit(true, parked_job(first.clone(), first_parked, first_ends)));
        first_is_parked.recv().unwrap();
        // The second worker is free: its job runs, and is held.
        let (started, second_started) = mpsc::channel();
        let (park_second, second_parks) = mpsc::channel::<()>();
        let second = Parking::new();
        let parking = second.clone();
        let (second_parked, second_is_parked) = mpsc::channel();
        let (end_second, second_ends) = mpsc::channel::<()>();
        let second_line = line!() + 1;
        assert!(pool.submit(
            true,
            Box::new(move || {
                started.send(()).unwrap();
                second_parks.recv().unwrap();
                parking.park();
                second_parked.send(()).unwrap();
                second_ends.recv().unwrap();
            })
        ));
        second_started.recv().unwrap();
        assert_eq!(count(work_ledger::held_names(), second_line), 1, "runnable");
        // Now both workers are parked: queued work cannot start.
        park_second.send(()).unwrap();
        second_is_parked.recv().unwrap();
        let (ran, third_ran) = mpsc::channel();
        let queued_line = line!() + 1;
        assert!(pool.submit(true, Box::new(move || ran.send(()).unwrap())));
        assert_eq!(count(work_ledger::held_names(), queued_line), 0);
        assert_eq!(count(work_ledger::parked_names(), queued_line), 1);
        // One release frees a worker: the queued work counts again at once.
        first.release();
        assert_eq!(count(work_ledger::held_names(), queued_line), 1);
        end_first.send(()).unwrap();
        third_ran.recv().unwrap();
        second.release();
        end_second.send(()).unwrap();
    }
}

#[cfg(all(test, feature = "native"))]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    fn pool(parallel: usize, capacity: usize) -> Pool {
        Pool::new(
            &crate::native::execution::NativeExecution,
            parallel,
            capacity,
        )
    }

    #[test]
    fn a_host_without_workers_refuses_refresh_work() {
        struct Idle;
        impl crate::execution::CooperativeHost for Idle {
            fn spawn(&self, _: crate::execution::Task) {}
            fn delay(&self, _: Duration) -> crate::execution::Task {
                Box::pin(std::future::pending())
            }
            fn now(&self) -> Duration {
                Duration::ZERO
            }
        }
        let execution = crate::execution::Cooperative::new(Arc::new(Idle));
        let pool = Pool::standard(&execution);
        assert!(!pool.submit(true, Box::new(|| panic!("no worker runs refused work"))));
    }

    #[test]
    fn a_panicking_source_does_not_remove_a_worker() {
        let pool = pool(1, 2);
        let (tx, rx) = mpsc::channel();
        assert!(pool.submit(false, Box::new(|| panic!("synthetic refresh failure"))));
        assert!(pool.submit(
            false,
            Box::new(move || {
                tx.send(()).unwrap();
            })
        ));
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
    }

    #[test]
    fn visible_source_runs_before_queued_background_and_queue_is_bounded() {
        let pool = pool(1, 2);
        let (started, running) = mpsc::channel();
        let (release, blocked) = mpsc::channel();
        assert!(pool.submit(
            false,
            Box::new(move || {
                started.send(()).unwrap();
                blocked.recv().unwrap();
            })
        ));
        running.recv_timeout(Duration::from_secs(5)).unwrap();
        let (order, received) = mpsc::channel();
        let background = order.clone();
        assert!(pool.submit(
            false,
            Box::new(move || background.send("background").unwrap())
        ));
        assert!(pool.submit(true, Box::new(move || order.send("visible").unwrap())));
        assert!(!pool.submit(true, Box::new(|| panic!("rejected work must not run"))));
        release.send(()).unwrap();
        assert_eq!(
            received.recv_timeout(Duration::from_secs(5)).unwrap(),
            "visible"
        );
        assert_eq!(
            received.recv_timeout(Duration::from_secs(5)).unwrap(),
            "background"
        );
    }

    #[test]
    fn many_sources_share_two_workers() {
        let pool = pool(2, 32);
        let (started, received) = mpsc::channel();
        for source in 0..20 {
            let started = started.clone();
            assert!(pool.submit(
                false,
                Box::new(move || {
                    // The receiver owns the release. Even unwinding drops every
                    // sender, including any still queued in the start channel.
                    let (release, held) = mpsc::channel::<()>();
                    if started.send((source, release)).is_ok() {
                        let _ = held.recv();
                    }
                })
            ));
        }
        drop(started);
        let first = received.recv_timeout(Duration::from_secs(5)).unwrap();
        let second = received.recv_timeout(Duration::from_secs(5)).unwrap();
        // Both workers have taken their jobs and cannot return before release.
        let active = pool.shared.state.lock().unwrap().active;
        let snapshot = (pool.workers, active);
        drop((first, second));
        for _ in 2..20 {
            drop(received.recv_timeout(Duration::from_secs(5)).unwrap());
        }
        assert_eq!(snapshot, (2, 2));
    }

    #[test]
    fn close_and_drain_drops_queued_work_and_waits_for_active_worker() {
        use std::sync::atomic::{AtomicBool, Ordering};

        let pool = pool(1, 4);
        let (started_tx, started_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let queued_ran = Arc::new(AtomicBool::new(false));
        let queued_ran_worker = Arc::clone(&queued_ran);

        assert!(pool.submit(
            true,
            Box::new(move || {
                started_tx.send(()).unwrap();
                release_rx.recv_timeout(Duration::from_secs(5)).unwrap();
            })
        ));
        started_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(pool.submit(
            false,
            Box::new(move || {
                queued_ran_worker.store(true, Ordering::SeqCst);
            })
        ));

        assert!(!pool.close_and_drain(Duration::ZERO));
        assert!(!pool.submit(true, Box::new(|| panic!("closed pool must refuse work"))));
        release_tx.send(()).unwrap();
        assert!(pool.close_and_drain(Duration::from_secs(5)));
        assert!(!queued_ran.load(Ordering::SeqCst));
    }

    #[test]
    fn close_and_drain_completes_after_a_panicking_worker() {
        let pool = pool(1, 2);
        let (tx, rx) = mpsc::channel();
        assert!(pool.submit(false, Box::new(|| panic!("synthetic refresh panic"))));
        assert!(pool.submit(
            false,
            Box::new(move || {
                tx.send(()).unwrap();
            })
        ));
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(pool.close_and_drain(Duration::from_secs(5)));
    }

    #[test]
    fn close_drops_queued_work_outside_pool_state_lock() {
        use std::sync::atomic::{AtomicBool, Ordering};

        let pool = Arc::new(pool(1, 4));
        let (started_tx, started_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let dropped = Arc::new(AtomicBool::new(false));

        assert!(pool.submit(
            true,
            Box::new(move || {
                started_tx.send(()).unwrap();
                let _ = release_rx.recv();
            })
        ));
        started_rx.recv_timeout(Duration::from_secs(5)).unwrap();

        struct ReentrantDrop {
            pool: Arc<Pool>,
            dropped: Arc<AtomicBool>,
        }
        impl Drop for ReentrantDrop {
            fn drop(&mut self) {
                // Re-entering Pool methods from a queued closure's Drop must
                // not deadlock against shared.state.
                assert!(!self.pool.is_drained());
                assert!(!self.pool.submit(true, Box::new(|| {})));
                self.dropped.store(true, Ordering::SeqCst);
            }
        }
        let guard = ReentrantDrop {
            pool: Arc::clone(&pool),
            dropped: Arc::clone(&dropped),
        };
        assert!(pool.submit(
            false,
            Box::new(move || {
                let _guard = guard;
            })
        ));

        assert!(!pool.close_and_drain(Duration::ZERO));
        assert!(dropped.load(Ordering::SeqCst));
        let _ = release_tx.send(());
        assert!(pool.close_and_drain(Duration::from_secs(5)));
    }
}
