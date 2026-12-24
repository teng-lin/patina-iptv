#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
test "$(cat nsh.rev)" = "$(git -C ../nsh-patina rev-parse HEAD)"
source mixed/env.sh
# Build only. import() chunks stay outside the bundle, so a debug app can mount
# a local Sports layout (PATINA_LOCAL_VIEW). Tests and packages never split.
if [ "${1:-}" = --split-desktop ]; then
    split=$PWD/target/mixed/split-desktop
    "$cli" build --split mixed/Lab.tsx -o "$split"
    if ! grep -Fq 'import("Plugin.js"' "$split/bundle.js"; then
        echo "The bundle does not load Plugin.js, so it cannot mount a local layout" >&2
        exit 1
    fi
    echo "PATINA_COMPILED_UI=$split/bundle.js"
    exit
fi
unset PATINA_LAB_SLOTS PATINA_NATIVE_PLAYER_INFO PATINA_PLAYER_PANELS_PROBE PATINA_NATIVE_CHANNEL_PREVIEW PATINA_NATIVE_SETTINGS
python3 mixed/retirement.py
python3 mixed/retirement_test.py
python3 mixed/parity.py
python3 mixed/parity_test.py
python3 mixed/row_bench_test.py
python3 mixed/build_desktop_test.py
mkdir -p target/mixed
cargo test --locked -p iptv-app --features mixed-pilot --test app --no-run --message-format=json >target/mixed/build.jsonl
bin=$(snapshot_app_binary "$PWD/target/mixed/build.jsonl")
trap 'unlink "$bin"' EXIT
check_workflows "$bin" desktop_workflows::mixed_settings_types_follow_registry
"$bin" --exact desktop_workflows::mixed_settings_types_follow_registry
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
    vod_library::mixed_vod_detail_header_preserves_native_fallback_and_updates_in_mounted_tsx_lab_slot
    desktop_workflows::mixed_guide_header_ruler_and_empty_state_preserve_preview_grid_and_actions
    desktop_workflows::number_editor_boundary_stepping_commit_and_cancel_matches_in_rust_and_tsx
    keyboard_remote_settings::tv_remote_dpad_repeat_focus_choice_and_back_in_settings
    desktop_workflows::settings_secondary_click_opens_playlist_actions_without_toggling_visibility
    cov_settings_screen::menus_favorites_and_settings
    device_settings::frame_rate_matching_is_an_android_tv_advanced_row_that_says_when_the_tv_forbids_it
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
    sports_watch::sports_agenda_chrome_keeps_native_rows_and_routes_private_scores
)
desktop=(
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
content=(
    vod_library::tablet_vod_browse_survives_resize_and_opens_details
    sports_watch::sports_agenda_chrome_keeps_native_rows_and_routes_private_scores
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
recovery=(
    corrupt_library_recovery::corrupt_library_start_fresh_requires_confirmation_defaults_to_cancel_and_opens_wizard
    corrupt_library_recovery::wrong_key_shows_credential_store_retry_and_never_offers_start_fresh
    corrupt_library_recovery::corrupt_library_restore_backup_rejects_bad_archive_then_restores_valid_library
)
sports_workflows=(
    sports_watch::mixed_centre_remote_browses_then_watches_without_menu
    sports_watch::mixed_centre_tries_both_candidates_then_opens_the_same_games_guide
    sports_watch::mixed_desk_remote_browses_then_watches_without_menu
    sports_watch::mixed_desk_tries_both_candidates_then_opens_the_same_games_guide
    sports_watch::mixed_matchday_drawer_restores_the_game_and_preview
    sports_watch::mixed_timeline_drawer_restores_the_game_and_preview
    sports_watch::mixed_matchday_remote_browses_then_watches_without_menu
    sports_watch::mixed_matchday_switch_hint_expires_without_blocking_player_details
    sports_watch::mixed_matchday_tries_both_candidates_then_opens_the_same_games_guide
    sports_watch::mixed_spotlight_remote_browses_then_watches_without_menu
    sports_watch::mixed_spotlight_renders_events_and_routes_score_visibility
    sports_watch::mixed_spotlight_tries_both_candidates_then_opens_the_same_games_guide
    sports_ui::fixture_browsing_starts_enabled_and_back_returns_to_setup
    sports_playback::late_join_watch_live_opens_full_screen_and_back_restores_the_game
    sports_playback::late_join_start_from_beginning_opens_full_screen_and_back_restores_the_game
    sports_pl_clubs::a_certified_empty_week_jumps_to_the_next_fixture_day
    sports_pl_hub::opening_league_requests_its_fixtures_and_failure_focuses_retry
)
lab=(
    "${sports_workflows[@]}"
    "${peer_library[@]}"
    cov_data_player::a_replaced_source_cannot_change_desktop_stream_information
    "${editors[@]}"
    cov_settings_screen::menus_favorites_and_settings
    device_settings::frame_rate_matching_is_an_android_tv_advanced_row_that_says_when_the_tv_forbids_it
    keyboard_remote_settings::handheld_replay_jumps_are_editable_in_advanced_without_connected_keys
    keyboard_remote_settings::tv_remote_dpad_repeat_focus_choice_and_back_in_settings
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
    combined_playlists::an_empty_favorites_view_of_missing_favorites_offers_their_removal
    desktop_workflows::mixed_guide_header_and_choosers_cover_all_four_desktop_surfaces
    desktop_workflows::mixed_guide_header_ruler_and_empty_state_preserve_preview_grid_and_actions
    vod_library::desktop_retries_a_failed_import_and_refreshes_an_empty_one
    casting::pairing_cancel_keeps_local_playback_and_retry_preserves_leading_zeroes
    casting::this_ipad_in_the_still_open_menu_restores_the_play_bar
    casting::this_ipad_while_the_receiver_approves_restores_the_play_bar
    casting::this_mac_while_the_receiver_approves_restores_the_play_bar
    parental::number_key_entry_protects_settings_and_changes_an_existing_pin
    parental::parental_setting_without_pin_requires_setup_under_default_policy
    sports_watch::mixed_game_check_routes_typed_answers_and_replaces_candidate_safely
    desktop_workflows::mixed_peer_remote_editor_and_custom_groups_isolate_and_reopen
    rate_match::mixed_rate_match_trial_countdown_accepts_keep_across_ticks
    play_bar_controls::mixed_play_bar_routes_transport_more_and_overlay_close
    play_bar_controls::mixed_play_bar_header_shows_current_next_and_pause_without_duplicate_metadata
    play_bar_customization::tv_customizes_the_bar_and_opens_search_from_more
    desktop_workflows::a_secondary_window_touch_zap_keeps_its_banner_after_switch_delay
    touch_zap::channel_preview_copy_follows_swipe_and_list_lifetimes
    desktop_workflows::mixed_player_info_actions_follow_focus_and_reject_retired_sessions
    multiview_by_device::a_dimmed_info_multiview_action_explains_the_limit_and_opens_when_available
    cov_mpv_pip_window::the_pip_windows_controls_follow_the_pointer
    multiview_heard::one_of_the_main_player_and_its_windows_is_heard_and_each_shows_it
    multiview_heard::mixed_multiview_menu_routes_focus_sound_and_rejects_a_reused_tile_command
    guide_player_windows::a_player_windows_star_offers_undo_in_that_window
    guide_player_windows::a_replacement_toast_keeps_its_own_expiry
    guide_player_windows::toast_placement_clears_safe_areas_and_play_bar_without_moving_it
    rate_match::a_switch_after_the_dwell_and_its_trial
    rate_match::back_during_the_notice_cancels_and_an_unanswered_trial_reverts
    rate_match::a_screen_reader_follows_the_prompts_focus
    desktop_workflows::search_chrome_is_independent_across_desktop_windows_and_surface_reuse
    search_history::search_tabs_switch_between_native_channel_and_program_rows
    search_history::keyboard_search_keeps_the_editor_and_reaches_named_results_at_narrow_width
    desktop_workflows::closing_the_main_window_during_a_capture_asks_whether_to_stop_and_quit
    desktop_workflows::explicit_quit_replaces_the_window_close_while_the_recorder_starts
    "${recovery[@]}"
    desktop_workflows::navigation_rail_matches_rust_clicks_keys_and_selection_in_each_window
    app_updates::a_held_release_check_disables_cached_downloads_and_keeps_remote_focus_on_enabled_actions
    app_updates::mounted_updates_route_four_windows_and_accept_discovery_after_initiator_closes
    app_updates::actual_about_check_shows_notes_retains_result_and_recovers_from_failed_check
    app_updates::compact_large_text_update_panel_keeps_actions_reachable_and_notes_scrollable
    app_updates::closing_a_joined_manual_check_keeps_the_unseen_result_and_notice_remote_focus
    app_updates::a_signed_manifest_supplies_the_release_summary_and_a_forged_one_is_an_error
    app_updates::default_launch_notice_physical_right_selects_no_without_opening_or_downloading
    app_updates::default_launch_notice_yes_triggers_update_and_about_hides_frequency_picker
    app_updates::update_notice_accept_requires_the_settings_pin_and_cancellation_keeps_the_notice
    personalization_appearance::the_about_update_action_keeps_manual_downloads_viewer_initiated
    vod_library::mixed_vod_detail_header_preserves_native_fallback_and_updates_in_mounted_tsx_lab_slot
    desktop_workflows::recordings_controls_follow_the_reused_surface_and_close_only_their_own_window_panel
    desktop_workflows::mixed_recording_return_banner_preserves_native_list_and_player
    recorder_startup::the_first_launch_after_upgrading_runs_nothing_scheduled_and_tells_the_viewer_once
    desktop_workflows::quit_confirmation_covers_the_recording_delete_backdrop
    desktop_workflows::the_wheel_right_click_and_hover_never_tune_and_context_menus_target_their_rows
    desktop_workflows::native_guide_grid_mounted_from_tsx_preserves_focus_keys_scroll_and_player_identity
    sports_watch::mixed_sports_keeps_peer_navigation_local_and_survives_surface_reuse
    sports_watch::mixed_sports_renders_events_and_routes_score_visibility
    sports_watch::mixed_sports_renders_header_status_and_routes_hub_controls
    combined_playlists::covering_a_peer_missing_favorites_banner_keeps_its_surface
    sports_playback::a_hub_opened_over_a_search_covers_it_and_the_search_returns_when_it_closes
    sports_watch::sports_agenda_chrome_keeps_native_rows_and_routes_private_scores
    search_history::search_clear_cancels_a_replacement_with_the_mounted_renderer
    "${library[@]}"
    "$inspect"
    foundation_inspection::guide_inspect_composition_is_window_local_and_survives_surface_reuse
    foundation_repair::playlists_and_guide_repair_composition_is_window_local_and_survives_surface_reuse
)
if [ "$(uname -s)" = Linux ]; then
    lab+=(app_updates::copying_a_verified_linux_install_command_leaves_the_download_action_open)
fi
mobile_shared=("${library[@]}" "${sports_workflows[@]}" search_history::search_clear_cancels_a_replacement_with_the_mounted_renderer)
navigation=tablet_journey::tablet_welcome_rail_and_menu_route_through_the_primary_surface
mobile_parity=(
    tablet_journey::touch_alone_plays_a_channel_and_a_past_program_and_returns
    cov_settings_screen::favorites_bulk_removal_keeps_other_lists
    combined_playlists::mixed_missing_favorites_banner_renders_tsx_and_removes_or_falls_back
    personalization_groups::guide_group_controls_and_channel_visibility_work_without_a_pin
    device_sync::a_pasted_text_that_is_no_code_says_so_and_closing_returns_to_the_welcome_page
)
mobile_sports=sports_watch::mixed_sports_renders_events_and_routes_score_visibility
fallback=app_updates::mounted_updates_uses_native_fallback_when_peer_slot_is_absent
settings_negative_control=cov_settings_screen::settings_renderer_assertion_rejects_native_fallback_when_tsx_expected
desktop_screens=()
seen_desktop_screens=" "
for workflow in "${desktop[@]}" "${lab[@]}"; do
    case "$seen_desktop_screens" in
        *" $workflow "*) ;;
        *)
            seen_desktop_screens+="$workflow "
            desktop_screens+=("$workflow")
            ;;
    esac
