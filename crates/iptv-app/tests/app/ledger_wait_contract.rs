//! Contract tests for the harness's ledger wait: a step of any scenario module
//! waits for the off-engine work it started, and for nothing else
//! (`crates/iptv-test-headless/src/ledger_wait.rs`).
//!
//! Every module waits by default; this one is not excluded. Each test runs
//! alone in its own process, because the ledger is process-wide.

use std::time::Duration;

use iptv_import::work_ledger;
use nsh_core::element::{Root, signal, spawn};
use nsh_core::prelude::*;
use nsh_engine::EngineConfig;
use tokio::sync::oneshot;

use crate::Headless;

/// A button whose press starts off-engine work. The work holds a ledger token
/// and, when it ends, posts its result to a task of the engine.
#[component]
fn WorkApp() -> impl IntoElement {
    let shown = signal("idle");
    view().child(text(move || shown.get())).child(
        view()
            .test_id("go")
            .on_press(move || {
                let (post, result) = oneshot::channel();
                let job =
                    work_ledger::track_job(work_ledger::begin_here("contract.work"), move || {
                        // The work ends once the step has looked for it twice:
                        // it ends because the step waits for it.
                        while iptv_test_headless::ledger_wait::rounds() < 2 {
                            std::thread::yield_now();
                        }
                        let _ = post.send("done");
                    });
                std::thread::spawn(job);
                let _task = spawn(async move {
                    if let Ok(next) = result.await {
                        shown.set(next);
                    }
                });
            })
            .child(text("Go")),
    )
}

/// An app with one timer on the app's clock, armed as it mounts, and a
/// button. The result waits for nothing but app time, so the ledger holds
/// nothing.
#[component]
fn TimerApp() -> impl IntoElement {
    let shown = signal("idle");
    let _timer = set_timeout(Duration::from_secs(5), move || shown.set("fired"));
    view()
        .child(text(move || shown.get()))
        .child(view().test_id("go").on_press(|| {}).child(text("Go")))
}

#[test]
fn a_step_waits_for_the_work_it_started_and_applies_its_result() {
    let Some(_home) = isolated!() else { return };
    let mut app = Headless::start_controlled(EngineConfig::new(Root::of::<WorkApp>())).unwrap();
    app.press("id:go").unwrap();
    // No wait of the test's own: the step returned after the work ended and
    // the engine took its result.
    assert!(app.shows("done"), "the step returned before its work ended");
}

#[test]
fn a_step_does_not_wait_for_what_the_ledger_cannot_see() {
    let Some(_home) = isolated!() else { return };
    let mut app = Headless::start_controlled(EngineConfig::new(Root::of::<TimerApp>())).unwrap();
    app.press("id:go").unwrap();
    // An app timer is the engine's own business: no token, so no wait, and
    // the result is not there until app time reaches it.
    assert!(!app.shows("fired"), "the step waited for an app timer");
    app.run_until("the timer fires", Duration::from_secs(6), |screen| {
        screen.matches("text:fired") == Ok(true)
    })
    .unwrap();
}

/// A button whose press starts work that never ends: it holds a ledger token
/// and blocks on a channel whose sender is kept alive.
#[component]
fn StuckApp() -> impl IntoElement {
    view().child(
        view()
            .test_id("go")
            .on_press(|| {
                let (keep, never) = std::sync::mpsc::channel::<()>();
                let job =
                    work_ledger::track_job(work_ledger::begin_here("contract.stuck"), move || {
                        let _ = never.recv();
                    });
                std::thread::spawn(job);
                // The sender outlives the press: the job is never released.
                std::mem::forget(keep);
            })
            .child(text("Go")),
    )
}

