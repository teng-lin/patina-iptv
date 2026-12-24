# Offline guide regression checks

Run on Linux with Python 3.12+, Git, user and network namespaces, the pinned
`NSH_CLI`, `NSH_TSC`, `NSH_RUNTIME` and the pinned mpv library path. The wrapper
creates a disposable home and XDG directories and starts with networking isolated.
Use synthetic data and trusted, locally built test executables only.

From the checkout root, run the gallery interaction and layout tests, journey
source checks, synthetic host defects and regression controls with

```sh
bash tools/screen-sdk/dev/qualification/run.sh --local-only
```

## Build record

Record the full commit and absolute compile checkout at build time. Keep
the record and evidence outside the tree. The Rust tests read sources using
paths embedded at compile time. Use a clean checkout throughout the run.
Use the runtime integration test with test support and the same mixed app
test that produced the journey evidence. Record lowercase SHA-256 digests
from trusted build outputs independently of the results under test.

```json
{
  "revision": "<full commit>",
  "root": "/absolute/checkout",
  "runtime": {"path": "/build/it-test", "sha256": "<digest>"},
  "app": {"path": "/build/app-test", "sha256": "<digest>"},
  "bundle_sha256": "<split desktop bundle digest>",
  "probe_sha256": "<measurement probe digest>"
}
```

To replay just the runtime shell boundary and app architecture and catalog
suites, use `--architecture-only --revision "$(git rev-parse HEAD)" --harnesses /build/build.json`
from that compile checkout. This mode omits the last two digests and can
use a wrapper from another worktree. Both partial modes exit successfully
when their checks pass and explicitly leave the revision unqualified.

## Full run

Keep the [journey matrix](../../journeys/README.md) and all sibling
trial logs, host logs and JUnit XML files. Use the external W71 validator with the raw measurement directory
and its `result.json`. The validator must implement
`validate DIR --head FULL_COMMIT --qualify` and emit the recomputed
`w71-v1` JSON on stdout. Treat the validator and build record as trusted code.

```sh
bash tools/screen-sdk/dev/qualification/run.sh \
  --revision "$(git rev-parse HEAD)" --harnesses /build/build.json \
  --journeys /evidence/journeys/results.json \
  --performance /evidence/measurements --validator /lab/compare.py
```

The command reruns both validators, checks the same bundle and pinned Cinema
and UHF digests, and requires a passing LIVE03 app smoke for each design.
Cinema and UHF must each draw the guide. Failed ranks block the gate.
Partial, inherited and unproven ranks remain visible in the counts. Passing
this regression gate leaves those coverage gaps open.

Require three or more rounds with 24 samples per action in each round,
correct cursor and page, actual wheel motion,
and zero tunes through the 600 ms guard. Both p50 and p95 must stay within
1.2 times Default separately for Down, Up and each wheel direction.
The runner checks the revision and clean status again before reporting
success. It never reuses a saved pass. A changed commit requires new evidence.

## W100 release evidence summary

From a clean integrated checkout, use the independently recorded full Git
commits for the app and synthetic fixture suite. Keep the evidence directory
outside the checkout and unchanged throughout the run.

```sh
bash tools/screen-sdk/dev/qualification/run.sh --summary "$EVIDENCE" \
  --revision "$(git rev-parse HEAD)" --fixture-revision "$FIXTURE_COMMIT"
```

The command writes sorted JSON to stdout. Exit 0 means all thirteen evidence
requirements passed. Exit 1 blocks incomplete evidence. A missing receipt
shows as `missing`. A rejected receipt shows as `blocked`. A dirty checkout,
wrong HEAD or invalid invocation stops the command without a summary.
Keep the report with its source files. The summary neither publishes a
release nor replaces the regression run above.

Use trusted validator results. For each wave retain a distinct nonempty
sanitized log and a normalized JSON receipt, for example `w91.log` and
`w91.json`. The coordinator must verify provenance and the underlying results
before recording checks. The summary verifies file digests and consistency.
It cannot authenticate a receipt or infer a device run from log contents.
Leave receipts absent for unrun work. Never copy a passing flag from a plan,
smoke run, build, inherited result or earlier revision.

Each receipt has exactly these fields plus the wave-specific fields below.

- `schema` is `w100-v1`. Use the lowercase `wave` and `kind` from the table.
- `app_revision` and `fixture_revision` are full lowercase 40-character commits.
- `plugins` maps `cinema` and `uhf` to the checked-out gallery's JS SHA-256 pins.
- `log_sha256` is the lowercase SHA-256 of the exact sibling log bytes.
- `checks` maps every name in the last column to a JSON boolean. Only literal
  `true` passes. Extra fields, duplicate keys and shared log digests block.

| Wave | Kind | Checks |
| --- | --- | --- |
| w87 | paired | down up left right paired_timing wheel_down wheel_up cursor page tune_guard |
| w88 | input | wheel_owner continuity |
| w89 | paging | edge_paging focus cancellation |
| w90 | soak | memory work clear_commands |
| w91 | tablet | physical_device switching cursor latency tune_guard |
| w92 | tv | physical_device first_key hold back cursor tune_guard |
| w93 | pointer | drag reveal targeting cancellation |
| w94 | journeys | matrix live03 playback movies search |
| w95 | distribution | catalog packages provenance updates |
| w96 | transfer | pairing consent pins |
| w97 | gallery | preview confirmation rollback uninstall |
| w98 | pressroom | opt_in escape host_actions |
| w99 | sports | reentry expiry invalidation |

W87 also requires `wheel` mapping `default`, `cinema` and `uhf` to observed
motion in both directions. Use `pixels` for viewport displacement with fixed
selection and `cursor` for movement by channel. Dispatch alone is insufficient.
Compare keyboard timings for each design against itself. Mixed wheel types
remain visible as `incomparable` and block the gate even if paired timing
passed. Matching motion types alone establish no performance parity.
The legacy W71 regression checks motion but cannot establish equivalence.

W90 also requires integer `cycles` of at least 1000, following the
[documented soak run](../endurance/README.md). Keep the sustained memory
and work results separate from physical tablet and TV runs. A headless
pointer check cannot satisfy either device requirement.
