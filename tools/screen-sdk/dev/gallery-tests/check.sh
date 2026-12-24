#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
stage=$(mktemp -d)
trap 'rm -r -- "$stage"' EXIT
cp ./*.tsx ../../../../mixed/{GuideGallery.tsx,settingsTheme.ts,PluginReload.ts} "$stage/"
cd "$stage"
echo '{"extends":"./.nsh/tsconfig.json","include":["*.ts","*.tsx"]}' >tsconfig.json
export HOME="$stage"
"${NSH_CLI:-nsh}" check App.tsx --tsc "$NSH_TSC"
"${NSH_CLI:-nsh}" test .
