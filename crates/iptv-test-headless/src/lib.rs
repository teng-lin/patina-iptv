//! Shared headless test harness wrapper with timeout scaling, panic capture,
//! file-picker answering, and target-waiting presses.
//!
//! Direct wait methods (`wait_for`, `wait_for_within`, `wait_for_gone`, and
//! `wait_until`) scale their timeout deadlines by [`wait_scale`]. Methods
//! advancing simulated time (`run_for`, `wait`, `fast_forward`) remain unscaled
//! to preserve deterministic test advancement and playback timing.

pub mod panic_guard;

pub use panic_guard::{PanicGuard, ThreadRecorder};

use nsh_core::TextEngine;
use nsh_core::picker::{Pick, PickedFile};
use nsh_engine::EngineConfig;
use nsh_testing::{DragOptions, Screen};
use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Default timeout for playlist and guide imports in headless scenarios.
pub const IMPORT: Duration = Duration::from_secs(20);

/// The app time an import's progress loop sleeps between two reports
/// (`iptv_runtime`'s `PROGRESS_FRAME`). What the loop does once the import
/// ends (show the playlist, stop playback, keep a guide check) waits behind
/// it: wait for that with [`Headless::wait_outside_paced`] or
/// [`Headless::wait_for_import`].
pub const PROGRESS_FRAME: Duration = Duration::from_millis(100);

/// Parses a wait scale factor from an environment variable value or raw string.
/// Returns 1 for missing, empty, invalid, non-positive, or overflow values.
pub fn parse_wait_scale(raw: Option<&str>) -> u32 {
    raw.and_then(|s| s.trim().parse::<u32>().ok())
        .filter(|&v| v >= 1)
        .unwrap_or(1)
}

/// Factor scaling scenario waits and timeouts (default 1).
pub fn wait_scale() -> u32 {
    let var = std::env::var("IPTV_TEST_WAIT_SCALE").ok();
    parse_wait_scale(var.as_deref())
}

/// Scales duration `d` by `factor` with saturation.
pub fn scale_duration_by(d: Duration, factor: u32) -> Duration {
    d.saturating_mul(factor)
}

/// Scales duration `d` by [`wait_scale`].
pub fn scaled_duration(d: Duration) -> Duration {
    scale_duration_by(d, wait_scale())
}

/// What the user picks for a pick the app asks for ([`Headless::on_pick`]).
type PickHandler = Box<dyn FnMut(&Pick) -> Vec<PickedFile> + Send>;

/// The files the user picks ([`Headless::on_pick`]), and how many picks they
/// answered.
pub struct Picker {
    handler: Mutex<PickHandler>,
    answered: AtomicUsize,
}

impl Picker {
    fn answer(&self, pick: &Pick) -> Vec<PickedFile> {
        self.answered.fetch_add(1, Ordering::SeqCst);
        (self.handler.lock().unwrap_or_else(|e| e.into_inner()))(pick)
    }

    /// A pick the app asked for that nobody answered yet.
    fn pending(&self, screen: &Screen) -> bool {
        screen.picks().len() > self.answered.load(Ordering::SeqCst)
    }
}

const TRANSIENT_CONTROL_IDS: &[&str] = &[
    "startup-splash",
    "play-bar-layer",
    "player-panels",
    "player-top-bar",
    "player-controls",
    "player-actions",
    "player-banner",
    "player-card",
    "chooser-items",
    "menu-layer",
    "description-layer",
    "channel-list-layer",
    "multiview-picker",
    "multiview-menu",
    "settings-layer",
    "settings-screen",
    "settings-editor",
    "playlists-screen",
    "playlists-task",
    "parental-layer",
    "quit-confirm",
    "swipe-preview",
    "keep-picture-mode",
    "favorites-editor",
    "search-screen",
    "vod-screen",
    "app-update-panel",
    "app-update-notice",
    "play-bar-airplay-picker",
    "store-startup-failure",
    "store-recovery-confirm-fresh",
    "remote-editor-screen",
    "organization-screen",
    "custom-groups-screen",
    "guide-sources-screen",
    "guide-inspection-screen",
    "guide-repair-screen",
    "recording-delete-confirmation",
];