done
check_workflows "$bin" "${settings[@]}" "${desktop_screens[@]}" "${mobile_shared[@]}" "${mobile_parity[@]}" "${peer_library[@]}" "$navigation" "${content[@]}" "$mobile_sports" "$fallback" "$settings_negative_control"
env -u PATINA_MIXED_BUNDLE "$bin" --test-threads=1 --exact "${settings[@]}" "${peer_library[@]}" "$settings_negative_control"
PATINA_LAB_SLOTS=1 PATINA_MIXED_BUNDLE="$PWD/target/mixed/lab/bundle.js" "$bin" --test-threads=1 --exact "${desktop_screens[@]}"
# Primary-slot action contracts also run against the two mobile bundles.
# These fixtures retain their own declared device shapes; the tablet journey
# and Android display scenarios below exercise platform-specific boundaries.
mobile_playback_slots=(
    touch_zap::channel_preview_copy_follows_swipe_and_list_lifetimes
    multiview_heard::mixed_multiview_menu_routes_focus_sound_and_rejects_a_reused_tile_command
    sports_watch::mixed_game_check_routes_typed_answers_and_replaces_candidate_safely
    casting::pairing_cancel_keeps_local_playback_and_retry_preserves_leading_zeroes
    parental::guide_data_mutations_wait_for_pin_and_cancel_keeps_the_store
    vod_library::mixed_vod_detail_header_preserves_native_fallback_and_updates_in_mounted_tsx_lab_slot
)
for platform in ipad android; do
    mobile_dir=target/mixed/mobile
    mobile_editors=(
        "${editors[@]}"
        play_bar_controls::mixed_mobile_playback_controls_keep_the_native_player_and_overlays
        play_bar_controls::mixed_mobile_player_status_mounts_fences_and_falls_back
    )
    if [ "$platform" = android ]; then
        mobile_dir=target/mixed/android
        mobile_editors+=(
            keyboard_remote_settings::a_d_pad_shows_remote_settings_with_every_key
            rate_match::a_stored_setting_on_an_android_tablet_does_nothing
            rate_match::a_switch_after_the_dwell_and_its_trial
            rate_match::mixed_rate_match_trial_countdown_accepts_keep_across_ticks
            tv_remote_journey::double_back_arms_only_at_the_rail_and_resets_on_timeout_or_navigation
            tv_remote_journey::double_back_opt_out_exits_immediately_on_android_tv
            tv_remote_journey::double_back_stays_off_on_android_tablet
            app_updates::delayed_android_distribution_does_not_cache_the_wrong_package_channel
            app_updates::android_store_report_releases_startup_check_without_offering_a_direct_apk
        )
    fi
    mobile_bundle="$PWD/$mobile_dir/bundle.js"
    check_workflows "$bin" "${mobile_editors[@]}" "${mobile_playback_slots[@]}"
    PATINA_LAB_SLOTS=1 PATINA_MIXED_BUNDLE="$mobile_bundle" "$bin" --test-threads=1 --exact "${mobile_shared[@]}" "${mobile_playback_slots[@]}"
    IPTV_TEST_PLATFORM="$platform" PATINA_LAB_SLOTS=1 PATINA_MIXED_BUNDLE="$mobile_bundle" \
        "$bin" --test-threads=1 --exact "${recovery[@]}"
    IPTV_TEST_PLATFORM="$platform" IPTV_TEST_DEVICE_SIGNALS=1 \
        PATINA_LAB_SLOTS=1 PATINA_MIXED_BUNDLE="$mobile_bundle" "$bin" --test-threads=1 --exact "${mobile_editors[@]}" "${mobile_parity[@]}" "$navigation" "$playlist_navigation" "$inspect" "${content[@]}" "$mobile_sports"
    IPTV_TEST_PLATFORM="$platform" IPTV_TEST_DEVICE_SIGNALS=1 \
        env -u PATINA_MIXED_BUNDLE "$bin" --test-threads=1 --exact "${content[@]}"
