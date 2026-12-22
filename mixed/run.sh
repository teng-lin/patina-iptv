#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
test "$(cat nsh.rev)" = "$(git -C ../nsh-patina rev-parse HEAD)"
source mixed/env.sh
unset PATINA_LAB_SLOTS
python3 mixed/retirement.py
python3 mixed/retirement_test.py
python3 mixed/parity.py
python3 mixed/parity_test.py
python3 mixed/build_desktop_test.py
"$cli" build mixed/App.tsx -o target/mixed
cargo test --locked -p iptv-app --features mixed-pilot --test app --no-run --message-format=json >target/mixed/build.jsonl
bin=$(app_binary target/mixed/build.jsonl)
check_workflows "$bin" desktop_workflows::mixed_settings_types_follow_registry
"$bin" --exact desktop_workflows::mixed_settings_types_follow_registry
"$cli" check mixed/App.tsx
"$cli" check mixed/Lab.tsx
"$cli" build mixed/Lab.tsx -o target/mixed/lab
mobile_source=target/mixed/mobile-source
mkdir -p "$mobile_source/ios" "$mobile_source/android"
cp mixed/*.ts mixed/*.tsx mixed/tsconfig.json "$mobile_source/"
for platform in ios android; do
    cp "mixed/$platform/Screens.tsx" mixed/tsconfig.json "$mobile_source/$platform/"
    "$cli" check "$mobile_source/$platform/Screens.tsx"
done
"$cli" build "$mobile_source/ios/Screens.tsx" -o target/mixed/mobile
"$cli" build "$mobile_source/android/Screens.tsx" -o target/mixed/android
settings=(
    desktop_workflows::number_editor_boundary_stepping_commit_and_cancel_matches_in_rust_and_tsx
    keyboard_remote_settings::tv_remote_dpad_repeat_focus_choice_and_back_in_settings
    desktop_workflows::settings_secondary_click_opens_playlist_actions_without_toggling_visibility
    cov_settings_screen::menus_favorites_and_settings
    cov_sources::playlists_and_their_guide_sources
    cov_sources::manage_playlists_is_offered_for_hidden_sources_and_disappears_when_empty
    cov_sources::reusing_existing_guide_source_across_playlists_shares_download
    foundation_inspection::guide_inspect_composition_is_window_local_and_survives_surface_reuse
    foundation_repair::playlists_and_guide_repair_composition_is_window_local_and_survives_surface_reuse
    cov_settings_wizard::the_wizard_and_the_choosers
    cov_settings_wizard::a_late_result_from_a_closed_wizard_cannot_complete_its_reopened_successor
    backup_restore::backup_export_cancel_restore_and_restart_preserve_personalized_library
    desktop_workflows::wizard_entry_add_back_and_cancellation
    foundation_repair::inspected_candidate_applies_verifies_and_undoes_during_uninterrupted_viewer_playback
    foundation_repair::protected_repair_apply_and_history_undo_recheck_pin_after_preview
    keyboard_remote_settings::a_keyboard_attached_to_a_tablet_shows_keyboard_settings_at_once
    keyboard_remote_settings::handheld_replay_jumps_are_editable_in_advanced_without_connected_keys
    keyboard_remote_settings::a_d_pad_shows_remote_settings_with_every_key
    play_bar_customization::tv_customizes_the_bar_and_opens_search_from_more
    parental::aggregate_playlist_reorder_requires_the_settings_pin
    parental::guide_data_mutations_wait_for_pin_and_cancel_keeps_the_store
    parental::number_key_entry_protects_settings_and_changes_an_existing_pin
    parental::parental_setting_without_pin_requires_setup_under_default_policy
    personalization_appearance::the_about_page_shows_the_privacy_address_before_opening_and_after_browser_failure
    personalization_appearance::the_about_update_action_keeps_manual_downloads_viewer_initiated
    personalization_overlay::disabling_the_playing_playlist_keeps_the_overlay_and_player_surface
)
desktop=(
    desktop_workflows::number_editor_boundary_stepping_commit_and_cancel_matches_in_rust_and_tsx
    keyboard_remote_settings::tv_remote_dpad_repeat_focus_choice_and_back_in_settings
    cov_settings_screen::mixed_tablet_touch_settings_rotation_draft_keyboard_and_stale_mount_safety
    cov_settings_screen::mixed_text_editor_hardware_ok_commits_live_draft_across_focus_keyboard_and_remote
    cov_settings_screen::mixed_text_editor_remote_ok_commits_live_draft_without_stale_submission
    desktop_workflows::mixed_settings_reopen_after_cancel_and_save
    desktop_workflows::mixed_settings_covers_all_desktop_window_slots_and_reuses_closed_peer_surface
    cov_settings_screen::mixed_settings_editors_preserve_text_focus_validation_and_parity
    device_sync::mixed_vpn_blocked_banner_link_draft_and_server_picker
    "${settings[@]}"
    desktop_workflows::mixed_settings_pages_route_other_and_cancel_vpn_import
    personalization_appearance::changing_the_guide_layout_preference_retires_the_keyboard_override
    personalization_appearance::category_switches_remap_focus_to_the_same_channel_and_preserve_favorites
    personalization_appearance::appearance_controls_apply_live_persist_and_change_actual_guide_geometry
    personalization_appearance::the_current_time_line_can_be_kept_in_the_time_bar_or_hidden
    desktop_workflows::mixed_appearance_distinguishes_focused_and_saved_colors_across_windows
    sports_ui::sports_master_setting_defaults_off_and_updates_the_live_rail
    desktop_workflows::mixed_draft_survives_peer_change_and_commits_to_disk
    desktop_workflows::the_wheel_right_click_and_hover_never_tune_and_context_menus_target_their_rows
    desktop_workflows::secondary_window_opens_settings_and_syncs_preferences_independently
)
library=(
    backup_restore::backup_export_cancel_restore_and_restart_preserve_personalized_library
    desktop_workflows::wizard_entry_add_back_and_cancellation
    desktop_workflows::mixed_playlists_header_mounts_acts_and_fences_when_covered_by_sheet
    foundation_inspection::mixed_guide_sources_renders_tsx_header_actions_modal_cover_and_dismissal
    foundation_repair::inspected_candidate_applies_verifies_and_undoes_during_uninterrupted_viewer_playback
    foundation_repair::protected_repair_apply_and_history_undo_recheck_pin_after_preview
)
inspect=foundation_inspection::mixed_guide_inspect_renders_tsx_info_navigation_covered_and_remount
editors=(
    cov_sources_assign::choosing_a_channels_guide_data
    multiview_menu::changing_picker_group_or_query_reveals_selection_after_touch_scrolling
    personalization_groups::custom_groups_filter_select_copy_move_rename_delete_and_restore_focus
    keyboard_remote_settings::a_keyboard_attached_to_a_tablet_shows_keyboard_settings_at_once
)
playlist_navigation=combined_playlists::guide_playlist_checkbox_keeps_a_second_press_during_the_first_save
peer_library=(
    desktop_workflows::peer_wizard_renderer_is_window_local_and_rejects_a_retired_mount
    desktop_workflows::peer_backup_renderer_is_window_local_and_rejects_a_retired_mount
)
lab=(
    "${peer_library[@]}"
)
lab=(
    "${peer_library[@]}"
    "${editors[@]}"
    keyboard_remote_settings::a_d_pad_shows_remote_settings_with_every_key
    "$playlist_navigation"
    desktop_workflows::settings_secondary_click_opens_playlist_actions_without_toggling_visibility
    recordings::upcoming_guide_menu_and_search_open_the_same_airing_details
    desktop_workflows::mixed_menus_playlist_menu_and_description_route_across_windows_and_preserve_geometry
    device_sync::a_pasted_text_that_is_no_code_says_so_and_closing_returns_to_the_welcome_page
    desktop_workflows::recordings_keyboard_action_cursor_highlights_target_and_isolates_windows
    interface_languages::custom_groups_and_guide_assignment_speak_the_interface_language
    personalization_groups::a_group_edit_finishes_after_its_editor_is_closed_during_write_contention
    personalization_groups::copy_channels_from_the_guide_is_scoped_to_its_group
    personalization_groups::synced_blocked_custom_group_requests_local_pin_setup_and_completes_with_fresh_grant
    personalization_groups::unblocked_custom_group_without_pin_needs_no_prompt
    cov_settings_screen::favorites_bulk_removal_keeps_other_lists
    combined_playlists::favorites_editor_keeps_same_named_entries_distinct_across_playlists
    personalization_groups::guide_group_rename_requires_a_custom_name_and_can_restore_a_provider_name
    personalization_groups::guide_group_controls_and_channel_visibility_work_without_a_pin
    personalization_groups::the_options_editor_action_row_reads_blocked_by_group
    personalization_order::channel_context_reorders_inline_with_the_pointer
    personalization_order::group_and_channel_sort_choices_apply_and_preserve_custom_positions
    personalization_order::restoring_provider_order_applies_to_the_original_playlist
    personalization_order::restoring_provider_order_cannot_reorder_a_replacement_playlist
    desktop_workflows::a_secondary_chooser_reopens_its_child_and_applies_the_focused_choice
    personalization_overlay::a_host_that_asks_before_leaving_confirms_back_on_the_welcome_screen
    desktop_workflows::mixed_guide_header_and_choosers_cover_all_four_desktop_surfaces
    desktop_workflows::mixed_guide_header_ruler_and_empty_state_preserve_preview_grid_and_actions
    desktop_workflows::search_chrome_is_independent_across_desktop_windows_and_surface_reuse
    search_history::search_tabs_switch_between_native_channel_and_program_rows
    search_history::keyboard_search_keeps_the_editor_and_reaches_named_results_at_narrow_width
    desktop_workflows::closing_the_main_window_during_a_capture_asks_whether_to_stop_and_quit
    desktop_workflows::explicit_quit_replaces_the_window_close_while_the_recorder_starts
    corrupt_library_recovery::corrupt_library_start_fresh_requires_confirmation_defaults_to_cancel_and_opens_wizard
    desktop_workflows::navigation_rail_matches_rust_clicks_keys_and_selection_in_each_window
    app_updates::a_held_release_check_disables_cached_downloads_and_keeps_remote_focus_on_enabled_actions
    desktop_workflows::recordings_controls_follow_the_reused_surface_and_close_only_their_own_window_panel
    desktop_workflows::the_wheel_right_click_and_hover_never_tune_and_context_menus_target_their_rows
    desktop_workflows::native_guide_grid_mounted_from_tsx_preserves_focus_keys_scroll_and_player_identity
    sports_watch::mixed_sports_renders_events_and_routes_score_visibility
    sports_watch::mixed_sports_renders_header_status_and_routes_hub_controls
    sports_playback::a_hub_opened_over_a_search_covers_it_and_the_search_returns_when_it_closes
    search_history::search_clear_cancels_a_replacement_with_the_mounted_renderer
    "${library[@]}"
    "$inspect"
    foundation_inspection::guide_inspect_composition_is_window_local_and_survives_surface_reuse
    foundation_repair::playlists_and_guide_repair_composition_is_window_local_and_survives_surface_reuse
)
mobile_shared=("${library[@]}" search_history::search_clear_cancels_a_replacement_with_the_mounted_renderer)
navigation=tablet_journey::tablet_welcome_rail_and_menu_route_through_the_primary_surface
check_workflows "$bin" "${settings[@]}" "${desktop[@]}" "${lab[@]}" "${mobile_shared[@]}" "$navigation"
env -u PATINA_MIXED_BUNDLE "$bin" --test-threads=1 --exact "${settings[@]}" "${peer_library[@]}"
PATINA_MIXED_BUNDLE="$PWD/target/mixed/bundle.js" "$bin" --test-threads=1 --exact "${desktop[@]}"
PATINA_LAB_SLOTS=1 PATINA_MIXED_BUNDLE="$PWD/target/mixed/lab/bundle.js" "$bin" --test-threads=1 --exact "${lab[@]}"
for platform in ipad android; do
    mobile_dir=target/mixed/mobile
    mobile_editors=("${editors[@]}")
    if [ "$platform" = android ]; then
        mobile_dir=target/mixed/android
        mobile_editors+=(keyboard_remote_settings::a_d_pad_shows_remote_settings_with_every_key)
    fi
    mobile_bundle="$PWD/$mobile_dir/bundle.js"
    PATINA_LAB_SLOTS=1 PATINA_MIXED_BUNDLE="$mobile_bundle" "$bin" --test-threads=1 --exact "${mobile_shared[@]}"
    IPTV_TEST_PLATFORM="$platform" IPTV_TEST_DEVICE_SIGNALS=1 \
        PATINA_LAB_SLOTS=1 PATINA_MIXED_BUNDLE="$mobile_bundle" "$bin" --test-threads=1 --exact "${mobile_editors[@]}" "$navigation" "$playlist_navigation" "$inspect"
done
cargo test --locked -p iptv-app --features mixed-pilot --lib shell::mixed::
python3 mixed/compare.py "$bin" "$PWD/target/mixed/bundle.js" "${1:-1}"
