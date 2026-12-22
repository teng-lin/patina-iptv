# How much does structural coupling cost Patina?

*Engineering assessment and proposed study · 22 December 2026*

> When a product requirement changes, how much of the application must we
> understand, modify and retest, and why?

Patina has a densely connected application layer. We have direct evidence
that some operations spread one decision across multiple callers. We have
much less evidence about how often ordinary changes cause unrelated edits,
regressions or delays. Investigate those costs before starting another
large refactor.

This note interprets the [74-wave measurements](2026-12-22-tsx-campaign-assessment.md)
at `13350f5fd`. The [architecture guide](../architecture.md#refactoring-scorecard)
owns the review rules. The experiments below are proposals, with no new CI
thresholds.

## Why reduce coupling?

A dependency becomes expensive when it makes one part of the system absorb
changes to another part's private decisions. That can turn a local feature
request into a coordinated edit, a slow test or a regression in an apparently
unrelated screen.

Consider two designs for tuning. In the first, Live TV and Sports both call a
single playback service. Each caller checks restrictions, cancels pending work,
reserves capacity, starts playback and handles failure. The graph has few links.
Changing the cancellation rule still requires finding every caller that knows
the sequence.

In the second design, both surfaces request a tune. The operation consults
admission, reservation and playback owners. It rechecks the target after a
wait and retires only the resources it owns. There may be more internal links.
A caller can change its presentation without learning that sequence.

Prefer the second design if the operation really owns the decisions. Prove
that by changing a rule and exercising both callers, including refusal paths
that can exit before the shared function runs.

This is an application of [Parnas's information-hiding criterion](https://www.cs.lafayette.edu/~gexia/cs301/resources/parnas.html).
A useful boundary hides a design decision likely to change. A hierarchical
call graph and effective information hiding are separate properties.

## How serious is it here?

The same Rust scanner compared beta 6, the pre-TSX checkpoint and the merged
campaign tree. See the [commands and revisions](2026-12-22-tsx-campaign-assessment.md#reproducing-the-analysis)
for reproduction.

| Measure | Beta 6 | Before TSX | Wave 74 |
| --- | ---: | ---: | ---: |
| Participating root modules | 30 | 30 | 30 |
| Root links | 175 | 168 | 168 |
| Direct two-way root dependencies | 37 | 28 | 28 |
| Largest root strongly connected component | 25 | 21 | 21 |
| Reachable ordered root pairs | 731 | 628 | 628 |
| Operation links | 423 | 410 | 422 |
| Direct two-way operation dependencies | 83 | 81 | 78 |
| Largest operation strongly connected component | 36 | 36 | 36 |
| Reachable ordered operation pairs | 2,513 | 2,513 | 2,621 |
| Root forwarders | 340 | 338 | 338 |
| Ambient runtime, schedule and settings calls | 299 | 283 | 287 |
| Root public functions | 686 | 698 | 700 |

The 21 modules in the largest root component represent 70% of the participating
root modules. A directed path connects each to every other. This says nothing
by itself about how many modules a developer must read or edit, which paths
execute, or what Cargo rebuilds. The graph describes application modules.
It cannot establish a Cargo package cycle.

The UI migration added 108 reachable operation pairs. Exactly 54 ended at
`screens` and 54 at `library_ui`. Neither new endpoint had outgoing links in
the measured graph. No previously existing pair gained or lost reachability.
This limits what we can conclude about new core dependencies. The scanner
also leaves 20 crossing rows unresolved at the final revision and cannot
follow every TSX callback. Inspect the return path from a control to its
Rust handler.

### Evidence that changes the decision

| Observation | What it supports | What remains uncertain |
| --- | --- | --- |
| From waves 3 to 6, repeated-call candidates fell from 280 to 232 while the largest root component stayed at 25. | Shared operations can simplify callers without changing reachability. | A candidate is a review prompt. Several can describe the same workflow. |
| The Wave 9 window prototype reduced the largest operation component by one and removed 46 reachable pairs. It required four manual synchronization sites and exposed a cross-owner subscription failure. | Preserve the reactive path until a replacement enforces publication and cleanup order. | A future design with a single writer may have different costs. |
| The admission precedence trial required three production files in the integrated design and one in a reference engine. Live TV could refuse before shared admission. | Trace early exits, retries and post-authorization checks. This was a real locality problem in the tested revision. | The reference engine covered a smaller system. Repeat the trial on the current code before proposing a rewrite. |
| The TSX migration kept root links and reachability unchanged while adding typed frames and command validation. | A stable static graph can coexist with new presentation boundaries. | We still need to measure the effort of a representative visual change. |

The [operation study](../coupling-audit/topology.md) records the early graph
history. The [campaign assessment](2026-12-22-tsx-campaign-assessment.md#4-what-the-experiments-taught-us)
describes the local pilots and their limits.

## Which dependencies deserve attention?

| Relationship | Usually reasonable | Investigate when |
| --- | --- | --- |
| Structural | A view reads its feature's presentation model. | It reaches into another feature's private store to decide what to do. |
| Behavioral | Two entry points request the same operation. | Each separately implements restrictions, admission or cleanup. |
| Temporal | The operation sequences preparation and publication. | Every caller must know which step precedes subscription or cancellation. |
| State | Several windows observe one authoritative setting. | Writers must manually keep several copies synchronized. |
| Lifecycle | A command carries the identity of its target. | A late callback can affect a replacement window, job or reservation. |
| Change | A feature and its tests evolve together. | One policy repeatedly requires unrelated feature edits or follow-up fixes. |

Start with policy, state and lifetime errors where failure affects users.
A rarely edited adapter with many callers may be inexpensive to maintain.
A small authorization function deserves attention even if it seldom changes.

## Eight questions for the next change

1. **What is the cost of one typical change?** Count production files, distinct
   owners and independent decisions. Separate mechanical updates to generated
   files, declarations, tests and inventories. Explain why each owner must change.
2. **What must a new contributor understand?** Ask them to trace an actual
   request, list implicit preconditions and identify the point where it takes
   effect. Record the facts they had to discover outside the owning module.
3. **Can either side evolve independently?** Try regrouping existing Settings
   controls with the current frame. Try replacing a backend behind the existing
   command. Record any information that unexpectedly crosses the boundary.
4. **Who owns the truth?** Identify the authoritative value, allowed writers,
   observers, cancellation owner and cleanup path. Check what happens when a
   window closes or a target changes while a request waits.
5. **What does a policy test require?** Find the smallest deterministic test
   that distinguishes two outcomes. Keep a production-path companion test
   that proves the real callers reach that decision.
6. **Can two people or agents work independently?** Record overlapping edits,
   actual merge conflicts, wait time and rework. Shared generated files
   and independent changes in different functions need separate treatment.
7. **What happens when we add or remove a capability?** Add a window, new
   entry point or renderer in a disposable branch. Look for unrelated edits,
   duplicate state and new manual registration steps.
8. **What would the proposed abstraction cost?** Compare added types, helpers,
   forwarding, runtime coordination and tests with the caller obligations
   removed. Reject an extraction that merely moves the dependency elsewhere.

## Our answers for Patina

These are provisional judgments for the tree at `13350f5fd`. The change
sample covers migration PRs, many deliberately large. Use it to locate
work worth studying. An ordinary maintenance baseline is still missing.

### 1. How expensive is a typical change?

**The range is wide. We lack a baseline for routine feature work.** Of
46 first-parent PR merges since #1343, 29 changed at least one file in
`crates/*/src/**/*.rs` (including files directly under `src`) or
`mixed/**/*.tsx`. Within those 29, the median was 13 such paths and the
nearest-rank 90th percentile was 53. These are file counts, including inline
tests. They do not measure time or independent policy decisions.

[The Updates focus fix](https://github.com/teng-lin/patina-iptv/pull/1382)
touched one TSX file and one Rust scenario test. The
[library migration](https://github.com/teng-lin/patina-iptv/pull/1369)
touched 63 paths in the sample. Treating those tasks as equivalent would
make a poor estimate of future maintenance cost.

### 2. How much must a contributor understand?

**A visual fix can be local. Playback still demands cross-module knowledge.**
In [Live TV entry](../../crates/iptv-app/src/root/live_tune.rs), `Tune::start`
checks the surface and Cast, cancels pending external playback and checks
the guide. A contributor reading only
[shared admission](../../crates/iptv-app/src/root/live_tune/admission.rs)
would miss that order and its effects on refusals. They also need to trace
[Sports](../../crates/iptv-app/src/root/sports_tune.rs) and paths after a wait.
This is a concrete discovery cost. We have no measured onboarding times.

### 3. Can either side change independently?

**Yes for some presentation changes. Extending capabilities still spans
the boundary.** The Updates change demonstrates reuse of an existing frame.
Of 20 PRs touching TSX, 18 also touched Rust under `crates/*/src`.
One of the two exceptions, #1350, touched a mobile Rust bridge outside that
directory. Those figures describe building the interface. They cannot tell
us how often an established component will need new Rust code for a redesign.
Try a layout change and a backend change independently before generalizing.

### 4. Who owns the truth?

**Ownership is clearest when we distinguish the displayed target from
permission to act.** The [session layer](../../crates/iptv-app/src/shell/mixed/session.rs)
checks the surface, mount and projection. The feature defines target
identity. The Rust operation must still check current authorization and
resource ownership after a delay. A frame may remain visually identical
after a replacement. The earlier window publication trial showed the risk
of asking several writers to maintain a second copy of the same state.

### 5. Can important behavior be tested independently?

**Some decisions can. Proving caller behavior still takes integrated tests.**
[Score privacy](../../crates/iptv-presentation/src/sports/score_privacy.rs)
can be tested with facts. Entry evaluation reads the bound runtime and
window state. Testing that Live TV and Sports agree on refusal precedence
requires their actual entry points. Keep the small decision test, then
mutate the rule and check that each caller's companion test fails.
Measure setup time before treating a test as too expensive.

### 6. Can contributors work in parallel?

**Yes on separate views. Registration and composition are shared editing
points.** Across the 46 PRs, `shell/mixed.rs` appeared in 18,
`shell/app.rs` in 16, `mixed/Lab.tsx` in 15 and `mixed/MobileScreens.tsx`
in 11. The first two paths are under `crates/iptv-app/src/`.
Review these files when scheduling concurrent UI work. A file appearing
in many PRs does not prove simultaneous edits, conflicts or lost time.

### 7. How easy is it to add or remove a feature?

**Adding a consumer is feasible. Removing a renderer is still expensive.**
Regular windows reuse the same composition and the app now has two renderers.
At the checkpoint the native Settings retirement check still listed 15
blockers, including missing evidence and active consumers. The PIN subtraction
experiment also showed why removing a prompt cannot remove enforcement.
Start with one small overlay and inventory its real consumers, including tests,
previews, unsupported hosts and rollback builds.

### 8. When is decoupling worth the cost?

**When it removes a recurring obligation or prevents a demonstrated failure.**
The window experiment would have made four writers responsible for manual
synchronization. Rejecting it was justified. The higher-value next experiment
is to change tune refusal precedence through both entry points while retaining
cancellation semantics. Compare the number of decisions and caller
obligations before and after. Leave a stable dependency alone when the
only observable benefit is a smaller graph.

### Reproducing the change sample

Run from the repository root. Each PR is compared with its first parent.
The filter includes inline tests and excludes separate Rust test directories,
platform bridges outside the crates tree, generated declarations and tooling.
Inspect the full diff before attributing a change to a particular layer.

```python
from collections import Counter
from math import ceil
from statistics import median
from subprocess import check_output
import re


def git(*args):
    return check_output(["git", *args], text=True).splitlines()


changes = []
touches = Counter()
tsx_prs = 0
both = 0
merges = git("log", "--first-parent", "--format=%H",
             "--grep=^Merge pull request #", "8030341d4..13350f5fd")
for sha in merges:
    paths = git("diff", "--name-only", sha + "^1", sha)
    rust = {p for p in paths if re.fullmatch(r"crates/[^/]+/src/.*\.rs", p)}
    tsx = {p for p in paths if p.startswith("mixed/") and p.endswith(".tsx")}
    if rust or tsx:
        changes.append(len(rust | tsx))
        touches.update(rust | tsx)
    tsx_prs += bool(tsx)
    both += bool(tsx and rust)
print(len(merges), len(changes), tsx_prs, both)
print(median(changes), sorted(changes)[ceil(0.9 * len(changes)) - 1])
print(touches.most_common(4))
```

## Measure engineering outcomes

Use the existing [refactoring scorecard](../architecture.md#refactoring-scorecard).
For a larger study, collect the following evidence alongside it.

| Outcome | Measurement | Interpretation guard |
| --- | --- | --- |
| Change scope | Median and 90th percentile production files and owners per localized request | Group comparable changes. Report sample size and outliers. |
| Policy locality | Independent decision sites that must change for one rule | Count early refusals and retries, even if they call a shared helper later. |
| Propagation | Features edited outside the requirement's expected owners | Write down those owners before looking at the diff. |
| Isolation | Smallest test tier, required services and setup time | A mounted end-to-end check can still add valuable evidence. |
| Regression risk | Confirmed follow-up fixes per change in a fixed observation window | Link the failure to the change. A nearby commit alone is weak evidence. |
| Parallel work | Overlap, conflicts and integration rework per concurrent task pair | File overlap alone does not prove contention. |
| Duplication | Independently maintained implementations of a policy | Separate deliberate platform differences from accidental drift. |
| Lifecycle | Manual synchronization, cancellation and cleanup obligations per caller | Exercise late completion, replacement and disposal. |
| Feedback time | Time to the first verified result and incremental rebuild duration | Separate compilation, runner queueing, setup and execution. |

Keep links, reciprocal pairs, strongly connected components, reachability,
ambient calls, forwarders, public functions, module size and fan-in or fan-out
as diagnostic measurements. Inspect each added and removed edge. A small
cycle can encode a fragile ordering requirement. A large stable component
can hide a decision effectively.

For prioritization, consider how often the requirement changes, how expensive
coordination is, and the consequence of getting it wrong. This is a judgment
aid. Keep high-consequence risks such as PIN authorization visible even when
there are few observed changes.

## Four proposed investigations

### A. Historical changes

Review the last 300–500 production changes at a pinned revision. Group commits
by PR or user requirement to avoid counting the same effort repeatedly.
Separate feature waves, generated inventory churn, formatting, release work
and bug fixes. Compare co-change frequency to how often each module changes
on its own. Inspect the actual diffs of the leading pairs. Label intentional
collaboration, duplicated policy, lifecycle coordination and uncertain cases.

Report examples of stable high-connectivity modules as well as costly pairs.
Publish the selection rules, exclusions and denominators so a second review
can reproduce the result.

### B. Controlled changes

Use disposable branches at the same base. State the desired behavior and
acceptance tests in advance. Preserve functional scope between alternatives.

| Trial | Evidence of a useful boundary |
| --- | --- |
| Change admission precedence | One authoritative rule reaches Live TV and Sports, including dual-cause refusals. |
| Add a regular window | Reuse composition without a second synchronization protocol. |
| Restyle Settings | Existing data and commands support the visual change without editing Rust policy. |
| Add a play-bar control | Reuse an operation and preserve target identity across press and release. |
| Change recording eligibility | One rule applies before and after authorization. |
| Change Sports score protection | Existing facts support the rule, or the necessary new game identity is explicit. |
| Replace a pending operation | Stale completion cannot publish or release the replacement's resource. |
| Remove one native fallback view | All remaining consumers still have a supported rendering path. |

For each trial, capture a failing test or observable before-state, the smallest
working diff, a negative control when applicable and the residual risk.
AnTT is useful for ordering and ownership invariants. A model still needs a
Rust counterpart and evidence from each relevant production entry point.

### C. Contributor and agent productivity

Assign comparable bounded tasks with equivalent starting information and
test environments. Capture files inspected and edited, time to locate the
decision, unexpected dependencies, test setup, integration conflicts and
review corrections. Compare multiple tasks and account for prior familiarity,
tool speed and CI queueing. Use the results to improve boundaries and docs.

### D. Testability and regressions

Map policy tests to the smallest tier that exercises the decision. Identify
cases requiring full application boot or real-time scheduling. Compare
first-attempt failures per 1,000 executions, same-commit recoveries and
duration percentiles for matched suites, platforms and runner loads.
Classify capacity cancellations, dependency downloads and packaging errors
separately. Follow the [weekly stability review](../test-stability.md#weekly-review).
Check whether high coupling still predicts problems after accounting for
change frequency and test volume.

## When to stop refactoring

Leave a relationship alone when representative changes stay local, policy
ownership is clear, tests isolate important decisions and parallel work rarely
requires coordination. Record any remaining risk and the evidence that would
justify revisiting it.

Prioritize a focused change when several trials reveal the same unnecessary
obligation or one verified defect exposes a serious ownership error. After
the change, repeat the original trial and compare the cost to callers. If the
graph improves while the work gets harder or correctness weakens, keep the
existing design.
