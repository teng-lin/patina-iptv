#!/usr/bin/env bash
# Every host-side check: formatting, core tests, wasm builds of the portable
# crates, and the app build. Run before committing.
# CI may run it as two parallel parts: `app` (iptv-app's integration harnesses
# and the checks that reuse them) and `core` (everything else). With no part,
# it runs both, one after the other.
set -euo pipefail
cd "$(dirname "$0")/.."
tier=${1:-full}
part=${2:-}
case "$tier" in pr|full) ;; *) echo "usage: tools/check.sh [pr|full] [app|core]" >&2; exit 2 ;; esac
case "$part" in ''|app|core) ;; *) echo "usage: tools/check.sh [pr|full] [app|core]" >&2; exit 2 ;; esac
case "$(uname -s)" in
  Linux) host=linux ;;
  Darwin) host=macos ;;
  *) echo 'tools/check.sh supports Linux and macOS; use tools/build-windows.ps1 on Windows' >&2; exit 2 ;;
esac
# macOS strips DYLD_* when starting a protected shell. Restore the selected
# runtime inside this shell; the Python planner also restores it for Cargo.
if [ "$(uname -s)" = Darwin ] && [ -n "${IPTV_RS_MPV_LIB_DIR:-}" ]; then
  export DYLD_LIBRARY_PATH="$IPTV_RS_MPV_LIB_DIR"
fi
# NSH is a path dependency, so Cargo.lock cannot pin it: nsh.rev does. Fail
# before compiling against another commit (IPTV_ALLOW_NSH_DRIFT=1 allows it).
python3 tools/ci/pins.py check-nsh
if [ "$part" = app ]; then
  # Linters, dependency policy and helper tests belong to the core part.
  python3 tools/ci/check-plan.py run --tier "$tier" --host "$host" --part app
  echo "app checks passed"
  exit 0
fi
if [ "${IPTV_HELPERS_CHECKED:-false}" != true ]; then
  PYTHONDONTWRITEBYTECODE=1 python3 -m unittest discover -s tools -p test_version.py
fi
# Only our packages: `--all` would also format path dependencies (the NSH checkout).
python3 tools/ci/check-plan.py format
bash tools/ci/check-line-length.sh
bash tools/ci/lint.sh
# No shipped build turns on the work ledger or test support. Feature
# resolution does not depend on the host, so Linux alone runs it.
if [ "$host" = linux ]; then
  python3 tools/ci/shipped-features.py
fi
if [ "${IPTV_DENY_ADVISORIES:-true}" = false ]; then
  cargo deny --locked check bans licenses sources
else
  cargo deny --locked check
fi
# The core plan also compiles the app unit tests without test-support.
python3 tools/ci/check-plan.py run --tier "$tier" --host "$host" ${part:+--part "$part"}
if [ "${IPTV_HELPERS_CHECKED:-false}" != true ]; then
  export IPTV_REAL_CARGO
  IPTV_REAL_CARGO=$(command -v cargo)
  for script in tools/ci/test-*.py; do python3 "$script"; done
  python3 tools/ci/check-package-lock.py
  python3 tools/mpv-runtime-ios/test_build.py
  python3 tools/performance/test_journeys.py
fi
echo "all checks passed"