fn mounted_transient_controls(screen: &Screen) -> Vec<&'static str> {
    let nodes = screen.layout_nodes();
    TRANSIENT_CONTROL_IDS
        .iter()
        .copied()
        .filter(|target| {
            nodes
                .iter()
                .any(|node| node.test_id.as_deref() == Some(*target))
        })
        .collect()
}

/// Formats clock and transient-control diagnostics appended to wait errors.
pub fn format_wait_diagnostics(
    is_manual_clock: bool,
    app_time_moved: Duration,
    mounted_controls: &[&str],
) -> String {
    let clock_kind = if is_manual_clock { "manual" } else { "system" };
    let controls = if mounted_controls.is_empty() {
        "none".to_owned()
    } else {
        mounted_controls.join(", ")
    };
    format!(
        "clock={clock_kind}, app_time_moved={} ms, mounted_controls=[{controls}]",
        app_time_moved.as_millis()
    )
}

/// A wrapper around [`nsh_testing::Headless`] that scales wait timeouts,
/// answers late file picks, waits for press/drag targets, and fails the test
/// if its engine thread caught any panics.
///
/// Field declaration order is load-bearing: `inner` is declared before `panics`
/// so Rust drops and joins the engine thread before [`PanicGuard`] checks
/// recorded panics (catching panics during root disposal and shutdown too).
pub struct Headless {
    inner: nsh_testing::Headless,
    ready_for_input: bool,
    picker: Option<Arc<Picker>>,
    clock_paused: bool,
    panics: PanicGuard,
}

impl Headless {
    fn wait_diagnostics(&self, app_start: nsh_core::time::Instant) -> String {
        let moved = self.clock().now().saturating_duration_since(app_start);
        let mounted = mounted_transient_controls(self.screen());
        format_wait_diagnostics(self.clock().is_manual(), moved, &mounted)
    }

    fn enrich_wait_error(&self, err: String, app_start: nsh_core::time::Instant) -> String {
        format!("{err} ({})", self.wait_diagnostics(app_start))
    }

    /// Observe initial mounts normally, but wait for the startup splash to
    /// clear before dispatching user input.
    pub fn ready_for_input(&mut self) -> Result<(), String> {
        if !self.ready_for_input {
            self.wait_until("initial app frame", Duration::from_secs(20), |screen| {
                !screen.layout_nodes().is_empty()
            })?;
            self.wait_for_gone("id:startup-splash", Duration::from_secs(20))?;
            self.ready_for_input = true;
        }
        Ok(())
    }

    /// Waits with a manual clock held still until `selector` resolves to an
    /// enabled press target. Invalid or ambiguous selectors fail immediately;
    /// timeouts fall through so NSH's own press reports missing/disabled state.
    fn wait_for_press_target(&mut self, selector: &str) -> Result<(), String> {
        if self.screen().press_target(selector)?.is_some() {
            return Ok(());
        }
        let immediate_err = std::cell::RefCell::new(None::<String>);
        let wait_res = self.with_paused_clock(|app| {
            app.wait_until(
                &format!("`{selector}` pressable"),
                nsh_testing::WAIT,
                |screen| match screen.press_target(selector) {
                    Ok(Some(_)) => true,
                    Ok(None) => false,
                    Err(err) => {
                        *immediate_err.borrow_mut() = Some(err);
                        true
                    }
                },
            )
        });
        if let Some(err) = immediate_err.into_inner() {
            return Err(err);
        }
        match wait_res {
            Ok(()) => Ok(()),
            Err(err) if err.contains(" never happened in ") => Ok(()),
            Err(err) => Err(err),
        }
    }

