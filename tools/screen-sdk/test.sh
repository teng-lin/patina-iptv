#!/usr/bin/env bash
# Run the Atlas and Beacon layouts with generated data and the desktop JS bundle.
set -euo pipefail
cd "$(dirname "$0")/../.."
# shellcheck source=mixed/env.sh
source mixed/env.sh
sdk=tools/screen-sdk
stage=$(mktemp -d)
trap 'rm -rf -- "$stage"' EXIT
export NSH_CLI="$cli"
pin=$("$sdk/build.sh" "$sdk/Plugin.tsx" local.beacon "$stage/beacon")
if [[ $# == 0 ]]; then
    ./mixed/run.sh --split-desktop
    cargo test --locked -p iptv-app --features mixed-pilot --test app --no-run \
        --message-format=json > "$stage/tests.jsonl"
    test_app=$(app_binary "$stage/tests.jsonl")
    bundle="$PWD/target/mixed/split-desktop/bundle.js"
elif [[ $# == 2 ]]; then
    test_app=$1
    bundle=$2
else
    echo 'Usage: test.sh [MIXED_PILOT_TEST_EXECUTABLE SPLIT_BUNDLE]' >&2
    exit 2
fi
guide=desktop_workflows::mixed_guide_header_ruler_and_empty_state_preserve_preview_grid_and_actions
media=vod_library::mixed_collection_pages_and_opens_movie_and_series_details
recordings=desktop_workflows::mixed_collection_recording_opens_and_returns_to_the_same_list
stock_media=vod_library::mixed_vod_detail_header_preserves_native_fallback_and_updates_in_mounted_tsx_lab_slot
stock_recordings=desktop_workflows::mixed_recording_return_banner_preserves_native_list_and_player
full_guide=desktop_workflows::mixed_full_guide_routes_pointer_and_keeps_the_player
sports_preview=sports_watch::mixed_sports_preview_holds_the_video_and_gives_it_back
check_workflows "$test_app" "$full_guide" "$guide" "$media" "$recordings" "$stock_media" "$stock_recordings" "$sports_preview"
export PATINA_LAB_SLOTS=1 PATINA_MIXED_BUNDLE="$bundle"
unset PATINA_TEST_VIEW PATINA_TEST_COLLECTION PATINA_TEST_SURFACE
atlas=$("$sdk/build.sh" "$sdk/Atlas.tsx" local.atlas "$stage/atlas")
PATINA_TEST_VIEW=atlas python3 "$sdk/launch_view.py" --headless --package "$stage/atlas" \
    --expect-sha256 "$atlas" --trust-local -- "$test_app" --test-threads=1 --exact \
    "$media" "$recordings" "$full_guide"
# A guide with the video behind it must still leave Sports its preview.
backdrop=$("$sdk/build.sh" "$sdk/Backdrop.tsx" local.backdrop "$stage/backdrop")
PATINA_TEST_VIEW=backdrop PATINA_TEST_HOME=backdrop PATINA_TEST_SHELF=1 \
    python3 "$sdk/launch_view.py" --headless --package "$stage/backdrop" \
    --expect-sha256 "$backdrop" --trust-local -- "$test_app" --test-threads=1 --exact "$sports_preview"
cat > "$stage/Withdraw.tsx" <<'EOF'
export const api = 5;
function fail(): never { throw new Error("intentional withdrawal"); }
export const views = {movies: fail, shows: () => null, recordings: fail, guide: fail};
EOF
withdraw=$("$sdk/build.sh" "$stage/Withdraw.tsx" local.withdraw "$stage/withdraw")
python3 "$sdk/launch_view.py" --headless --package "$stage/withdraw" \
    --expect-sha256 "$withdraw" --trust-local -- "$test_app" --test-threads=1 --exact \
    "$stock_media" "$stock_recordings" "$guide"
PATINA_TEST_COLLECTION=beacon PATINA_TEST_SURFACE=beacon \
    python3 "$sdk/launch_view.py" --headless --package "$stage/beacon" \
    --expect-sha256 "$pin" --trust-local -- "$test_app" --test-threads=1 --exact \
    "$media" "$recordings" "$guide"
python3 "$sdk/launch_view.py" --headless --builtin -- "$test_app" --test-threads=1 --exact \
    "$stock_media" "$stock_recordings" "$guide"

# A stock fallback can pass all ordinary workflow assertions. Require plugin-side draws too.
python3 -B "$sdk/check_default.py" "$test_app" "$bundle"
