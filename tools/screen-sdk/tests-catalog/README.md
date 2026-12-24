# Independent channel catalog test

This private Linux fixture exercises the existing desktop app test. After the stored guide is adopted, the test presses Start. The API 5 plugin then closes the startup columns and browses Sport through the public service. The trusted Lab probe saves a real next-page command and challenges the native pilot with stale and unknown commands. Only the main Guide gets the probe. Keep both outputs out of desktop packages.

## Stage the pair

From the repository root, export absolute paths to the pinned NSH_CLI, NSH_TSC and NSH_RUNTIME. Use a new output directory. The tool copies the current mixed sources into temporary storage, changes the copied Lab entry, type-checks it and saves only bundle.js and Plugin.js.

```sh
scratch=$(mktemp -d)
mkdir -m700 "$scratch"/{home,cache,config,data,state,run}
unshare -Urn env -i PATH=/usr/bin:/bin HOME="$scratch/home" TMPDIR="$scratch" \
  XDG_CACHE_HOME="$scratch/cache" XDG_CONFIG_HOME="$scratch/config" \
  XDG_DATA_HOME="$scratch/data" XDG_STATE_HOME="$scratch/state" XDG_RUNTIME_DIR="$scratch/run" \
  NSH_CLI="$NSH_CLI" NSH_TSC="$NSH_TSC" NSH_RUNTIME="$NSH_RUNTIME" \
  python3 -B tools/screen-sdk/tests-catalog/stage.py "$scratch/pair"
```

## Run the isolated test

Use Bash on Linux with user and network namespaces and iproute2. Use a fresh, successful Cargo JSON build record from this same checkout for the debug iptv-app target built with `--test app --features mixed-pilot --no-run --message-format=json` and without provider-lab. Keep that build unchanged. Set BUILD_LOG to its absolute path and MPV_LIB to the pinned mpv runtime library directory.

The journey driver verifies the app test target from Cargo, lists tests and runs the exact scenario. Both invocations get separate synthetic HOME and XDG directories, a clean environment and an isolated network with only loopback enabled for the mock server. Never start a desktop binary or invoke the test executable directly.

```sh
env -i PATH=/usr/bin:/bin:/usr/sbin:/sbin TMPDIR="$scratch" HOME="$scratch/home" \
  python3 -B - "$BUILD_LOG" "$MPV_LIB" "$scratch/pair" <<'PY'
from pathlib import Path
import sys
from types import SimpleNamespace

sys.path.insert(0, str(Path("tools/screen-sdk/journeys").resolve()))
import qualify as q

log, mpv, pair = map(Path, sys.argv[1:])
options = SimpleNamespace(test_app=q.test_executable(log), mpv_lib=mpv.resolve(strict=True),
                          bundle=(pair / "bundle.js").resolve(strict=True), timeout=60)
out = pair.parent / "evidence"
out.mkdir()
session = q.Session(options, out)
design = dict(name="catalog", plugin=(pair / "Plugin.js").read_text(encoding="utf-8"),
              env={"PATINA_TEST_VIEW": "catalog", "PATINA_SHARE_CATALOG": "1"})
name = "desktop_workflows::mixed_catalog_pages_reject_unknown_and_stale_grants_without_moving_guide"
result = session.app(name, design)
print(result)
if result["status"] != q.PASS or "guide" not in result.get("drew", []):
    raise SystemExit(1)
PY
```

Require a pass with a Guide draw and scenario timing evidence. The test returns early for other view names. The driver sets PATINA_LAB_SLOTS, PATINA_MIXED_BUNDLE and PATINA_TEST_SPORTS_PLUGIN and records the run under the scratch directory. A pass covers independent paging, command rejection and unchanged Guide selection and playback counters. It does not qualify a shipped design.