    /// Waits with a manual clock held still until `selector` matches an enabled
    /// long-press target. NSH's `long_press` accepts `LongPress`, `Press`, or
    /// `Touch` handlers, so `on_long_press`-only controls (which return `None`
    /// from `Screen::press_target`) are treated as ready once mounted and
    /// enabled. Invalid or ambiguous selectors fail immediately; timeouts fall
    /// through to NSH's own `long_press` error.
    fn wait_for_long_press_target(&mut self, selector: &str) -> Result<(), String> {
        let ready = |screen: &Screen| -> Result<bool, String> {
            if screen.press_target(selector)?.is_some() {
                return Ok(true);
            }
            if !screen.matches(selector)? {
                return Ok(false);
            }
            screen.enabled(selector)
        };
        if ready(self.screen())? {
            return Ok(());
        }
        let immediate_err = std::cell::RefCell::new(None::<String>);
        let wait_res = self.with_paused_clock(|app| {
            app.wait_until(
                &format!("`{selector}` long-pressable"),
                nsh_testing::WAIT,
                |screen| match ready(screen) {
                    Ok(found) => found,
                    Err(err) => {
                        *immediate_err.borrow_mut() = Some(err);
                        true
                    }
                },
            )
        });
        if let Some(err) = immediate_err.into_inner() {
            return Err(err);
        }
        match wait_res {
            Ok(()) => Ok(()),
            Err(err) if err.contains(" never happened in ") => Ok(()),
            Err(err) => Err(err),
        }
    }

    /// Waits with a manual clock held still until `selector` matches a visible
    /// view for `drag` / `drag_and_hold`. Invalid selectors fail immediately;
    /// timeouts fall through to NSH's own drag error.
    fn wait_for_drag_target(&mut self, selector: &str) -> Result<(), String> {
        if self.screen().matches(selector)? {
            return Ok(());
        }
        let immediate_err = std::cell::RefCell::new(None::<String>);
        let wait_res = self.with_paused_clock(|app| {
            app.wait_until(
                &format!("`{selector}` visible"),
                nsh_testing::WAIT,
                |screen| match screen.matches(selector) {
                    Ok(found) => found,
                    Err(err) => {
                        *immediate_err.borrow_mut() = Some(err);
                        true
                    }
                },
            )
        });
        if let Some(err) = immediate_err.into_inner() {
            return Err(err);
        }
        match wait_res {
            Ok(()) => Ok(()),
            Err(err) if err.contains(" never happened in ") => Ok(()),
            Err(err) => Err(err),
        }
    }

    pub fn press(&mut self, selector: &str) -> Result<(), String> {
        self.ready_for_input()?;
        self.wait_for_press_target(selector)?;
        self.inner.press(selector)
    }

    /// Presses `selector` immediately without waiting for it to appear or
    /// become enabled (for negative assertions and optional-control probes).
    pub fn press_now(&mut self, selector: &str) -> Result<(), String> {
        self.ready_for_input()?;
        self.inner.press(selector)
    }

    pub fn long_press(&mut self, selector: &str) -> Result<(), String> {
        self.ready_for_input()?;
        self.wait_for_long_press_target(selector)?;
        self.inner.long_press(selector)
    }

    pub fn wait_for_dialog(&mut self, title: &str, timeout: Duration) -> Result<(), String> {
        let app_start = self.clock().now();
        let scaled = scaled_duration(timeout);
        let deadline = Instant::now() + scaled;
        while !self
            .inner
            .pending_dialog()
            .is_some_and(|dialog| dialog.title.as_deref() == Some(title))
        {
            if self.inner.screen().sent(&nsh_core::Command::ExitApp) {
                return Err(self.enrich_wait_error(
                    format!("app exited before alert dialog `{title}` opened"),
                    app_start,
                ));
            }
            let Some(left) = deadline.checked_duration_since(Instant::now()) else {
                return Err(self.enrich_wait_error(
                    format!(
                        "alert dialog `{title}` never opened in {} ms",
                        scaled.as_millis()
                    ),
                    app_start,
                ));
            };
            self.inner
                .next_change(left.min(Duration::from_millis(50)))
                .map_err(|err| self.enrich_wait_error(err, app_start))?;
        }
        Ok(())
    }

    pub fn drag(
        &mut self,
        selector: &str,
        by: nsh_core::geometry::Point<nsh_core::prelude::Points>,
    ) -> Result<(), String> {
        self.ready_for_input()?;
        self.wait_for_drag_target(selector)?;
        self.inner.drag(selector, by, DragOptions::default())
    }

    pub fn drag_and_hold(
        &mut self,
        selector: &str,
        by: nsh_core::geometry::Point<nsh_core::prelude::Points>,
    ) -> Result<(), String> {
        self.ready_for_input()?;
        self.wait_for_drag_target(selector)?;
        self.inner
            .drag_and_hold(selector, by, DragOptions::default())
    }

