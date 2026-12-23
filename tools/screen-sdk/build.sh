#!/usr/bin/env bash
# Build in isolation. The author supplies a single file, not a build script.
set -euo pipefail

if [[ $# != 3 || ! -f $1 ]]; then
    echo 'Usage: build.sh Plugin.tsx package.id NEW_OUTPUT_DIRECTORY' >&2
    exit 2
fi

here=$(cd "$(dirname "$0")" && pwd)
cli=$(command -v "${NSH_CLI:-nsh}") || { echo 'Set NSH_CLI to the pinned nsh executable.' >&2; exit 2; }
case $cli in
    /*) ;;
    *) cli="$PWD/$cli" ;;
esac
stage=$(mktemp -d)
trap 'rm -rf -- "$stage"' EXIT
cp "$1" "$stage/Plugin.tsx"
cp "$here/../../mixed/"{ScreenSDK,SurfaceSDK,ViewSDK,ServiceSDK,DestinationSDK,ProviderSDK,ProviderQueue}.ts "$stage/"
(
    cd "$stage"
    echo 'import("./Plugin").then((m) => console.log(m.api, m));' > App.tsx
    echo '{"extends":"./.nsh/tsconfig.json","include":["*.ts","*.tsx"]}' > tsconfig.json
    "$cli" build --split App.tsx -o out
    "$cli" check App.tsx
) >&2
python3 "$here/launch_view.py" --pack "$stage/out/Plugin.js" --id "$2" --out "$3"
