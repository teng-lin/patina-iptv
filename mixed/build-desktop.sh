#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
source mixed/env.sh
exec python3 mixed/build_desktop.py "$@"
