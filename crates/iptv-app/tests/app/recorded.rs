//! State a test records itself (a batch observer's, a fake's) and reads
//! only by waiting for it.
//!
//! What an observer records comes in when the test applies the app's
//! batches, which the app sends when its workers get to them; a read right
//! after an action can still see the state from before it (#792). So a
//! [`Recorded`] has no plain read: a test waits until what it needs was
//! recorded ([`Recorded::wait`], [`Recorded::run_until`]) and asserts on the
//! copy that wait returns, or checks that something was never recorded
//! ([`Recorded::never`]) once a wait acknowledged the transition.

use crate::Headless;
use crate::personalization::step;
use std::cell::{OnceCell, RefCell};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// State a test records itself, read only by waiting (see the module).
pub(crate) struct Recorded<T>(Arc<Mutex<T>>);

impl<T> Clone for Recorded<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T: Default> Default for Recorded<T> {
    fn default() -> Self {
        Self(Arc::default())
    }
}

impl<T> Recorded<T> {
    fn state(&self) -> MutexGuard<'_, T> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Records: for the observer or fake that fills it.
    pub(crate) fn record(&self, change: impl FnOnce(&mut T)) {
        change(&mut self.state());
    }

    /// Panics with `what` (and what was recorded) if `happened` holds now:
    /// for checking, after a wait acknowledged a transition, that something
    /// was not recorded. To read what an action recorded, wait for it.
    #[track_caller]
    pub(crate) fn never(&self, what: &str, happened: impl FnOnce(&T) -> bool)
    where
        T: std::fmt::Debug,
    {
        let state = self.state();
        assert!(!happened(&state), "{what}: {:?}", *state);
    }
}

impl<T: Clone> Recorded<T> {
    /// The wait may recheck its predicate, and a writer can run between
    /// the successful poll and the caller resuming. Preserve that poll's
    /// value while the predicate and clone still share a lock.
    #[track_caller]
    fn snapshot<C>(
        &self,
        done: impl FnMut(&C, &T) -> bool,
        wait: impl FnOnce(&dyn Fn(&C) -> bool) -> Result<(), String>,
    ) -> T {
        let matched = OnceCell::new();
        let done = RefCell::new(done);
        step(wait(&|context| {
            if matched.get().is_none() {
                let state = self.state();
                if done.borrow_mut()(context, &state) {
                    matched.get_or_init(|| state.clone());
                }
            }
            matched.get().is_some()
        }));
        matched
            .into_inner()
            .expect("wait succeeded without a match")
    }

    /// Waits until `done` holds for what was recorded (the app's clock
    /// fixed, as [`Headless::wait_outside`]), `timeout` at most; then what
    /// was recorded, to assert on.
    #[track_caller]
    pub(crate) fn wait(
        &self,
        app: &mut Headless,
        what: &str,
        timeout: Duration,
        mut done: impl FnMut(&T) -> bool,
    ) -> T {
        self.snapshot(
            |_, value| done(value),
            |poll| app.wait_outside(what, timeout, || poll(&())),
        )
    }

    /// Match the screen and recorded state on the same poll. As with
    /// Headless::wait_until, use this when the screen is part of the evidence.
    #[track_caller]
    pub(crate) fn wait_with_screen(
        &self,
        app: &mut Headless,
        what: &str,
        timeout: Duration,
        done: impl Fn(&nsh_testing::Screen, &T) -> bool,
    ) -> T {
        self.snapshot(done, |poll| {
            app.wait_until(what, timeout, |screen| poll(screen))
        })
    }

    /// Whether `done` already holds once the batches the app sent so far
    /// are applied (a wait of no time): for choosing whether to move app
    /// time before a [`Recorded::wait`], never to assert.
    pub(crate) fn holds(&self, app: &mut Headless, mut done: impl FnMut(&T) -> bool) -> bool {
        app.wait_outside("recorded state", Duration::ZERO, || done(&self.state()))
            .is_ok()
    }

    /// Moves the app's clock until `done` holds for what was recorded,
    /// `max_app_time` at most, as [`Headless::run_until`]; then what was
    /// recorded, to assert on.
    #[track_caller]
    pub(crate) fn run_until(
        &self,
        app: &mut Headless,
        what: &str,
        max_app_time: Duration,
        done: impl Fn(&T) -> bool,
    ) -> T {
        self.snapshot(
            |_, value| done(value),
            |poll| app.run_until(what, max_app_time, poll),
        )
    }
}

#[test]
fn a_writer_after_the_match_cannot_replace_the_returned_observation() {
    let observed = Recorded::<usize>::default();
    let result = observed.snapshot(
        |&ready, &source| ready && source == 2,
        |poll| {
            assert!(!poll(&true));
            observed.record(|source| *source = 2);
            assert!(!poll(&false));
            assert!(poll(&true));
            observed.record(|source| *source = 3);
            assert!(poll(&false));
            Ok(())
        },
    );
    assert_eq!(result, 2);
}

mod contract {
    use super::*;
    use nsh_core::element::{Root, signal};
    use nsh_core::prelude::*;
    use nsh_engine::EngineConfig;

    // Separate actions force the engine acknowledgement to precede the
    // observed source batch without relying on the scheduler.
    #[component]
    fn TuneApp() -> impl IntoElement {
        let engine = signal(1usize);
        let shown = signal(1usize);
        view()
            .child(text(move || format!("Engine {}", engine.get())))
            .child(text(move || format!("Source {}", shown.get())))
            .child(
                view()
                    .test_id("open")
                    .on_press(move || engine.set(2))
                    .child(text("Open")),
            )
            .child(
                view()
                    .test_id("apply")
                    .on_press(move || shown.set(engine.get()))
                    .child(text("Apply")),
            )
    }

    #[test]
    fn observer_wait_replays_tune_prefixes() {
        let Some(_home) = isolated!() else { return };
        const TRACES: &str = include_str!("../../../../contracts/stability/observer-traces.tsv");
        const WAIT: Duration = Duration::from_secs(5);
        let mut app = Headless::start_controlled(EngineConfig::new(Root::of::<TuneApp>())).unwrap();
        let observed = Recorded::<usize>::default();
        let sink = observed.clone();
        app.observe(move |_, batch| {
            for item in &batch.items {
                if let nsh_core::MountItem::Text { text, .. } = item
                    && let Some(value) = text.visible_text().strip_prefix("Source ")
                {
                    sink.record(|source| *source = value.parse().unwrap());
                }
            }
        });
        let positive = TRACES.lines().take_while(|line| !line.starts_with('N'));
        assert_eq!(positive.clone().count(), 3);
        for line in positive {
            let (prefix, expected) = line.split_once('\t').unwrap();
            match prefix {
                "-" => app.wait_for("text:Engine 1").unwrap(),
                "O" => {
                    app.press("id:open").unwrap();
                    app.wait_for("text:Engine 2").unwrap();
                }
                "OB" => app.press("id:apply").unwrap(),
                _ => panic!("unknown observer prefix {prefix}"),
            }
            let engine = if app.screen().matches("text:Engine 2").unwrap() {
                2
            } else {
                1
            };
            let source = observed.wait(&mut app, "source batch", WAIT, |&id| {
                if prefix == "OB" { id == 2 } else { id != 0 }
            });
            let ready = observed.holds(&mut app, |&id| id == 2);
            assert_eq!(
                format!("{engine}\t{source}\t{}", u8::from(ready)),
                expected,
                "after {prefix}"
            );
        }
    }
}
