//! Contract tests for Patina's headless test harness and the NSH behaviors it
//! relies on (`settle`, manual/paused clock waits, gesture timing, `press`
//! failure semantics, and `on_pick` timeout reporting).
//!
//! Run `headless_contract::` first whenever updating `nsh.rev`. If a test here
//! fails after an NSH bump, audit the tests that depend on the old behavior
//! before updating the expected contract.

use std::cell::RefCell;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use nsh_core::element::{Root, signal, spawn};
use nsh_core::geometry::point;
use nsh_core::prelude::*;
use nsh_core::time::Clock;
use nsh_engine::EngineConfig;
use tokio::sync::oneshot;

use crate::Headless;

type GateSlot = Arc<Mutex<Option<oneshot::Receiver<&'static str>>>>;

static WORKER_GATE: Mutex<Option<GateSlot>> = Mutex::new(None);

fn install_worker_gate() -> oneshot::Sender<&'static str> {
    let (tx, rx) = oneshot::channel();
    let slot = Arc::new(Mutex::new(Some(rx)));
    *WORKER_GATE.lock().unwrap_or_else(|e| e.into_inner()) = Some(slot);
    tx
}

#[component]
fn HeldWorkerApp() -> impl IntoElement {
    let label = signal("Initial");
    let rx = WORKER_GATE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
        .and_then(|slot| slot.lock().unwrap_or_else(|e| e.into_inner()).take());
    if let Some(rx) = rx {
        let _task = spawn(async move {
            if let Ok(next) = rx.await {
                label.set(next);
            }
        });
    }
    view().child(text(move || label.get()))
}

#[component]
fn ShortTimerApp() -> impl IntoElement {
    let fired = signal(false);
    let _timer = set_timeout(Duration::from_millis(10), move || {
        fired.set(true);
    });
    view().child(text(move || {
        if fired.get() {
            "Timer fired"
        } else {
            "Waiting"
        }
    }))
}

#[component]
fn StaticApp() -> impl IntoElement {
    view().child(text("Steady"))
}

#[component]
fn DraggableBoxApp() -> impl IntoElement {
    view()
        .test_id("drag-box")
        .w(px(200.0))
        .h(px(200.0))
        .child(text("Drag me"))
}

#[component]
fn DisabledButtonApp() -> impl IntoElement {
    view().child(
        view()
            .test_id("disabled-btn")
            .disabled(true)
            .on_press(|| {})
            .child(text("Disabled")),
    )
}

static ENABLE_GATE: Mutex<Option<oneshot::Receiver<()>>> = Mutex::new(None);
static PRESS_ONCE_COUNT: AtomicUsize = AtomicUsize::new(0);

#[component]
fn DelayedEnableButtonApp() -> impl IntoElement {
    let disabled = signal(true);
    let pressed = signal(false);
    let rx = ENABLE_GATE.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some(rx) = rx {
        let _task = spawn(async move {
            if rx.await.is_ok() {
                disabled.set(false);
            }
        });
    }
    view().child(
        view()
            .test_id("delayed-btn")
            .disabled(move || disabled.get())
            .on_press(move || pressed.set(true))
            .child(text(
                move || if pressed.get() { "Pressed" } else { "Pending" },
            )),
    )
}

#[component]
fn SinglePressApp() -> impl IntoElement {
    view().child(
        view()
            .test_id("once-btn")
            .on_press(|| {
                PRESS_ONCE_COUNT.fetch_add(1, Ordering::SeqCst);
            })
            .child(text("Tap once")),
    )
}

#[component]
fn LongPressOnlyApp() -> impl IntoElement {
    let triggered = signal(false);
    view().child(
        view()
            .test_id("long-press-only")
            .on_long_press(move || triggered.set(true))
            .child(text(move || {
                if triggered.get() {
                    "Long pressed"
                } else {
                    "Hold me"
                }
            })),
    )
}

#[component]
fn SplashApp() -> impl IntoElement {
    let splash = signal(true);
    let _timer = set_timeout(Duration::from_millis(150), move || {
        splash.set(false);
    });
    view()
        .child(when(
            move || !splash.get(),
            || view().child(text("Splash cleared")),
        ))
        .child(when(
            move || splash.get(),
            || view().test_id("startup-splash").child(text("Loading")),
        ))
}

