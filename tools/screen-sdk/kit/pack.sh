#!/usr/bin/env bash
# Trusted offline single-file API 5 authoring lab.
set -euo pipefail
if [[ $# != 4 || ! -f $1 || ! -d $2 || ! -f $2/nsh.json || -L $2 ]]; then
    echo 'Usage: bash pack.sh ENTRY MODULE_DIR ID NEW_OUTPUT_DIR' >&2
    exit 2
fi
here=$(cd "$(dirname "$0")" && pwd)
launcher=$here/package_view.py
digest_tool=$here/module_digest.py
cli=${NSH_CLI:-${NSH_RUNTIME:+$NSH_RUNTIME/release/}nsh}
cli=$(command -v "$cli") || { echo "Set NSH_CLI to the pinned nsh executable." >&2; exit 2; }
[[ $cli = /* ]] || cli=$PWD/$cli
# Resolve Python before changing HOME or PATH. A version-manager shim may
# need the original home even to select the interpreter.
python=${PATINA_KIT_PYTHON:-}
if [[ -z $python ]]; then
    python=$(python3 -B -c 'import sys; print(sys.executable)')
fi
NSH_TSC=$("$python" -B "$here/offline.py")
export NSH_TSC
pin=$(cat "$here/sdk.pin")
[[ "$pin" =~ ^sha256:[0-9a-f]{64}$ ]] || exit 2
stage=$(mktemp -d "${TMPDIR:-/tmp}/patina.XXXXXXXX")
stage=$(cd "$stage" && pwd)
trap 'rm -rf -- "$stage"' EXIT
mkdir "$stage/home" "$stage/tmp"
export NSH_HOME=$stage/home/.nsh HOME=$stage/home TMPDIR=$stage/tmp XDG_CACHE_HOME=$stage/home/.cache PATH=/usr/bin:/bin
"$python" -B "$here/native_css.py" "$1" "$stage/Plugin.tsx"
cp -R -P -- "$2" "$stage/patina-sdk"
(
    cd "$stage"
    "$python" "$digest_tool" digest patina-sdk --expect="$pin"
    echo '{"dependencies":{"patina-sdk":{"path":"./patina-sdk"}}}' >nsh.json
    echo 'import("./Plugin").then((m) => console.log(m.api, m));' >App.tsx
    echo '{"extends":"./.nsh/tsconfig.json","include":["*.ts","*.tsx"]}' >tsconfig.json
    "$cli" add --path ./patina-sdk
    "$python" "$digest_tool" write .
    "$cli" build --split App.tsx -o out
    "$cli" check App.tsx
    "$python" "$digest_tool" check . --map out/Plugin.js.map
) >&2
"$python" - "$launcher" "$stage" "$3" "$4" <<'PY'
import runpy, sys
from pathlib import Path
launcher = runpy.run_path(sys.argv[1])
stage, name, output = Path(sys.argv[2]), sys.argv[3], Path(sys.argv[4])
plugin = stage / "out/Plugin.js"
record = output.with_name(output.name + ".nsh.sources.json")
try:
    launcher["check_exports"](plugin.read_text(), 5)
    # The launcher accepts only Plugin.js and manifest.json in the package.
    data = (stage / "nsh.sources.json").read_bytes()
    f = record.open("xb")
    try:
        with f:
            f.write(data)
        api, digest = launcher["pack"](plugin, name, output)
    except BaseException:
        record.unlink()
        raise
except (launcher["Refused"], OSError) as error:
    sys.exit(f"refused: {error}")
print(f"created {output} (api {api}). Source record {record}", file=sys.stderr)
print(digest)
PY
