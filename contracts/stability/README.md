# Test stability contracts

Each [recurring flake category](../../docs/test-stability.md#recurring-flake-categories)
has one AnTT model. Start with the counterexample to see which event order
breaks the old rule. The positive control shows that the proposed rule still
allows success. The safety theorem states what follows from the model's
assumptions. AnTT checks these models independently of Rust and the OS.

| Category | Decision to review | Scope or assumption |
| --- | --- | --- |
| 1 [Target](src/Target.antt) | Check identity at dispatch. | Replacement can occur after readiness. |
| 2 [Teardown](src/Teardown.antt) | Require compact state on the same player. | UI idle alone says nothing about player identity. |
| 3 [Clock](src/Clock.antt) | Freeze app time for external work. | Work that needs an app timer must advance it. |
| 4 [Freshness](src/Freshness.antt) | Attribute completion to the current attempt. | A count needs sequential exactly-once completions. IDs must stay unique. |
| 5 [Observer](src/Observer.antt) | Wait for the recorded tune. | A neighboring UI signal can arrive earlier. |
| 6 [Release](src/Release.antt) | Serve held data only after explicit release. | Disconnect and timeout both fail closed. |
| 7 [Socket](src/Socket.antt) | Advance the timeout only after a confirmed stall. | Assumes an accurate stall signal. No progress guarantee. |
| 8 [Report](src/Report.antt) | Preserve a waiter's release across rearming. | Duplicate holds must preserve parking and accounting. |
| 9 [Space](src/Space.antt) | Budget the fixture against available bytes. | Known synthetic capacity, empty library and fixed recording rate. |
| 10 [Image](src/Image.antt) | Observe detach and deregistration before reuse. | Assumes exclusive access and stable release. |
| 11 [Metadata](src/Metadata.antt) | Observe growing media through a current handle. | Directory metadata may lag. Assumes monotone growth. |
| 12 [Hooks](src/Hooks.antt) | Keep concurrent registrations on distinct keys. | No live key reuse or wraparound. |

## Check a change

Run from the repository root with Python 3 and Docker on Linux amd64.

```sh
python3 tools/ci/stability-contracts.py
python3 tools/ci/test-stability-contracts.py
```

The [inventory](../../tools/ci/stability-contracts.py) maps each category to
its three claims and an executable example. Use `--inventory-only` on the
first command for a quick check without Docker. This checks names and files.
It also validates trace coverage, order and column values. Run the full
checker to prove the expected states and the Rust tests to compare actual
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
  headless_contract::a_stale_toast headless_contract::worker_gates_replay recorded::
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

The [observer table](observer-traces.tsv) records the engine source,
the observed source and readiness for source 2. A controlled component
acknowledges the open (`O`) before publishing the observed batch (`B`).
AnTT checks the recorded wait is disabled until `OB`. The replay uses
the headless batch observer and `Recorded`. It forces the order without
depending on a real player or measuring the frequency of this schedule.

A separate test inserts a write after a successful poll and before the
wait returns. The returned snapshot must still contain the matched value.
For a history that must include later events, wait for the corresponding
acknowledgement before reading it.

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

## Category 8 replay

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