#[test]
fn settle_returns_while_worker_is_still_held() {
    let release = install_worker_gate();
    let mut app = Headless::start(EngineConfig::new(Root::of::<HeldWorkerApp>())).unwrap();
    app.wait_for("text:Initial").unwrap();

    // `settle` returns `true` promptly without waiting for external/background
    // work still held on a gate.
    assert!(
        app.settle(),
        "settle() must complete without waiting on a held worker"
    );
    assert!(app.shows("Initial"));
    assert!(!app.shows("Released"));

    // Releasing the gate lets the background task complete and update the screen.
    release.send("Released").unwrap();
    app.wait_for("text:Released").unwrap();
    assert!(app.shows("Released"));
}

#[test]
fn settle_on_system_clock_waits_for_short_timer() {
    let mut app = Headless::start(EngineConfig::new(Root::of::<ShortTimerApp>())).unwrap();
    app.settle();
    app.wait(Duration::ZERO).unwrap();
    assert!(
        app.shows("Timer fired"),
        "expected settle() on system clock to wait for a 10 ms timer"
    );
}

#[test]
fn wait_until_on_manual_clock_advances_in_100ms_steps_up_to_timeout() {
    let mut config = EngineConfig::new(Root::of::<StaticApp>());
    config.clock = Clock::manual(SystemTime::now());
    let mut app = Headless::start(config).unwrap();
    app.wait_for("text:Steady").unwrap();

    let clock = app.clock().clone();
    let start = clock.now();
    let timeout = Duration::from_millis(250);
    let scaled = crate::isolated::scaled_duration(timeout);
    let stamps = RefCell::new(Vec::new());

    let err = app
        .wait_until("never true", timeout, |screen| {
            stamps.borrow_mut().push(clock.now());
            screen.matches("text:Never").unwrap_or(false)
        })
        .expect_err("wait_until must time out when predicate stays false");
    assert!(
        err.contains("never true never happened"),
        "unexpected error: {err}"
    );

    let stamps = stamps.into_inner();
    assert!(
        stamps.len() >= 2,
        "expected multiple observations across manual-clock wait, got {}",
        stamps.len()
    );
    for pair in stamps.windows(2) {
        let step = pair[1].saturating_duration_since(pair[0]);
        assert!(
            step <= Duration::from_millis(100),
            "manual-clock wait jumped {} ms between looks (limit 100 ms)",
            step.as_millis()
        );
    }

    let total = clock.now().saturating_duration_since(start);
    assert_eq!(
        total, scaled,
        "expected wait_until to advance manual clock by the full scaled timeout"
    );
}

#[test]
fn wait_for_after_pause_clock_times_out_in_real_time_without_moving_clock() {
    let mut config = EngineConfig::new(Root::of::<StaticApp>());
    config.clock = Clock::manual(SystemTime::now());
    let mut app = Headless::start(config).unwrap();
    app.wait_for("text:Steady").unwrap();
    app.pause_clock().unwrap();

    let app_start = app.clock().now();
    let wall_start = Instant::now();
    let timeout = Duration::from_millis(120);
    let scaled = crate::isolated::scaled_duration(timeout);

    let err = app
        .wait_for_within("text:Missing", timeout)
        .expect_err("missing target must time out");
    assert!(err.contains("never happened"), "unexpected error: {err}");
    assert_eq!(
        app.clock().now(),
        app_start,
        "wait_for_within must not advance a paused manual clock"
    );
    assert!(
        wall_start.elapsed() >= scaled.saturating_sub(Duration::from_millis(20)),
        "paused-clock wait_for_within returned too early: {:?} < {:?}",
        wall_start.elapsed(),
        scaled
    );
}

#[test]
fn wait_after_pause_clock_only_passes_real_time_and_run_for_moves_exact_app_time() {
    let mut config = EngineConfig::new(Root::of::<StaticApp>());
    config.clock = Clock::manual(SystemTime::now());
    let mut app = Headless::start(config).unwrap();
    app.wait_for("text:Steady").unwrap();
    app.pause_clock().unwrap();

    let app_start = app.clock().now();
    let wall_start = Instant::now();
    app.wait(Duration::from_millis(80)).unwrap();
    assert_eq!(
        app.clock().now(),
        app_start,
        "wait() must not advance a paused manual clock"
    );
    assert!(
        wall_start.elapsed() >= Duration::from_millis(60),
        "wait() on a paused clock should elapse real time, elapsed {:?}",
        wall_start.elapsed()
    );

    let step = Duration::from_millis(250);
    app.run_for(step).unwrap();
    assert_eq!(
        app.clock().now().saturating_duration_since(app_start),
        step,
        "run_for() must advance the manual clock by exactly the requested duration"
    );
}

