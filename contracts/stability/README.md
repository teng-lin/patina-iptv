# Test stability contracts

Each [recurring flake category](../../docs/test-stability.md#recurring-flake-categories)
has one AnTT model. Start with the counterexample to see which event order
breaks the old rule. The positive control shows that the proposed rule still
allows success. The safety theorem states what follows from the model's
assumptions. AnTT checks these models independently of Rust and the OS.

## Coverage matrix

The first column links to the model containing the counterexample, positive
control and safety theorem. The second links to the table checked by AnTT
and replayed by the implementation. The last two columns record experiments.
Repeat them when the decision or its owner changes.

| Proof | Shared replay | Mutation caught | Reachability and limits |
| --- | --- | --- | --- |
| 1 [Target](src/Target.antt) | [5 rows](target-traces.tsv) | Fall back to row zero | Guide key replaced after lookup. Gesture dispatch tested separately. |
| 2 [Teardown](src/Teardown.antt) | [3 rows](teardown-traces.tsv) | Accept compact controls alone | Real compact entry, injected replacement player. |
| 3 [Clock](src/Clock.antt) | [15 rows](clock-traces.tsv) | Advance time on an external poll | Controlled publication and real app timer. |
| 4 [Freshness](src/Freshness.antt) | [5 rows](freshness-traces.tsv) | Accept a stale toast | Sequential attempts with unique IDs and one completion each. |
| 5 [Observer](src/Observer.antt) | [21 rows](observer-traces.tsv) | Read before delivery or forget a clear | Delayed delivery, clear and restore, and [5 rows](dispatch-traces.tsv) at a browse deadline. |
| 6 [Release](src/Release.antt) | [3 rows](release-traces.tsv) | Serve after sender drop | Loopback HTTP with queued release, drop or forced expiry. |
| 7 [Socket](src/Socket.antt) | [11 rows](socket-traces.tsv) | Return success on timeout | Controlled backpressure. The kernel socket pacer has separate tests. |
| 8 [Report](src/Report.antt) | [121 rows](report-traces.tsv) | Lose release or mix up receipts | Simulated wake and [8 rows](overlap-traces.tsv) with two real imports. |
| 9 [Space](src/Space.antt) | [8 rows](space-traces.tsv) | Refuse an exact fit | Synthetic free bytes and empty library, fixed estimate. |
| 10 [Image](src/Image.antt) | [5 rows](image-traces.tsv) | Take a shared lock | Real file locks with simulated DiskImages. Native reuse also passed on macOS 26.6. |
| 11 [Metadata](src/Metadata.antt) | [4 rows](metadata-traces.tsv) | Require more than 188 bytes | Open file with frozen directory snapshot. Native NTFS lag unconfirmed. |
| 12 [Hooks](src/Hooks.antt) | [191 rows](hooks-traces.tsv) | Take the other key | Two registrations. Assumes no key reuse or wraparound. |

The original twelve replays passed 20 ordinary and 20 loaded runs each on Linux
with four assigned CPUs and four busy processes in the loaded runs.
A forced ordering shows the consequence of that ordering. Repetition
measures stability under these conditions and cannot exclude other orders.
The mutation column records temporary implementation changes across the
series. The socket and storage mutations used isolated copies of the
corresponding Rust functions. CI runs the intact replays and proofs.

## Check a change

Run from the repository root with Python 3 and Docker on Linux amd64.

```sh
python3 tools/ci/stability-contracts.py
python3 tools/ci/test-stability-contracts.py
```

The [inventory](../../tools/ci/stability-contracts.py) maps each category to
its claims and executable examples. Use `--inventory-only` on the
first command for a quick check without Docker. This checks names and files.
It also validates trace coverage, order and column values. Run the full
checker to prove the expected states and the Rust and Python tests to compare actual
observations.

The validation helpers check the inventory and run the proofs for changes to
the project, checker, checker tests or workflows, and on non-PR runs. The
checker pins the Linux image digest for Rattle 0.1. Docker may need to pull
it first. AnTT then runs offline with a read-only project and no cache.
When updating the digest, check the library mounts in `antt-project.json`
and confirm every module reports zero rejections and zero holes.

When a caller changes, trace the event order through the real owner and
check the assumptions above. Update the model, its registration in
[Lib.antt](src/Lib.antt) and the inventory together when adding a category.
Force the bad order and a successful control in an executable test where
possible. Record observed orders separately from outcomes across matched
ordinary and CPU-loaded runs. Keep native checks for platform behavior.
A forced schedule demonstrates the consequence of that order. Establish
whether real callers can reach it separately.

## Replaying shared traces in the app harness

Run the proof checker above and the app tests below. A trace starts at
`-`. AnTT checks the tab-separated observations in a temporary copy of each
module. Generated proof names end in the one-based row number. The Rust
tests read the same files at compile time.

```sh
cargo test --locked -p iptv-app --features test-support --lib -- guide::grid::tap_tests::
cargo test --locked -p iptv-app --features test-support --test app -- \
  headless_contract::clock_traces pip_control::picture_in_picture_turns_the_main_window \
  headless_contract::a_stale_toast headless_contract::worker_gates_replay recorded:: \
  recordings_transport::negative_observer_replays_source_changes
```

### Category 1 — Is the intended channel still there?

The [target table](target-traces.tsv) records the visible channel key
(0 for no row), remembered readiness and permission to select channel 1.
Populate the guide with channel 1 (`P`), optionally observe readiness (`C`)
and replace the row with channel 2 (`R`). Both `PR` and `PCR` must fail
selection. The replay calls the guide's key lookup and tap resolver.
Separate gesture tests cover dispatch.

### Category 2 — Did the same player enter compact mode?

The [teardown table](teardown-traces.tsv) records player identity (1 for
the original, 2 for a replacement), compact readiness and acceptance.
The headless test observes the original player before entry and the
visible player after compact controls appear (`S`). It also checks the
player history for intermediate changes. The negative control (`R`)
injects a different identity alongside the observed compact state.
It tests the acceptance rule without inducing a real player replacement.

### Category 3 — Who advances the timer?

The [clock table](clock-traces.tsv) records elapsed 2 ms ticks, publication,
timer expiry and wait completion. In one controlled app, five external
polls (`P`) leave time frozen. In another, five explicit advances (`T`)
fire a 10 ms timer. The test thread then publishes a channel message
(`W`) and finishes the external wait (`F`) in each run. Controlling the
publication order isolates clock behavior from OS thread scheduling.

### Category 4 — Does this refusal belong to the latest action?

The [freshness table](freshness-traces.tsv) drives two sequential attempts
through a synthetic app. Each issue (`I`) starts a held worker and each
delivery (`D`) releases it. The four observations are the issued and
delivered IDs, whether the toast is visible and whether the current
attempt's refusal can be accepted. After `IDI` the old toast still matches
but attempt 2 has no result. After `IDID` the same text accompanies the
correct ID. AnTT checks each step from the preceding row and whether
`c4s_assert_with_id` is possible. This assumes one ordered delivery per
attempt. The replay does not exercise overlapping network requests.

### Category 5 — Which value satisfied the wait?

The first three rows of the [observer table](observer-traces.tsv) record the engine source,
the observed source and readiness for source 2. A controlled component
acknowledges the open (`O`) before publishing the observed batch (`B`).
AnTT checks the recorded wait is disabled until `OB`. The replay uses
the headless batch observer and `Recorded`. It forces the order without
depending on a real player or measuring the frequency of this schedule.

A separate test inserts a write after a successful poll and before the
wait returns. The returned snapshot must still contain the matched value.
For a history that must include later events, wait for the corresponding
acknowledgement before reading it.

#### When can a test conclude that the source never changed?

The other 18 rows start with `N`, a playing source and zero changes
since the baseline. Their columns give the visible source (1 for playing),
the number of observed transitions and whether the negative check can pass.
Each row replays an independent prefix. `C` queues a clear, `R` queues a
restore, `F` closes the producer and queues a completion marker, and `D`
delivers the queue in order.

| Prefix | What the observer sees | Decision |
| --- | --- | --- |
| `NCF` | The worker finished but the clear and marker are still queued. | Wait for delivery. |
| `NCRFD` | The same source is visible again after two changes. | Reject the claim. |
| `NFD` | Completion arrived with no changes. | Accept the claim. |

`cat5_negative_safe` proves that for every reachable prefix, receiving
completion with zero recorded changes implies that zero transitions were
emitted and the producer is closed. The invariant accounts for every
emitted transition as recorded or pending. Receipt of the marker implies
that no pending transition remains. The proof allows arbitrarily many
clears and restores. It gives no bound on when delivery happens.

The [Rust replay](../../crates/iptv-app/tests/app/recordings_transport.rs)
uses the recording fixture's actual `Playback::observe_source` method and
a simulated queue. It assumes one action, a fresh baseline and ordered,
lossless delivery through the final marker. The replay cannot establish
those properties for a real worker. If a host merges updates or a second
producer can write later, check dispatch history at the owner or establish
a barrier covering all writers before making a negative claim.

In isolated Rust copies, acknowledging on `F` failed at `NF`. Comparing
only the visible source or forgetting the clear failed at `NCRFD`.
AnTT rejected early acknowledgement, dropping queued changes, and table
edits accepting `NCF` or reporting zero transitions for `NCRFD`.

The nine observer and recording transport tests each passed ten ordinary
and ten loaded runs on Linux. The loaded runs shared eight CPUs with
eight pinned busy processes. The simulated marker order is deterministic.

#### Can a browse request still be waiting when the player has not opened?

Yes. At the 500 ms browse deadline, authorization can be outstanding even
when both the visible source and the number of opens are unchanged.
`cat5_dispatch_surface_safe` proves that for arbitrary modeled event
sequences, a quiet verdict for a surface entails zero pending requests
and zero publications for that surface since the baseline. It also
identifies which side of the deadline was observed. A quiet verdict
before the deadline cannot exclude a later dispatch.

The [5 rows](dispatch-traces.tsv) give the event prefix, main verdict,
auxiliary verdict and auxiliary open delta. Verdicts 0 and 1 mean no
dispatch before and at or after the deadline respectively. Verdicts 2
and 3 mean a dispatch has been seen at the corresponding checkpoint.

| Prefix | Observation in the isolated Rust replay |
| --- | --- |
| `-` | Just after Up, neither surface has a new request. |
| `T` | At 499 ms, both counters and the auxiliary source are unchanged. |
| `TLA` | At 500 ms the auxiliary request has entered authorization. Holding the reply keeps the open count unchanged. |
| `TLAQ` | Releasing authorization allows the source to change and the player to open once. |
| `TL` | A separate Up arms the timer. Close the window, reuse its slot and advance past the deadline. Neither surface dispatches. |

The [replay](../../crates/iptv-app/tests/app/guide_player_windows.rs)
samples the two request counters before each Up, including before closing
and reopening the window. The last row measures opens relative to the
replacement's own initial publication. The model covers browse dispatches
recorded by the live tune owner. It assumes monotone counters without
wraparound and counts an unpublished request as pending even if canceled.
Direct tile creation and reauthorization can open a player through other
paths. Source and open assertions remain necessary. The model assumes the
clock events and cannot establish that a platform delivers timers on time.

Changing the auxiliary verdict at `TLA` to quiet failed both the
generated AnTT proof and the Rust replay. AnTT also rejected dropping
the auxiliary count or consulting opens instead. The restored replay
passed ten ordinary and ten loaded Linux runs with eight busy processes
sharing the same eight CPUs.

### Category 12 — Can another caller take my receiver?

The [hook table](hooks-traces.tsv) covers all 191 sequences through four
operations with at most one installation per key. `A` and `B` install
receivers 1 and 2. `X` and `Y` take from the respective slots, even when
empty. The columns after the trace give the remaining receiver in each
slot, with 0 for empty. AnTT evaluates both keys with `applyAll`. The
Rust replay allocates two fresh keys for each row, checks the label
delivered by each take against the preceding prefix and drains both
slots to compare the final state. This assumes the allocator does not
wrap around to a live key.

## Network, recording and packaging replays

```sh
cargo test --locked -p iptv-runtime --features test-support --test it -- held_guide_requires_explicit_release
cargo test --locked -p iptv-net --lib -- socket_traces_check_progress_and_stall
cargo test --locked -p iptv-app --features test-support --lib -- space_traces_match_record_now_admission
cargo test --locked -p iptv-app --features test-support --test app -- two_roots::metadata_traces
python3 tools/ci/test-macos-dmg.py
```

### Category 6 — What authorizes a guide reply?

Each row records the terminal event sequence, explicit release bit and
HTTP status. A hold (`H`) sees a disconnected sender (`D`), a live silent
sender at expiry (`T`) or release and reply (`RP`). The test arranges
channel state before the request and checks the actual body. Only explicit
release allows the guide XML. Both failures require an empty response body.

### Category 7 — Has the writer actually stalled?

The columns are virtual ticks, remaining bytes, stall flag and outcome
(0 running, 1 completed, 2 timed out). The healthy path (`H`) reads two
bytes (`PP`) and completes (`C`) without advancing time. The stalled path
(`S`) fills a one-byte duplex stream and polls the pending relay write
before each advance (`A`). The timeout (`T`) follows five ticks. This checks
the writer given known backpressure. It cannot establish that a wall-clock
pacer always detects kernel progress.

### Category 9 — Does the recording fit?

Cases A–H give free decimal MB, remaining airing seconds (0 for no usable
end), effective seconds and admission. The app selects the window and
the core checks space at 1 MB per second. The table compares 600 seconds
and the 3600-second fallback on 700 MB, then checks both exact fits and
one MB short. With 60 MB free, 59 seconds left triggers the fallback and
refusal, while 60 seconds fits exactly. AnTT checks the window choice
before admission. The replay bypasses OS free-space discovery.

### Category 10 — When can the image be reused?

Observe attachment, registration, backing lock and phase (0 active,
1 detached, 2 reused). Detach (`D`), deregistration (`G`) and unlocking
(`U`) precede reuse (`R`). The Python test runs the release helper and
probes an actual file lock while controlling DiskImages responses. The
macOS-only test also attaches the same temporary image twice without
mounting a filesystem, with release between attempts.

### Category 11 — Which size is current?

The columns give written bytes, cached directory length, readiness and
a missed packet. Keep the writer open, save a directory snapshot, write
one packet (`W`) and compare polling the stale snapshot (`D`) with opening
a fresh handle (`H`). The latter uses the recorder scenario's own helper.
The real filesystem need not produce a stale directory entry on demand.

## Category 8 replay

### Two workers and one report count

The [8 rows](overlap-traces.tsv) cover one overlapping refresh and add.
The four bits are the older and newer parked states, then the older
and newer successful receipts. The older refresh parks (`P`). The newer
add reaches the publication gate (`N`). At `PN`, a report is parked
and it belongs to the refresh. Release it (`R`) and read its receipt
(`A`). Only then allow the add to park (`B`), release it (`S`) and
read its own receipt (`C`). A release alone says nothing about when the
receiver processes a report.

`import_identity_safe` proves that removing every older event from any
interleaving preserves the newer import's phase. The Rust replay uses
separate message receivers, checks the source IDs, and forces one worker
at a time to be eligible for the report gate. A global count alone cannot
identify an operation when both workers can park.

```sh
cargo test --locked -p iptv-runtime --features test-support --lib -- overlapping_imports_require_their_own_receipts
```

### One parked worker

The [report traces](report-traces.tsv) start with one worker parked on a
held report gate. Each row contains a trace followed by four tab-separated
bits in [Report.State](src/Report.antt) order.

| Field | Meaning |
| --- | --- |
| trace | `-` for the start, otherwise hold (`H`), release (`R`) and wake attempt (`W`) |
| closed | The gate currently holds incoming reports. |
| parked | The work ledger still counts the original worker as parked. |
| releasedOnce | The original worker's parking has received a release. |
| waiting | The original worker has yet to observe release on a wake attempt. |

For example, after `RH` the gate is closed again and the worker has been
released but has yet to wake. After `RHW` the gate stays closed and that
worker leaves the wait. Checking only the current gate would trap it.

Run both sides from the repository root.

```sh
python3 tools/ci/stability-contracts.py
cargo test --locked -p iptv-runtime --features test-support --lib -- workers::ledger_tests imports::shutdown_tests::drain_services_releases
```

The inventory requires all 121 traces of length zero through four, including
every prefix. In a temporary project the checker appends one equality per
row to Report.antt. AnTT reduces `runEvents fixed start` and checks the
entire expected state. A failure in `trace_10` refers to TSV line 10.
The Rust unit test reads the same rows, calls the real test hooks and
checks ledger observations and the wake predicate used by `before_report`.
CI runs the replay with the runtime library tests.

This comparison covers one parked worker and a bounded set of decisions.
It simulates the handoff at the condition variable. Keep the threaded
duplicate-hold and shutdown tests to exercise notifications and draining.
Neither a successful replay nor the model's general theorem establishes
that the OS schedules a wake or that every caller reaches these sequences.

## Engine wall clock audit

`IPTV_TEST_USE_ENGINE_WALL_CLOCK` changes the app's wall-time reader. Guide imports still use host time. Follow [runtime imports](../../crates/iptv-runtime/src/imports.rs) and [guide replacement](../../crates/iptv-store-sqlite/src/epg_replacement.rs) to the [Sports reader](../../crates/iptv-store-sqlite/src/inspection/sports.rs). It checks both the fetch time and the time the guide horizon advanced. A successful check alone cannot establish a verified game. Expiry, errors, identity and airing evidence still matter.

[Clock](src/Clock.antt) proves the exact future-timestamp predicate and checks both stamps independently. If both writes precede publication, and the consumer samples the same nondecreasing host clock after publication, neither stamp is in the future. [Report](src/Report.antt) shows how any fixed lead can be exceeded. The mutation suite drops the progress check and separately freezes the import stamp. These are model results. The two lineup tests exercise the handoff in Rust with the consumer initially five seconds behind. The assumptions exclude backward host clock jumps and a new publication between synchronization and the read.

The table covers all 18 direct settings in `crates/iptv-app/tests/app`. Each helper entry includes its callers. Recheck affected callers when adding a setting or changing a fixture. A scheduled fixture's lead is a conditional assumption, including on relaunch.

| File and setting owner | Clock relationship and review finding |
| --- | --- |
| `recordings.rs::stationary_long_press_keeps_the_airing_across_guide_rollover` | Local fixture starts before noon. The assertion concerns guide rollover and has no Sports freshness dependency. |
| `sports_admission_pins.rs::a_parental_lock_during_an_in_flight_read_does_not_cache_the_old_snapshot` | The initial cacheable banner read establishes readiness. The parked read follows a 300 s jump and tests parental revision invalidation, waiting for a cacheable read under the current revision. |
| `sports_admission_pins.rs::a_parental_lock_during_a_truncated_read_accepts_the_locked_retry` | Uses the same 300 s jump and parked read, forces truncation and observes the usable locked-revision retry before hub entry. |
| `sports_final_cutoffs.rs::check` | Generated final scenarios use UTC kickoff or 24-hour boundaries. They test final visibility independently of live guide verification. |
| `sports_lineup.rs::a_channel_confirmed_from_the_guide_and_the_strip` | The former startup clock could leave Game Check in control. Synchronize after guide publication, before selecting a feed. |
| `sports_lineup.rs::a_sports_refresh_keeps_the_groups_column_open_in_a_games_guide` | Same startup helper. Keep the subsequent 61 s refresh jump separate. |
| `sports_nba.rs::home` | Generated evening slot at least 300 s ahead. Import must finish before that slot for verified feeds. |
| `sports_nba.rs::saturday_game_shows_local_kickoff_without_tuning` | The engine starts on the next Wednesday at 19:15 UTC. The guide import uses host time. In Favorites, wait for the Saturday 8:05 PM (UTC+02:00) label on the expected game, then open its options and wait for the matching panel title. Advance through the switch delay before checking that tune requests and player opens stayed unchanged. |
| `sports_pl_clubs.rs::home` | Generated morning slot at least 300 s ahead. Reminder relaunches use their own kickoff-relative clock. |
| `sports_pl_clubs.rs::abandoned_club_fixture_does_not_keep_a_finished_row_or_replay` | Uses the same club launch and scenario-specific status transition. |
| `sports_pl_hub.rs::home` | Morning slot at least 300 s ahead. Keep the fixture publication wait before clock jumps. |
| `sports_playback.rs::watch_live_promotes_a_verified_preview_after_reopening_sports` | Minute-aligned preview starts 120 s plus 20 s after the host minute began. Verification depends on startup completing within that lead. |
| `sports_playback.rs::watch_live_can_restart_after_canceling_preparation_and_reopening_sports` | Same preview constraint. A later reopen must still refer to the selected airing. |
| `sports_playback.rs::check_due_reminder` | The clock starts 120 s after the host minute began. The reminder needs its precise interval, leaving 61–120 s for startup. |
| `sports_playback.rs::kickoff_test_home` | Kickoff scenarios start 45 minutes after the minute boundary and use separate relaunch and notification times. |
| `sports_premier_league.rs::isolated` | Matchday slot at least 300 s ahead. Preserve guide and matchday time together. |
| `sports_state_regressions.rs::slow_read_home` | The first channel check follows a 120 s advance. Controlled read expirations test cache behavior. The advance assumes a shorter import. |
| `tablet_gestures.rs::a_pan_android_ends_with_a_press_neither_tunes_nor_opens_a_menu` | Local listings span a day around the start. One jump of 6 to 35 minutes sets the minute, and two of 61 s turn it after a pan. No freshness or Sports dependency. |
