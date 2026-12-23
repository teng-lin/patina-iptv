# Renderer retirement after the TSX migration

Follow-up to the [74-wave assessment](2026-12-22-tsx-campaign-assessment.md).
The development target is `develop/0.3.0`. These measurements describe a
local integration after the alpha tag. They do not describe the published
alpha or imply that every candidate change has shipped.

The terminal and Tizen hosts have since been removed. Use the
[current host matrix](../../mixed/README.md#build-paths) for build instructions.

## Decisions at the time of the review

| Area | Decision | Evidence needed before further deletion |
| --- | --- | --- |
| Terminal and experimental Tizen clients | Retire both hosts and their packaging dependencies. Preserve shared Web tooling and Android TV. | Check workspace membership, package inputs and live documentation. |
| General Settings and editors | Omit native views in embedded builds. Keep the native path for explicit rollback and tests. | Exercise TSX controls by role, name and visible text. Verify a missing binding cannot silently satisfy that test. |
| Guide assignment and Channel picker | Require title and actions together on each strict Screens host. Keep data, selection and native list behavior in Rust. | Omit each required callback in turn and check startup rejection. |
| Desktop picture-in-picture | Require the controls and sound capability at strict startup. Keep the player and video surface native. | Check controls during hover, renderer loss and recovery, including whether the video stays visible. |
| Other native views | Keep paths with live callers, platform duties or deliberate fallback. | Trace the last consumer before deleting code. A TSX entry point alone does not demonstrate coverage. |

See the [host matrix and checks](../../mixed/README.md#screens-startup-and-package-checks)
and [retirement inventory](../../mixed/retirement-inventory.json). The
inventory counts reasons native paths remain. It cannot be converted to a
percentage of user-visible screens.

## What changed structurally

We compared the alpha source `fa5b9bc45` with the combined implementation
at `0a584e034`. A fresh scan from the six-PR integration to `70d723b72`
after the accessibility fix confirmed the same graph counts. Keep graph
definitions fixed when repeating the comparison.

| Measure | Alpha | Integration |
| --- | ---: | ---: |
| Retirement inventory entries | 15 | 13 |
| Root forwarders | 338 | 338 |
| Syntax graph links | 168 | 168 |
| Syntax graph reciprocal pairs | 28 | 28 |
| Largest syntax cycle group | 21 | 21 |
| Feature crossing links | 422 | 422 |
| Largest feature crossing cycle group | 36 | 36 |
| Reachable ordered pairs across features | 2,621 | 2,621 |

Removing whole hosts accounts for most of the reduction. The combined
diff through `70d723b72` removed 10,293 net lines. Excluding the terminal crate and
both Tizen host directories, the diff added 2,996 net lines across
implementation, tests, tooling and documentation. The checked-in
operation inventory gained two references, one in the native PiP module
and one in the Settings router. The smaller package surface did not
untangle the root feature graph.

The practical question for a new change is whether one owner can change a
rule without coordinating callers. For example, a renderer may display a
refusal, but the same Rust operation must decide it for every surface.
Measure the number of production decision sites a change touches and test
the callers with a deliberately wrong rule. Track reciprocal dependencies
separately so an improvement in one measure cannot hide a regression in
another.

## Lifecycle checks

A strict startup check only establishes which bindings existed at mount.
Exercise loss, replacement, cleanup and re-entry as separate transitions.
A closing root must leave a newer root's bindings intact. A retained editor
callback must check the surface, mount, form and subject it opened with
before using the latest command version. A new version for the same editor
can carry a validation error while the draft remains live.

The retained-callback probe deliberately invokes handlers before cleanup.
Normal synchronous replacement disposed the old handlers first in the
observed run. The probe tests a defensive invariant. It does not establish
how often an end user could encounter that ordering.

## Runtime sample

On Linux under Sway, we compared the alpha source and `70d723b72`
using embedded Screens development binaries with one warm-up and seven
fresh launches per revision in alternating order. Median readiness was
208.6 ms versus 209.4 ms. The ranges overlapped (189.6–228.3 ms and
188.7–209.9 ms). Median steady resident memory was 337.5 versus 337.6 MiB.
Stripped copies measured 194.76 versus 194.50 MiB. These samples establish
no material speed or size improvement.

Two dependency-warm development builds per revision took 28.54 and 30.02
seconds on the alpha source and 23.33 and 23.59 seconds at `0a584e034`.
They used separate bundle paths and a shared Cargo target directory.
Build order and host load were uncontrolled. No cold or release build
speedup can be inferred. Release optimization, mobile devices and sustained
playback require separate measurements.
