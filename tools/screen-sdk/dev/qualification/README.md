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