done
cargo test --locked -p iptv-app --features mixed-pilot --lib shell::mixed::
probe_dir=$(mktemp -d "$PWD/target/mixed/player-panels-probe.XXXXXX")
cp mixed/*.ts mixed/*.tsx mixed/tsconfig.json "$probe_dir/"
python3 mixed/player-panels-probe.py "$probe_dir/PlayerPanels.tsx"
# Expose the supplied banner surface on the probe wrapper to check a covered peer.
sed 's/testID="tsx-missing-favorites-banner"/testID={"tsx-missing-favorites-banner-" + panel.surface}/' \
    mixed/MissingFavorites.tsx >"$probe_dir/MissingFavorites.tsx"
"$cli" build "$probe_dir/Lab.tsx" -o "$probe_dir/bundle"
PATINA_LAB_SLOTS=1 PATINA_PLAYER_PANELS_PROBE=1 PATINA_MISSING_FAVORITES_PROBE=1 \
    PATINA_MIXED_BUNDLE="$probe_dir/bundle/bundle.js" \
    "$bin" --exact desktop_workflows::mixed_player_info_actions_follow_focus_and_reject_retired_sessions \
        desktop_workflows::secondary_info_panel_commands_follow_its_own_player \
        combined_playlists::covering_a_peer_missing_favorites_banner_keeps_its_surface
# The main Lab slot remains present, while this peer must use native Updates.
fallback_tmp=$(mktemp mixed/.Lab-without-updates-peer-XXXXXX)
fallback_entry="$fallback_tmp.tsx"
mv "$fallback_tmp" "$fallback_entry"
trap 'unlink "$bin"; unlink "$fallback_entry"' EXIT
sed '/^[[:space:]]*peerUpdates={/d' mixed/Lab.tsx >"$fallback_entry"
"$cli" build "$fallback_entry" -o target/mixed/lab-without-updates-peer
PATINA_LAB_SLOTS=1 PATINA_UPDATES_MISSING_PEER=1 PATINA_MIXED_BUNDLE="$PWD/target/mixed/lab-without-updates-peer/bundle.js" \
    "$bin" --exact "$fallback"
unlink "$fallback_entry"
trap 'unlink "$bin"' EXIT
PATINA_LAB_SLOTS=1 python3 mixed/compare.py "$bin" "$PWD/target/mixed/lab/bundle.js" "${1:-1}"
