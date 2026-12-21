#!/usr/bin/env bash
# Run after run.sh, using the same compiled test binary.
set -euo pipefail
cd "$(dirname "$0")/.."
source mixed/env.sh
bin=$(app_binary)
dir="$PWD/target/pilot-results"
mkdir -p "$dir"
settings=desktop_workflows::secondary_window_opens_settings_and_syncs_preferences_independently
channels=desktop_workflows::window_full_screen_resizing_and_display_scale_keep_the_stream_and_the_channel
sed 's/width: 200/width: 226/;s/gap: 16/gap: 12/g' mixed/App.tsx >"$dir/layout.tsx"
grep -q 'width: 226' "$dir/layout.tsx"
"$cli" build "$dir/layout.tsx" -o "$dir/layout"
PATINA_MIXED_BUNDLE="$dir/layout/bundle.js" "$bin" --exact "$settings" "$channels" --test-threads=1
sed 's/onPress={() => send(action)}/onPress={() => { if (panel.surface !== 0 || id !== "row-general.resume_last_channel") send(action); }}/' mixed/App.tsx >"$dir/broken.tsx"
"$cli" build "$dir/broken.tsx" -o "$dir/broken"
if PATINA_MIXED_BUNDLE="$dir/broken/bundle.js" "$bin" --exact "$settings" --nocapture >"$dir/broken.log" 2>&1; then
    echo "The disconnected switch escaped detection" >&2
    exit 1
fi
grep -F 'settings.json persists general.resume_last_channel never happened' "$dir/broken.log"
sed '/peerSettings={/d' mixed/App.tsx >"$dir/single.tsx"
"$cli" build "$dir/single.tsx" -o "$dir/single"
PATINA_RUST_PEER=1 PATINA_MIXED_BUNDLE="$dir/single/bundle.js" "$bin" --exact "$settings"
python3 mixed/probe.py "$dir/probe.tsx"
"$cli" build "$dir/probe.tsx" -o "$dir/probe"
PATINA_STALE_PROBE=1 PATINA_MIXED_BUNDLE="$dir/probe/bundle.js" "$bin" --exact "$settings"