    pub fn press_key(&mut self, key: &str) -> Result<(), String> {
        self.ready_for_input()?;
        self.inner.press_key(key)
    }

    pub fn back(&mut self) -> Result<(), String> {
        self.ready_for_input()?;
        self.inner.back()
    }

    /// Process-wide `nsh-extra` registry shared across `Headless` instances in
    /// the same process so overlapping roots (e.g. cold-start restart tests) do
    /// not deadlock on `FakeShare`'s `FAKES_IN_USE` condvar.
    fn extra_registry() -> nsh_core::element::Registry {
        static EXTRA: std::sync::LazyLock<nsh_core::element::Registry> =
            std::sync::LazyLock::new(nsh_extra::registry);
        EXTRA.clone()
    }

    /// Starts the headless application runner with `config`.
    pub fn start(config: EngineConfig) -> std::io::Result<Self> {
        Self::start_with_text_engine(config, || nsh_core::ApproxTextEngine)
    }

    /// Starts the headless runner using a custom text engine.
    pub fn start_with_text_engine<M, F>(
        mut config: EngineConfig,
        factory: F,
    ) -> std::io::Result<Self>
    where
        M: TextEngine + 'static,
        F: FnOnce() -> M + Send + 'static,
    {
        config.ui_sets.push(Self::extra_registry());
        let (panics, recorder) = PanicGuard::new();
        match nsh_testing::Headless::start_with_text_engine(config, move || {
            recorder.register_current_thread();
            factory()
        }) {
            Ok(inner) => Ok(Self {
                inner,
                ready_for_input: false,
                picker: None,
                clock_paused: false,
                panics,
            }),
            Err(err) => {
                let _ = panics.into_panics();
                Err(err)
            }
        }
    }

    /// Drains panics caught on this engine thread so far while continuing to
    /// watch it for later panics (including during shutdown).
    pub fn take_panics(&mut self) -> Vec<String> {
        self.panics.take_panics()
    }

    /// Shuts down the engine and returns all panics caught on its thread
    /// without asserting.
    pub fn into_panics(self) -> Vec<String> {
        let Self { inner, panics, .. } = self;
        drop(inner);
        panics.into_panics()
    }

    /// Pauses a manual clock so waits and settling do not advance app time.
    pub fn pause_clock(&mut self) -> Result<(), String> {
        self.inner.pause_clock()?;
        self.clock_paused = true;
        Ok(())
    }

    /// Resumes a paused manual clock.
    pub fn resume_clock(&mut self) -> Result<(), String> {
        self.inner.resume_clock()?;
        self.clock_paused = false;
        Ok(())
    }

    /// Runs `f` with a manual clock paused, restoring its earlier paused state
    /// on every return path (errors included).
    fn with_paused_clock<T>(
        &mut self,
        f: impl FnOnce(&mut Self) -> Result<T, String>,
    ) -> Result<T, String> {
        let should_pause = self.clock().is_manual() && !self.clock_paused;
        if should_pause {
            self.pause_clock()?;
        }
        let result = f(self);
        if should_pause {
            let resume = self.resume_clock();
            return result.and_then(|value| resume.map(|()| value));
        }
        result
    }

    /// The user picks the files `handler` returns whenever the app asks
    /// (`Picker.pickFiles`), as [`nsh_testing::Headless::on_pick`]. A step
    /// answers only a pick asked for before it settles, and the app asks from
    /// a task that may run later; the waits below answer such a late pick.
    pub fn on_pick(&mut self, handler: impl FnMut(&Pick) -> Vec<PickedFile> + Send + 'static) {
        let picker = Arc::new(Picker {
            handler: Mutex::new(Box::new(handler)),
            // Picks asked for before this one were answered already.
            answered: AtomicUsize::new(self.inner.picks().len()),
        });
        let steps = picker.clone();
        self.inner.on_pick(move |pick| steps.answer(pick));
        self.picker = Some(picker);
    }

