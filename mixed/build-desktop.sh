#!/usr/bin/env bash
# Produce an opt-in desktop executable with a compile-time bundle.
set -euo pipefail
cd "$(dirname "$0")/.."
[[ $(uname) == Linux ]]
test "$(cat nsh.rev)" = "$(git -C ../nsh-patina rev-parse HEAD)"
source mixed/env.sh
dir=$PWD/target/mixed-desktop
mkdir -p "$dir"
"$cli" check mixed/App.tsx
"$cli" build mixed/App.tsx -o "$dir"
PATINA_COMPILED_UI="$dir/bundle.js" cargo rustc --locked -p iptv-app --bin iptv-app \
    --features mixed-ui --message-format=json-render-diagnostics \
    -- --cfg patina_embedded_ui >"$dir/build.jsonl"
bin=$(python3 - "$dir/build.jsonl" <<'PY'
import json, sys
with open(sys.argv[1]) as log:
    app = next(x for x in map(json.loads, log)
               if x.get("executable") and x["target"]["name"] == "iptv-app")
if "test-support" in app["features"] or "mixed-ui" not in app["features"]:
    sys.exit("Unexpected features for desktop pilot")
print(app["executable"])
PY
)
install -m755 "$bin" "$dir/patina"
echo "Built $dir/patina"
