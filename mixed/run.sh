#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
test "$(cat nsh.rev)" = "$(git -C ../nsh-patina rev-parse HEAD)"
source mixed/env.sh
"$cli" build mixed/App.tsx -o target/mixed
cargo test --locked -p iptv-app --features mixed-pilot --test app --no-run --message-format=json >target/mixed/build.jsonl
bin=$(app_binary)
"$bin" --exact desktop_workflows::mixed_settings_types_follow_registry
"$cli" check mixed/App.tsx
workflows=(
    personalization_appearance::changing_the_guide_layout_preference_retires_the_keyboard_override
    personalization_appearance::category_switches_remap_focus_to_the_same_channel_and_preserve_favorites
    personalization_appearance::appearance_controls_apply_live_persist_and_change_actual_guide_geometry
    personalization_appearance::the_current_time_line_can_be_kept_in_the_time_bar_or_hidden
    desktop_workflows::mixed_appearance_distinguishes_focused_and_saved_colors_across_windows
    desktop_workflows::native_guide_grid_mounted_from_tsx_preserves_focus_keys_scroll_and_player_identity
    desktop_workflows::mixed_draft_survives_peer_change_and_commits_to_disk
    desktop_workflows::the_wheel_right_click_and_hover_never_tune_and_context_menus_target_their_rows
    sports_watch::mixed_sports_renders_events_and_routes_score_visibility
    search_history::search_clear_cancels_a_replacement_with_the_mounted_renderer
)
"$bin" --list >target/mixed/tests.txt
for workflow in "${workflows[@]}"; do
    grep -Fxq "$workflow: test" target/mixed/tests.txt
done
PATINA_MIXED_BUNDLE="$PWD/target/mixed/bundle.js" "$bin" --test-threads=1 --exact "${workflows[@]}"
python3 mixed/compare.py "$bin" "$PWD/target/mixed/bundle.js" "${1:-1}"
