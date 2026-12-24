# Test Stability Guide

Read this guide before writing, modifying, or debugging tests in Patina IPTV.

Check two properties independently. **Reliability** means a correct result
still passes under valid changes in timing and ordering. **Defect detection**
means the test fails when the behavior it promises to check is broken.
A test can pass every CI run while reading stale state or missing a late event.
Reuse existing synchronization and observation helpers from the
[test helper catalog](test-helper-catalog.md) before adding a new wait or probe.

## Five questions before writing or editing a test

Make the answers clear in the test or PR. Pure functions often need only an
input and contrasting expected outputs.

1. What behavior must hold?
2. What shows that the target and its data are ready for the action?
3. Which event or revision proves the operation finished? Before asserting
   absence, identify what prevents a later event from invalidating the check.
4. Which concrete defect would make this assertion fail?
5. Which clocks timestamp the data and evaluate it? Which platform, fixture and isolation assumptions does the test rely on?

## Verification tiers (L1-L3)

| Tier | Scope | Evidence |
| --- | --- | --- |
| L1 | Pure logic, parsers and reducers | Direct inputs and contrasting outputs. |
| L2 | UI, workers, storage and networking | Explicit readiness and completion, an appropriate clock and a contrasting control. Retain history when intermediate events matter. |
| L3 | Shared synchronization protocols or recurring races | Specify the invariant and caller obligations. Where a model fits, pair AnTT traces with an executable replay and a fault the replay rejects. |

## Admission and repeated runs

Compare committed changes with the branch the PR targets. For a stack, use
the parent PR branch instead of master.

```sh
base=$(git merge-base HEAD origin/master)
python3 tools/ci/check-test-admission.py --base "$base"
python3 tools/ci/repeat-changed-tests.py --base "$base" --dry-run
python3 tools/ci/repeat-changed-tests.py --base "$base" --runs 10
```

Every PR checks added test lines. Known patterns such as direct observer
locks, uncontrolled headless starts, blocking sleeps and unbounded synchronous
Python subprocess calls in CI tests block admission. Review warnings for
immediate reads, absence checks, mutable globals, polling, retries and timing
changes. Explain how the test rules out stale state or a late event.
The Rust scan cannot expand macros, resolve types or follow helper calls.

The Linux host jobs repeat up to 50 changed test functions per job ten times
with 1, 4, 2 and 8 test threads in rotation. A passing draft job already
includes this evidence when Ready reuses it. The selector covers app, runtime
and net library tests and their main integration harnesses, plus native sync
library tests. Explicit Rust module aliases use their declared paths. A selected test
that fails, times out or cannot be matched fails the job. Check the selection
for ignored tests, feature gates, module aliases and omissions. For a
helper-only change, run affected callers explicitly. The regular suite
remains responsible for indirect coverage.

### Replay Guide dependencies before pushing

A changed Guide viewport broke five unchanged Sports tests only near
half-hour boundaries. Ten repetitions during the same minute missed the
failure. To run the PR check locally from a clean checkout, use the base of
your branch and a prepared offline Cargo cache with the pinned player runtime.

```sh
python3 tools/ci/guide_gate.py --base "$(git merge-base HEAD origin/develop/0.3.0)"
```

To run it on push, use `git -c core.hooksPath=tools/ci/hooks push` if you
have no other hooks. Otherwise chain the checked-in `pre-push` script from
your existing hook with a copy of Git's ref updates on stdin. New branches
use the merge base with `origin/develop/0.3.0`. Existing branches compare
against the remote tip. The Linux app PR job runs the same check against
the merge's first parent and reuses the compiled app test binary.

Guide, Sports and SDK changes exercise the five Sports scenarios plus
playback, recording and navigation. On 64-bit Linux with a C compiler,
the test launcher fixes realtime in each isolated Sports child at minutes
00, 01, 28, 29, 30, 31, 58 and 59. Monotonic deadlines continue to run.
Each child must report the expected UTC timestamp on its first clock read.
Other local platforms run ordinary checks and leave the matrix to Linux CI.

For every new failure, add a path glob, exact test name and evidence to
[the regression registry](../contracts/stability/guide-regressions.tsv).
Update `tools/ci/guide_impact.py` for shared callers. Exercise each path
independently with `test-guide-impact.py`. Run `test-guide-gate.py` to
check missing, duplicated and mis-timed evidence. Replay the failing
revision and the fix using the same settings before closing the issue.

## Flake investigation and enforcement

Reproduce the failure, map it to a category below and trace the assertion
back to the operation owner. Fix the cause and replay the same conditions.
For a false pass, inject a fault and verify the test fails for that reason.
Search for other callers of the same pattern. Extend a shared helper,
architecture check or contract when that can prevent a recurrence.

## Weekly review

- Read the weekly stability report. Compare first-attempt successes with
  eligible runs, then inspect same-commit recoveries and repeated signatures.
  A recovery can reflect a runner problem or a different selection of jobs.
  Keep infrastructure failures separate from test failures.
- For a before-and-after comparison, match the scenario, platform and
  runner conditions. Report unexpected first-attempt test failures and the
  number of executions. Break out same-commit recoveries, cancellations,
  dependency downloads and packaging failures. A smaller failure count with
  fewer executions cannot establish that a test became more reliable.
- Inspect the scheduled Linux stress artifacts and weekly macOS results.
  The nightly Linux job targets nine checks for 50 rounds under CPU load.
  Check completed counts because a budget cutoff produces partial evidence.
  Sunday Windows validation repeats two socket controls ten times.
- Run `python3 tools/ci/mutate-stability-contracts.py` with Docker to reproduce
  the weekly Clock, Socket, Observer and Report controls. Require a clean
  baseline and rejection of the intended theorems for each mutation.
- On available physical devices, use a synthetic validation profile and a
  looping stream. Check remote navigation on TV and touch on tablet, then
  select, enter fullscreen and return. Match each tune to its first rendered
  frame and check for extra opens. Record build, OS, controls and visual
  confirmation. Record unavailable devices as untested.

---

## Core Rules

1. **Wait on the exact interactive target and its state, not its container or text child.**
   - `press`, `long_press`, `drag`, and `drag_and_hold` wait for their target (and enabled state for presses) on a paused clock before dispatching once; use `press_now` for negative assertions or optional-control probes.
   - For assertions, mounting a container (`id:vod-screen`, `id:guide-groups`, `id:menu-panel`) does not mean its async SQLite/EPG data has populated, and disabled/busy state lives on the control (`role:menuitem[Open in new window]`, `id:play-bar-cast`), not an inner `text:` child.
   - Upstream NSH `settle()` returns in `<1 ms` once the NSH engine is idle and does **not** wait for Patina's background Tokio, SQLite, player, or host workers.
2. **Wait on non-UI state with `Headless::wait_outside`, never `wait_until(..., |_| ...)`.**
   - `wait_until` only re-evaluates when the UI emits a batch; polling fakes, stores, or native hosts with an unused `Screen` hangs on an idle screen.