#[test]
fn a_step_whose_work_never_ends_fails_at_its_bound_naming_the_token() {
    let Some(_home) = ({
        fn here() {}
        crate::isolated::run_with_env(
            ::std::any::type_name_of_val(&here),
            &[("IPTV_TEST_LEDGER_WAIT_LIMIT_MS", "50")],
        )
    }) else {
        return;
    };
    let mut app = Headless::start_controlled(EngineConfig::new(Root::of::<StuckApp>())).unwrap();
    // Real-time watchdog, well past the 50 ms bound: if the bound path is
    // missing the step never returns, so end the process with a clear message.
    let (done, watching) = std::sync::mpsc::channel::<()>();
    let watchdog_limit = crate::isolated::scaled_duration(std::time::Duration::from_secs(5));
    std::thread::spawn(move || {
        if watching
            .recv_timeout(watchdog_limit)
            .is_err_and(|e| e == std::sync::mpsc::RecvTimeoutError::Timeout)
        {
            eprintln!(
                "bound did not fire: the step was still waiting {:?} after a 50 ms bound",
                watchdog_limit
            );
            std::process::exit(101);
        }
    });
    let result = app.press("id:go");
    let _ = done.send(());
    let err = result.expect_err("the step must fail at its bound");
    assert!(
        err.contains("work was still in flight after 50 ms"),
        "{err}"
    );
    assert!(err.contains("contract.stuck@"), "{err}");
}

/// The hold of the scenario's parked job (each test has a process of its
/// own).
fn parking() -> work_ledger::Parking {
    static PARKING: std::sync::OnceLock<work_ledger::Parking> = std::sync::OnceLock::new();
    PARKING.get_or_init(work_ledger::Parking::new).clone()
}

/// Two threads serve one queue, as the refresh pool's two workers do. The
/// button parks a job on one of them on purpose and queues a job on the queue
/// that nothing has started: the other thread is free, so the queued job is
/// runnable and the step must wait for it. (Were it parked while *any*
/// thread is held, the step would end at once and see the old state.) The
/// free thread starts it after the wait's second look, and posts its result.
#[component]
fn PoolApp() -> impl IntoElement {
    let parking = parking();
    let shown = signal("idle");
    view().child(text(move || shown.get())).child(
        view()
            .test_id("go")
            .on_press(move || {
                let queue = std::sync::Arc::new(work_ledger::Queue::new());
                let (post, result) = oneshot::channel();
                let parked = parking.clone();
                let held_queue = queue.clone();
                // Both threads serve the queue, one of them parked, before the
                // press returns: the step then sees the queue as it is.
                let (ready, both) = std::sync::mpsc::channel();
                let parked_ready = ready.clone();
                let held =
                    work_ledger::track_job(work_ledger::begin_here("contract.parked"), move || {
                        let _serving = held_queue.serve();
                        parked.park();
                        parked_ready.send(()).unwrap();
                        while !parked.is_released() {
                            std::thread::yield_now();
                        }
                    });
                std::thread::spawn(held);
                let queued = work_ledger::begin_here("contract.queued");
                queued.queue_in(&queue);
                std::thread::spawn(move || {
                    let _serving = queue.serve();
                    ready.send(()).unwrap();
                    while iptv_test_headless::ledger_wait::rounds() < 2 {
                        std::thread::yield_now();
                    }
                    let _running = queued.running();
                    let _ = post.send("done");
                });
                both.recv().unwrap();
                both.recv().unwrap();
                let _task = spawn(async move {
                    if let Ok(next) = result.await {
                        shown.set(next);
                    }
                });
            })
            .child(text("Go")),
    )
}

#[test]
fn a_step_waits_for_a_free_workers_job_beside_a_held_one() {
    let Some(_home) = isolated!() else { return };
    let mut app = Headless::start_controlled(EngineConfig::new(Root::of::<PoolApp>())).unwrap();
    app.press("id:go").unwrap();
    // The step neither waited out its bound for the parked job nor left
    // before the free worker's job ended.
    assert!(
        app.shows("done"),
        "the step did not wait for the runnable job"
    );
    parking().release();
}

