#!/usr/bin/env bash
# Wave 34 headless TV remote compatibility check for native & TSX Settings.
# Runs entirely headless (no devices, no adb): builds the TSX Settings bundle,
# exercises synthetic TV D-pad, key-repeat, visible focus/active choice, and
# Back navigation against both the native Rust reference and the TSX bundle,
# plus a negative control that verifies missing focus reveal fails loudly.
set -euo pipefail
cd "$(dirname "$0")/.."
source mixed/env.sh
unset PATINA_LAB_SLOTS

export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-4}"
export CARGO_PROFILE_DEV_DEBUG="${CARGO_PROFILE_DEV_DEBUG:-0}"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"

dir="$CARGO_TARGET_DIR/remote-check"
mkdir -p "$dir"

# 1. Build clean TSX Settings bundle.
"$cli" check mixed/App.tsx
"$cli" build mixed/App.tsx -o "$dir/bundle"

# 2. Build the headless app test binary with mixed-pilot enabled.
mkdir -p "$CARGO_TARGET_DIR/mixed"
cargo test --locked -p iptv-app --features mixed-pilot --test app --no-run \
    --message-format=json >"$CARGO_TARGET_DIR/mixed/build.jsonl"
bin=$(python3 -c 'import json,sys;print(next(x["executable"] for x in map(json.loads,sys.stdin) if x.get("executable") and x["target"]["name"]=="app" and "test" in x["target"]["kind"]))' <"$CARGO_TARGET_DIR/mixed/build.jsonl")

tv_test=keyboard_remote_settings::tv_remote_dpad_repeat_focus_choice_and_back_in_settings
tv_tabs=keyboard_remote_settings::a_tv_keeps_remote_settings_and_puts_zapping_in_advanced
tv_hold=keyboard_remote_settings::a_hold_is_offered_where_keys_report_their_release

# 3. Native Rust reference (no PATINA_MIXED_BUNDLE).
echo "=== [1/3] Native Rust TV Settings reference ==="
"$bin" --exact "$tv_test" "$tv_tabs" "$tv_hold" --test-threads=1

# 4. TSX Settings bundle at TV layout.
echo "=== [2/3] TSX Settings bundle at TV layout ==="
PATINA_MIXED_BUNDLE="$dir/bundle/bundle.js" \
    "$bin" --exact "$tv_test" "$tv_tabs" "$tv_hold" --test-threads=1

# 5. Negative control: strip keyboard/remote scroll reveal in TSX SettingsPageView.tsx
#    and verify the TV D-pad repeat visibility assertion rejects the broken bundle.
echo "=== [3/3] Negative control (omitted reveal must fail) ==="
mkdir -p "$dir/neg"
cp mixed/*.ts mixed/*.tsx "$dir/neg/"
sed 's/node.reveal({ vertical, animated: false });/\/\/ Deliberately omit TV remote reveal./' \
    mixed/SettingsPageView.tsx >"$dir/neg/SettingsPageView.tsx"
grep -q 'Deliberately omit TV remote reveal' "$dir/neg/SettingsPageView.tsx"
"$cli" build "$dir/neg/App.tsx" -o "$dir/neg-bundle"
if PATINA_MIXED_BUNDLE="$dir/neg-bundle/bundle.js" \
    "$bin" --exact "$tv_test" --nocapture >"$dir/neg.log" 2>&1; then
    echo "Negative control escaped detection: omitted TV reveal passed" >&2
    exit 1
fi
grep -F 'last TV accent option visibly revealed after D-pad repeat never happened' "$dir/neg.log"
echo "Negative control caught as expected."