3. **Start tests with `Headless::start_controlled(config)` so app time moves only when the test asks.**
   - `start_controlled` installs a manual clock (if none was set) and pauses it immediately. All waits (`wait_for`, `wait_for_within`, `wait_for_gone`, `wait_until`, `wait_outside`, `wait_for_dialog`) wait in real time and leave app time fixed, so unrelated app timers (400 ms long-press, 3–5 s play bar, 4.8 s rate-match dwell) never expire mid-scenario.
   - Advance known app timers or animations explicitly with `run_for(duration)` (or `fast_forward(duration)`). `app.wait(t)` only passes real time on a controlled clock.
   - When the awaited work itself sleeps on app time (such as an import's progress loop), use `run_until` or `wait_for_import`.
   - Sockets, SQLite, and Tokio timers still run on real time: wait for their results with `wait_for` or `wait_outside`, never by advancing app time.

   | To wait for | Use |
   | --- | --- |
   | Something on screen | `wait_for`, `wait_for_within`, `wait_for_gone`, `wait_until` |
   | Something outside the screen | `wait_outside` |
   | App time to pass | `run_for`, `run_until` (or `wait_for_import` for imports) |
   | A wall-clock moment (a cutoff, a kick-off) | `fast_forward_to(at_unix_ms)` to reach it; `run_until_past(at_unix_ms, what, done)` when an app timer set for it must run |

   Never work out that jump by hand from `clock().unix_ms()` (`left_ms as u64`):
   the clock counts fractions of a millisecond, so truncating lands short, and
   a timer armed for the moment can come due a fraction after it. The kit
   rounds up and says in its doc comments what it promises; an architecture
   check rejects `.unix_ms()` reads in the scenario tests.
4. **Never wait on controls or text already mounted before the action.**
   - Wait for the previous overlay/spinner/toast to disappear (`wait_for_gone`), or for a unique post-transition identity, text, or count.
   - Beware permanent wrapper IDs (e.g. `id:parental-layer` stays mounted while its visibility toggles; wait for `id:parental-layer >> text:Enter parental PIN` or `id:parental-card` to leave instead).
   - When a keyboard scenario verifies that a specific field scrolls into view, advance toward that control with a bounded number of key presses and stop on its visible focus state. Assert exact navigation order in scenarios that explicitly test that order.
5. **Use level-triggered latches over fixed sleeps, timed holds, or edge-triggered notifies.**
   - Make wait predicates safe to evaluate repeatedly. A poll that consumes
     a one-shot reply with `try_recv()` can succeed once and fail on the
     final recheck. Retain the result and poll its recorded state.
   - Prefer `iptv_app::hold_writer()` (`TestGate`) over `occupy_writer(Duration)`.
   - Prefer `tokio::sync::watch::channel(false)` over `tokio::sync::Notify::notify_waiters()` (which loses wakeups if the receiver is mid-`.await` or between `select!` blocks).
   - Never use `app.idle(300ms)` or `std::thread::sleep` to wait for async teardown, window close, or playback stop; wait on the actual post-condition (`!player_has_source(n)`, `wait_for_gone`, window visibility).
6. **Use `screen().matches(...)` for selectors and `shows(...)` only for exact whole text.**
   - `Headless::shows` and `Screen::shows` compare plain text for exact equality; passing a selector (`id:…`, `text:…`, `role:…`, `label:…`, `view:…`) or a substring always returns `false`, making `!app.shows(...)` vacuous.
   - Use `app.screen().matches(selector).unwrap()` for selectors and regex substring checks (`text:/…/`).
7. **Verify boundary-delay fixes fail-before and pass-after.**
   - Never mask races with retries, `#[ignore]`, or blind timeout bumps (`#496`).
   - When fixing a flake reproducible via `IPTV_TEST_BOUNDARY_DELAY_MS`, confirm it fails before the fix and passes after under the same delay and operation selector.
   - When fixing any flake, grep for structural twins in the same and neighboring test files.

---

## Assessing existing tests

For each PR, review new and modified tests alongside existing tests that
exercise the same operation, fixture or helper. Use all
[recurring categories](#recurring-flake-categories) as a checklist. Record
which apply and explain any important coverage gaps. For a suite-wide review,
use the [audit inventory and reporting format](test-stability-audit.md).

1. **Trace the assertion back to the action.** Identify what must have
   changed, who publishes it and which observation proves it. Try the wait
   against the state before the action. If it can already succeed, require
   the new identity, revision, result or acknowledgement. Check negative
   assertions after the event had a chance to arrive.
2. **Control the suspected race.** Seed the starting time and time zone
   where relevant. Exercise both sides of minute, hour, midnight, program
   expiry and daylight-saving boundaries, including equality at expiry.
   For a held gesture, refresh or scroll until the target moves or its cell
   is reused. Verify the original action is canceled, then verify that a
   fresh gesture dispatches exactly once. Keep a control where the same
   identity should survive. A gate can force an order that real callers never
   encounter. Trace how the caller could reach that order and use a probe
   to see whether it actually does.
3. **Record what ran.** Capture the revision, platform, exact test names,
   fixture, trigger and outcome. Verify the filter selected the intended
   tests, including nested modules. For [boundary delays](#boundary-delay-testing),
   record operation, delay, seed if used and actual hits on each revision.
   Zero hits leave that boundary untested. For a scheduler race, record
   the order forced by the test gates instead. Repeat timing-sensitive tests under ordinary
   conditions and under CPU pressure. Match the run count for each condition
   before and after the change. Record test outcomes, observed event orders
   and missing observations separately. CPU pressure can hide a race too.
4. **Verify the fix.** Match the trigger and controls on both revisions.
   Use the expected outcomes below. Include the category, evidence and
   remaining platform gaps in the PR. A passing retry alone leaves the
   cause unresolved.

### Prove the assertion can fail

For a new regression test, run it against the broken behavior and the fix.
For a suspected weak assertion, use a temporary, deterministic fault in a
synthetic fixture or fake. Verify the fault reached the observation point
and inspect the failure reason. A timeout in unrelated setup proves nothing
about the assertion. Remove the temporary fault and rerun the clean control.

| Probe | Original test | Corrected test |
| --- | --- | --- |
| Ordinary correct behavior | Pass | Pass |
| Flake repair with correct behavior and forced ordering | Fail | Pass |
| False-pass repair with the same deliberately broken behavior | Pass | Fail for the intended reason |

Choose a probe that exercises the suspected gap. A pure unit test usually
needs only a contrasting input with a known result. For asynchronous tests,
identify the event that makes the assertion meaningful.

| Risk seen in the audit | What to verify |
| --- | --- |
| A PIN prompt closes while verification is still pending | Hold the reply, then release it. Observe the result for that request and the intended destination. Repeat with a retired request and verify its reply has no effect. |
| A forbidden tune arrives after a quiet interval | Hold the worker past the old wait. Release it and observe dispatch or cancellation before checking the count. A permitted gesture must still tune exactly once. |
| A guide cell still contains the previous program | Seed fixture and reader clocks consistently. Cross the hour and check the current airing identity in the header. Leave the old cell visible as a control. |
| A monitor starts and stops before its worker runs | Hold the worker before its first sample. Require acknowledgement of the sample before measuring or stopping. |
| A failed read looks like an empty result | Require a successful read of required data before asserting absence. Exercise unreadable and forbidden-content fixtures separately. Allow a missing optional file only when the contract permits it. |

When several tests share a helper, reproduce the problem at the narrowest
boundary first. Then exercise a real caller and check which other callers
have the same preconditions. Record direct and inferred coverage separately
in the [audit evidence](test-stability-audit.md#follow-up-evidence).

### A connection limit needs an account playlist

An `.m3u` playlist has no streams-at-once limit, whatever Settings says
(#1278). Only an account playlist (Xtream Codes, Stalker, or an Emby
playlist once its sign-in has resolved) is bound by Settings' number, its
provider's allowance or the fallback of two. A
test whose premise is a limit (a refusal, a claim that takes the last
connection, "within limit one") must run on an account playlist. On an
`.m3u` it fails, or passes only by accident: for example through the
cautious limit of one for a playlist the runtime has not loaded yet. Make
the playlist an account one with the shared helper, not a hand-written
Xtream source:

| Test | Use |
| --- | --- |
| Any crate, holding a `Store` | `iptv_store_sqlite::testing::as_account_playlist` (an account of its own), or `as_playlist_of_account` (playlists that share one account). Behind the store's `test-support` feature. |
| `iptv-runtime` recordings tests | `seed_account` |
| `iptv-app` library tests on the seeded harness | `SeedOptions::account()`. The library reaches the helper through `Runtime::make_account_playlist`, since app source may not name the store. |
| App scenarios | `personalization::start_account`, or `personalization::as_catalog_playlist` as `launch_prepared`'s `prepare` step |

Changing a playlist's kind gives it a new incarnation. So convert it before
the runtime loads it, or open it again afterwards, as the seeded harness
does. A provider allowance (`provider_limits`, `AccountStreams`) belongs to
an account playlist too: only an account's provider reports one.

## Recurring Flake Categories

Each category has an [AnTT contract](../contracts/stability/README.md)
with a failing trace, a successful trace and a safety property. Use those
traces to design a test. Establish separately whether the implementation
can reach them. Use the [coverage matrix](../contracts/stability/README.md#coverage-matrix)
to distinguish controlled schedules from native observations. When adding
a category, register its proof, shared table and executable replay in
[the inventory](../tools/ci/stability-contracts.py) and record which
mutation the replay caught and how the schedule was exercised.

### 1. Container or action mounts before async data / state settles (`iptv-app`)
- **Symptom:** `press(...)` or `assert!` fails immediately after `open_rail_item`, `right_click`, `drag`, or `scroll` because the shell mounted synchronously while SQLite/EPG/menu state was still loading on a worker thread.
- **Anti-pattern:**
  ```rust
  step(app.wait_for("id:vod-screen"));
  step(app.press("label:/^Generated Voyage ·/"));
  ```
- **Preferred:**
  ```rust
  step(app.wait_for("id:vod-screen"));
  step(app.wait_for("label:/^Generated Voyage ·/"));
  step(app.press("label:/^Generated Voyage ·/"));
  ```
- **Menu enabled state:** Target `role:menuitem[...]` (not `text:...`) when checking `accessibility_state(...).is_ok_and(|s| !s.disabled)`.
- **Startup refresh:** The guide shows a stored source's channels before its startup refresh lands, so a stored row on screen does not mean the refresh is done. A Stalker channel has no portal session until then. Before choosing one, wait for something only the refresh brings: for example, store one channel and wait for the second one the portal serves (`stalker_cancel.rs`).
- **Historical examples:** `vod_episode_end.rs`, `pane_collapse.rs`, `tablet_journey.rs`, `combined_playlists.rs`, `tablet_gestures.rs`, `personalization_order.rs`, `window_store_workflows.rs`, `guide_player_windows.rs`, `guide_nav.rs`.

### 2. Fixed `.idle(...)` or `settle()` waiting for async teardown (`iptv-app`)
- **Symptom:** `app.idle(Duration::from_millis(300))` returns as soon as UI batches go quiet for 300 ms—before async player stop, auxiliary surface release, window hide, or PiP unmount completes.
- **Anti-pattern:**
  ```rust
  step(app.press_window_close("main"));
  app.idle(Duration::from_millis(300)).unwrap();
  assert!(!iptv_app::player_has_source(0));
  ```
- **Preferred:**
  ```rust
  step(app.press_window_close("main"));
  step(app.wait_outside(
      "main playback stopped on close",
      Duration::from_secs(5),
      || !iptv_app::player_has_source(0),
  ));
  ```
  To check UI quiescence after the transition has been acknowledged, use
  `app.assert_quiet(duration)` (import `crate::AppHeadlessExt`) and check the
  negative condition. This helper asserts that UI batches went quiet within
  NSH's limit. Background workers may still be running. For example, a
  blank submit must produce its validation message before an empty store
  can count as evidence. The architecture scan flags an empty database
  assertion immediately after a submit. The [direct assertion report](test-stability-audit.md#direct-assertions-outside-the-helpers)
  lists other candidates for manual review.
- **Historical examples:** `guide_player_windows.rs`, `desktop_workflows.rs`, `pip_control.rs`, `parental.rs`, `multiview_heard.rs`, `cov_mpv_pip_window.rs`.

### 3. Manual clock advancing while waiting on async workers (`iptv-app`)
- **Trace both clocks.** A paused app can read a future timestamp from a real worker. Identify who writes each timestamp, who compares it, their units and what publishes the write. If possible, inject one clock into both. Otherwise wait for publication and align the consumer once before the first freshness check, while advancing timers is safe. Keep the clock paused during the interaction.
- **Guide example.** In [the lineup fixture](../crates/iptv-app/tests/app/sports_lineup.rs), startup writes both `fetched_at` and `advanced_at`. If either is ahead of Sports, Local C can appear unverified and Game Check takes the next OK. The fixture deliberately starts behind, waits for the guide and catches up before opening Sports. A later import needs its own check. See the [clock audit](../contracts/stability/README.md#engine-wall-clock-audit).
- **Symptom:** On an unpaused manual clock or in a `for _ in 0..N { run_for(100ms) }` loop, waiting spins simulated app time faster than real workers complete, exhausting the wait budget or expiring unrelated app timers (400 ms long-press, 5 s play bar auto-hide, 4.8 s rate-match dwell).
- **Anti-pattern:**
  ```rust
  let mut app = Headless::start(manual_config).unwrap();
  step(app.remote_phase(RemoteKey::Ok, KeyPhase::Down));
  step(app.press("id:guide-ui >> label:Local C"));
  step(app.run_for(Duration::from_millis(300)));
  step(app.wait_for(PIN)); // unpaused manual clock advances past 400 ms long-press!
  step(app.remote_phase(RemoteKey::Ok, KeyPhase::Up));
  ```
- **Preferred:**
  ```rust
  let mut app = Headless::start_controlled(config).unwrap();
  // ...
  step(app.wait_for(PIN)); // controlled clock stays frozen while waiting in real time
  ```
  For debounce/switch-delay waits, advance once (`app.run_for(Duration::from_millis(300))`), then wait at fixed app time with `app.wait_outside(...)`. For work that sleeps on app time (like an import's intermediate progress), use `app.run_until(...)` or `app.wait_for_import(...)`. An import's result (done, failed or canceled) never waits for a progress frame: the progress loop delays only further progress, so a real-time wait at a held clock sees the result.
- **The reverse: a real-time wait for app-time work.** On a controlled clock, `wait_for` (or `wait_until`, `wait_outside`) for a result that is published only after app time passes (an import's intermediate progress, a debounce, a refresh publication) can never succeed, yet it can pass when the real-time work happens to win the race. When such a wait times out while an app timer is pending, its error says so right after the timeout:
  ```text
  `… >> text:Refreshed channel` showing never happened in 5000 ms; the app clock is paused and the next app timer is due in 100 ms of app time: if the awaited result needs app time, use run_until or wait_for_import (docs/test-stability.md category 3); on screen: […]
  ```
  The note does not prove the timer was the cause: Patina nearly always has some app timer pending. If the awaited result needs app time, switch to `run_until` or `wait_for_import`. If it does not, the wait is short of real-time work instead. A due time of 100 ms is the import progress loop's `PROGRESS_FRAME`, which delays only the next progress report, never the import's result. Waits never end early on this: NSH cannot see Patina's Tokio, SQLite, or mock-server work, so a quiet screen with a pending timer can still be about to change.
- **Combined playlist refresh.** The All playlists grid can already show a
  cached channel while a replacement account import is still running. The
  replacement's result once waited for the import's next 100 ms progress
  frame (E-107); now a result never waits for a frame, so a real-time wait
  at a held clock sees the newly imported row (`wait_for_within(…, IMPORT)`,
  as the two earlier-playlist scenarios in `combined_playlists.rs` do).
  `wait_for_import` still works where a test also needs progress or other
  app timers. Keep the original request held until the replacement
  publishes so the test still proves that the app replaced the pending import.
- **A picked playlist file is kept in the background.** The wizard shows the
  chosen file as `<name>, saving…` at once and `<name>` when its private copy
  is kept; Add pressed meanwhile waits for the copy and then starts. Wait for
  the completion signal on screen: the exact `text:<name>` (`text:` matches
  the whole text, so it appears only once the copy is kept). Do not use
  `wait_for_gone("text:<name>, saving…")` alone: it passes before the label
  ever showed. Never wait with a longer wall-clock budget. To hold the copy
  open, use `boundary_delay::hold_next("file_picks", "keep_file")` and bound
  the wait for the hook with `wait_outside("the copy … held at keep_file", …)`
  so a stuck path fails one test with a name (`boundary_delay.rs`). A press
  made while the copy is held has no on-screen sign that it was waited on:
  prove that in the wizard's state (presentation and store tests), and let the
  import that starts after the release be the scenario's signal. To make the
  copy fail for a real reason, block the private `playlists` directory with a
  plain file instead of faking the error.
- **Play Bar recording toggle.** The Record control is unavailable while Stop
  is pending. A system-clock test can let the Play Bar auto-hide before the
  completed job reaches the UI. In
  `play_bar_records_immediately_without_a_form_or_reopening_the_player`, pause
  the app clock while waiting for the recording commit, then advance the
  store's one-second refresh timer. With a six-second delay injected before
  the recording commit, the system-clock fixture timed out waiting for the
  idle toggle. The controlled-clock fixture passed with the same delay and
  15-second wait budget.
- **Historical examples:** `tv_remote_journey.rs`, `rate_match.rs`, `resume_favorites.rs` (#797).

#### The guide-read deadline is off in app scenarios
- **Symptom:** under load or a boundary delay, OK on a game opens its panel or does nothing: a wait for the player, the watch question or the hub closing times out with the clock paused.
- **Cause:** a guide read has `QUERY_DEADLINE` (3 s of real time). A reread that exceeds it publishes the hub with no channels, and a tune's recheck that exceeds it rejects the press. A wait before the press cannot help: the read can expire after it.
- **Fix:** `isolated.rs` starts every scenario with `IPTV_TEST_QUERY_DEADLINE=off`, which lifts that standard deadline only (a shorter `InspectionControl::timeout` still expires). To see the deadline act, export `IPTV_TEST_QUERY_DEADLINE=real` and delay one read past 3 s (`IPTV_TEST_BOUNDARY_DELAY_OPERATION=store_results`, `_PHASE=analyze`, `_OCCURRENCE=<n>`).
- **Runtime tests:** the `it` binary runs its tests in one process, so a test that asserts a full scan's coverage (`GuideCoverage::Complete`) or queries a fixture-backed snapshot (where `query_sports` degrades a timed-out guide read to `guide_read_error: Some(Deadline)` with empty `options`, `#1285`) reruns itself in a child process with the deadline off (`without_query_deadline` in `sports_journeys.rs`). `ordinary_programs_do_not_crowd_out_games_on_later_guide_channels` scans 64 channels: on two loaded cores the scan passed its cutoff at half the deadline (1.5 s) and reported `Unknown` in 3 of 30 runs.

### 4. Stale-state waits & premature baselines (`iptv-app`)
- **Symptom:** Waiting on a selector already visible before the action (`id:app-update-notice` sitting underneath a PIN modal) or snapshotting a counter (`let detour = opens(3)`) before an in-flight async transition completes.
- **Preferred:** Wait for the previous overlay/control to disappear (`wait_for_gone("id:parental-layer >> text:Enter parental PIN", ...)`), or wait for the in-flight transition's post-condition before sampling the baseline.
- **Historical examples:** `app_updates.rs`, `multiview_heard.rs`, and the Cast picker in `casting.rs` (the handoff clears before the picker closes on screen).
- **Back without waiting for the last Back.** A helper that tries a press once (`press_now`, or `press(..).is_ok()`) and, when the target is hidden, presses Back a fixed number of times, or Back again right after Back, acts on a screen the app is still changing. In #1236's CI run, a full-screen video was still being handed over to Live TV, so the rail stayed covered (`` `id:navigation-rail >> label:Sports hub` is covered: a press there reaches `id:video` ``) and the next Back overshot. It passes locally and fails in CI.
  - **Anti-pattern:**
    ```rust
    for _ in 0..3 {
        if app.press_now(item).is_ok() {
            break;
        }
        step(app.back());
    }
    ```
  - **Preferred:** `app.back_until_pressed(item, max_backs)` (`AppHeadlessExt`, `tests/app/headless.rs`) to press a target the screen may hide. To go Back to a state, use `app.back_until(what, max_backs, |screen| …)`. Both helpers:
    - press Back only while nothing on screen can take the press (folded away, hidden or disabled) or another view covers the target;
    - after each Back, wait within the scaled `WAIT` for the screen to answer: the cover moves or goes, or the layout or text changes;
    - fail with the target, what hides it, and the number of Backs.

    Between two hand-written Backs, wait for what the first one closes (`wait_for_gone`).
  - **Check:** `architecture::press_probes` reads `tests/app/**` and rejects three shapes:
    - a Back in the failure branch of a press probe;
    - a loop that leaves on a probe's success and presses Back;
    - two Backs with no wait, input action or helper call between them, including a loop's wraparound.

    Today's sites are rows in `architecture-data/press-probes.tsv`, which only shrinks. The module's doc comment says what the check cannot see.

### 5. State a test recorded itself, read without a wait (`iptv-app`)
- **Symptom:** A batch observer (`app.observe`) or a fake records state (`tv.player` mounts, `source` props, cast events), and the test reads it right after an action, or after a wait on a neighboring fact. An observer records only when the test applies the app's batches. `player_opens(n)` and `player_has_source(n)` count on the engine thread before the batch with the new `source` reaches the observer. A fake that clears a flag and then records its event can be caught between the two.
- **Anti-pattern:**
  ```rust
  step(app.remote_tap(RemoteKey::Right));
  let player = *lifetime.lock().unwrap().players.first().expect("one tv.player");

  step(app.wait_outside("reopened", WAIT, || iptv_app::player_opens(0) == before + 1));
  let token = props.lock().unwrap()["source"]["token"].clone(); // may still be the old one
  ```
- **Preferred:** Record into a `recorded::Recorded` (`tests/app/recorded.rs`). It has no plain read. Wait for the state you need, and assert on the copy the wait returns. Both `wait` and `run_until` copy the first matching value under the same lock as the predicate. A separate read could return a later value that fails the predicate. To check that something did not happen once a wait acknowledged the transition, use `never`:
  ```rust
  let lifetime = Players::default(); // tv_shared_controls: Recorded<Lifetime>
  // ... record_players_into(app, lifetime.clone()) in the launch's setup hook
  let player = lifetime.first_player(app); // waits until a tv.player mounted
  let seen = lifetime.wait(app, "Local B plays", WAIT, |l| l.sources.last().is_some_and(|u| u == B));
  assert_eq!(seen.sources, [B]);
  lifetime.never("an unknown number tuned", |l| l.sources != [B]);
  ```
  Put the recorded fact itself in the wait condition: wait on the event a fake records, not on a flag it sets just before.
- **Observers see the whole start:** pausing a controlled start's clock applies the batches the engine has sent by then. On a slow runner that includes the first frame, before a launch's setup hook can call `observe`. The first observer set before anything else is applied gets those batches replayed (`Headless::observe`, #792).
- Use `Recorded::wait_with_screen` when the screen and the recording must
  match on the same poll. The screen must contribute to the decision.
  When only the recording matters, use `wait` with the app clock frozen
  or `run_until` when the transition needs app time. All three return the
  first matching snapshot, even if a writer changes the state before the
  wait returns.
- **Guardrail:** `observers_record_into_recorded_state` rejects every direct
  `.lock()` in an `.observe(...)` argument in app scenarios. The token scan
  cannot see locks inside separate helpers or tell whether a matching
  value belongs to the action under test.
  The stability scan also flags a literal `|_| true` in four-argument
  `wait` and `run_until` calls. A matching value must acknowledge the
  event. Negative checks need an independent completion signal and history
  that survives a later clear.
- **Choose the evidence for a negative claim.** A final value answers
  “what is playing now?” To show that nothing reopened, compare the
  dispatch count before the action and after its deadline or acknowledgement.
  To show that a source never disappeared, retain transitions including
  clears. To show that the same URL reopened, require a fresh source
  token. UI quiet alone cannot tell whether a worker has finished.
  A completion marker is sufficient only if it follows every relevant
  event from every writer and the observer retains those transitions.
  See the [negative assertion audit](test-stability-audit.md#negative-assertions)
  and the [category 5 contract](../contracts/stability/README.md#when-can-a-test-conclude-that-the-source-never-changed).
- **Historical examples:** `tv_remote_journey.rs` (#792), `recordings_transport.rs`, `casting.rs`.

### 6. Debug-build CPU spikes, unscaled waits, and timing assertions
- **Symptom:** Before test builds got their own PIN cost, PBKDF2-SHA256 at 210,000 iterations (PIN setup hashes both the PIN and the recovery code) took 6–33 s per hash under load and broke 5–10 s waits; unscaled `Instant::now() + 5s` loops or `occupy_writer(3s)` bypass `IPTV_TEST_WAIT_SCALE` (which macOS and Windows CI set to `2`).
- **Preferred:**
  - PIN hashes in tests cost 1,000 PBKDF2 rounds, not 210,000: `cfg(test)` and iptv-runtime's `test-pin-cost` feature (turned on by `test-support`; `tools/ci/shipped-features.py` keeps it out of shipped builds) select it in `store_service/parental_repo.rs`. A hash takes milliseconds, so a PIN step needs no wait of its own: never add a longer bound for one. A verifier a test seeds must be hashed at that cost (`parental::pin_2468` in the app scenarios); a 210,000-round one never verifies. Every hash goes through `pin_hash::COST`, whose private field leaves no caller a cost of its own; the shipped cost is pinned by a known-answer unit test of that hash and by a compile-time assertion on `COST` in every build without the feature.
  - After `unlock`, still wait for the check itself with `parental::wait_for_unlock` (the PIN card leaves once the store worker has verified; a store round trip, 10 s), then wait for the destination at its own bound. The order matters, not the bound: the check runs off the engine, so `unlock` returning does not mean it is done.
  - Scale any custom wall-clock deadline with `crate::isolated::scaled_duration(...)` (or use `Headless::wait_outside`, which scales automatically).
  - Use `iptv_app::hold_writer()` instead of `occupy_writer(Duration)`.
  - Count work in parser regression tests. A load change between input sizes can skew even a comparison of the fastest runs.
- **Historical examples:** `archive_external.rs`, `app_updates.rs`, `foundation_repair.rs`, `recordings_transport.rs`, `combined_playlists.rs`, `guide_check_recovery.rs`, `tv_replay.rs`, `desktop_workflows.rs`, `parental.rs`.

### 7. Paused Tokio time (`start_paused = true`) vs real I/O or `spawn_blocking` (`iptv-net`)
- **Symptom:** With `tokio::time::pause()`, Tokio auto-advances virtual time whenever all tasks are parked—including while real loopback TCP or `spawn_blocking` file I/O is in flight—tripping deadlines prematurely. Measuring elapsed time with `std::time::Instant` under a paused Tokio clock also measures real wall time instead of virtual time.
- **Preferred:**
  - Pair `#[tokio::test(start_paused = true)]` on loopback sockets with `pace_socket_clock()`, `crate::playback::use_inline_relay_runtime()`, and `tokio::time::Instant`.
  - When testing `spawn_blocking` + loopback socket stalls, bound virtual-time advance passes tightly (e.g., at most 2 passes) so regressions in the timeout constant are not masked.
- **Historical examples:** `crates/iptv-net/src/live/tests.rs` (`#671`, `#672`, `#684`), `crates/iptv-net/tests/it/recording.rs`.

### 8. Wall-clock & OS-scheduler races in runtime/network mocks (`iptv-runtime`, `iptv-net`, `iptv-cast`)
- **Force the boundary.** For each independent producer timestamp, place the consumer one tick before, exactly at and one tick after it. Check the decision that owns the next action. For guide freshness, equality passes the future-timestamp check. At expiry the comparison is strict. Include an ordinary run and a loaded run, but use a forced crossing to show that a faulty implementation fails.
- **State the scheduling assumption.** A fixed clock lead only covers delays within that lead. If the scenario requires a precise kickoff or cutoff, preserve that time and document how import timestamps relate to it. Check for a host clock moving backwards when sampling after publication. See [category 3](#3-manual-clock-advancing-while-waiting-on-async-workers-iptv-app).
- **Common hazards:**
  - **Pending work can precede queue insertion.** In the [import shutdown
    failure on #1027](https://github.com/teng-lin/patina-iptv/actions/runs/49605324236/job/152775187770),
    the pending counter could rise before the worker submitted its request.
    Shutdown could then close admission first. Hold the writer, wait for
    the worker to acknowledge submission, close admission, release the
    writer and check the reply and worker exit separately. A queue count
    alone proves neither submission of this request nor its completion.
  - **Mock `peak == 1` vs loopback FIN delivery:** When a client closes connection 1 and opens connection 2, the OS can deliver SYN on connection 2 in the same epoll batch as FIN on connection 1 before connection 1's server task runs `Drop`.
  - **Edge-triggered `Notify::notify_waiters()`:** Lost wakeups whenever the receiver is suspended inside `write_all().await` or between two `select!` blocks. Use `tokio::sync::watch::channel(false)` (wrapping `wait_for` in `async { let _ = rx.wait_for(...).await; }` inside `tokio::spawn` `select!` so the `!Send` `watch::Ref` is not held across awaits).
  - **Silent poll-loop fallthroughs:** `for _ in 0..100 { if ready { break; } sleep(20ms).await; }` silently proceeds on timeout and causes confusing downstream panics. Always assert the condition against an explicit deadline.
  - **Finite mock trickles & tight `accept()` / `elapsed()` bounds:** Keep trickling servers open until aborted/closed; cancel idle mock listeners via a `watch` channel with a `biased;` final drain rather than a 350 ms `accept()` timeout; leave adequate CI scheduling headroom on wall-clock bounds.
  - **Ephemeral port bind-and-drop TOCTOU:** Dropping a `127.0.0.1:0` listener/UDP socket and rebinding/connecting to that port races parallel tests. Prefer port `0` or an owned bound-but-not-listening socket.
- **Historical examples:** `crates/iptv-runtime/src/recordings/shared_tests.rs`, `crates/iptv-runtime/src/recordings/tests.rs`, `crates/iptv-runtime/src/store_service/mod.rs`, `crates/iptv-net/src/live/soak_tests.rs`, `crates/iptv-net/src/playback.rs`, `crates/iptv-cast/src/airplay/tests.rs`.

### 9. Recording fixtures size admission for the runner's temporary volume
- **Symptom:** A record-now test times out waiting for a durable job because an hour-long fixture exceeds the free space estimated for the capture on the runner's temporary volume.
- **Preferred:** Give the synthetic airing a short remaining duration that stays clear of the recorder's one-hour fallback. Keep the real space check and verify the stored job uses the airing's end.
- **Reproduction:** Run the Sports recording scenario with its `TMPDIR` on a private temporary volume that fits the short airing and cannot fit an hour at the recorder's estimated rate.
- **Historical examples:** `sports_playback.rs` (`record_verified_game`), `sports_cast_pins.rs` (`launched_recording`: the recording's stored window is asserted to be the short airing, so a fixture that asks for an hour fails on any volume). Free space needed is 1 MB per second of airing: A refused capture stores no job (`schedule_recording` checks the space before any write), so the test's wait sees an empty job list. The stored job is checked against a fixed `MAX_RECORDING_BUDGET` of its own, not against the constant the fixture is built from. `TMPDIR` on a 500 MB volume refuses a 600 s airing, 700 MB admits it (`unshare -Urm` + `mount -t tmpfs -o size=…` makes such a volume without root).

### 10. OS resource teardown races in packaging

- A macOS disk image can stay registered with DiskImages after the creating
  command returns. A later command that needs the backing file can fail or
  wait on a lock that the registered device still holds.
- Detach the image's backing device, confirm it has disappeared from
  `hdiutil info`, and check the backing lock before handing the image off.
  Release failed lock probes before collecting diagnostics or polling.
- Reproduce the lifecycle with a fake delaying deregistration and a native
  synthetic image held open by DiskImages.
- Do not let `hdiutil create` attach the image (`-srcfolder`, `-fs`): it
  attaches, formats, mounts or ejects inside one command, and a failure there
  (`create failed - Resource busy`, #1244) names no holder and can leave the
  image attached. Do not use `hdiutil makehybrid -hfs` either: on macOS it
  injects `com.apple.FinderInfo` detritus that causes `codesign --verify --deep
  --strict` to reject the packaged app. `create-macos-dmg.sh` creates a blank
  image with `-partitionType Apple_HFS`, attaches `-nomount` and formats with
  `newfs_hfs` (avoiding APFS synthesized-container teardown races), copies on a
  `-nobrowse` private mount with `ditto --norsrc` followed by `sync`, and
  releases through `verify-macos-dmg.py --detach` after each step, while macOS
  packaging workflows disable Spotlight indexing (`sudo mdutil -a -i off`). On
  a failure, `verify-macos-dmg.py --holders` names what holds the image file,
  its volumes and its devices (`/dev/diskN*` and `/dev/rdiskN*`), falling back
  to `sudo -n lsof` when non-root `lsof` sees no holder (e.g. root-owned
  daemons).
- `tools/ci/script-stability.py` fails a new `-srcfolder` create, an attach
  or mount in a script that never releases through `verify-macos-dmg.py
  --detach`, and a loop around `hdiutil`, `mount` or `umount` (see Automated
  Guardrails).

---

### 11. Platform-specific capabilities and observations
- **Check the capability before waiting for a notice.** In `archive_external.rs`,
  the fake handler controls availability only on hosts that support external
  playback (Linux and Android). macOS and Windows go straight to internal
  playback. Check the captured channel and restart on every host. Wait for the
  fallback notice and its expiry only where the handoff can be attempted.
- **A flush is a slow call on a loaded Windows runner; count them.** A
  picked 210-byte playlist took 11.6 s to keep, so the wizard's 10 s wait for
  its name timed out (`present_started_callers`). The write staged its
  database with SQLite's default `synchronous=FULL`: thirteen flushes for one
  tiny document, about 0.9 s each under the runner's parallel disk load.
  Stage a file that is renamed into place after one explicit `sync_all` with
  `synchronous=OFF`. To reproduce, preload a shim that delays `fsync` and
  `fdatasync`: 13 flushes at 900 ms took 11.7 s before, one flush 0.9 s after
  (`a_staged_document_leaves_the_flushing_to_the_final_sync` guards the
  setting). Do not widen the wait.
- **A generated player must not depend on the developer's host.** The fake
  `vlc` in `archive_external.rs` runs with a replaced `HOME`. It failed with an
  empty event log when `TMPDIR` was mounted `noexec` or `python3` was a shim
  that needed the real `HOME`, and with `transport-error` when `http_proxy` was
  set. Keep such a script beside the test binary, name a system interpreter,
  bypass proxies for loopback requests and check that it runs before the
  scenario waits on it.
- **Read live recording metadata from the file handle.** In `two_roots.rs`,
  Windows directory enumeration can return an old size while the recorder
  still has the file open. Use the directory entry to find the partial file,
  then open it and check its length on the handle. Wait for both a media packet
  and the recording inhibitor before closing the first window.

### 12. Process-wide test hooks installed by more than one non-isolated test
- **Symptom.** A test fails only when run alone, filtered, or beside a
  different set of tests, and passes in the full suite. libtest runs the
  `#[test]`s of one binary as threads of one process, so a `static` that test
  code writes (a gate, a handler, a counter that is read back, a `set_*_for_test`
  global) is one slot for every test beside it. Two tests that install into it
  overwrite or release each other's value. The full suite passes by ordering
  luck: the colliding tests happen to run apart.
- **Example.** `WORKER_GATE` in `headless_contract.rs` was one slot that two
  tests installed a held worker into. Run filtered, one test's gate was
  replaced by the other's (#1216). Each test now takes a key from a counter
  and the slot is a map, `WORKER_GATES`, keyed per test.
- **Fix.** Scope the hook per test (a key, an origin or port the test owns) or
  per app instance (a field of the object the test builds, a `thread_local!`
  its own thread reads), or start the tests that use it with `isolated!()` so
  each has a process of its own. Serialise with a lock held for the whole run
  only when scoping is impossible, and say so in the row. Do not widen a
  timeout or retry.
- **Check.** `architecture::shared_test_hooks` rejects a writable static or
  `thread_local!` that test code writes and two or more non-isolated tests
  reach, unless a row in
  [shared-test-hooks.tsv](../crates/iptv-app/tests/app/architecture-data/shared-test-hooks.tsv)
  names its owning functions and why it is safe. The list only shrinks:
  `IPTV_ARCHITECTURE_BLESS=1` removes rows and never adds one.

## Non-app tests (the other crates)

The unit and integration tests of `iptv-net`, `iptv-runtime`, `iptv-cast`,
`iptv-sync`, `iptv-tunnel`, `iptv-player-mpv`, `iptv-store-sqlite`,
`iptv-epg`, `iptv-import` and the `iptv-app` unit tests have no harness that
scales or pauses time for them. Categories 6, 7 and 8 apply to them directly.

**The clock rule: a time bound in a non-app test is either exact on a paused
clock or scaled.**

- On a paused Tokio clock (`start_paused = true`, or `tokio::time::pause()`), a
  sleep or a deadline is virtual and exact: assert `assert_eq!(elapsed, …)`.
  Keep real sockets and `spawn_blocking` out of a paused test; use an
  in-memory transport (`iptv-net`'s `test_transport`) or run on the real clock.
- On the real clock, take every budget through `iptv_net::testing`:
  `scaled_duration(d)` multiplies by `IPTV_TEST_WAIT_SCALE` (CI sets 2 on
  macOS and Windows), and `eventually(what, budget, cond)` waits for a
  condition with a scaled budget and panics naming `what` when it runs out.
  Never write a sleep-poll loop, a bare `Instant::now() + Duration::…`, or a
  real-time upper bound (`assert!(elapsed < …)`).
- A refused port is a held one: `iptv_net::testing::refused_endpoint()` keeps
  the port reserved (and `127.0.0.1:0` on macOS) until it is dropped. Never
  bind a listener, read its address and drop it, and then expect a refusal:
  a parallel test's `127.0.0.1:0` bind can take the port in between.

`iptv_net::testing` is behind `iptv-net`'s `test-support` feature (add
`iptv-net = { workspace = true, features = ["test-support"] }` as a
dev-dependency). `iptv-test-headless` reads the same variable with the same
rules.

A shrink-only ratchet keeps new cases out:
[test-stability-crates.tsv](../crates/iptv-app/tests/app/architecture-data/test-stability-crates.tsv)
counts, per `file::fn rule`, the existing cases in these crates' test code.
The check is
[crate_stability.rs](../crates/iptv-app/tests/app/architecture/crate_stability.rs).

What it scans, exactly:

- **Files:** every `.rs` file under `src/` and `tests/` of `iptv-net`,
  `iptv-runtime`, `iptv-cast`, `iptv-sync`, `iptv-tunnel`, `iptv-player-mpv`,
  `iptv-store-sqlite`, `iptv-epg` and `iptv-import`, plus
  `iptv-app/src` and `iptv-app/tests/*.rs` (not `iptv-app/tests/app/`, which
  has the scenario ratchet above).
- **Test files, scanned whole:** a file with a path component (directory or
  file name) that is `test`, `tests`, `fakes`, `test_support`, `*_tests`,
  `*_test` or `test_*`; any file under `tests/`; and the file or directory
  that a test-only `#[cfg(test)] mod x;` declaration names (`x.rs`,
  `x/mod.rs` and what is under `x/`).
- **Other files:** only the block of each test-only inline module
  (`#[cfg(test)] mod x { … }`, from its `{` to its matching `}`). Production
  code before or after the module is not counted, and an out-of-line
  declaration starts no region.
- **Test-only gates:** `test`, `all(…)` with a test-only argument (so
  `all(test, not(target_family = "wasm"))` counts), and `any(…)` whose every
  argument is test-only. `any(target_os = "android", test)` and `not(test)` do
  not. A `#[cfg(test)]` on a function, `impl` or `use` is not a module and
  starts no region.
- **What it cannot see:** it reads tokens and does not follow calls. A paused
  test that calls a helper doing real I/O (a socket opened in a fixture
  function) looks like an in-memory test and is not counted as `paused-real-io`
  unless it names a socket type, `spawn_blocking`, or a helper listed in
  `REAL_IO_HELPERS` (today `pace_socket_clock`; the three live tests that use
  it are rows). A bare `sleep(` on a paused clock is counted only when the file
  imports `sleep` from `std::thread`; an alias or a path written another way
  escapes it. Reviewers still check what a paused test calls.
  Real-time limits held in a named constant or a variable (`Instant::now() +
  limit`, a fixture's `LIMIT`, a production constant reused as a test bound),
  a stopwatch whose assertion does not say `elapsed`, and blocking waits under
  other names (`wait(…)`, `run(limit)`) escape `unscaled-deadline` and
  `unscaled-wait` alike.

| Rule | Counts | What to use |
| --- | --- | --- |
| `sleep` | `thread::sleep`, a `sleep(` imported from `std::thread`, or any other free `sleep(` outside a paused-clock test | `eventually`, a latch, or a paused clock |
| `unscaled-deadline` | `Instant::now() + Duration::…`, `timeout(Duration::from_…)` outside a paused-clock test | `scaled_duration`, `eventually` |
| `unscaled-wait` | `.recv_timeout(`, `.wait_entered(`, `.flush_files(` or `.flush(` given a literal `Duration::from_…`, paused clock or not (they block on std primitives) | `scaled_duration`, or wait on the result |
| `elapsed-bound` | an `assert!` that bounds `elapsed()` or `duration_since` from above, outside a paused-clock test | a paused clock and an exact `assert_eq!`, or a count |
| `paused-real-io` | a paused-clock test naming `TcpListener`, `UdpSocket`, `TcpStream`, `spawn_blocking` or `pace_socket_clock` | an in-memory transport, or the real clock |
| `port-rebind` | a bound listener's address read, then the listener dropped | `refused_endpoint()` |
| `notify-waiters` | `.notify_waiters()` in test code | a `watch` channel |

Do not convert an existing case just to shrink the list in an unrelated
change; convert it with its file's tests. After removing cases, run

```bash
IPTV_ARCHITECTURE_BLESS=1 cargo test --locked -p iptv-app --features test-support --test app -- architecture::crate_stability::crate_test_stability_exceptions_only_shrink
```

It refuses new rows and increases, like the scenario ratchet.

## Automated Guardrails & Verification

The Linux validation plan runs the app architecture tests. Run just the
stability checks locally with

```bash
cargo test --locked -p iptv-app --features test-support --test app -- architecture::stability:: architecture::shared_test_hooks::
```

(The second filter is the last row of the table below. `check-plan.py architecture`
runs every architecture check.)

The [source checks](../crates/iptv-app/tests/app/architecture/stability.rs)
scan `crates/iptv-app/tests/app/` outside the architecture checks themselves.

| What fails | What to use |
| --- | --- |
| A `wait_until` predicate that ignores the screen or cannot be resolved | `wait_outside` for external state, a screen-reading closure for UI |
| Direct NSH Headless use, including in app source | Patina's `Headless` wrapper |
| Selector literals in plain-text `shows` calls | `screen().matches(...)` |
| Conditional polling loops that move app time | Advance a known timer once, then wait on the result |
| More observers locking private state in a file | `recorded::Recorded` |
| New `Headless::start` or `start_with_text_engine` calls | `start_controlled` or `start_controlled_with_text_engine` |
| New free-function `sleep` or direct `.idle` calls | Wait on the post-condition, or use `assert_quiet` for UI quiescence |
| New `Instant::now() + Duration::…` deadlines | `crate::isolated::scaled_duration` or a scaled harness wait |
| New `occupy_writer` or `.notify_waiters()` calls | `hold_writer` or a watch channel |
| New `#[ignore]` attributes | Keep the scenario enabled and fix the race |
| A static or `thread_local!` that test code writes and two or more non-isolated tests reach | Scope it per test or app instance, use `isolated!()`, or a reasoned row in `shared-test-hooks.tsv` (category 12) |

The five rows above the last one use [test-stability.tsv](../crates/iptv-app/tests/app/architecture-data/test-stability.tsv).
Each count belongs to a file, function name and rule. After removing legacy
calls, run the following command and review the deletions. It refuses new
entries and increases. For a rename, move the existing entry with the function.

```bash
IPTV_ARCHITECTURE_BLESS=1 cargo test --locked -p iptv-app --features test-support --test app -- architecture::stability::stability_exceptions_only_shrink
```

The last row (a shared test hook) uses
[shared-test-hooks.tsv](../crates/iptv-app/tests/app/architecture-data/shared-test-hooks.tsv),
one row per static with its owning functions and the reason it is safe. Its
filter is `architecture::shared_test_hooks::`; blessing removes the rows of
statics that are gone and never adds one:

```bash
IPTV_ARCHITECTURE_BLESS=1 cargo test --locked -p iptv-app --features test-support --test app -- architecture::shared_test_hooks::process_wide_test_hooks_are_isolated_scoped_or_listed_with_a_reason
```

These checks recognize source patterns. Aliases and indirect calls can escape
them. Reviewers still need to verify that the target changed after the action,
the wait observes the right state, and a timeout increase or retry does not
hide a race. For flake fixes, include the category and fail-before/pass-after
evidence in the PR.

Scripts have their own check, [script-stability.py](../tools/ci/script-stability.py),
run by the helpers job through `tools/ci/test-script-stability.py`. In the
Python CI tool tests (`tools/ci/test-*.py`) it fails a `time.sleep` followed
directly by an assertion, a git command reading an old revision of the real
repository (the helpers checkout is blobless and fetches it over the network,
#1240), `gh`, `curl` or a networked git command without a `timeout`, and a
`.wait()` or `.communicate()` without a `timeout` on a process not just
killed. In packaging scripts it enforces the category 10 rules. Its
shrink-only list is [script-stability.tsv](../tools/ci/script-stability.tsv);
`python3 tools/ci/script-stability.py` prints the findings. It reads calls
where they are written: a helper that sleeps or runs git for a test escapes it.

### Measuring the flake rate

Fixing flakes one at a time gives no overall rate. `tools/ci/flake-stress.py`
runs the same build's suites N times, optionally under CPU load, and counts
failures per test (k of N runs), per likely cause (the categories above, where
the message makes one clear, else `unknown`) and per binary. A scenario that
failed in its own process is read from the child's panic, and lane I's
`[in flight: ...; previous step: ...]` suffix is parsed when it is present.

```bash
python3 tools/ci/flake-stress.py --runs 3 --load 1 --out flake-out \
  --wrapper /path/to/cargo-slot \
  --prepare 'cargo test --locked --features iptv-runtime/test-support,iptv-app/test-support -p iptv-app --test app --no-run' \
  --suite 'app=cargo test --locked --features iptv-runtime/test-support,iptv-app/test-support -p iptv-app --test app -- --format=pretty --test-threads 6'
```

- A suite that runs several test binaries (`-p a -p b`, or a whole crate) needs
  `--no-fail-fast`: without it cargo stops at the first failing binary, and the
  later ones never run. The script counts a test only in the runs where its
  binary ran, lists such binaries in `summary.md`, and never reports a test
  that did not run as passed.
- A suite that runs past `--timeout` seconds is killed with its
  whole process tree and reported as data: one row per test that had started
  and not finished, with cause `hang`. The timeout counts from the start of
  the command, so with `--wrapper cargo-slot` it includes the wait for a build
  slot (CI has no wrapper).
- `--budget SECONDS` (needs `--timeout`) bounds the whole script: a run is not
  started when less than one `--timeout` is left, and the prepare steps get what
  is left as their timeout. Set it below the job's `timeout-minutes` (minus the
  setup and the upload), so two hanging suites cannot use up the job before a
  summary exists. The runs not started are listed in `summary.md`.
- A job that is cut off still leaves its data. `results.jsonl` gets each
  finished run's rows at once; `meta.json` and `summary.md` are rewritten after
  every run, marked `PARTIAL` until the script ends; SIGINT and SIGTERM (what
  the runner sends at `timeout-minutes`) kill the running suite's tree, write
  them a last time with the run that was cut off named (its log is kept, the
  run is not counted), and exit 128 + the signal.
- `--load K` starts K busy processes per core. The script always kills them,
  also on Ctrl-C and on error. `--wrapper` replaces a leading `cargo`.
- It writes every run's full log under `flake-out/logs/`, `results.jsonl` (one
  row per failure: run, test, binary, panic location, message, the lane I
  fields, cause guess), `meta.json` and `summary.md`. The exit code is 0 when
  tests fail (flakes are data) and 2 only when the harness broke.
- It never sets `IPTV_TEST_WAIT_SCALE`, and `summary.md` records whether the
  environment had it. A test that fails in every run is a real failure, not a
  flake, and is marked so.
- The `Flake stress` workflow (`.github/workflows/flake-stress.yml`) runs the
  app scenarios and the iptv-net, iptv-runtime and iptv-cast tests nightly on
  Linux (N=3, load 1) and weekly on macOS (N=2). A scheduled workflow runs only
  from the default branch. It uploads `flake-stress-<platform>-<attempt>`
  artifacts and writes `summary.md` to the job summary; its status is red only
  when the harness broke. `tools/ci/flake-trend.py --runs 14` downloads the
  last K runs' `results.jsonl` and prints per-test rates over time, with tests
  that newly appear listed first.

These numbers are the input for removing the crutches: `IPTV_TEST_WAIT_SCALE=2`
(macOS and Windows CI) and `IPTV_TEST_QUERY_DEADLINE=off` (`isolated.rs`). Remove
them only after the nightly rates show no failure that they were hiding.

### Runtime checks

The Linux `cargo test` parent requires every isolated scenario to have zero
uncontrolled starts. This includes starts inside shared fixtures and each
restart in a scenario. Use `Headless::start_controlled` even when measuring
wall time. Use `Instant` for elapsed time and advance only the app timers
needed for the action. The harness contract tests exercise clock modes
directly outside the isolated scenarios.

A filtered run checks only the scenarios it executes. Nextest runs without
this parent. On every platform, successful real-time waits on a paused
clock reject unexpected changes in app time after startup.

To audit a passing scenario and reproduce its delay sequence, run

```bash
out=$(mktemp -d)
mkdir "$out/hits"
IPTV_TEST_STABILITY_DIR="$out/audit" IPTV_TEST_BOUNDARY_DELAY_LOG="$out/hits" \
  IPTV_TEST_BOUNDARY_DELAY_MS=60 IPTV_TEST_BOUNDARY_DELAY_SEED=48291 \
  cargo test --locked -p iptv-app --features test-support --test app -- \
  --exact guide_pages::older_days_are_read_in_when_browsing_back
```

Each audit file contains JSON lines for one process. The start record
identifies the scenario. Other records include an action, category, source
location when available and the number of armed runtime delays. No screen
text or selector is recorded. Review these as clues, even on passing runs.

- Category 4 compares the first direct `id:` wait after a wrapped press,
  drag, key or Back action against the earlier visible node and test ID.
  A control can intentionally persist. Other NSH actions can bypass the
  wrapper.
- Categories 2 and 3 report overlap between injected runtime delays and
  UI quiescence, teardown or explicit clock advancement. The count covers
  the process's armed runtime hooks only. DNS and uninstrumented workers
  are outside that count.
- Without a seed the delay is fixed. With an unsigned seed the chosen delay
  ranges from zero through the configured maximum. Hit logs record the
  actual delay, seed, operation, phase, surface, occurrence and outcome.
  Reusing the same seed and filters reproduces delays for the same sequence
  of hits. OS scheduling and the order in which workers arrive can vary.

Validation compares the guide's final programme membership under zero delay
and seeded mixed delays. Linux runtime tests use Loom to explore the worker
gate's release and acknowledgement orderings. PR and nightly boundary sweeps
upload audit files alongside hit logs. The scheduled run also exercises
guide, casting, picker and DNS scenarios with the workflow run ID as seed.

### Boundary-delay testing

Reproduce and verify async boundary races locally with

  ```bash
  IPTV_TEST_BOUNDARY_DELAY_MS=250 IPTV_TEST_BOUNDARY_DELAY_OPERATION=<seam> \
    cargo test --locked -p iptv-app --features test-support --test app -- <scenario> --exact
  ```
  The `boundary-delay-sweep` CI workflow sweeps all `iptv-app` scenario modules
  (discovered from `cargo test --test app -- --list`, minus
  `NON_SCENARIO_APP_MODULES`) for `store_results` alongside the targeted seam
  modules for `source_preparation`, `cast`, `file_picks`, `import_publication`,
  and `dns`:
  - Failed scenarios at delays above 60 ms are re-run alone at **60 ms**.
    Failures that reproduce at 60 ms and are not listed in
    `tools/ci/boundary-delay-known-failures.txt` (one `<operation> <scenario> <#issue>`
    entry per line) **fail the nightly run**.
  - Failures only at 250 ms (passing when re-run at 60 ms) are reported without
    failing the job.
  - Listed known failures that pass emit a warning so the list shrinks as fixes
    land.
  - Targets with zero delayed calls are reported as **not exercised** (even when
    they fail, so unrelated failures are not blamed on the delayed seam).
  - Pull request sweeps stay report-only and outside the required Validation
    merge gate.

### Work ledger (report-only)

The engine cannot see work outside it: store jobs, the refresh pool, the
file-writer queue, `NetClient` requests, `host::background` threads and Tokio
tasks. `iptv_import::work_ledger` counts that work in flight. It exists only in
test builds (`iptv-runtime/test-support`) and nothing waits on it or fails
because of it. To see what was in flight at every scenario action:

  ```bash
  IPTV_TEST_WORK_LEDGER_DIR=/tmp/ledger \
    cargo test --locked -p iptv-app --features test-support --test app -- <scenario>
  ```
  - Each process writes `<pid>.jsonl`: one `action` row for every `press`,
    `press_now`, `long_press`, `drag`, `drag_and_hold`, `press_key` and `back`
    that ran with tokens held (token names are an operation and its start site,
    never data), and one `summary` row per scenario.
  - A token starts when work is queued or spawned and ends when its result has
    been delivered to the awaiting task, or the work is dropped, not when the
    I/O call returns. A job parked on a hold (`hold_next`, `hold_writer`,
    `TestGate`) holds no token. Long-lived producers wrap their start in
    `work_ledger::long_lived("<name>")` and take none.
  - The architecture test `architecture::spawns` rejects a new raw
    `std::thread::spawn`, `thread::Builder`, `tokio::spawn` or `spawn_blocking`
    in `iptv-app`, `iptv-runtime` and `iptv-net` outside the hooked wrappers.
    The existing ones are in `raw-spawn-sites.tsv` with a reason, and the list
    can only shrink.
  - Three guards keep the shipped build unchanged by the ledger's hooks.
    `work_ledger.rs` asserts at compile time that a token (and every other
    ledger handle) is zero-sized without the feature; the app build compiles
    it that way, which also bounds hooks that call the ledger directly. The
    architecture test `architecture::ledger_guards` reads the hooked sources:
    `NetClient::fetch` and `fetch_stream` stay `async fn` without the
    feature, every `track_caller` in `iptv-import`, `iptv-app`,
    `iptv-runtime` and `iptv-net` is
    `cfg_attr(feature = "work-ledger", track_caller)` (or sits on an item
    gated on the feature), and `ledger::tracked_*` hand back their input
    unchanged without it. `tools/ci/shipped-features.py` (run by
    `tools/check.sh` on Linux) reads the release recipe (`release.yml`, the
    workflows it calls and the scripts they run) and fails on a build of an
    unknown package or target, or with a feature flag; it then resolves the
    features of every shipped package and target with `cargo tree` and fails
    if `work-ledger`, a `test-support` feature or `iptv-test-headless`
    appears.

### Ledger wait (on for every module; exclusions only shrink)

A scenario step waits for the off-engine work it started. Every scenario
module waits; `crates/iptv-test-headless/ledger-wait-modules.tsv` lists the
exclusions (a module, or one `module::test`, each with a reason), and
`architecture::ledger_wait` lets that list only shrink
(`IPTV_ARCHITECTURE_BLESS=1` removes rows, never adds one). After an action
settles, the harness drives the engine
until the ledger holds no token, then once more so the results that work
posted are applied, and on until that applying starts no more work.

  - **A real signal, not a duration.** The wait ends when the last token ends.
    Its bound (`ledger_wait::LIMIT`, 10 s of real time) goes through
    `scaled_duration` like every other real-clock budget, so it is 10 s on
    Linux CI and 20 s where CI sets `IPTV_TEST_WAIT_SCALE=2`.
    `IPTV_TEST_LEDGER_WAIT_LIMIT_MS` can only lower it (and is not scaled).
    On expiry the step fails and names the tokens still held.
  - **Only an isolated scenario waits** (the ledger is process-wide): one that
    names itself in `IPTV_TEST_SCENARIO`. Lib tests and shared-process tests
    never do.
  - **A scenario that keeps work in flight on purpose waits through
    `Parking`** (a gate or a held server parks the work it holds, so the ledger
    does not count it). One whose hold is not yet parked is excluded by a row
    naming it (`module::test`, with what it holds): a mock server that
    withholds a guide download, a second connection that locks the database, a
    stalled worker. Waiting there would skip the state the test asserts.
    Never lengthen the bound. The list only shrinks, so a new hold is parked
    (`Parking`, `hold_server`) rather than excluded; a row is for a hold that
    cannot be parked yet.
  - **The token ends when the result is delivered.** A store request
    (`store.read`, `store.write`, `store.analyze`) carries its token from the
    job to the awaiting caller, so it spans the reply and the
    `store_results` delay seam, not only the SQLite job.
  - **Controls.** `IPTV_TEST_LEDGER_WAIT=zero` is a stub that reads no token and keeps the engine drives (the
    module behaves as without the wait); `=slower=<ms>` pauses a fixed time
    after each action instead. They exist to show what the wait adds.
  - The report (`IPTV_TEST_WORK_LEDGER_DIR`) gains a `ledger_wait` row for each
    step that waited, with how long and for which tokens.
