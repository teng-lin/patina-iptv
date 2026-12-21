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
PATINA_COMPILED_UI="$dir/bundle.js" cargo build --locked -p iptv-app --bin iptv-app \
    --features mixed-ui --message-format=json-render-diagnostics >"$dir/build.jsonl"
bin=$(python3 - "$dir/build.jsonl" <<'PY'
import json, pathlib, sys
with open(sys.argv[1]) as log:
    app = next(x for x in map(json.loads, log)
               if x.get("executable") and x["target"]["name"] == "iptv-app")
if "test-support" in app["features"] or "mixed-ui" not in app["features"]:
    sys.exit("Unexpected features for desktop pilot")
# Check rustc's actual input set, not just the requested Cargo features.
inputs = pathlib.Path(app["executable"]).with_suffix(".d").read_text()
for component in ("mixed", "device", "model/contract", "view", "editors"):
    present = f"/screens/settings_view/{component}.rs" in inputs
    if present != (component not in ("view", "editors")):
        sys.exit(f"Unexpected Settings renderer dependency: {component}")
print(app["executable"])
PY
)
# Another Cargo invocation can replace target/debug/iptv-app after cargo
# reports its features. Check the copied executable before publishing it.
stage=$(mktemp "$dir/.patina.XXXXXX")
trap 'rm -f "$stage"' EXIT
install -m755 "$bin" "$stage"
python3 - "$stage" "$dir/bundle.js" <<'PY'
import mmap, pathlib, sys
bundle = pathlib.Path(sys.argv[2]).read_bytes()
with open(sys.argv[1], "rb") as binary:
    with mmap.mmap(binary.fileno(), 0, access=mmap.ACCESS_READ) as image:
        if not bundle or image.find(bundle) == -1:
            sys.exit("Desktop executable lacks the requested bundle. Retry after concurrent builds finish.")
PY
mv -f "$stage" "$dir/patina"
echo "Built $dir/patina"
