# Test Stability Guide

Read this guide before writing, modifying, or debugging tests in Patina IPTV.

Most flaky tests in this workspace come from a small set of recurring timing and
synchronization hazards. Following the patterns below prevents races across
Linux, macOS, Windows (6× parallel app scenarios), and `IPTV_TEST_BOUNDARY_DELAY_MS`
sweeps.

---

## Core Rules

1. **Wait on the exact interactive target and its state, not its container or text child.**
   - Mounting a container (`id:vod-screen`, `id:guide-groups`, `id:menu-panel`) does not mean its async SQLite/EPG data has populated.
   - Disabled/busy state lives on the control (`role:menuitem[Open in new window]`, `id:play-bar-cast`), not on an inner `text:` child.
   - Upstream NSH `settle()` returns in `<1 ms` once the NSH engine is idle and does **not** wait for Patina's background Tokio, SQLite, player, or host workers.
2. **Wait on non-UI state with `Headless::wait_outside`, never `wait_until(..., |_| ...)`.**
   - `wait_until` only re-evaluates when the UI emits a batch; polling fakes, stores, or native hosts with an unused `Screen` hangs on an idle screen.
3. **Never advance a manual app clock while waiting on an async worker.**
   - **These hold a manual clock still:** `wait_outside`, `wait_for_fixed_clock`, `wait_for_within_fixed_clock`, `wait_for_gone_fixed_clock`, `wait_until_fixed_clock`, and `try_wait_until_fixed_clock`. The `*_fixed_clock` waits need a manual clock and panic without one.
   - **These move it:** `wait_for`, `wait_for_within`, `wait_for_gone`, and `wait_until` (up to 100 ms per look), and `wait_outside_advancing` (one frame per look). They can spend their whole timeout of app time in well under a second of real time, so an active UI timer (400 ms long-press, 3–5 s play bar, 4.8 s rate-match dwell) can expire mid-scenario.
   - After `app.pause_clock()`, only explicit steps such as `run_for` and `fast_forward` move the clock, so `wait_for` and `wait_until` are safe too. Prefer this when a key is held or a timer must not fire across several steps.
   - When the awaited work itself sleeps on app time (an import's progress loop), use `wait_until_paced` or `wait_outside_paced`.
   - Advance known app timers explicitly (`app.run_for(known_delay)` once), then wait with the clock still.
4. **Never wait on controls or text already mounted before the action.**
   - Wait for the previous overlay/spinner/toast to disappear (`wait_for_gone`), or for a unique post-transition identity, text, or count.
   - Beware permanent wrapper IDs (e.g. `id:parental-layer` stays mounted while its visibility toggles; wait for `id:parental-layer >> text:Enter parental PIN` or `id:parental-card` to leave instead).
5. **Use level-triggered latches over fixed sleeps, timed holds, or edge-triggered notifies.**
   - Prefer `iptv_app::hold_writer()` (`TestGate`) over `occupy_writer(Duration)`.
   - Prefer `tokio::sync::watch::channel(false)` over `tokio::sync::Notify::notify_waiters()` (which loses wakeups if the receiver is mid-`.await` or between `select!` blocks).
   - Never use `app.idle(300ms)` or `std::thread::sleep` to wait for async teardown, window close, or playback stop; wait on the actual post-condition (`!player_has_source(n)`, `wait_for_gone`, window visibility).
6. **Verify boundary-delay fixes fail-before and pass-after.**
   - Never mask races with retries, `#[ignore]`, or blind timeout bumps (`#496`).
   - When fixing a flake reproducible via `IPTV_TEST_BOUNDARY_DELAY_MS`, confirm it fails before the fix and passes after under the same delay and operation selector.
   - When fixing any flake, grep for structural twins in the same and neighboring test files.

---

## The Seven Recurring Flake Categories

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
  Reserve `.idle(duration)` strictly for negative/quiescence assertions *after* any triggering transition has already been acknowledged.
- **Historical examples:** `guide_player_windows.rs`, `desktop_workflows.rs`, `pip_control.rs`, `parental.rs`, `multiview_heard.rs`, `cov_mpv_pip_window.rs`.

### 3. Manual clock advancing while waiting on async workers (`iptv-app`)
- **Symptom:** On a manual clock, `wait_for`, `wait_until`, `wait_outside_advancing`, or `for _ in 0..N { run_for(100ms) }` spins simulated app time faster than real workers complete, exhausting the wait budget or expiring unrelated app timers (400 ms long-press, 5 s play bar auto-hide, 4.8 s rate-match dwell).
- **Anti-pattern:**
  ```rust
  step(app.remote_phase(RemoteKey::Ok, KeyPhase::Down));
  step(app.press("id:guide-ui >> label:Local C"));
  step(app.run_for(Duration::from_millis(300)));
  step(app.wait_for(PIN)); // advances manual clock past 400 ms long-press!
  step(app.remote_phase(RemoteKey::Ok, KeyPhase::Up));
  ```
- **Preferred:**
  ```rust
  step(app.wait_for_fixed_clock(PIN));
  ```
  `wait_until` is not a substitute: it moves the clock just as `wait_for` does.
  For debounce/switch-delay waits, advance once (`app.run_for(Duration::from_millis(300))`), then wait at fixed app time with `app.wait_outside(...)`.
- **Historical examples:** `tv_remote_journey.rs`, `rate_match.rs`.

### 4. Stale-state waits & premature baselines (`iptv-app`)
- **Symptom:** Waiting on a selector already visible before the action (`id:app-update-notice` sitting underneath a PIN modal) or snapshotting a counter (`let detour = opens(3)`) before an in-flight async transition completes.
- **Preferred:** Wait for the previous overlay/control to disappear (`wait_for_gone("id:parental-layer >> text:Enter parental PIN", ...)`), or wait for the in-flight transition's post-condition before sampling the baseline.
- **Historical examples:** `app_updates.rs`, `multiview_heard.rs`.

### 5. Debug-build CPU spikes & unscaled waits (`iptv-app`, `iptv-runtime`)
- **Symptom:** Unoptimized debug-build Argon2id hashing (PIN setup hashes both PIN and recovery code) exceeds 5–10 s under 6× parallel CI load; unscaled `Instant::now() + 5s` loops or `occupy_writer(3s)` bypass `IPTV_TEST_WAIT_SCALE` (which macOS and Windows CI set to `2`).
- **Preferred:**
  - Use `Duration::from_secs(20)` for Argon2id PIN setup/verification waits.
  - Scale any custom wall-clock deadline with `crate::isolated::scaled_duration(...)` (or use `Headless::wait_outside`, which scales automatically).
  - Use `iptv_app::hold_writer()` instead of `occupy_writer(Duration)`.
- **Historical examples:** `archive_external.rs`, `app_updates.rs`, `foundation_repair.rs`, `recordings_transport.rs`, `combined_playlists.rs`, `guide_check_recovery.rs`, `tv_replay.rs`, `desktop_workflows.rs`, `parental.rs`.

### 6. Paused Tokio time (`start_paused = true`) vs real I/O or `spawn_blocking` (`iptv-net`)
- **Symptom:** With `tokio::time::pause()`, Tokio auto-advances virtual time whenever all tasks are parked—including while real loopback TCP or `spawn_blocking` file I/O is in flight—tripping deadlines prematurely. Measuring elapsed time with `std::time::Instant` under a paused Tokio clock also measures real wall time instead of virtual time.
- **Preferred:**
  - Pair `#[tokio::test(start_paused = true)]` on loopback sockets with `pace_socket_clock()`, `crate::playback::use_inline_relay_runtime()`, and `tokio::time::Instant`.
  - When testing `spawn_blocking` + loopback socket stalls, bound virtual-time advance passes tightly (e.g., at most 2 passes) so regressions in the timeout constant are not masked.
- **Historical examples:** `crates/iptv-net/src/live/tests.rs` (`#671`, `#672`, `#684`), `crates/iptv-net/tests/it/recording.rs`.

### 7. Wall-clock & OS-scheduler races in runtime/network mocks (`iptv-runtime`, `iptv-net`, `iptv-cast`)
- **Common hazards:**
  - **Mock `peak == 1` vs loopback FIN delivery:** When a client closes connection 1 and opens connection 2, the OS can deliver SYN on connection 2 in the same epoll batch as FIN on connection 1 before connection 1's server task runs `Drop`.
  - **Edge-triggered `Notify::notify_waiters()`:** Lost wakeups whenever the receiver is suspended inside `write_all().await` or between two `select!` blocks. Use `tokio::sync::watch::channel(false)` (wrapping `wait_for` in `async { let _ = rx.wait_for(...).await; }` inside `tokio::spawn` `select!` so the `!Send` `watch::Ref` is not held across awaits).
  - **Silent poll-loop fallthroughs:** `for _ in 0..100 { if ready { break; } sleep(20ms).await; }` silently proceeds on timeout and causes confusing downstream panics. Always assert the condition against an explicit deadline.
  - **Finite mock trickles & tight `accept()` / `elapsed()` bounds:** Keep trickling servers open until aborted/closed; cancel idle mock listeners via a `watch` channel with a `biased;` final drain rather than a 350 ms `accept()` timeout; leave adequate CI scheduling headroom on wall-clock bounds.
  - **Ephemeral port bind-and-drop TOCTOU:** Dropping a `127.0.0.1:0` listener/UDP socket and rebinding/connecting to that port races parallel tests. Prefer port `0` or an owned bound-but-not-listening socket.
- **Historical examples:** `crates/iptv-runtime/src/recordings/shared_tests.rs`, `crates/iptv-runtime/src/recordings/tests.rs`, `crates/iptv-runtime/src/store_service/mod.rs`, `crates/iptv-net/src/live/soak_tests.rs`, `crates/iptv-net/src/playback.rs`, `crates/iptv-cast/src/airplay/tests.rs`.

---

## Automated Guardrails & Verification

- **Source-scanning stability ratchets** live in `crates/iptv-app/tests/app/architecture/stability.rs` and run in `architecture::`:
  - `wait_until_never_ignores_screen`
  - `app_tests_start_headless_through_wrapper`
  - Shrink-only caps on `wait_outside_advancing`, `thread::sleep`, and `clock_moving_wait_loops` (lower the constant whenever you remove occurrences).
- **Boundary-delay testing:** Reproduce and verify async boundary races locally with:
  ```bash
  IPTV_TEST_BOUNDARY_DELAY_MS=250 IPTV_TEST_BOUNDARY_DELAY_OPERATION=<seam> \
    cargo test --locked -p iptv-app --features test-support --test app -- <scenario> --exact
  ```
  Check the report-only `boundary-delay-sweep` CI job for newly exposed seams (it can also catch real production bugs such as `CastStore::open` during in-flight discovery).
