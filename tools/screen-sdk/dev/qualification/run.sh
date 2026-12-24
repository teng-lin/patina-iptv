#!/usr/bin/env bash
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
home=$(mktemp -d)
trap 'rm -rf -- "$home"' EXIT
unshare -Urn env -i PATH=/usr/bin:/bin HOME="$home" TMPDIR="$home" \
  XDG_CACHE_HOME="$home/cache" XDG_DATA_HOME="$home/data" XDG_STATE_HOME="$home/state" \
  XDG_RUNTIME_DIR="$home" XDG_CONFIG_HOME="$home/config" \
  NSH_CLI="${NSH_CLI:?set pinned NSH_CLI}" NSH_TSC="${NSH_TSC:?set pinned NSH_TSC}" \
  NSH_RUNTIME="${NSH_RUNTIME:?set pinned NSH_RUNTIME}" LD_LIBRARY_PATH="${LD_LIBRARY_PATH:-}" \
  python3 -B "$here/check.py" "$@"