#[test]
fn drag_on_paused_clock_advances_expected_gesture_time() {
    let mut config = EngineConfig::new(Root::of::<DraggableBoxApp>());
    config.clock = Clock::manual(SystemTime::now());
    let mut app = Headless::start(config).unwrap();
    app.wait_for("id:drag-box").unwrap();
    app.pause_clock().unwrap();

    let before = app.clock().now();
    app.drag("id:drag-box", point(px(50.0), px(0.0))).unwrap();
    let elapsed = app.clock().now().saturating_duration_since(before);

    // Default DragOptions uses LANDING = 100 ms (5 display frames at 16.667 ms
    // since 6 * 16.667 ms > 100 ms) plus ceil(50 / 10) = 5 drag-step frames
    // = 10 display frames total.
    let expected = Duration::from_micros(16_667) * 10;
    assert_eq!(
        elapsed, expected,
        "drag(50 px) on a paused clock moved app time by {:?}, expected {:?}",
        elapsed, expected
    );
}

#[test]
fn nsh_press_fails_immediately_on_missing_or_disabled_target() {
    let mut app = Headless::start(EngineConfig::new(Root::of::<DisabledButtonApp>())).unwrap();
    app.wait_for("id:disabled-btn").unwrap();

    assert_eq!(app.screen().press_target("id:missing-btn"), Ok(None));
    assert_eq!(app.screen().press_target("id:disabled-btn"), Ok(None));

    let started = Instant::now();
    let missing_err = (*app)
        .press("id:missing-btn")
        .expect_err("NSH press on a missing target must fail");
    let disabled_err = (*app)
        .press("id:disabled-btn")
        .expect_err("NSH press on a disabled target must fail");

    assert!(
        started.elapsed() < Duration::from_secs(1),
        "NSH press should fail immediately, took {:?}",
        started.elapsed()
    );
    assert!(
        !missing_err.is_empty() && !disabled_err.is_empty(),
        "expected descriptive errors: missing={missing_err:?}, disabled={disabled_err:?}"
    );
}

#[test]
fn wait_until_with_on_pick_reports_full_timeout() {
    let mut app = Headless::start(EngineConfig::new(Root::of::<StaticApp>())).unwrap();
    app.wait_for("text:Steady").unwrap();
    app.on_pick(|_| Vec::new());

    let timeout = Duration::from_millis(150);
    let scaled = crate::isolated::scaled_duration(timeout);
    let err = app
        .wait_until("picker target", timeout, |screen| {
            screen.matches("text:Never").unwrap_or(false)
        })
        .expect_err("wait_until must time out");

    let expected = format!("picker target never happened in {} ms", scaled.as_millis());
    assert!(
        err.contains(&expected),
        "expected timeout error to name full timeout `{expected}`, got: {err}"
    );
}

#[test]
fn press_waits_for_held_worker_to_enable_button_while_press_now_fails() {
    let (tx, rx) = oneshot::channel();
    *ENABLE_GATE.lock().unwrap_or_else(|e| e.into_inner()) = Some(rx);

    let mut config = EngineConfig::new(Root::of::<DelayedEnableButtonApp>());
    config.clock = Clock::manual(SystemTime::now());
    let mut app = Headless::start(config).unwrap();
    app.wait_for("id:delayed-btn").unwrap();

    // While the worker is held, the button is disabled and press_now fails immediately.
    let err = app
        .press_now("id:delayed-btn")
        .expect_err("press_now must fail immediately while button is disabled");
    assert!(err.contains("disabled"), "unexpected error: {err}");

    let before = app.clock().now();
    // Release the worker; `press` waits for the button to become enabled without
    // advancing the manual clock, then presses it once.
    tx.send(()).unwrap();
    app.press("id:delayed-btn").unwrap();
    assert_eq!(
        app.clock().now(),
        before,
        "waiting inside press() must hold a manual clock still"
    );
    app.wait_for("text:Pressed").unwrap();
    assert!(app.shows("Pressed"));
}

#[test]
fn press_sends_tap_only_once() {
    PRESS_ONCE_COUNT.store(0, Ordering::SeqCst);
    let mut app = Headless::start(EngineConfig::new(Root::of::<SinglePressApp>())).unwrap();
    app.wait_for("id:once-btn").unwrap();

    app.press("id:once-btn").unwrap();
    assert_eq!(
        PRESS_ONCE_COUNT.load(Ordering::SeqCst),
        1,
        "press() must dispatch the tap exactly once"
    );
}

