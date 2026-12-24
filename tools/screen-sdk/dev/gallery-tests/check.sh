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

mkdir layout
cp "$OLDPWD"/layout/*.tsx GuideGallery.tsx settingsTheme.ts PluginReload.ts tsconfig.json layout/
cp "$OLDPWD"/../../../../mixed/{SettingsPageView.tsx,native.d.ts} layout/
python3 - "$OLDPWD/../gallery.json" > layout/catalog.ts <<'PY'
import json
import sys
from pathlib import Path

entries = [{"id": item["id"][4:], "title": item["name"].replace("-News", " + Pressroom"),
            "installed": False} for item in json.loads(Path(sys.argv[1]).read_bytes())["plugins"]]
print("export const entries = " + json.dumps(entries))
PY
cd layout
"${NSH_CLI:-nsh}" check App.tsx --tsc "$NSH_TSC"
"${NSH_CLI:-nsh}" test .
