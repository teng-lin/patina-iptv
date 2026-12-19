//! A scenario step that waits for the off-engine work it started.
//!
//! After an action settles, a module that opted in (see
//! `ledger-wait-modules.tsv`) drives the engine until the work ledger
//! (`iptv_import::work_ledger`) holds no token, then drives it once more so
//! the results that work posted are applied. It waits for the real
//! completion signal, never for a duration: `LIMIT` only bounds a step
//! whose work never ends, and then the step fails naming the tokens held.
//!
//! Only a scenario that runs alone in its process waits, because the ledger
//! is process-wide: another test's work in the same process would be waited
//! for. Such a scenario names itself in `IPTV_TEST_SCENARIO`
//! (`tests/app/isolated.rs`).

use std::time::Duration;

/// The longest a step waits for its work to end, in real time. A bound of
/// its own: it is not any step limit and `IPTV_TEST_WAIT_SCALE` does not
/// scale it. It is checked between engine drives, which it does not
/// interrupt: a drive that is under way adds its own nsh-testing bound
/// (about 2 s to settle, up to 10 s for a clock move, which then fails with
/// nsh's clock-stall error instead of the ledger's), so a step can end that
/// much past it, still in bounded time.
pub(super) const LIMIT: Duration = Duration::from_secs(10);

/// `LIMIT`, or the shorter bound `IPTV_TEST_LEDGER_WAIT_LIMIT_MS` names (it
/// can only lower the bound, so a contract test need not wait it out).
pub(super) fn limit() -> Duration {
    std::env::var("IPTV_TEST_LEDGER_WAIT_LIMIT_MS")
        .ok()
        .and_then(|ms| ms.parse::<u64>().ok())
        .map_or(LIMIT, |ms| LIMIT.min(Duration::from_millis(ms)))
}

/// How many times the wait has driven the engine to look for the work's end,
/// in this process. A contract test of the wait lets its fixture work end
/// only after the wait has looked: the work then ends because the step is
/// waiting for it, whatever the machine does.
static ROUNDS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub(super) fn looked() {
    ROUNDS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
}

/// See `ROUNDS`.
pub fn rounds() -> usize {
    ROUNDS.load(std::sync::atomic::Ordering::SeqCst)
}

/// The modules that opted in.
const MODULES: &str = include_str!("../ledger-wait-modules.tsv");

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

/// How the scenario named `scenario` waits, or `None` when its module did
/// not opt in.
pub(super) fn mode(scenario: &str) -> Option<Mode> {
    if !opted_in(scenario) {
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
    MODULES
        .lines()
        .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
        .filter_map(|line| line.split('\t').next())
}

fn opted_in(scenario: &str) -> bool {
    let module = scenario.split("::").next().unwrap_or(scenario);
    rows().any(|name| name == module) && !rows().any(|name| name == scenario)
}

/// The modules that opted in, for the check that each one exists.
pub fn modules() -> Vec<&'static str> {
    rows().filter(|name| !name.contains("::")).collect()
}

/// The scenarios excluded from their module's wait.
pub fn excluded() -> Vec<&'static str> {
    rows().filter(|name| name.contains("::")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_listed_module_waits() {
        assert!(opted_in("combined_playlists::a_test"));
        assert!(!opted_in("combined::a_test"));
        assert!(!opted_in("guide_nav::a_test"));
        assert_eq!(mode("guide_nav::a_test"), None);
        // An excluded scenario does not wait; its neighbours do.
        let excluded = excluded().first().copied().expect("an exclusion");
        assert!(!opted_in(excluded));
        assert_eq!(mode(excluded), None);
    }

    #[test]
    fn every_line_names_its_module_and_why() {
        for line in MODULES.lines().filter(|l| !l.starts_with('#')) {
            let (name, why) = line.split_once('\t').expect("module, a tab, and why");
            assert!(!name.is_empty() && !why.trim().is_empty(), "{line}");
        }
    }
}
