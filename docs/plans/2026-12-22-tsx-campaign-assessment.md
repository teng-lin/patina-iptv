# Patina IPTV · 74-wave campaign review

**Recommendation as of 22 December 2026.** Keep the five TSX package defaults. Preserve
native fallback builds. Spend the next engineering effort on release confidence, simpler
UI integration and retiring genuinely redundant views. Avoid another bulk conversion
until those changes demonstrate lower maintenance cost.

**Scope.** The merged product snapshot is [develop/0.3.0 at
13350f5fd](https://github.com/teng-lin/patina-iptv/tree/13350f5fd). The broad comparison
starts at 0.2.5-beta.6 (1eeef40d7). The UI comparison starts at
[#1343](https://github.com/teng-lin/patina-iptv/pull/1343) (8030341d4), immediately
before the migration. Beta 7 was cut separately on master.
[#1391](https://github.com/teng-lin/patina-iptv/pull/1391) is the alpha packaging and
update-policy change. It is outside the merged measurements. Waves are overlapping
workstreams, including experiments we intentionally stopped. This report groups them by
decision and distinguishes merged changes from local trials.

### Findings at a glance

| Question | Finding |
| --- | --- |
| Can we change the UI independently? | Existing typed actions and frame data support layout changes in TSX. The bridge still needs Rust for new capabilities. |
| Did coupling fall? | Root reciprocal pairs fell from 37 to 28 before migration. During migration the root graph held steady and the largest operation cycle stayed at 36 modules. |
| Did the codebase get simpler? | Supporting two renderers added substantial code. Native retirement still has 15 blockers. |
| Can we trust the tests more? | The campaign strengthened checks for stale observations, false passes and races. A lower flake rate remains unproven. |
| Is the build ready to release? | Five packaging paths select TSX. Distribution builds, upgrades and rollback require evidence on each target. |

## 1. What shipped to development

| Phase | Outcome | Evidence and limits |
| --- | --- | --- |
| Stability foundation and early work, waves 1–6 | Regression tests for producer completion, stale observations, process hooks and clocks. AnTT models, Rust companion tests, test admission and repeated execution. Regular secondary windows and shared operations. | PRs [#1307](https://github.com/teng-lin/patina-iptv/pull/1307)–[#1329](https://github.com/teng-lin/patina-iptv/pull/1329). Twelve recurring flake categories are documented. An accepted model does not establish that every Rust caller obeys it. |
| Waves 7–12 | Sound handoff, shared Live TV and Sports entry evaluation, input cleanup and a repeatable dependency study. | [#1336](https://github.com/teng-lin/patina-iptv/pull/1336)–[#1338](https://github.com/teng-lin/patina-iptv/pull/1338), [#1340](https://github.com/teng-lin/patina-iptv/pull/1340). The Favorites, window playback and Sports privacy pilots demonstrated reasons to stop. The dependency partition study did not justify a broad domain split. |
| Waves 13–16 | PIN subtraction, a clean-room playback engine and policy changes, recording and retirement experiments. | Local experiments. Removing a prompt preserved enforcement but removed useful functionality. The clean-room design exposed lease ownership bugs of its own. No evidence supports wholesale replacement of the core. |
| Waves 17–19 | More accurate dependency scanning and targeted reciprocal dependency removal. | [#1341](https://github.com/teng-lin/patina-iptv/pull/1341)–[#1343](https://github.com/teng-lin/patina-iptv/pull/1343). The integrated Rust branch is the UI baseline. Historical scripts used different scanner coverage. See the same-scanner comparison below. |
| Waves 20–35 | Tested TSX with Settings, defined typed view data and commands, exercised multiple windows, focus and lifecycle boundaries. | The Settings parity inventory records individual pages and exceptions. Desktop parity alone cannot qualify a mobile package. |
| Waves 36–48 | Extended packaging, rollback and host validation. Preserved a development checkpoint. | [#1345](https://github.com/teng-lin/patina-iptv/pull/1345), [#1346](https://github.com/teng-lin/patina-iptv/pull/1346) and [#1348](https://github.com/teng-lin/patina-iptv/pull/1348). Verified that all commits on the tracked w47 and w48 branches are ancestors of the merged tree. |
| Waves 49–57 | iOS and Windows integration, Linux host, library, editors and surface reuse. | [#1347](https://github.com/teng-lin/patina-iptv/pull/1347), [#1349](https://github.com/teng-lin/patina-iptv/pull/1349)–[#1357](https://github.com/teng-lin/patina-iptv/pull/1357). The tracked w51 iOS branch also has zero unmerged commits. |
| Waves 58–69 | Navigation, playback, timelines, update persistence, restart handling, stale targets and Sports. | [#1358](https://github.com/teng-lin/patina-iptv/pull/1358)–[#1382](https://github.com/teng-lin/patina-iptv/pull/1382). Changes span UI and platform concerns. [#1363](https://github.com/teng-lin/patina-iptv/issues/1363) tracks intermittent failures and remains a separate reliability question. |
| Waves 70–72 | Preview and recording chrome, Sports prompts and multiview controls, desktop PiP sound badge. | [#1383](https://github.com/teng-lin/patina-iptv/pull/1383)–[#1385](https://github.com/teng-lin/patina-iptv/pull/1385). PiP remains a hybrid. Native pointer handling and old-bundle compatibility were retained. Some explored alternatives were never merged. |
| Waves 73–74 | Embedded Screens selected by default for Linux, Windows, Android, iOS and macOS packages. Qualification and retirement assessment. | [#1386](https://github.com/teng-lin/patina-iptv/pull/1386)–[#1390](https://github.com/teng-lin/patina-iptv/pull/1390). [#1392](https://github.com/teng-lin/patina-iptv/pull/1392) resolved a dependency advisory. Portable qualification passed. The native Settings retirement gate remains closed. |

The baseline-to-head first-parent history contains 83 pull-request merges, 46 after
[#1343](https://github.com/teng-lin/patina-iptv/pull/1343). These totals include
parallel fixes and tooling. They are not counts of completed UI features. Reproduce the
[merge history and graph comparisons](#reproducing-the-analysis) from the recorded
revisions.

## 2. Did structural coupling improve?

The comparison uses the same `coupling-report.py` from the final tree against all
baselines. Root links are distinct directed module dependencies. Operation crossings
include calls, closures and other evidence across owners. Reciprocal pairs count direct
two-way dependencies. The largest strongly connected component (SCC) counts modules
mutually reachable through paths. Reachable pairs count ordered source and destination
pairs connected by any path.

| Measure | Beta 6 | Pre-TSX | End of wave 74 |
| --- | ---: | ---: | ---: |
| Root links | 175 | 168 | 168 |
| Root reciprocal pairs | 37 | 28 | 28 |
| Largest root SCC | 25 | 21 | 21 |
| Reachable root pairs | 731 | 628 | 628 |
| Operation graph nodes | 75 | 75 | 77 |
| Operation links | 423 | 410 | 422 |
| Operation reciprocal pairs | 83 | 81 | 78 |
| Largest operation SCC | 36 | 36 | 36 |
| Reachable operation pairs | 2,513 | 2,513 | 2,621 |
| Scanned crossing sites | 1,509 | 1,445 | 1,545 |
| Root forwarders | 340 | 338 | 338 |
| Ambient runtime, schedule and settings calls | 299 | 283 | 287 |
| Root public functions | 686 | 698 | 700 |

**The root improvement happened before TSX.** Compared with beta 6, reciprocal root
pairs fell 24%, the largest root cycle fell 16%, and reachable root pairs fell 14%.
After [#1343](https://github.com/teng-lin/patina-iptv/pull/1343), the root graph gained
and lost zero distinct links. The TSX period also added four ambient calls, left all 338
forwarders in place and expanded the number of scanned crossing sites by 100.

**The operation graph needs a more careful reading.** During migration 16 links appeared
and four disappeared. Three direct reciprocal pairs went away. All 108 additional
reachable pairs end at the two new destinations, 54 at screens and 54 at library_ui.
Neither has outgoing edges in the measured crossing graph. No old-to-old reachable pairs
were gained or lost. UI models and actions are now visible across more boundaries. The
36-module cycle survived unchanged in size. These data do not show a broad new web of
core-to-core dependencies.

Eight of the 16 added links target player.surface, from backup, device_sync,
epg_sources, guide_repair, organization, playlists, vod and wizard. The function reads a
window's player store for a surface identifier. The scanner classifies these as argument
evidence. Trace the binding at each call site before claiming a business dependency on
playback. This is a concrete lead for a small ownership experiment.

**Limits.** The scanner analyzes Rust. It cannot see every TSX callback, native event or
runtime dependency. It excluded 18 unresolved crossing rows at beta 6 and 20 at each
later snapshot. Some metrics use checked-in inventories. The comparisons include non-UI
work. They describe changes over time and do not prove causality. Early wave reports
used different coverage. Use the three fresh reports for comparisons.

For the review method, see [Reading a coupling
report](../architecture.md#reading-a-coupling-report).
The [earlier pilot study](../coupling-audit/topology.md) explains why a
smaller graph can still leave callers with more work.

## 3. What changed for users and developers

The same core can now supply desktop and mobile layouts. Rust owns the operation and its
rules. A feature projects the information a particular window may display. TSX renders
that frame and sends a typed command. Rust verifies the active surface, mount and
projection, then checks the target and authorization again if time has passed. See the
[architecture
contract](https://github.com/teng-lin/patina-iptv/blob/13350f5fd/docs/architecture.md#composing-rust-and-tsx-views).

This helps when changing labels, spacing, grouping, visibility, focus cues and
arrangements of existing controls. It also supports a common action in several windows.
A new recording rule, privileged action or new data source still requires changes in
Rust. The packaged bundle is embedded. A user-supplied plug-in system, remote bundle
channel and in-app renderer toggle were not delivered.

### Coverage and cost

- Five of five targeted release packaging paths select embedded Screens by default.
  Plain Cargo, Tizen and terminal paths retain Rust. The renderer can be changed at
  build time using the host-specific `PATINA_*_RENDERER` setting. Actual installed
  builds require independent validation.
- The [Settings
  inventory](https://github.com/teng-lin/patina-iptv/blob/13350f5fd/mixed/parity-matrix.json)
  records 12 desktop pages. Ten have standard parity coverage. Sports settings work but
  some full hub workflows use native fallback. VPN retains phone setup and QR dialogs on
  supported hosts. This is a desktop inventory. Android does not offer the VPN settings
  page.
- The tree contains 55 TSX files under mixed/ with 6,985 lines. The Rust shell/mixed
  prefix contains 36 source files and 20,318 lines including tests. The generated
  native.d.ts contains 1,935 lines. These counts include shared plumbing, variants and
  tests. They are neither runtime coverage nor a denominator for a UI replacement
  percentage.
- Since [#1343](https://github.com/teng-lin/patina-iptv/pull/1343), crates/iptv-app/src
  changed by 45,509 insertions and 3,875 deletions across 199 files, including tests.
  Supporting both renderers has increased the amount of code to maintain. There is no
  evidence for a net reduction in development time, memory or start-up cost yet.
- Keep video surfaces, input routing, focus ownership, high-frequency virtualized
  channel and guide content, OS integrations, secure dialogs and async lifecycle
  operations native where they need their existing guarantees. Revisit presentation
  around those components separately.

### What a contributor can change

| Request | Starting point | Check |
| --- | --- | --- |
| Change spacing or grouping of existing Settings rows | [SettingsPageView.tsx](../../mixed/SettingsPageView.tsx) and the shared theme | Focus, Back, long labels and both window sizes |
| Change a play-bar control | [PlayBar.tsx](../../mixed/PlayBar.tsx) and its typed frame | A stale command cannot affect a replacement session |
| Add a recording eligibility rule | Recording operation and its production callers | The same rule applies before and after authorization |
| Add a platform capability | Platform adapter, typed model and command handler | Unsupported hosts, permissions, cancellation and a real device |

A UI agent can work within the exposed data and command set. A privileged
operation, new data source or changed policy needs an explicit Rust owner.
For the practical steps, see [feature recipes](../recipes.md#change-a-packaged-view).

## 4. What the experiments taught us

1. **Move the decision before sharing the UI.** In the tune precedence trial, an early
   Live TV check ran before the shared entry function. A dual-cause denial therefore
   stopped at a different place. Changing precedence took three production files in the
   integrated trial and one in the reference engine. A shared function name is weak
   evidence. Change one rule and prove every production entry path reacts.
2. **Preserve ownership across waits.** A closed window can reuse a surface number. Row
   zero can represent a different item. Equal labels can describe different repair
   plans. Carry the target identity and generation. Separate focus repaint from target
   replacement so a press and release survive a harmless redraw.
3. **Prefer precise local wins.** Touch cleanup removed a real ownership mismatch.
   Favorites would have moved a helper and added caller obligations. The window playback
   experiment reduced the graph by one module but introduced four manual synchronization
   sites and exposed a subscription-order failure. Sports privacy already had a shared
   predicate for the available facts. Stopping those experiments prevented new
   obligations.
4. **Use formal models on invariants.** AnTT helped expose stale reservations,
   publication order, PIN fail-open behavior and PiP reuse. Retain a counterexample, a
   corresponding Rust test and a mutation that breaks it. An admitted model cannot rule
   out a second caller bypassing a guard or prove that a release package mounts the
   expected renderer.
5. **Test the observation.** A mounted container says little about async readiness.
   Waiting for the producer, identifying the actual target, advancing test clocks
   intentionally and observing teardown are stronger. Use repeated loaded runs for risky
   changes. A longer timeout alone can hide a race.
6. **Treat packaging as a product path.** The macOS catalog lint missed two non-display
   literals. The iOS offline check depended on a warm cache. The new DNS license was
   absent from a synthetic macOS fixture. A full platform test caught each class of
   issue that a narrower check missed.

## 5. Qualification and remaining risk

The merged tree passed 233 portable checks and five qualification-runner tests. The
retirement command intentionally returned failure with 15 blockers. These include actual
native consumers as well as missing evidence. They are not 15 known production defects.
The inventory primarily covers Settings. See [qualification
scope](https://github.com/teng-lin/patina-iptv/blob/13350f5fd/mixed/qualify.md).

| Target | Evidence collected during the campaign | Still required for a release claim |
| --- | --- | --- |
| Linux | Embedded and fallback package probes, preferences, strict builds | Install, upgrade and rollback on the exact release candidate |
| Windows | Installer CI and renderer-selection checks | Final candidate startup, keyboard navigation, persistence and rollback |
| macOS | Arm64 package staging, ad hoc signature verification and mismatched-renderer rejection | Installed application launch, update and rollback on a signed candidate |
| Android | Tablet touch, import and settings persistence on an isolated build, TV pilot navigation and emulator checks | Stock candidate, remote, IME, rotated layout, playback and upgrade with preserved data |
| iOS | Development-signed iPad launch, orientation and process continuity | Signed distribution build, playback, persistence, backgrounding and upgrade |

One Chromecast fullscreen capture showed an offset video image with black space above
and to the left. Check the physical panel alongside a capture before classifying this as
a layout bug or a hardware-overlay capture artifact. The devices exercised earlier
revisions. The Android comparison app is a separate development APK. The iPad app used a
development profile. Neither establishes release acceptance. Several earlier CI runs
were intentionally cancelled to release runners. On alpha head 0837de723 the local
version, release and packaging helper suites ran 189 tests with 179 passes and 10 skips.
For the final job outcomes, consult the [combined alpha validation
run](https://github.com/teng-lin/patina-iptv/actions/runs/51089684843).

**Stability has better enforcement. A lower flake rate is unproven.** The [12
categories](https://github.com/teng-lin/patina-iptv/blob/13350f5fd/docs/test-stability.md)
now have explicit review and prevention guidance. The tree has 29 AnTT source files
across ownership, stability and windows, including library entry points.
[#1363](https://github.com/teng-lin/patina-iptv/issues/1363) and
[#833](https://github.com/teng-lin/patina-iptv/issues/833) remain the places to track
actual intermittent failures. Exclude deliberate cancellations, package errors and
dependency advisories from the flake numerator.

## 6. Recommended next work

These recommendations describe the next decisions at the end of wave 74.
Use the [build guide](../../mixed/README.md), [rollout checks](../../mixed/rollout.md)
and [retirement inventory](../../mixed/retirement-inventory.json) for current
platform requirements. The historical counts here are not rollout gates.

| Priority | Action | Evidence to require |
| --- | --- | --- |
| 1. Qualify the integrated build | Review [#1391](https://github.com/teng-lin/patina-iptv/pull/1391) validation. File isolated follow-ups for reproducible merged regressions. Prepare a reviewed changelog and a trusted candidate before tagging. | One exact commit, artifact hashes, installed smoke results, retained profiles, explicit rollback and unresolved failures by host. |
| 2. Measure a real change | Pick a Settings layout improvement, a new playback policy and a second-window action. Record the baseline files, decision sites, tests and time for each. | A visual-only change edits no Rust business logic. One admission rule changes at one owner. A second window needs no duplicate state or new lifecycle protocol. |
| 3. Trace surface ownership | Audit the eight surface links. Trial a single mount-owned identifier in two panels, retaining current invalidation. | Remove actual player lookups where redundant. No new forwarders, ambient reads or mirrored state. Cover simultaneous windows, close/reopen, focus repaint, disposal and stale commands. Reject the trial if it only renames the dependency. |
| 4. Retire duplicates by capability | Expand retirement inventory beyond Settings. Classify every native view by active caller, platform, fallback and required evidence. Start with a low-risk informational overlay after qualifying its hosts. | Demonstrate the supported fallback for every caller, remove real duplicate rendering code, run both renderer modes and preserve deliberate native controls. |
| 5. Make reliability measurable | Track first-attempt unexpected failures per 1,000 executions by scenario and platform, rerun recoveries, p95 duration and runner load. Repeat changed async tests under contention. | Compare matched suites and hosts over two release windows, with confidence intervals and separate infrastructure categories. |
| 6. Reduce temporary maintenance | Replace the meow-dns patch when upstream permits a safe version. Keep the advisory enabled. | Verify a single patched maxminddb, rerun VPN target audits and license fixtures, remove the vendored library and its release wiring together. |

**Release boundary.** The proposed 0.3.0-alpha.1 is a manual prerelease. Stable and beta
OTA channels reject alpha offers. A normally signed Android alpha can prevent
downgrading to beta 7. Preserve the maintenance line before changing master. Follow the
[release runbook](../release.md) for any tag, publication or OTA rollout.


### Suggested allocation for the next phase

As a starting point, reserve 35% of engineering capacity for stabilization and
device testing, 20% for duplicate renderer retirement, 15% for bridge
simplification, 15% for UX and shared design components, 10% for operation
ownership and 5% for formal verification and reliability measurement.
These are planning estimates. Revisit them after the first installed-build
review. If a host lacks rollback evidence, use its retirement time to collect
that evidence before deleting code.

For the UX pilot, share typography, spacing, focus rings and loading, error
and empty states across a Settings page and a playback control. Record the
files changed and the input modes exercised. The useful outcome is a visible
improvement that leaves authorization and playback behavior intact.

## Reproducing the analysis

Use a checkout at 13350f5fd with the pinned toolchain. The commands below write one
Markdown report and a directory of TSVs for each baseline in a temporary directory.
Compare the rows in dependency-changes.tsv for each scope and direction. The pilot
baseline 829b7e6c6 falls between beta 6 and the pre-TSX checkpoint. The qualification
logs cover a clean tree with the identical tracked content as 13350f5fd. The final
command checks deletion eligibility and is expected to fail until the underlying
blockers are resolved.

```sh
out=$(mktemp -d)
git log --first-parent --format='%h%x09%s' v0.2.5-beta.6..13350f5fd |
  grep 'Merge pull request' > "$out/merges.tsv"
for base in v0.2.5-beta.6 829b7e6c6 8030341d4
do
  python3 tools/ci/coupling-report.py --head 13350f5fd --base "$base" \
    --scan-output "$out/$base" > "$out/$base.md"
done
python3 mixed/qualify.py
python3 mixed/qualify_test.py
python3 mixed/retirement.py --require-ready
```