#[test]
fn long_press_on_long_press_only_target_dispatches_promptly() {
    let mut app = Headless::start(EngineConfig::new(Root::of::<LongPressOnlyApp>())).unwrap();
    app.wait_for("id:long-press-only").unwrap();

    let started = Instant::now();
    app.long_press("id:long-press-only").unwrap();
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "long_press() on an on_long_press-only target must not stall for WAIT, took {:?}",
        started.elapsed()
    );
    app.wait_for("text:Long pressed").unwrap();
    assert!(app.shows("Long pressed"));
}

#[test]
fn start_controlled_installs_and_pauses_manual_clock() {
    let mut app =
        Headless::start_controlled(EngineConfig::new(Root::of::<ShortTimerApp>())).unwrap();
    assert!(
        app.clock().is_manual(),
        "start_controlled must install a manual clock when config uses the system clock"
    );
    app.wait_for("text:Waiting").unwrap();
    let app_start = app.clock().now();
    let err = app
        .wait_for_within("text:Timer fired", Duration::from_millis(80))
        .expect_err("paused clock wait must not fire a 10 ms app timer");
    assert!(err.contains("never happened"), "unexpected error: {err}");
    assert_eq!(
        app.clock().now(),
        app_start,
        "start_controlled must keep app time frozen during waits"
    );

    app.run_for(Duration::from_millis(10)).unwrap();
    app.wait_for("text:Timer fired").unwrap();
    assert!(app.shows("Timer fired"));

    // Caller-provided manual clocks are preserved.
    let mut custom = EngineConfig::new(Root::of::<StaticApp>());
    custom.clock = Clock::manual(SystemTime::UNIX_EPOCH);
    let custom_app = Headless::start_controlled(custom).unwrap();
    assert_eq!(custom_app.clock().unix_ms(), 0.0);
}

#[test]
fn run_until_advances_app_time_step_by_step_up_to_limit() {
    let mut app =
        Headless::start_controlled(EngineConfig::new(Root::of::<ShortTimerApp>())).unwrap();
    app.wait_for("text:Waiting").unwrap();
    let before = app.clock().now();
    app.run_until("short timer fires", Duration::from_millis(250), |screen| {
        screen.shows("Timer fired")
    })
    .unwrap();
    let moved = app.clock().now().saturating_duration_since(before);
    assert!(
        moved > Duration::ZERO && moved <= crate::headless::PROGRESS_FRAME,
        "expected run_until to fire the 10 ms timer in one step, moved {moved:?}"
    );

    let mut steady =
        Headless::start_controlled(EngineConfig::new(Root::of::<StaticApp>())).unwrap();
    steady.wait_for("text:Steady").unwrap();
    let start = steady.clock().now();
    let limit = Duration::from_millis(200);
    let err = steady
        .run_until("never happens", limit, |screen| screen.shows("Never"))
        .expect_err("run_until must fail once max_app_time is exhausted");
    assert!(
        err.contains("never happened in 200 ms of app time"),
        "unexpected error: {err}"
    );
    assert_eq!(
        steady.clock().now().saturating_duration_since(start),
        limit,
        "run_until must stop at exactly max_app_time"
    );
}

#[test]
fn controlled_first_wait_clears_startup_splash_via_run_until() {
    let mut app = Headless::start_controlled(EngineConfig::new(Root::of::<SplashApp>())).unwrap();
    app.wait_for("id:startup-splash").unwrap();
    assert!(app.screen().matches("id:startup-splash").unwrap());
    app.wait_for("text:Splash cleared").unwrap();
    assert!(app.shows("Splash cleared"));
    assert!(!app.screen().matches("id:startup-splash").unwrap());

    // First-call run_until respects max_app_time (including Duration::ZERO)
    // without an unbudgeted readiness advance.
    let mut budgeted =
        Headless::start_controlled(EngineConfig::new(Root::of::<SplashApp>())).unwrap();
    let before = budgeted.clock().now();
    let err = budgeted
        .run_until(
            "splash cleared with zero budget",
            Duration::ZERO,
            |screen| screen.shows("Splash cleared"),
        )
        .expect_err("zero-budget run_until must not advance app time past the splash");
    assert!(
        err.contains("never happened in 0 ms of app time"),
        "unexpected error: {err}"
    );
    assert_eq!(
        budgeted.clock().now(),
        before,
        "zero-budget run_until must leave the manual clock untouched"
    );
}
