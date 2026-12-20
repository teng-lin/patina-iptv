//! A scenario step that waits for the off-engine work it started.
//!
//! After an action settles, a scenario drives the engine until the work ledger
//! (`iptv_import::work_ledger`) holds no token, then drives it once more so
//! the results that work posted are applied. Every module waits by default;
//! `ledger-wait-modules.tsv` lists the exclusions. It waits for the real
//! completion signal, never for a duration: `LIMIT` only bounds a step
//! whose work never ends, and then the step fails naming the tokens held.
//!
//! Only a scenario that runs alone in its process waits, because the ledger
//! is process-wide: another test's work in the same process would be waited
//! for. Such a scenario names itself in `IPTV_TEST_SCENARIO`
//! (`tests/app/isolated.rs`).

use std::time::Duration;

/// The longest a step waits for its work to end, in real time, before the
/// wait scale: the bound is taken through `scaled_duration` like every other
/// real-clock budget (10 s on Linux CI, 20 s where CI sets
/// `IPTV_TEST_WAIT_SCALE=2`). It is checked between engine drives, which it
/// does not interrupt: a drive that is under way adds its own nsh-testing
/// bound (about 2 s to settle, up to 10 s for a clock move, which then fails
/// with nsh's clock-stall error instead of the ledger's), so a step can end
/// that much past it, still in bounded time.
pub(super) const LIMIT: Duration = Duration::from_secs(10);

/// The bound for the wait scale `scale`: `LIMIT` scaled, or the shorter bound
/// `lowered_ms` names (`IPTV_TEST_LEDGER_WAIT_LIMIT_MS`). The override can
/// only lower the unscaled `LIMIT`, so a contract test need not wait it out.
fn bound(scale: u32, lowered_ms: Option<u64>) -> Duration {
    match lowered_ms {
        Some(ms) => LIMIT.min(Duration::from_millis(ms)),
        None => crate::scale_duration_by(LIMIT, scale),
    }
}

/// The bound this process's steps wait for work to end.
pub(super) fn limit() -> Duration {
    bound(
        crate::wait_scale(),
        std::env::var("IPTV_TEST_LEDGER_WAIT_LIMIT_MS")
            .ok()
            .and_then(|ms| ms.parse::<u64>().ok()),
    )
}

/// How many times the wait has driven the engine to look for the work's end,
/// in this process. A contract test of the wait lets its fixture work end
/// only after the wait has looked: the work then ends because the step is
/// waiting for it, whatever the machine does.
static ROUNDS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub(super) fn looked() {
    ROUNDS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    notify_wait_point(WaitPoint::BeforeEmptyCheck);
}

/// See `ROUNDS`.
pub fn rounds() -> usize {
    ROUNDS.load(std::sync::atomic::Ordering::SeqCst)
}

/// The deterministic points in [`crate::Headless`]'s ledger wait where a
/// contract test can synchronize with off-engine workers to force a valid
/// concurrent ordering without sleeps or retries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaitPoint {
    /// After the loop's engine drive and before checking whether the ledger is
    /// empty.
    BeforeEmptyCheck,
    /// After the empty check succeeded and before the post-empty engine drive.
    BeforePostEmptyDrive,
    /// After the post-empty engine drive and before rechecking the ledger.
    BeforeRecheck,
}

type WaitPointHook = Box<dyn FnMut(WaitPoint) + Send>;

static HAS_WAIT_POINT_HOOK: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
static WAIT_POINT_HOOK: std::sync::Mutex<Option<WaitPointHook>> = std::sync::Mutex::new(None);

/// Removes the wait-point hook installed by [`on_wait_point`] when dropped.
#[must_use = "the hook stays installed only while the guard is alive"]
pub struct WaitPointGuard {
    _private: (),
}

impl Drop for WaitPointGuard {
    fn drop(&mut self) {
        HAS_WAIT_POINT_HOOK.store(false, std::sync::atomic::Ordering::Release);
        *WAIT_POINT_HOOK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
    }
}

/// Installs `hook` to run at each [`WaitPoint`] until the returned guard is
/// dropped. Intended for isolated contract tests.
pub fn on_wait_point(hook: impl FnMut(WaitPoint) + Send + 'static) -> WaitPointGuard {
    *WAIT_POINT_HOOK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Box::new(hook));
    HAS_WAIT_POINT_HOOK.store(true, std::sync::atomic::Ordering::Release);
    WaitPointGuard { _private: () }
}

