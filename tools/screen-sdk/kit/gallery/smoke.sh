#!/usr/bin/env bash
# Reuse the playground's pinned, temporary project and substitute gallery assertions.
set -euo pipefail
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
cp -RP playground starter patina-sdk sdk.pin native_css.py offline.py toolchain.py toolchain.json module_digest.py verify.py "$tmp/"
cp gallery/Guide.test.tsx "$tmp/playground/App.test.tsx"
python3 -B "$tmp/playground/launch.py" gallery/Guide.tsx
