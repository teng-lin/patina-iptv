#!/usr/bin/env bash
# Focused Wave 33 tablet Settings parity check (headless Linux with synthetic
# device signals, using the existing Settings-only mixed/App.tsx bundle).
# Does not exercise Android runtime or physical devices.
set -euo pipefail
cd "$(dirname "$0")/.."
source mixed/env.sh
unset PATINA_LAB_SLOTS

target_dir="${CARGO_TARGET_DIR:-$PWD/target}"
dir="$target_dir/tablet-check-results"
mkdir -p "$dir" "$target_dir/mixed"

# Type-check and build the Settings-only bundle.
"$cli" check mixed/App.tsx
"$cli" build mixed/App.tsx -o "$target_dir/mixed"

# Build the headless app test binary if not already recorded.
cargo test --locked -p iptv-app --features mixed-pilot --test app --no-run \
    --message-format=json >"$target_dir/mixed/build.jsonl"
bin=$(python3 -c 'import json,sys;print(next(x["executable"] for x in map(json.loads,sys.stdin) if x.get("executable") and x["target"]["name"]=="app" and "test" in x["target"]["kind"]))' <"$target_dir/mixed/build.jsonl")

tablet_parity=cov_settings_screen::mixed_tablet_touch_settings_rotation_draft_keyboard_and_stale_mount_safety
tablet_replay=keyboard_remote_settings::handheld_replay_jumps_are_editable_in_advanced_without_connected_keys
tablet_keyboard=keyboard_remote_settings::a_keyboard_attached_to_a_tablet_shows_keyboard_settings_at_once

# 1. Positive controls: tablet touch viewport, rotation mid-draft, Back/cancel
#    and commit, keyboard attach/detach, and existing tablet keyboard/replay cases.
PATINA_MIXED_BUNDLE="$target_dir/mixed/bundle.js" "$bin" --exact \
    "$tablet_parity" "$tablet_replay" "$tablet_keyboard" --test-threads=1

# 2. Stale mount safety probe across close, rotation, and reopen.
cp mixed/*.ts mixed/*.tsx "$dir/"
python3 mixed/probe.py "$dir/Settings.tsx"
"$cli" build "$dir/App.tsx" -o "$dir/probe"
cp mixed/Settings.tsx "$dir/"
PATINA_STALE_PROBE=1 PATINA_MIXED_BUNDLE="$dir/probe/bundle.js" "$bin" --exact \
    "$tablet_parity" --test-threads=1

# 3. Deliberate broken control A: drop number-editor Keep/save dispatch.
sed 's/SettingsBridge.send({/if (panel.form === "number" \&\& _id === "save") return; SettingsBridge.send({/' \
    mixed/Settings.tsx >"$dir/Settings.tsx"
grep -q 'panel.form === "number"' "$dir/Settings.tsx"
"$cli" build "$dir/App.tsx" -o "$dir/broken-save"
cp mixed/Settings.tsx "$dir/"
if PATINA_MIXED_BUNDLE="$dir/broken-save/bundle.js" "$bin" --exact \
    "$tablet_parity" --nocapture >"$dir/broken-save.log" 2>&1; then
    echo "Disconnected tablet number-editor save escaped detection" >&2
    exit 1
fi
grep -Fq 'id:tsx-settings >> id:settings-editor` gone never happened' "$dir/broken-save.log"

# 4. Deliberate broken control B: unstable tab key breaks keyboard attach identity.
sed 's/key={(p: Item) => p.id}/key={(p: Item) => p.action}/' \
    mixed/SettingsPageView.tsx >"$dir/SettingsPageView.tsx"
grep -Fq 'key={(p: Item) => p.action}' "$dir/SettingsPageView.tsx"
"$cli" build "$dir/App.tsx" -o "$dir/broken-tabs"
cp mixed/SettingsPageView.tsx "$dir/"
if PATINA_MIXED_BUNDLE="$dir/broken-tabs/bundle.js" "$bin" --exact \
    "$tablet_parity" --nocapture >"$dir/broken-tabs.log" 2>&1; then
    echo "Unstable tablet tab identity escaped detection" >&2
    exit 1
fi
grep -Fq 'attaching a keyboard on tablet must preserve the identity of tabs after Keyboard' "$dir/broken-tabs.log"

# 5. Deliberate broken control C: drop text draft on rotated text-editor commit.
sed 's/send("commit", draft(), submit);/send("commit", "", submit);/' \
    mixed/TextEditor.tsx >"$dir/TextEditor.tsx"
grep -Fq 'send("commit", "", submit);' "$dir/TextEditor.tsx"
"$cli" build "$dir/App.tsx" -o "$dir/broken-text"
cp mixed/TextEditor.tsx "$dir/"
if PATINA_MIXED_BUNDLE="$dir/broken-text/bundle.js" "$bin" --exact \
    "$tablet_parity" --nocapture >"$dir/broken-text.log" 2>&1; then
    echo "Dropped tablet text draft escaped detection" >&2
    exit 1
fi
grep -Fq 'committing the rotated text draft must filter out Local A' "$dir/broken-text.log"

echo "mixed/tablet-check.sh: all positive controls, stale-mount probe, and 3 negative controls passed."