/// A writer lane parked on purpose with a write queued behind it, and a
/// reader lane of its own. The button queues both; the read runs and posts
/// its result, the write waits for the writer.
#[component]
fn LanesApp() -> impl IntoElement {
    let parking = parking();
    let shown = signal("idle");
    view().child(text(move || shown.get())).child(
        view()
            .test_id("go")
            .on_press(move || {
                let writer = std::sync::Arc::new(work_ledger::Queue::new());
                let (post, result) = oneshot::channel();
                let queued_write = work_ledger::begin_here("contract.write");
                queued_write.queue_in(&writer);
                let parked = parking.clone();
                let lane = writer.clone();
                let hold = work_ledger::track_job(
                    work_ledger::begin_here("contract.writer_held"),
                    move || {
                        let _serving = lane.serve();
                        parked.park();
                        while !parked.is_released() {
                            std::thread::yield_now();
                        }
                        // The write behind it runs once the writer is free.
                        let _running = queued_write.running();
                    },
                );
                std::thread::spawn(hold);
                let reader = work_ledger::Queue::new();
                let read =
                    work_ledger::track_job(work_ledger::begin_here("contract.read"), move || {
                        let _serving = reader.serve();
                        while iptv_test_headless::ledger_wait::rounds() < 2 {
                            std::thread::yield_now();
                        }
                        let _ = post.send("read");
                    });
                std::thread::spawn(read);
                let _task = spawn(async move {
                    if let Ok(next) = result.await {
                        shown.set(next);
                    }
                });
            })
            .child(text("Go")),
    )
}

#[test]
fn a_step_waits_for_a_read_while_the_writer_is_held() {
    let Some(_home) = isolated!() else { return };
    let mut app = Headless::start_controlled(EngineConfig::new(Root::of::<LanesApp>())).unwrap();
    app.press("id:go").unwrap();
    assert!(app.shows("read"), "the step did not wait for the read");
    parking().release();
}

/// A job parked on purpose, which posts its result once released and looked
/// for by the wait. A second button records what the screen held when it was
/// pressed.
#[component]
fn ReleaseApp() -> impl IntoElement {
    let parking = parking();
    let shown = signal("idle");
    let saw = signal("nothing");
    view()
        .child(text(move || shown.get()))
        .child(text(move || saw.get()))
        .child(
            view()
                .test_id("go")
                .on_press(move || {
                    let (post, result) = oneshot::channel();
                    let parked = parking.clone();
                    let job = work_ledger::track_job(
                        work_ledger::begin_here("contract.until_released"),
                        move || {
                            parked.park();
                            while !parked.is_released() {
                                std::thread::yield_now();
                            }
                            // Released: it ends once the wait has looked twice
                            // more, so only a wait for the release ends it.
                            let base = iptv_test_headless::ledger_wait::rounds();
                            while iptv_test_headless::ledger_wait::rounds() < base + 2 {
                                std::thread::yield_now();
                            }
                            let _ = post.send("done");
                        },
                    );
                    std::thread::spawn(job);
                    let _task = spawn(async move {
                        if let Ok(next) = result.await {
                            shown.set(next);
                        }
                    });
                })
                .child(text("Go")),
        )
        .child(
            view()
                .test_id("look")
                .on_press(move || {
                    saw.set(if shown.get() == "done" {
                        "saw done"
                    } else {
                        "saw stale"
                    });
                })
                .child(text("Look")),
        )
}

/// What a release lets run is waited for before the next step acts: a gate
/// release, a server's `serve()` and `hold_reports(false)` all count as
/// releases the same way (`Parking::release`). Fails with the settle point at
/// a release (`settle_releases`) removed: the step then acts on the old
/// state.
#[test]
fn a_step_after_a_release_waits_for_the_work_it_let_run() {
    let Some(_home) = isolated!() else { return };
    let mut app = Headless::start_controlled(EngineConfig::new(Root::of::<ReleaseApp>())).unwrap();
    app.press("id:go").unwrap();
    assert!(app.shows("idle"), "the parked job posted nothing yet");
    parking().release();
    app.press("id:look").unwrap();
    assert!(
        app.shows("saw done"),
        "the step acted before the work the release let run had ended"
    );
}