    /// Waits up to `timeout` for `done`, answering every pick the app asks
    /// for meanwhile ([`Headless::on_pick`]). The time left: the caller's own
    /// wait then checks `done` (and reports it) as it would have.
    fn answering_picks(&mut self, timeout: Duration, done: impl Fn(&Screen) -> bool) -> Duration {
        let Some(picker) = self.picker.clone() else {
            return timeout;
        };
        let deadline = Instant::now() + timeout;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let waited = self
                .inner
                .wait_until("a pick or the condition", left, |screen| {
                    picker.pending(screen) || done(screen)
                });
            if waited.is_err() || !picker.pending(self.inner.screen()) {
                return deadline.saturating_duration_since(Instant::now());
            }
            let Some(pick) = self.inner.pending_pick() else {
                return deadline.saturating_duration_since(Instant::now());
            };
            let files = picker.answer(&pick);
            if self.inner.answer_pick(files).is_err() {
                return deadline.saturating_duration_since(Instant::now());
            }
        }
    }

    /// Checks whether the screen currently displays an exact plain text string.
    ///
    /// Rejects selector prefixes (`id:`, `text:`, `role:`, `label:`, `view:`)
    /// because [`nsh_testing::Headless::shows`] compares plain text; passing a
    /// selector always returns `false`. Use `app.screen().matches(selector).unwrap()`
    /// for selectors.
    #[track_caller]
    pub fn shows(&self, text: &str) -> bool {
        assert!(
            !["id:", "text:", "role:", "label:", "view:"]
                .iter()
                .any(|p| text.starts_with(p)),
            "`shows` compares plain text; use `screen().matches({text:?})`"
        );
        self.inner.shows(text)
    }

    /// Replaces the remaining-budget timeout reported by `nsh_testing` after
    /// [`Self::answering_picks`] consumed part or all of `full` with the full
    /// wait timeout so timeout errors never report `0 ms`.
    fn rewrite_wait_timeout(err: String, reported: Duration, full: Duration) -> String {
        if reported == full {
            return err;
        }
        let from = format!(" never happened in {} ms", reported.as_millis());
        let to = format!(" never happened in {} ms", full.as_millis());
        err.replacen(&from, &to, 1)
    }

    /// The step `waitFor(<selector>)`: applies batches until a view on
    /// screen matches `selector`, waiting scaled [`nsh_testing::WAIT`] at most.
    pub fn wait_for(&mut self, selector: &str) -> Result<(), String> {
        self.wait_for_within(selector, nsh_testing::WAIT)
    }

    /// [`Headless::wait_for`], waiting scaled `timeout` at most.
    pub fn wait_for_within(&mut self, selector: &str, timeout: Duration) -> Result<(), String> {
        let app_start = self.clock().now();
        let timeout = scaled_duration(timeout);
        let left = self.answering_picks(timeout, |screen| screen.matches(selector).unwrap_or(true));
        self.inner
            .wait_for_within(selector, left)
            .map_err(|err| Self::rewrite_wait_timeout(err, left, timeout))
            .map_err(|err| self.enrich_wait_error(err, app_start))
    }

    /// The step `waitFor(<selector>, gone)`: applies batches until no view
    /// on screen matches `selector`, waiting scaled `timeout` at most.
    pub fn wait_for_gone(&mut self, selector: &str, timeout: Duration) -> Result<(), String> {
        let app_start = self.clock().now();
        let timeout = scaled_duration(timeout);
        let left =
            self.answering_picks(timeout, |screen| !screen.matches(selector).unwrap_or(false));
        self.inner
            .wait_for_gone(selector, left)
            .map_err(|err| Self::rewrite_wait_timeout(err, left, timeout))
            .map_err(|err| self.enrich_wait_error(err, app_start))
    }

    /// Answers any file pick the app has asked for and nobody answered yet,
    /// while the manual clock is paused and bounded by `deadline`.
    fn answer_pending_picks(&mut self, deadline: Instant) -> Result<(), String> {
        let Some(picker) = self.picker.clone() else {
            return Ok(());
        };
        while Instant::now() < deadline && picker.pending(self.inner.screen()) {
            let Some(pick) = self.inner.pending_pick() else {
                return Err("a pending pick disappeared before it could be answered".into());
            };
            let files = picker.answer(&pick);
            self.inner.answer_pick(files)?;
        }
        Ok(())
    }

    /// Applies batches until `done` holds for the screen, scaled `timeout` at most.
    ///
    /// Moves a manual clock while it waits, as [`Headless::wait_for`] does,
    /// unless [`Headless::pause_clock`] holds it. To wait for a worker while a
    /// key is held or an app timer runs, use [`Headless::wait_until_fixed_clock`].
    pub fn wait_until(
        &mut self,
        what: &str,
        timeout: Duration,
        done: impl Fn(&Screen) -> bool,
    ) -> Result<(), String> {
        let app_start = self.clock().now();
        let timeout = scaled_duration(timeout);
        let left = self.answering_picks(timeout, &done);
        self.inner
            .wait_until(what, left, done)
            .map_err(|err| Self::rewrite_wait_timeout(err, left, timeout))
            .map_err(|err| self.enrich_wait_error(err, app_start))
    }

    /// Waits until `done`, which reads state outside the screen (a database
    /// row, a mock server's requests, a native fake), scaled `timeout` at
    /// most; the app runs meanwhile. Unlike [`Headless::wait_until`], which
    /// looks again only when the app sends a batch (so an idle screen would
    /// wait out the whole timeout), this looks again at least every 50 ms.
    ///
    /// On a manual clock, the clock stays fixed so real-thread latency cannot
    /// push app timers (such as the play bar's auto-hide) ahead of the awaited
    /// work. Use [`Headless::wait_outside_advancing`] only when the awaited
    /// event itself requires an app timer to fire.
    pub fn wait_outside(
        &mut self,
        what: &str,
        timeout: Duration,
        done: impl FnMut() -> bool,
    ) -> Result<(), String> {
        let app_start = self.clock().now();
        let scaled = scaled_duration(timeout);
        let deadline = Instant::now() + scaled;
        let done = std::cell::RefCell::new(done);
        let result = self.with_paused_clock(|app| {
            loop {
                if app.clock().is_manual() {
                    app.inner.fast_forward(Duration::ZERO)?;
                }
                app.answer_pending_picks(deadline)?;
                if (done.borrow_mut())() {
                    return Ok(());
                }
                if Instant::now() >= deadline {
                    return Err(format!(
                        "{what} never happened in {} ms",
                        scaled.as_millis()
                    ));
                }
                let left = deadline.saturating_duration_since(Instant::now());
                let slice = left.min(Duration::from_millis(50));
                let picker = app.picker.clone();
                match app.inner.wait_until(what, slice, |screen| {
                    picker.as_ref().is_some_and(|p| p.pending(screen)) || (done.borrow_mut())()
                }) {
                    Ok(()) => {
                        if (done.borrow_mut())() {
                            return Ok(());
                        }
                    }
                    Err(err) if err.contains(" never happened in ") => {
                        if (done.borrow_mut())() {
                            return Ok(());
                        }
                        if Instant::now() >= deadline {
                            return Err(format!(
                                "{what} never happened in {} ms",
                                scaled.as_millis()
                            ));
                        }
                    }
                    Err(err) => {
                        if err.contains("the app left") && (done.borrow_mut())() {
                            return Ok(());
                        }
                        return Err(err);
                    }
                }
            }
        });
        result.map_err(|err| self.enrich_wait_error(err, app_start))
    }

    /// Like [`Headless::wait_outside`], for state that waits behind a known
    /// app timer which may come round more than once: an import's progress
    /// loop sleeps `period` of app time between reports
    /// ([`PROGRESS_FRAME`]) before it hands over its result.
    ///
    /// Looks with the clock fixed for `period` of real time; only when that
    /// look ends without `done` does a manual clock move by `period`. App
    /// time therefore never runs ahead of real time, so the scenario's other
    /// timers (toasts, the play bar's auto-hide) fire no sooner than they
    /// would for a user. Scaled `timeout` of real time at most.
    pub fn wait_outside_paced(
        &mut self,
        what: &str,
        timeout: Duration,
        period: Duration,
        mut done: impl FnMut() -> bool,
    ) -> Result<(), String> {
        self.paced(timeout, period, |app, look| {
            app.wait_outside(what, look, &mut done)
        })
    }

    /// [`Headless::wait_outside_paced`] for a predicate that also reads the
    /// screen.
    pub fn wait_until_paced(
        &mut self,
        what: &str,
        timeout: Duration,
        period: Duration,
        done: impl Fn(&Screen) -> bool,
    ) -> Result<(), String> {
        if !self.clock().is_manual() {
            return self.wait_until(what, timeout, done);
        }
        self.paced(timeout, period, |app, look| {
            app.try_wait_until_fixed_clock(what, look, &done)
        })
    }

    /// Waits for an import's result at the pace of real time.
    pub fn wait_for_import(&mut self, selector: &str) -> Result<(), String> {
        let _ = self.screen().matches(selector)?;
        if !self.clock().is_manual() {
            return self.wait_for_within(selector, IMPORT);
        }
        self.wait_until_paced(selector, IMPORT, PROGRESS_FRAME, |screen| {
            screen.matches(selector).unwrap()
        })
    }

    /// Runs fixed-clock `look`s of `period` until one succeeds, moving a
    /// manual clock by `period` after each that timed out; scaled `timeout`
    /// of real time at most. Any other failure ends the wait.
    fn paced(
        &mut self,
        timeout: Duration,
        period: Duration,
        mut look: impl FnMut(&mut Self, Duration) -> Result<(), String>,
    ) -> Result<(), String> {
        let scaled = scaled_duration(timeout);
        let scale = wait_scale().max(1);
        let deadline = Instant::now() + scaled;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let slice = period.min(left);
            // Inner wait helpers apply `scaled_duration` again; divide once so
            // each look lasts `slice` of real time rather than `scale * slice`.
            let unscaled_slice = (slice / scale).max(Duration::from_millis(1));
            match look(self, unscaled_slice) {
                Ok(()) => return Ok(()),
                Err(err) if !err.contains(" never happened in ") => return Err(err),
                Err(err) if Instant::now() >= deadline => {
                    return Err(format!(
                        "{err}; paced by {} ms for {} ms in all",
                        period.as_millis(),
                        scaled.as_millis()
                    ));
                }
                Err(_) => {}
            }
            if self.clock().is_manual() {
                self.run_for(period)?;
            }
        }
    }

    /// Like [`Headless::wait_outside`], but on a manual clock advances app
    /// time one display frame per look (up to scaled `timeout`), then pumps
    /// with the clock fixed for the rest of its real-time budget so app timers
    /// such as retry backoffs can fire while waiting without spinning past the
    /// deadline or after the app exits.
    pub fn wait_outside_advancing(
        &mut self,
        what: &str,
        timeout: Duration,
        done: impl FnMut() -> bool,
    ) -> Result<(), String> {
        let app_start = self.clock().now();
        let scaled = scaled_duration(timeout);
        let deadline = Instant::now() + scaled;
        let clock_end = self
            .clock()
            .is_manual()
            .then(|| self.clock().now() + scaled);
        let done = std::cell::RefCell::new(done);
        let result = self.with_paused_clock(|app| {
            loop {
                app.answer_pending_picks(deadline)?;
                if (done.borrow_mut())() {
                    return Ok(());
                }
                if Instant::now() >= deadline {
                    return Err(format!(
                        "{what} never happened in {} ms",
                        scaled.as_millis()
                    ));
                }
                let clock_left = clock_end
                    .map(|end| end.saturating_duration_since(app.clock().now()))
                    .unwrap_or(Duration::ZERO);
                if !clock_left.is_zero() {
                    app.inner.run_for(clock_left.min(nsh_core::time::FRAME))?;
                    app.answer_pending_picks(deadline)?;
                    if (done.borrow_mut())() {
                        return Ok(());
                    }
                    if app.inner.screen().sent(&nsh_core::Command::ExitApp) {
                        return Err(format!("{what} never happened: app exited"));
                    }
                    continue;
                }
                let left = deadline.saturating_duration_since(Instant::now());
                let slice = left.min(Duration::from_millis(50));
                let picker = app.picker.clone();
                match app.inner.wait_until(what, slice, |screen| {
                    picker.as_ref().is_some_and(|p| p.pending(screen)) || (done.borrow_mut())()
                }) {
                    Ok(()) => {
                        if (done.borrow_mut())() {
                            return Ok(());
                        }
                    }
                    Err(err) if err.contains(" never happened in ") => {
                        if (done.borrow_mut())() {
                            return Ok(());
                        }
                        if Instant::now() >= deadline {
                            return Err(format!(
                                "{what} never happened in {} ms",
                                scaled.as_millis()
                            ));
                        }
                    }
                    Err(err) => {
                        if err.contains("the app left") && (done.borrow_mut())() {
                            return Ok(());
                        }
                        return Err(err);
                    }
                }
            }
        });
        result.map_err(|err| self.enrich_wait_error(err, app_start))
    }

    /// Applies batches and pumps work from other threads while leaving a manual
    /// clock fixed, bounded by scaled `timeout`.
    ///
    /// Reports app errors, app exit, and failed pick answers immediately
    /// instead of spinning. Use this for screen waits on worker results or
    /// transient controls where advancing app time could fire unrelated timers.
    pub fn try_wait_until_fixed_clock(
        &mut self,
        what: &str,
        timeout: Duration,
        done: impl Fn(&Screen) -> bool,
    ) -> Result<(), String> {
        assert!(
            self.clock().is_manual(),
            "fixed-clock wait requires a manual clock"
        );
        let app_start = self.clock().now();
        let scaled = scaled_duration(timeout);
        let deadline = Instant::now() + scaled;
        let result = self.with_paused_clock(|app| {
            loop {
                app.inner.fast_forward(Duration::ZERO)?;
                app.answer_pending_picks(deadline)?;
                if done(app.screen()) {
                    return Ok(());
                }
                if Instant::now() >= deadline {
                    return Err(format!(
                        "{what} never happened in {} ms",
                        scaled.as_millis()
                    ));
                }
                let left = deadline.saturating_duration_since(Instant::now());
                let slice = left.min(Duration::from_millis(50));
                let picker = app.picker.clone();
                match app.inner.wait_until(what, slice, |screen| {
                    done(screen) || picker.as_ref().is_some_and(|p| p.pending(screen))
                }) {
                    Ok(()) => {
                        if done(app.screen()) {
                            return Ok(());
                        }
                    }
                    Err(err) if err.contains(" never happened in ") => {
                        if done(app.screen()) {
                            return Ok(());
                        }
                        if Instant::now() >= deadline {
                            return Err(format!(
                                "{what} never happened in {} ms",
                                scaled.as_millis()
                            ));
                        }
                    }
                    Err(err) => {
                        if err.contains("the app left") && done(app.screen()) {
                            return Ok(());
                        }
                        return Err(err);
                    }
                }
            }
        });
        result.map_err(|err| self.enrich_wait_error(err, app_start))
    }

    /// Like [`Headless::wait_for`], but holds a manual clock fixed while
    /// waiting for `selector` to appear.
    pub fn wait_for_fixed_clock(&mut self, selector: &str) -> Result<(), String> {
        self.wait_for_within_fixed_clock(selector, nsh_testing::WAIT)
    }

    /// Like [`Headless::wait_for_within`], but holds a manual clock fixed while
    /// waiting for `selector` to appear.
    pub fn wait_for_within_fixed_clock(
        &mut self,
        selector: &str,
        timeout: Duration,
    ) -> Result<(), String> {
        self.screen().matches(selector)?;
        self.inner.step(format!("waitForFixed({selector})"));
        self.try_wait_until_fixed_clock(&format!("`{selector}` showing"), timeout, |s| {
            s.matches(selector) == Ok(true)
        })
    }

    /// Like [`Headless::wait_for_gone`], but holds a manual clock fixed while
    /// waiting for `selector` to disappear.
    pub fn wait_for_gone_fixed_clock(
        &mut self,
        selector: &str,
        timeout: Duration,
    ) -> Result<(), String> {
        self.screen().matches(selector)?;
        self.inner.step(format!("waitForFixed({selector}, gone)"));
        self.try_wait_until_fixed_clock(&format!("`{selector}` gone"), timeout, |s| {
            s.matches(selector) == Ok(false)
        })
    }

    /// Pumps work from other threads while leaving the manual clock fixed.
    #[track_caller]
    pub fn wait_until_fixed_clock(
        &mut self,
        what: &str,
        timeout: Duration,
        done: impl Fn(&Screen) -> bool,
    ) {
        if let Err(err) = self.try_wait_until_fixed_clock(what, timeout, done) {
            panic!("{err}");
        }
    }
}

impl Deref for Headless {
    type Target = nsh_testing::Headless;

    fn deref(&self) -> &Self::Target {
        &self.inner
    }
}

impl DerefMut for Headless {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.inner
    }
}
