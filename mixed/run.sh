#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
test "$(cat nsh.rev)" = "$(git -C ../nsh-patina rev-parse HEAD)"
source mixed/env.sh
"$cli" build mixed/App.tsx -o target/mixed
cargo test --locked -p iptv-app --features mixed-pilot --test app --no-run --message-format=json >target/mixed/build.jsonl
bin=$(app_binary)
"$bin" --exact desktop_workflows::mixed_settings_types_follow_registry
"$cli" check mixed/App.tsx
python3 mixed/compare.py "$bin" "$PWD/target/mixed/bundle.js" "${1:-1}"