pub(super) fn notify_wait_point(point: WaitPoint) {
    if !HAS_WAIT_POINT_HOOK.load(std::sync::atomic::Ordering::Acquire) {
        return;
    }
    let mut guard = WAIT_POINT_HOOK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(hook) = guard.as_mut() {
        hook(point);
    }
}

/// The exclusions: modules and scenarios that do not wait, each with a reason
/// (a shrink-only list, `architecture::ledger_wait`).
const EXCLUSIONS: &str = include_str!("../ledger-wait-modules.tsv");

/// What the wait does, as `IPTV_TEST_LEDGER_WAIT` says (controls of the
/// pilot, see `docs/test-stability.md`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mode {
    /// Wait for the ledger.
    Ledger,
    /// The ledger reads as empty: nothing waits.
    Zero,
    /// A fixed real-time pause after each action instead of the ledger.
    Slower(Duration),
}

/// How the scenario named `scenario` waits, or `None` when it or its module
/// is excluded.
pub(super) fn mode(scenario: &str) -> Option<Mode> {
    if excluded_from_wait(scenario) {
        return None;
    }
    Some(
        match std::env::var("IPTV_TEST_LEDGER_WAIT").ok().as_deref() {
            None | Some("") | Some("ledger") => Mode::Ledger,
            Some("zero") => Mode::Zero,
            Some(other) => match other
                .strip_prefix("slower=")
                .and_then(|ms| ms.parse::<u64>().ok())
            {
                Some(ms) => Mode::Slower(Duration::from_millis(ms)),
                None => {
                    panic!("IPTV_TEST_LEDGER_WAIT: `{other}` is not ledger, zero or slower=<ms>")
                }
            },
        },
    )
}

fn rows() -> impl Iterator<Item = &'static str> {
    EXCLUSIONS
        .lines()
        .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
        .filter_map(|line| line.split('\t').next())
}

/// Whether the scenario, or the module it belongs to, is on the exclusion list.
fn excluded_from_wait(scenario: &str) -> bool {
    let module = scenario.split("::").next().unwrap_or(scenario);
    rows().any(|name| name == module || name == scenario)
}

/// The modules excluded as a whole, for the check that each one exists.
pub fn modules() -> Vec<&'static str> {
    rows().filter(|name| !name.contains("::")).collect()
}

/// The scenarios excluded from a module that otherwise waits.
pub fn excluded() -> Vec<&'static str> {
    rows().filter(|name| name.contains("::")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_scenario_waits_unless_it_or_its_module_is_excluded() {
        assert!(!excluded_from_wait("guide_nav::a_test"));
        assert!(mode("guide_nav::a_test").is_some());
        assert!(!excluded_from_wait("no_such_module::a_test"));
        // An excluded scenario, or a scenario of an excluded module, does not wait.
        for name in rows() {
            assert!(excluded_from_wait(name), "{name}");
            assert_eq!(mode(name), None, "{name}");
        }
    }

    #[test]
    fn the_bound_follows_the_wait_scale_and_the_override_only_lowers_it() {
        assert_eq!(bound(1, None), Duration::from_secs(10));
        assert_eq!(bound(2, None), Duration::from_secs(20));
        assert_eq!(bound(2, Some(300)), Duration::from_millis(300));
        // Lowering never scales, and never raises past the unscaled limit.
        assert_eq!(bound(2, Some(60_000)), Duration::from_secs(10));
    }

    #[test]
    fn the_process_bound_is_taken_through_scaled_duration() {
        // At any scale the CI sets: without the override it is the scaled limit.
        if std::env::var_os("IPTV_TEST_LEDGER_WAIT_LIMIT_MS").is_none() {
            assert_eq!(limit(), crate::scaled_duration(LIMIT));
        }
    }

    #[test]
    fn every_line_names_its_module_and_why() {
        for line in EXCLUSIONS.lines().filter(|l| !l.starts_with('#')) {
            let (name, why) = line.split_once('\t').expect("module, a tab, and why");
            assert!(!name.is_empty() && !why.trim().is_empty(), "{line}");
        }
    }
}
