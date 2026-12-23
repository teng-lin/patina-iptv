# Measuring the cost of changing Back behavior

This is the P81 baseline and protocol for an experiment, anchored at `a1b3cd02d`. The [structural coupling review](2026-12-22-structural-coupling-cost.md#eight-questions-for-the-next-change) asks how much a specific change costs. Use one operation with multiple real entry paths. Run the same changes on two isolated trees.

**Outcome.** The [campaign review](2026-12-23-extension-campaign.md#a-smaller-graph-can-conceal-the-same-work)
records the paired trials and the Back fix selected for the app.

## What to count

The platform can send Back after the app has handled a physical key. The app must swallow that delivery once in certain cases. A *write site* emits a command. A *decision site* determines which outcome applies. Count independent branches even when they share a helper. Two branches in the same function can impose different obligations on callers.

| Guard outcome | Command sites | Decisions at the baseline |
| --- | ---: | --- |
| Disarm on a fresh press | 2 | Destination and ordinary dispatch |
| Disarm when a press ends | 1 | Cancelled Back and lifecycle loss |
| Arm for the following release | 1 | Long action, destination release, changed capture session, two consumed-release paths, dropped hold, focus loss while holding Back |

The four writes hide eleven decisions. The arm command is already centralized. A wrapper could reduce the disarm count without removing any caller obligation. The two calls to the consumed-release helper are counted separately because different events must route there. Also record the number of distinct conditions if the calls are collapsed.

Reproduce the source inventory from the repository root.

```sh
git grep -n -E 'BackGuardPressed|BackGuardLongBack|arm_back_guard|swallow_release|release_consumed|GuardStep' a1b3cd02d -- crates/iptv-app/src/shell
git show a1b3cd02d:crates/iptv-nav/src/back.rs
```

Trace the callers through [input dispatch](../../crates/iptv-app/src/shell/input.rs), [platform handling](../../crates/iptv-app/src/shell/input/back.rs) and [BackGuard](../../crates/iptv-nav/src/back.rs). Exclude tests and declarations. Record who owns the press, which event changes the guard, and what invalidates the press. Count the shell's platform callback readers separately from the writes.

## Paired exercises

Give different contributors the same task on each tree. Keep the trials independent. Each starts from its own unchanged baseline or candidate. Keep test-only code separate in the counts.

| Change | Required evidence |
| --- | --- |
| Avoid redundant guard resets | Skip every reset command when the window's guard is clear. An armed guard must still clear on every existing reset path. |
| Instrument guard requests | Emit one fixed debug label for each reset or arm request and none for a guard read. No viewer or content data. |
| Introduce a second destination identity | Use a synthetic Guide tool. Same window, mount and ticket with a different kind must consume release without dismissing the replacement. Require a positive dismissal and peer isolation. |
| Control for an unchanged policy | Test focus loss during held Back, then lifecycle loss after the press is gone, plus a non-Back contrast. No production change. |

The first two tasks favor a common write location. The latter two check whether a new target or an independent test actually gets easier. Record incomplete trials as such. Source edits, extracted tests, integrated builds and physical device journeys are distinct levels of evidence.

## Decision rule

Preserve ordinary short and long Back, remapping, repeat behavior, capture, cancellation, focus loss, picture-in-picture and per-window isolation. Record suspected baseline bugs separately. Changing semantics to improve a metric invalidates the comparison.

For each exercise report files, substantive functions, independent decisions, changed lines split between production and tests, omitted paths, conflicts and rework. Elapsed time includes agent and machine variation. Avoid inferring a speedup from it. Check dependency direction, new cycles and the cost of the abstraction itself.

Retain a candidate only if it eliminates a required decision outside the owner or demonstrates a cheaper correct independent change without a detected behavior regression. A lower command count alone is insufficient. A positive result for Back does not justify applying the design to all operations.
