# Test stability audit

## Admission warning review, 20 December 2026

The [135 reviewed warnings](test-stability-warnings.tsv) cover the change from
`e3e9cd70b` to `74487d270` (#1322). File and line identify the site at #1322.
Reproduce the input with the checker at that revision and both commits available.

```sh
python3 tools/ci/check-test-admission.py --base e3e9cd70b --head 74487d270
```

| Warning | Covered | Benign | Fixed |
| --- | ---: | ---: | ---: |
| Async read | 57 | 5 | 4 |
| Negative assertion | 33 | 17 | 3 |
| Increased duration | 5 | 0 | 0 |
| Process global | 4 | 0 | 0 |
| Retry or ignore | 0 | 4 | 0 |
| Polling loop | 0 | 2 | 0 |
| Timer future | 1 | 0 | 0 |
| Total | 100 | 28 | 7 |

Covered sites already had a boundary or isolation mechanism. Benign sites
include fixture comparisons, baseline reads and loops over known trace rows.
Fixed sites needed stronger evidence. These are historical decisions. A new
edit still receives the normal admission checks.

### Six tests that accepted injected faults

Each original test passed with the fault below. Each revised test failed at
the intended checkpoint with the same fault and passed after removing it.
These are controlled changes to observations or test behavior. They do not
establish that the application exhibited these faults.

| IDs | Injected fault | Revised evidence |
| --- | --- | --- |
| 038 | Add one observed main open once a switch delay has elapsed after compact video mounts. | Cross the deadline, drain tracked work and compare both dispatches and opens. |
| 083, 084 | Add an observed tune request 500 ms after the Undo toast disappears. | Seed the delay, cross it after Undo and recheck the original counters. |
| 091 | Feed a visible recovery code followed by its absence to the observer before the PIN gate checkpoint. | Retain whether any observed batch showed the code before fresh verification. |
| 104 | Add a tune request to the observation one switch delay after promotion shows the banner. | Advance the manual clock to that deadline and compare requests and opens. |
| 110 | Omit the last transient audio focus loss before Stop. | Require the interrupted pause before Stop and drain tracked work on focus gain. |
| 134 | Release the synthetic share's engagement after sending the library and before save confirmation. | A second loopback peer must receive Busy while the first is saving. |

The sports test in row 104 compiles under `sports_watch::regressions` through
a Rust path attribute. The repeat runner now resolves that alias. Row 134
requires the sync crate's native feature. Check the exact selected names and
counts when reproducing the tests.

## Negative assertions

The [call inventory](test-stability-negatives.tsv) covers every literal
`.assert_quiet(` and `.never(` call in app test sources at `7b008e5ab`
(#1315). The earlier 51 calls grew to 195 in 35 files as observers moved
to `Recorded`. There were 22 quiet checks and 173 negative reads. The
reminder history check in #1316 brought the latter to 174. After the
follow-up there are 175 negative reads and 18 quiet checks. A helper
called from several tests counts once. Other forms of negative assertion are
outside this inventory.

The rows use baseline line numbers and enclosing top-level functions.
Of the 195 calls, 82 check retained history, 55 check a snapshot, and
39 cover a bounded interval. Another 15 raised inspection concerns and
four accepted deliberate errors. Each call has one classification.
The notes describe changes and limits. An inspection concern alone
does not establish a failure.

### Four false passes under controlled changes

In a separate checkout, apply each change to the original and revised
scenario. Each baseline passed. Each revised test failed at its intended
checkpoint. These experiments change test inputs or recorded observations.
They do not demonstrate that production emits those sequences.

| Scenario | Injected change | Evidence that rejected it |
| --- | --- | --- |
| iPad return | Drop the second token-bearing source update in the observer while retaining the engine open. | Wait for a fresh token on reauthorization. |
| Explicit selection | Append a second B publication on entering full screen, producing A, B, B. | Compare the entire matched history and the request count. |
| Recording preview | Follow a non-null source with a clear and restore in the same observed batch. | Count source transitions even when the last value matches. |
| Lost swipe lift | Move the next valid swipe immediately after the tap opens the bar, ahead of the cancellation check. | Cross the switch deadline and compare dispatch counts before another gesture. |

The [category 5 model](../contracts/stability/src/Observer.antt) explains
why engine readiness can precede publication. Its positive wait theorem
does not establish the absence of a transient event. For a negative claim,
identify the end of the operation and keep evidence that cannot be erased
by a later update. Category 3 applies when the deadline uses app time,
category 4 when an old value can match, and category 6 when an interval
only samples worker activity.

On Linux, all 219 tests in the 16 changed modules passed with and
without added load. The four scenarios above each passed ten unmodified
runs per condition, including the broad runs. The loaded runs used eight
test threads sharing eight CPUs with a busy process pinned to each CPU.
These runs sampled schedules without an injected boundary delay.

### Follow-up on the 15 inspection concerns

The table keeps the line numbers in the [original inventory](test-stability-negatives.tsv).
Five sites already had stronger evidence in #1316. The follow-up to
#1317 revisited those sites and changed the ten others. The
[negative observer proof](../contracts/stability/README.md#when-can-a-test-conclude-that-the-source-never-changed)
requires both a meaningful end to the action and observations that
survive later updates.

| Baseline file and lines | Evidence and limit |
| --- | --- |
| desktop_workflows 2009, 2057 | Hold the timeout result before delivery, or park the native request before its timeout while system shutdown proceeds. This checks ordering, without measuring the duration of the grace period. |
| recordings_transport 296, 596 | #1316 waits for pause or dismissal and counts resumes and source transitions. |
| recordings_transport 743, 744 | Wait until the main player rejects the old token before dispatch. Compare engine opens and retained source changes. |
| sports_pl_clubs 971 | Change the synthetic listing, require a hub reload and observe the updated title in Live TV. Reopen the same fixture and check speech through the next 30 app seconds. |
| sports_pl_hub 571 and sports_state_regressions 2669 | Require the visible hub to choose the cache. Reject a read dispatched through the reopen checkpoint. A later refresh is outside this check. |
| tablet_journey 921 | #1316 checks both tune requests and opens through focus recovery after Stop. |
| touch_zap 971 | #1316 crosses the debounce deadline and checks dispatch history before another gesture. |
| tv_shared_controls 886 | #1316 checks the request count before releasing the held startup read. |
| vod_library 1249, 2110 | Require the accepted token, seek ID and position when sending a timeline. Retain seek commands by token. For Ended without a timeline, wait for the next episode. |
| vod_library 2805 | Focus alone must leave the second playlist's dispatch flag and provider count unchanged. The next Enter must produce both. |

Four baseline scenarios passed when we omitted the native quit request,
stale reauthorization, Update guide action or TV restart timeline. Each
revised scenario failed at the missing acknowledgement. The revised tests
also rejected a dropped blank group submit and a Retry dispatch during
focus movement. These changes were temporary test mutations.

The 42 focused Linux app scenarios passed three ordinary and three loaded
runs with eight busy processes sharing the same eight CPUs. In a separate
matched check, the two desktop quit scenarios and TV restart passed at
zero and 60 ms maximum delay for `store_results` with seed 48291. The
delayed run recorded 133 completed positive delays. These samples cannot
exclude schedules beyond the tested intervals.

### Direct assertions outside the helpers

Run `python3 tools/ci/audit-negative-assertions.py --output /tmp/assertions.tsv`
to find review candidates. At `124e4a0f6` the scanner flagged 1,933 of
4,368 direct assertion macros across 119 files. This includes positive
controls. Of 32 candidates directly after settle, four compared counters
with zero or a possible baseline. Another 21 such comparisons followed
input. These are lexical observations, not a defect count.

The only directly adjacent empty collection check after input queried
custom groups. A lost blank submit left the database empty too. The test
now waits for validation, cancels and waits for dismissal before reading
the store. The architecture check rejects this direct submit and empty
database pattern. The two remote navigation scenarios also compare tune
requests before relying on player opens. In guide recovery, 16 calls
that used a fixed real-time sleep now drain ledger work after the clock
advance. Timer continuity checks compare the same owner's source ticket.

At `1d095c163` we reviewed 19 immediate counter comparisons after input
and one after settle. Some already had a later check or covered only a
bounded interval. We strengthened ten scenarios. For example, the archive
test checks cancellation through the next PIN prompt, duplicate window
requests must leave every surface's open count unchanged, and sports
navigation checks the previous-channel state through the debounce period.
These ten scenarios passed three ordinary and three loaded runs under
the same CPU conditions as the first 42. All 52 also passed together.
### Direct assertion review

The [first-pass review](test-stability-direct.tsv) assigns all 1,933
candidates to a class. IDs count data rows from one in the scanner output
at `124e4a0f6`. The scanner itself came from `7d001e091`. Use the original
checkout for the source locations. Of the 119 files scanned, 110 had
candidates. Four reviewers split those files without overlap and compared
the original assertions with `7d001e091`. Related checks in the same
workflow can share a rationale.

| Class | Rows | What the reviewer saw |
| --- | ---: | --- |
| snapshot | 1,104 | State at one checkpoint, such as the contents of a menu |
| history | 393 | Evidence accumulating up to an observed action or result |
| positive | 256 | Expected presence, increment or control |
| bounded | 124 | An explicit observation interval |
| risk | 30 | A plausible ordering in which the assertion misses a defect |
| fixed | 25 | Stronger evidence already in `7d001e091` |
| unsure | 1 | File removal and persistence may complete at different times |

These are review judgments. A snapshot can be appropriate for visibility
at one moment. It cannot establish that a command was never dispatched.
A count is meaningful only when the intended action had time to reach
the counted boundary. The classes preserve the first pass so the next
reviewer can trace the reasons for the changes below. They do not
certify the individual assertions against an AnTT model.

- IDs 1638, 1640, 1642, 1645, 1646, 1652, 1669, 1692 and 1774 count TV
  remote tune requests and player opens across the switch deadline.
  IDs 743, 1360 and 1398 check tune requests through undo, the next
  panel or the delayed Previous action.
- IDs 92, 94 and 112 inspect the result of canceling export, restore or
  VPN setup again when the next attempt reaches confirmation. Export
  also checks the save dialog history before and after confirmation.
- IDs 190 and 191 retain the Cast command sequence through idle and
  resumed playback. For ID 1928 a test-only observer acknowledges the
  end event on the current movie token before replay. The PiP button
  label only reflects pause state.
- ID 449 waits for both the migrated search rows and removal of the old
  file. An early file read could fail while migration was still working.
- ID 729 compares the auxiliary tune count just before and at 500 ms,
  then checks both surfaces after replacement. ID 368 checks portal
  reauthentication without a tune and uses explicit selection as a
  positive control.
- ID 1551 holds the original main portal connection until the auxiliary
  player retries. The exact response must reach the main player with
  one slow request. A disconnected client cannot pass by starting again.
- IDs 837–839 check the persisted import results. A companion runtime
  test records the selected sources through two complete scheduler
  sweeps. Only B starts at launch and only A starts at the next tick.
  C stays disabled. This tests the selection logic separately from
  the app's explicit playlist switch.
- IDs 1285, 1287 and 1290 inspect retained fixture decisions including
  startup, hub entry and the absence of consent. The positive cases
  require both a new Premier League fetch plan and provider activity.
- ID 575 distinguishes peer receipt from confirmation that the import
  was saved. A transport test also exercises decline and approval and
  checks the order of the request and sending events.
- IDs 31 and 44 distinguish evaluation of Android package metadata,
  admission of a check and arrival at the HTTP fixture. The related
  distribution checks at IDs 24, 25 and 28 use the same observations.

### Operation identity and real I/O

- The [import replay](../contracts/stability/README.md#two-workers-and-one-report-count)
  stages a newer add while an older refresh is parked. Using the older
  receipt for the add failed the Rust replay. AnTT rejected both the
  mixed-up row and a rule letting the older receipt set the newer phase.
  The real overlap passed 20 ordinary and 20 CPU-loaded runs.
- The three loopback TCP scenarios using `pace_socket_clock` passed 100
  ordinary and 100 loaded rounds before mutation testing. A missing HLS
  segment path and a prefix without subsequent trickle both passed the
  baseline. The revised checks require tags 1 then 3 on the expected
  segments and at least two successful trickle writes on one connection.
  Both mutations failed. The intact tests passed 20 ordinary and 20
  loaded rounds on four CPUs. Successful socket writes alone do not
  establish when the peer consumed them.

## Observer follow-up, 20 December 2026

At `77fd332ca` (#1314), the architecture check allowed 35 calls to
`.observe(...)` with direct locks in 31 app test files. All 35 now use
[`Recorded`](../crates/iptv-app/tests/app/recorded.rs). The check now
requires zero direct locks. These counts measure code patterns. They
do not establish how often a test failed.

The table names files under `crates/iptv-app/tests/app` without the Rust
extension. Each had one site except where a count appears in parentheses.

| Evidence to check | Sites | Files |
| --- | ---: | --- |
| Playback source, stop, handoff and cancellation | 9 | archive_external, casting, combined_playlists (3), combined_resume, cov_data_player, sports_playback, stalker_cancel |
| Window and player identity, lifecycle and mode | 6 | desktop_workflows, guide_player_windows, ipad_windows, multiview_menu, pip_control, rate_match |
| Repair, recovery, settings and restricted actions | 4 | foundation_repair, guide_check_recovery, interface_languages, parental |
| Selection, ordering and tune history | 4 | personalization_order, personalization_playback, personalization_selection, personalization_zapping |
| Input and playback across devices | 9 | pointer, tablet_gestures, tablet_journey, touch_zap, tv_remote_journey (2), tv_replay, vod_library (2) |
| Work counts and latency | 3 | guide_scroll_cost, performance, store_latency |

A screen transition alone can precede the recorded event. Seven calls in
`foundation_repair`, `personalization_order` and `tv_remote_journey` now
require both facts on one poll. The helper clones the matching state under
the same lock. A deterministic regression stages a write after the match.
In isolated copies of the helper, rereading after the wait returned 3
instead of 2, and ignoring screen readiness accepted a premature poll.
The regression rejected both changes.

The architecture check covers direct lock syntax in observer arguments.
It cannot follow every delegated writer, establish freshness for repeated
equal values or prove that a negative check waited long enough. The AnTT
model covers the observation protocol. Each Rust caller still needs a
predicate that distinguishes its own event.

On Linux, 237 selected cases passed both with and without added load.
Another 442 passed across the changed modules. Both ignored database
budgets passed separately, one at a time. That covers 681 distinct cases.
The eight cases below ran 20 times per condition including the broad run.
Eight test threads shared eight CPUs with one busy process per CPU in
the loaded runs. These runs sample schedules and cannot rule out a race.

```text
casting::a_validated_extensionless_channel_hands_off_as_dash_from_runtime_playback
interface_languages::a_settings_write_failure_is_localized_once_and_keeps_the_previous_value
performance::channel_selection_has_one_identified_player_acceptance
personalization_order::fullscreen_channel_order_preserves_the_focused_channel
personalization_selection::explicit_guide_and_list_choices_debounce_and_cancel_when_focus_leaves
recorded::a_writer_after_the_match_cannot_replace_the_returned_observation
recorded::contract::observer_wait_replays_tune_prefixes
tv_remote_journey::a_desktop_favorite_remap_holds_repeats_and_restores_menu_navigation
```

## Contract caller audit, 20 December 2026

This follow-up traces the [twelve contracts](../contracts/stability/README.md#coverage-matrix)
from the decision in the model to selected callers at `0f49ba26c` (#1313).
The [case inventory](test-stability-callers.tsv) identifies 36 distinct tests
by harness name and baseline declaration line. The new spool regression has
no baseline line. Verdicts describe the evidence that motivated the changes.
The inventory covers 27 inspection risks, two demonstrated false passes and
seven controls with no issue found in scope. All 36 ran. None of these
counts estimates the number of flaky tests in the full suite.

### What failed under a controlled change

- **Two relay scenarios accepted the wrong payload.** In `iptv-net`'s
  `live::serve`, substitute `&[0x47; 188]` for the first payload passed to
  `write_with_idle_timeout`, keeping HTTP 200. The twelve-second burst and
  credited-gap cases both passed at the baseline. Both failed when the
  tests read the complete headers and compared the first packet with
  `packet(2)`. Both passed with the original writer restored. Changing
  the pre-roll lifetime alone failed to distinguish these tests.
- **A missing file ended a recording wait.** The previous loop continued
  only while metadata was readable and the spool held at most one packet.
  Restoring that exit predicate in `resumed_media` failed the regression
  with both paths missing. Require two whole packets on the spool or the
  finalized file. This is a helper probe. The complete cold-start scenario
  still checks the recorded bytes and could have failed later.
- **The model omitted the minimum recording window.** At 60 MB free,
  59 seconds remaining triggers the fallback hour and refusal. Exactly
  60 seconds fits. AnTT rejected separate changes that excluded 59 from
  the fallback or 60 from the usable window. Both Rust cases passed.

### Where the proof applies

Counts below refer to source sites at the baseline. Shared paths and search
hits can overlap. Review a caller's event order before extending a result
to another caller.

| Category | Callers inspected and action | Assumption to keep checking |
| --- | --- | --- |
| 1 Target | Five guide refusals now select the intended channel within its editor row. Two bare guide-row waits concern navigation and reorder setup. | A row number alone cannot identify a channel after replacement. |
| 2 Teardown | Check six compact entries and four fullscreen returns with the shared player history. Remote Stop now waits for source release. | The source observer cannot attest to native decoder teardown. |
| 3 Clock | Two of four app waits on `reports_waiting()` advanced the clock. Both now use `wait_outside`. Removed the idle before the auxiliary source wait. | These reports come from an external worker. Timers that start work still need explicit advancement. |
| 4 Freshness | All five `wait_for` calls on `REFUSED` now check for an absent toast before the action. | One blocked attempt per fixture. Overlapping attempts would require an ID. |
| 5 Observer | Six recording transport tests now use `Recorded`, matching the player and preserving publication across a clear. Two strip tests shared an unconditional read. | A successful snapshot establishes one instant. Negatives need completion and retained history. |
| 6 Release | Seven non-replay guide holds in `foundation_repair_fences` use the same fail-closed handler. The deletion case drops the sender. | Explicit release permits a response. A fixture configured to fail can still send 404. |
| 7 Socket | Three of six paced tests now drive the real relay over a bounded duplex transport and check that registration costs zero virtual time. | Three remaining TCP tests exercise kernel delivery. The handshake model assumes a reliable stall signal. |
| 8 Report | The shutdown test scales its entry and parking waits. The four app callers wait for a positive parked count. | A count identifies the right report only with one relevant import. The model covers one parked worker. |
| 9 Space | Eighteen calls to `capture_fixture`, `record_verified_game` and `launched_recording` include twelve positive captures and six other paths. | The budget assumes known free bytes, an empty library and the modeled recording rate. |
| 10 Image | Reviewed create, package and smoke scripts. Native macOS exercised release and reattachment of the same temporary image. | Exclusive destination ownership remains necessary. Do not infer safety for concurrent packaging to the same path. |
| 11 Metadata | Four app observation sites now share `has_media_packet`. Three runtime sites read through fresh handles. | A frozen snapshot forces directory lag. Windows filesystem timing still needs native evidence. |
| 12 Hooks | Two non-isolated callers of `held_worker_root` use keyed registration. Two of 55 entries in the hook inventory belong to this protocol. | The other 53 entries need separate review. The model assumes no live key reuse. |

### Recheck and remaining work

Run the Rust selectors from the TSV with `cargo test --locked`, the owning
package, and `-- --exact` followed by the full name. Use `--features test-support`
for app and runtime, `--test app` for app scenarios and `--lib` for source
tests. On macOS, run these two selectors together.

```sh
python3 tools/ci/test-macos-dmg.py NativeRelease Verification.test_cleanup_waits_for_the_read_only_helper_to_release_its_lock
```

All 36 cases passed 20 ordinary and 20 loaded runs each.
The Linux cohorts used four or eight assigned CPUs and one busy process
per assigned CPU in loaded runs. The native tests ran on macOS 26.6 with
four low-priority busy processes for load. The runs used each fixture's
clock settings and no injected boundary delays. Controlled mutations ran
separately. No naturally occurring flake was needed to demonstrate either
false pass.

The observer follow-up above covers the 35 mutex-backed observers in this
baseline. The negative assertion audit above follows up on the earlier
22 `.assert_quiet(` and 29 `.never(` calls. The operation identity and real I/O
follow-up above covers the three socket callers and overlapping imports.
Unlisted tests remain unassessed in this pass.

## Phase 12 baseline, 15 December 2026

**Source review complete.** The initial inventory contained **6,722
candidate cases** at `2a03c4c46832953c16a3e5b6a12579ce44f5ddc6`.
After reconciliation, reviewers tracked 6,813 distinct source cases.
These include platform variants and entries outside runnable test suites.

The source scan identified 6,712 declarations across Rust, Python and Kotlin.
Two Rust macros in `crates/iptv-app/tests/app/sports_final_cutoffs.rs`
contributed ten more named scenarios. Generated tests, build flags, platform
filters and helper functions can change the runnable count. Reconcile the
inventory with each harness's test list on the relevant target. Record additions,
duplicates, exclusions and the reason for each adjustment.

| Owner | Initial scope | Candidates |
| --- | --- | ---: |
| p1G | Runtime, shutdown, worker and store ordering | 912 |
| p1H | Network, casting, tunnel, sync and providers | 611 |
| p15 | Sports, reminders and calendar boundaries | 328 |
| p16 | Native hosts, platform integration and emulators | 201 |
| p17 | Library, playlists, import, startup, refresh and search | 110 |
| p18 | Other Rust crates including core, presentation, SQLite and guide | 1,719 |
| p19 | Recording, playback, VOD, casting UI and mpv | 530 |
| p1B | Parental controls, Settings, PIN, backup and preferences | 148 |
| p1C | Shell, navigation, input, remaining app tests and helpers | 592 |
| p1D | Guide, channels, lists, favorites, multiview and player windows | 220 |
| p1F | CI, packaging, headless harness and architecture checks | 1,351 |
| **Total** | | **6,722** |

### What the review found

The first pass flagged 315 inspection risks and left 324 cases unassessed.
Reviewing those 324 found 295 with no issue in the inspected scope and
29 more risks. The **344 follow-up cases** are candidates for investigation.
The first pass also recorded six observed failures and three reproduced
flakes in separate verdicts. Keep those separate when calculating outcomes.

Two patterns stood out. Multiple Sports PIN scenarios depended on the same
reply ordering, so one synchronization repair covered several tests. Other
tests could stay green when an event arrived late or a required read failed.
Use [contrasting controls](test-stability.md#prove-the-assertion-can-fail)
to check both reliability and defect detection. A count of affected callers
cannot establish how often CI fails or how many independent repairs are needed.

## Classify each test

Follow [Assessing existing tests](test-stability.md#assessing-existing-tests).
The [recurring categories](test-stability.md#recurring-flake-categories) describe
failure mechanisms. The verdict records the strength of the evidence and
where the problem belongs. A test can have several categories and one
current verdict.

| Verdict | Evidence required |
| --- | --- |
| `reproduced-flake` | A controlled change in timing or ordering exposes a test assumption while the product still satisfies its contract. Record the failing and passing conditions. |
| `false-pass` | The check accepts a demonstrated violation of its contract. Record where the violation was observed and whether the full scenario ran. |
| `observed-failure` | A log or local run shows a failure whose cause remains unresolved. |
| `inspection-risk` | Source review identifies a plausible failing sequence. Document the specific gap and the probe needed to reproduce it. |
| `product-defect` | Evidence shows the application violates the expected behavior. Keep the assertion and route the defect to the operation owner. |
| `infrastructure` | Runner, environment or tooling evidence accounts for the failure. If a runner never starts, record the job separately and leave unexecuted tests unassessed. |
| `no-issue-found` | Review traced the relevant helpers, trigger and assertions. State the scope and whether the test ran. A successful run alone is insufficient. |
| `unassessed` | Review is incomplete. This includes cases discovered only by a pattern match. |

For example, the [shutdown test on #1027](https://github.com/teng-lin/patina-iptv/pull/1027)
is a category 8 reproduced flake. Holding the worker between incrementing
the pending count and submitting the request reproduced the failure on the
base. Waiting for the worker's submission acknowledgement passed under
the same forced ordering. Track the repair revision and platform results
separately so a pending fix cannot erase the baseline finding.

## Follow-up evidence

Keep the original verdict. Track investigation progress and repair status
separately. In particular, distinguish these states in every summary.

| Follow-up state | Meaning | Next step |
| --- | --- | --- |
| Pending reconciliation | The owner has yet to record or reconcile a result. Probes may already have run. | Collect the evidence and match it to the exact case and revision. |
| Unresolved after investigation | A specific question remains open after review or a probe. | Record what was tried, what is still unknown, the next decisive check and its owner. |
| Cleared for the stated scope | Evidence rules out the suspected sequence under stated conditions. | Name the invariant or control that rules it out and any untested platforms. |

For example, a delayed window opening might escape an immediate absence
check. If the probe cannot show whether that window accepted the request,
the case remains unresolved. Observe admission on that specific window,
then release the delayed result and check ownership. A passing rerun, a
filter selecting zero tests or a delay with zero hits cannot settle it.

Label evidence as a **direct scenario**, **helper or assertion probe**, or
**inference from a shared path**. An isolated predicate accepting stale data
establishes a weakness in that predicate. To claim a scenario false pass,
show that the scenario can reach it and still finish successfully. Track
local repairs, merged revisions and platform verification separately.

## Record and reconcile evidence

Use one TSV row per case at the pinned revision. Keep the full test name,
including its module or class. For shared helper defects, name each affected
test and link to one common explanation.

```text
path	line	test	categories	verdict	evidence	trigger	recommendation	related_pr
```

- Record category numbers separated by commas. Explain why none apply
  when using `none`. Leave unknown categories unresolved until reviewed.
- Link to source lines, exact selectors, commands, logs and ordinary and
  forced outcomes. Record the OS, clock seed, delay settings and actual
  boundary hits where relevant. Keep synthetic data in all examples.
- Check the [master failure ledger](https://github.com/teng-lin/patina-iptv/issues/833)
  and existing PR evidence. A failure after a green PR warrants investigation.
  Verify that the same test actually ran on both revisions.
- Report discovered, individually reviewed, executed and unassessed counts
  separately. Count each test once in verdict totals. Category totals can
  overlap. Report unique shared causes alongside the number of affected tests.
- For each cohort, report reproduced flakes and false passes separately,
  split by evidence scope. Track how many deliberately broken controls the
  strengthened tests rejected out of those actually exercised. List pending
  and inconclusive cases separately so neither inflates the cleared count.
- Prioritize reproduced failures and shared helpers affecting multiple workflows.
  Route corrections to the existing owner, preserve matched evidence and
  group related fixes that share verification and rollback. Keep open risks
  visible until a probe settles them.

For trend comparisons, use equivalent windows of completed master Validation
runs. Report the fraction affected by confirmed flakes separately from named
test failures, product defects and runner acquisition failures. Deduplicate
retries by commit and disclose missing ledger entries or changes in test
selection. Preserve a separate count of recurring failures after a fix.
