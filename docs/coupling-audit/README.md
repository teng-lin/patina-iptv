# Which operation should own the decision?

This is a review of the app at `31cd5c1db`. Start with a user action. Trace the
callers that make the same decision, find the state that makes the answer
authoritative and put one operation beside that state. Keep the window's
identity and the lifetime of the request explicit. A feature can own many
operations. A shared operation need not become a new service.

The tables preserve that baseline. See [the six extracted operations](../async-ownership.md#operation-pilots) for the implementation and remaining limits.
See the [dependency study](topology.md) for the measured changes and proposed boundary tests.

## What the scanner found

| Inventory | Review result | How to use it |
| --- | --- | --- |
| [340 root forwarders](forwarder-sites.tsv) | 149 delegates, 130 lifecycle checks, 46 fallback policies, 15 decisions | Start with delegates. Keep a single missing-store policy and the distinction between reading with and without a reactive subscription. |
| [300 ambient references in 65 files](ambient.tsv) | 159 runtime, 92 schedule, 45 settings references and four settings imports | The imports inflate the legacy total. Playback has 91 references, including 39 in player.rs. Trace which operations can receive a narrower dependency. |
| [297 ordered pairs in 147 callers](protocol-candidates.tsv) | 44 repeated pairs across 37 callers, 147 workflow pairs, 71 reads, 31 independent pairs, four wiring pairs | A caller can contribute several pairs. Repetition is a review hint. Check the order, conditions and failure behavior before extracting code. |

The two disposition columns are human judgments. A delegate may still
return false or do nothing on absence. A lifecycle label indicates the
caller relies on an ownership or lifetime boundary. Read the rationale
and the [caller ledger](../../crates/iptv-app/tests/app/architecture-data/root-caller-ledger.tsv)
before removing an entry point. Some lexical hits are test-support functions.

These files are historical evidence. To inspect a checkout with the enhanced
scanner, run from the repository root with an unused output directory.

```sh
out=$(mktemp -d)
cargo run --locked --manifest-path tools/ci/coupling-scan/Cargo.toml -- \
  "$PWD" crates/iptv-app/tests/app/architecture-data "$out"
```

The first four columns of each reviewed list are scanner keys.
`forwarder-sites.tsv` and `ambient-sites.tsv` report file, one-based line,
one-based byte column and token. For settings paths the token is the member.
Group ambient sites by file and token, separating settings imports. The
protocol keys are file, caller and two operations in source order. Paths
are relative to `crates/iptv-app/src` for this snapshot. The lexical counts
retain the original test exclusions so comparisons stay meaningful.
No historical count is a budget or a deletion target.

## Three decisions to test before moving code

### Edit an existing recovery failure

In [startup_view.rs](../../crates/iptv-app/src/shell/startup_view.rs),
`set_restore_available`, `change_controls`, `change_effect` and `finish_work`
each read, edit and publish the current failure. Have the window's Chrome
store perform one conditional edit. Recovery still decides when to clear
a notice and what effect to return. Keep `store_failed_in` separate because
it can install a new failure. Test missing and disposed windows, the returned
effect, and a replacement between operations.

[ChromeFacts](../../contracts/ownership/src/ChromeFacts.antt) checks the
lookup policy needed for that move. Deriving key hints from the default
Keys input would show them in an empty window. The Rust example exercises
a live parent and an installing and disposed child. The model describes
subscription intent. It cannot establish what the reactive engine subscribed
to or prove recovery edits atomic.

### Confirm a Sports listing and undo it

[Sports Watch](../../crates/iptv-app/src/root/sports_watch.rs) resolves linked
event keys and uses runtime confirmations. Bind the operation to the accepting
runtime. A deferred Undo needs that identity, the event and the channel.
Preserve the existing rule for resolving linked listings and refreshing the
answer signal. The model uses a fixed pair of linked keys and one channel.

[SportsAnswers](../../contracts/ownership/src/SportsAnswers.antt) shows what
happens if the callback executes under a different ambient runtime. The Rust
tests check independent runtimes, exact expiry, revocation, and merged listings.
Reproduce a root switch through the actual callback before claiming a user bug.
Two windows sharing one runtime are expected to see the same answers.

### Route a pause request during Cast handoff

The [play bar](../../crates/iptv-app/src/root/play_bar.rs) and
[router](../../crates/iptv-app/src/wiring/cast_playback.rs) already share
pause override and command support. Preserve that reuse. The remaining
question is who accepts a toggle while a destination is changing.

[CastControls](../../contracts/ownership/src/CastControls.antt) considers a
busy connection where the local player still owns output. The current
branch can both hold an intent and return a local action. A proposed stricter
policy holds only eligible intent and suppresses the local action. This
might change what a viewer hears during connection. Establish that product
choice before applying it. The model assumes one reply per serialized command.

A second toggle while a remote Pause is pending is a different case. On
completion the store hands the newer intent back through
`handoff_set_paused`. The live hook re-enters the router. The fake verifies
the callback arguments, not a second network command. Preserve ticket checks,
disconnect handling and queued return to local playback.

## Criteria for a successful extraction

Compare two callers before and after the change. Count how many decide
eligibility, run the sequence, handle stale results or repeat a fallback.
The operation should remove a caller obligation without adding an ambient
lookup. Run the Rust examples, try a deliberately broken transition and
compare the scanner report. Only then decide which forwarders can disappear.

## Follow-up on the 29 remaining pairs

At `6b39d8852`, 29 of the 44 rows marked `repeated` still matched by file,
caller and both callees. The table groups those rows by decision. A changed
name can remove a match, so review the surviving code as well as the count.

| Rows | Callers | Decision and limits |
| ---: | --- | --- |
| 2 | Guide rebuild and settle | `group_preview_owed_untracked` compares focus with the mounted list in one window, without subscribing. |
| 2 | Shift+F10 and Guide menu | The desktop shortcut checks the exact Groups input owner, then settles before reading the group. Menu dispatch retains pane-specific behavior for Groups, Rail and Guide. |
| 2 | Browse target and pending zap | `guide_source` tracks guide and library changes together. A matching pending target that disappeared must not fall back to a different channel. |
| 2 | Fullscreen playback and PiP entry | `close_if_open` avoids firing the close hook for a closed list. Both paths are commands and check visibility without subscribing. |
| 2 | Recording and VOD starts | `admit_on_demand` checks the player and Cast before departure. Only recording releases live viewing here. Each caller retains its resume and fullscreen order. |
| 2 | Retry and reauthorization | `continue_surface_reopen` offers the old session to the opener first. Retry clears parked state before starting a session. Reauthorization clears it only on success. Retry reports for a window's primary surface, reauthorization for surface zero. |
| 2 | Touch zap and key down | `keep_if_shown` refreshes a visible bar. Only touch zap shows the playing banner instead when the bar is hidden. |
| 2 | Play bar binding and visibility | `surface_allows` owns the fullscreen and key-hint rule. |
| 2 | Toast and layer placement | `visible_height` reads size only while visible. Each caller still owns its placement fallback. |
| 2 | Sports pick and previous | `watch_confirmed_live` resolves a current choice and validates the airing. A failed lookup leaves each caller's own fallback intact. |
| 2 | Sports Back and modal input | `input_target` gives a permitted notice first refusal. Back retains its consumed result when the store is absent. |
| 2 | Host Back binding and dispatch | `back_controls` reads common panel and menu facts. Only the host binding subscribes. The rail test also checks hints, lists and the picker. |
| 2 | Channel-number Back and Select | An active unmatched number consumes the key. Inactive Select still resets the buffer once. Inactive Back leaves it alone. |
| 2 | Key down and pending long press | `keep_controls` checks visibility once per control. A deadline extends the hold. Key down alone counts as use. |
| 1 | Startup failure installation | `store_failed_in` can install or replace a failure and preserve an in-progress retry. Existing-failure edits cannot create a failure. |

Three original keys remain. The checks in `keep_controls` and Guide menu
dispatch now have one caller sequence each. Installation deliberately stays
separate from editing a failure. The new pairs inside the shared playback
operations are expected. Check that callers cannot bypass them.

For a local comparison, intersect the first four tab-separated fields of
the audited `repeated` rows with the scanner's `protocol-candidates.tsv`
at each revision. The full candidate set went from 280 to 244 (43 removed,
7 added). The scanner counted 35 fewer root call sites but five more root
forwarders and 13 more owner parameters. Those costs matter when deciding
whether to extract another operation. Prefer an existing boundary when
only one caller needs the decision.
