# Test helper catalog

Use this catalog to find an existing helper and choose the evidence that ends
the assertion. The [stability guide](test-stability.md) defines the testing
rules. The [contract caller audit](test-stability-audit.md#contract-caller-audit-20-december-2026)
records the experiments behind selected examples.

## Drive the app and observe completion

| Need | Helper and assumptions | Completion and common bypass |
| --- | --- | --- |
| Act on an enabled control | [`Headless::press` and `press_now`](../crates/iptv-test-headless/src/lib.rs). Start with `Headless::start_controlled` and select the actual control. | `press` waits for the target and dispatches once. `press_now` attempts the press immediately. Wait for the resulting state separately. A mounted wrapper can precede the control, and a waiting press can hide that the control was unavailable at the checkpoint. |
| Navigate past overlays | [`AppHeadlessExt::back_until_pressed` and `back_until`](../crates/iptv-app/tests/app/headless.rs). Start from an acknowledged screen and set a bound on Back presses. | The first helper presses the target when reachable. The second returns when the supplied screen condition holds. Use a specific destination state. A loop of immediate probes and Back presses can overshoot while a cover is still moving. |
| Wait for a worker or a timer | [`Headless::wait_outside`, `fast_forward_to` and `run_until_past`](../crates/iptv-test-headless/src/lib.rs). Choose the clock that owns the event. | `wait_outside` polls external state with app time fixed and scales its real-time budget. Keep received replies in a latch so repeated polls see them. `fast_forward_to` reaches a wall-clock moment. `run_until_past` also requires the timer's screen result. A zero-budget worker probe can miss the blocking poll loop. |
| Read a batch observer or fake | [`Recorded::wait`, `wait_with_screen`, `run_until` and `never`](../crates/iptv-app/tests/app/recorded.rs). Install the observer during fixture setup and match the identity from the current action. | The waits return the first matching snapshot. Use `wait_with_screen` when a screen change contributes to the predicate and `run_until` for app-timed work. `never` checks what the recorder retained at the checkpoint. A latest-value map can erase a clear followed by a restore. Reading a lock directly can sample stale state. |

For controls, see `press_waits_for_held_worker_to_enable_button_while_press_now_fails`.
For clock behavior, `clock_traces_distinguish_worker_polls_from_app_time` tests
an unsuccessful external wait with a positive budget, then makes a later poll
observe the reply. For source history, `negative_observer_replays_source_changes`
checks that a clear followed by a restore still counts as two changes.
[Headless examples](../crates/iptv-app/tests/app/headless_contract.rs) ·
[Source replay](../crates/iptv-app/tests/app/recordings_transport.rs)

## Force the ordering and observe the owner

| Need | Helper and assumptions | Completion and common bypass |
| --- | --- | --- |
| Hold SQLite's writer | [`iptv_app::hold_writer`](../crates/iptv-app/src/lib.rs) returns a [`TestGate`](../crates/iptv-runtime/src/testing.rs). Start the app and wait for `wait_entered(scaled_duration(...))`. | Entry acknowledges the worker's pause. Release or drop the gate, then wait for the intended store result. The gate's wait takes the supplied duration literally. Counting queued writes cannot establish persistence. |
| Hold an async seam | [`boundary_delay::hold_next`](../crates/iptv-runtime/src/boundary_delay.rs). Register before the trigger and isolate competing calls to the same operation and phase. | Wait for `is_entered` using `wait_outside`. Release or drop lets the worker continue. Observe a fresh result or a cancellation after that. Entry only identifies the next matching hook. For seeded delay experiments, check completed positive delay records in the [boundary-delay guide](test-stability.md#boundary-delay-testing). |
| Hold a synthetic HTTP response | [`work_ledger::hold_server` and `server_target`](../crates/iptv-import/src/work_ledger.rs). Pair the guard with a fixture that actually withholds the response and use its own loopback host, port and optional path. | The guard parks matching ledger work. The fixture must acknowledge the exact request it is holding. Release the response and wait for the caller's result. A drained ledger can coexist with parked requests. |
| Distinguish tune dispatch from an open | [`tune_requests` and `watch_playback_continuation`](../crates/iptv-app/src/test_support/playback.rs). Baseline the affected surface slots before input. Register the continuation observer before scheduling it. | Compare dispatch deltas after the deadline. Wait for the continuation and, when required, a new source token or source publication. Counters survive slot reuse and omit ordinary auxiliary creation and reauthorization. A completed continuation can reject a stale result. An unchanged open count can hide a pending dispatch. |
| Observe a Sports read under current parental access | [`sports_hub_current_reads`](../crates/iptv-app/src/test_support/playback.rs) counts cacheable answers whose dispatch parental revision still matches at publication. | Baseline before releasing a parked stale response; wait for the counter to advance before asserting a locked game is hidden. A retry may land before the hub opens. |
| Split planning from I/O | [`premier_league_fixture_decisions` and `premier_league_fixture_requests`](../crates/iptv-app/src/test_support/sports_premier_league_fixture.rs) use the isolated synthetic hub control. [`app_update_gate_checks` and `app_update_checks_admitted`](../crates/iptv-app/src/test_support/app_updates.rs) observe the update owner. | Wait for a fresh scope or plan, or for a gate evaluation after the trigger, before checking that admission stayed unchanged. A provider or HTTP count can remain zero after work has been selected. Use an action that permits a request as the positive control. |
| Isolate process-wide hooks | [`isolated!` and `run_with_env`](../crates/iptv-app/tests/app/isolated.rs). Return immediately in the parent when the helper gives `None`. | The scenario runs in its own process with fresh app data. Install gates and capture baselines there. For same-process tests, give the hook an instance or request key. Separate app roots can still share one static. |

The auxiliary browse replay holds authorization after the tune counter moves,
checks the unchanged player open count, then releases the worker and waits
for a different source. Its close-and-reuse leg takes the dispatch baseline
before the second input. [`a_closed_windows_browse_timer_does_not_tune_its_replacement`](../crates/iptv-app/tests/app/guide_player_windows.rs)

## Reuse fixtures that exercise the actual boundary

| Boundary | Helper and assumptions | Negative control or bypass |
| --- | --- | --- |
| Player lifetime | [`record_players` and `persistent`](../crates/iptv-app/tests/app/tv_shared_controls.rs). Start recording during setup, then use the original player ID when the new controls are visible. | The helper checks mount, removal and insertion history and current visibility. A replacement can render the same controls. Native decoder teardown needs its own acknowledgement. |
| Account capacity | [`personalization::start_account` or `launch_prepared` with `as_catalog_playlist`](../crates/iptv-app/tests/app/personalization.rs). For store tests, use [`as_account_playlist` or `as_playlist_of_account`](../crates/iptv-store-sqlite/src/testing.rs) before the runtime loads the source. | Observe admission or refusal and the intended playback outcome. An ordinary M3U source can bypass account capacity. Keep a control with an available connection. |
| Network failure and timing | [`iptv_net::testing::refused_endpoint` and `eventually`](../crates/iptv-net/src/testing.rs) are for real-time network tests. Keep the endpoint alive through the failed connect. Use a [capacity-limited duplex stream](../crates/iptv-net/src/live/tests.rs) with paused Tokio time for deterministic write backpressure. | Dropping a bound port early permits a parallel test to take it. In the duplex test, compare a full buffer that stalls with a partial write that renews the idle deadline. A response status alone can pass while the stream carries the wrong packet. |
| Recording admission and live bytes | [`record_now_window`](../crates/iptv-app/src/stores/recordings.rs) selects the window, then [`check_space`](../crates/iptv-core/src/recording.rs) checks known free bytes and library usage. [`has_media_packet`](../crates/iptv-app/tests/app/recordings.rs) opens a fresh file handle and checks for at least 188 bytes. | Compare the exact fit and a shortfall in the space replay. Require successful file metadata and the expected byte threshold. An older directory length can be stale, and a false result from `has_media_packet` can also mean the file is missing or unreadable. Byte length alone cannot verify packet content. |
| Disk image teardown | [`release_image(image, deadline)`](../tools/ci/verify-macos-dmg.py). Use a caller-owned image path and an absolute monotonic deadline. | Release waits for deregistration and exclusive access to the backing file. The [fake and native tests](../tools/ci/test-macos-dmg.py) exercise timeout, partial attach and reuse. A successful detach command can precede both deregistration and lock release. |
