"""Require real calls across the API 7 split boundary, even when built-in renders identically."""
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

SDK = Path(__file__).resolve().parent
KIT = SDK / "kit"
EXAMPLE = SDK / "examples/default"
CASES = {
    "sports_watch::mixed_spotlight_renders_events_and_routes_score_visibility":
        ['DefaultSpotlight'],
    "personalization_groups::guide_group_controls_and_channel_visibility_work_without_a_pin":
        ['DefaultOrganizationHeader', 'DefaultOrganizationControls'],
    "foundation_inspection::mixed_guide_sources_renders_tsx_header_actions_modal_cover_and_dismissal":
        ['DefaultGuideSourcesHeader', 'DefaultGuideSourcesModal'],
    "touch_zap::channel_preview_copy_follows_swipe_and_list_lifetimes":
        ['DefaultChannelPreview'],
    "desktop_workflows::a_secondary_chooser_reopens_its_child_and_applies_the_focused_choice":
        ['DefaultChooser'],
    "cov_settings_screen::favorites_bulk_removal_keeps_other_lists":
        ['DefaultFavoritesHeader', 'DefaultFavoritesMenu'],
    "desktop_workflows::mixed_peer_remote_editor_and_custom_groups_isolate_and_reopen":
        ['DefaultRemoteEditor', 'DefaultCustomGroups'],
    "backup_restore::backup_export_cancel_restore_and_restart_preserve_personalized_library":
        ['DefaultLibrary'],
    "desktop_workflows::mixed_playlists_header_mounts_acts_and_fences_when_covered_by_sheet":
        ['DefaultPlaylistsHeader', 'DefaultPlaylistsModal'],
    "foundation_inspection::mixed_guide_inspect_renders_tsx_info_navigation_covered_and_remount":
        ['DefaultInspect'],
    "multiview_menu::changing_picker_group_or_query_reveals_selection_after_touch_scrolling":
        ['DefaultPickerTitle', 'DefaultPickerActions'],
    "play_bar_controls::mixed_mobile_player_status_mounts_fences_and_falls_back":
        ['DefaultStatus'],
    # The digit 9 produces a passive toast. Undo uses a separate host control.
    "play_bar_controls::mixed_mobile_playback_controls_keep_the_native_player_and_overlays":
        ['DefaultToast'],
    "desktop_workflows::mixed_player_info_actions_follow_focus_and_reject_retired_sessions":
        ['DefaultPlayerPanels', 'DefaultInfo'],
    "sports_watch::mixed_game_check_routes_typed_answers_and_replaces_candidate_safely":
        ['DefaultActionToast', 'DefaultGameCheck'],
    "combined_playlists::mixed_missing_favorites_banner_renders_tsx_and_removes_or_falls_back":
        ['DefaultMissing'],
    "corrupt_library_recovery::corrupt_library_start_fresh_requires_confirmation_defaults_to_cancel_and_opens_wizard":
        ['DefaultRecovery', 'DefaultConfirmation'],
    # The two mixed_multiview_* controls probe tests skip on the stock bundle.
    "multiview_heard::multiview_exit_stays_available_beside_an_update_notice":
        ['DefaultMultiviewControls'],
    "multiview_heard::mixed_multiview_menu_routes_focus_sound_and_rejects_a_reused_tile_command":
        ['DefaultMultiviewMenu'],
    "multiview_heard::one_of_the_main_player_and_its_windows_is_heard_and_each_shows_it":
        ['DefaultPip'],
    "recordings::upcoming_guide_menu_and_search_open_the_same_airing_details":
        ['DefaultDescription'],
    "desktop_workflows::mixed_guide_header_ruler_and_empty_state_preserve_preview_grid_and_actions":
        ['DefaultGuideEmpty', 'DefaultGuideHeader', 'DefaultGuideRuler'],
    "vod_library::mixed_vod_detail_header_preserves_native_fallback_and_updates_in_mounted_tsx_lab_slot":
        ['DefaultMediaBrowse', 'DefaultMediaDetail'],
    "desktop_workflows::mixed_menus_playlist_menu_and_description_route_across_windows_and_preserve_geometry":
        ['DefaultMenu'],
    "play_bar_controls::mixed_play_bar_routes_transport_more_and_overlay_close":
        ['DefaultPlayBar'],
    "play_bar_controls::mixed_play_bar_header_shows_current_next_and_pause_without_duplicate_metadata":
        ['DefaultPlayBarHeader'],
    "desktop_workflows::navigation_rail_matches_rust_clicks_keys_and_selection_in_each_window":
        ['DefaultRailItem'],
    "desktop_workflows::mixed_recording_return_banner_preserves_native_list_and_player":
        ['DefaultRecordings'],
    "desktop_workflows::search_chrome_is_independent_across_desktop_windows_and_surface_reuse":
        ['DefaultSearchControls', 'DefaultSearchHint', 'DefaultSearchHistoryHeading', 'DefaultSearchResultsChrome', 'DefaultSearchTitle'],
    "desktop_workflows::search_rows_keep_native_styling_focus_and_presses_across_two_windows":
        ['DefaultSearchRow'],
    "sports_pl_hub::opening_league_requests_its_fixtures_and_failure_focuses_retry":
        ['DefaultSports', 'DefaultSportsBody', 'DefaultSportsPreview', 'DefaultSportsRail'],
    "desktop_workflows::mixed_settings_pages_route_other_and_cancel_vpn_import":
        ['renderDefaultSettingsRow', 'renderDefaultSettingsRows'],
}


def trace(source):
    # Change only the fixture. Production draws and benchmarks stay uninstrumented.
    roles = {role for names in CASES.values() for role in names}
    start, table = source.split("export const presentation = {")
    body, end = table.split("} satisfies DefaultPresentation")
    if sorted(s.strip() for s in body.split(",") if s.strip()) != sorted(roles) or len(roles) != 52:
        raise ValueError("Update the Default journey matrix for the public renderer list")
    return start + """
function trace<F extends (...args: any[]) => unknown>(name: string, draw: F): F {
  return ((...args: Parameters<F>) => {
    const result = draw(...args);
    if (result != null) console.log("DEFAULT_RENDER/" + name);
    return result;
  }) as F;
}
export const presentation = {
""" + "".join(f'  {name}: trace("{name}", {name}),\n' for name in sorted(roles)) + "} satisfies DefaultPresentation" + end


def verify(binary, bundle, mode, options):
    env = dict(os.environ, RUST_LOG="warn,js=info", PATINA_LAB_SLOTS="1", PATINA_MIXED_BUNDLE=str(bundle.resolve()))
    for case, names in CASES.items():
        result = subprocess.run(
            [sys.executable, "-B", SDK / "launch_view.py", "--headless", *options, "--", binary, "--exact", case,
             "--test-threads=1", "--nocapture"], env=env, stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT, text=True, timeout=150)
        seen = set(re.findall(r"^.*INFO +js\] DEFAULT_RENDER/(\w+)$", result.stdout, re.M))
        if (result.returncode or f"test {case} ... " not in result.stdout
                or "test result: ok. 1 passed; 0 failed; 0 ignored;" not in result.stdout
                or not seen.issuperset(names)):
            print(result.stdout, file=sys.stderr)
            raise SystemExit(f"Failed {case}, missing Default draws {set(names) - seen}")
        print(f"Default {mode} verified {case}", flush=True)


def main(binary, bundle):
    with tempfile.TemporaryDirectory() as scratch:
        root = Path(scratch)
        entry = root / "Plugin.tsx"
        entry.write_text(trace((EXAMPLE / entry.name).read_text()))
        package = root / "package"
        pin = subprocess.check_output(["bash", KIT / "pack.sh", entry, KIT / "patina-sdk",
                                       "local.default-test", package], text=True, timeout=120).strip()
        verify(binary, bundle, "plugin", ["--package", package, "--expect-sha256", pin, "--trust-local"])

        # Launch the ordinary single-bundle path too. Only instrument the bundled
        # entry so a direct SDK fallback cannot produce the evidence.
        host = root / "mixed"
        host.mkdir()
        for source in (SDK.parents[1] / "mixed").glob("*.ts*"):
            if source.is_file():
                shutil.copyfile(source, host / source.name)
        linked = host / "BundledDefault.ts"
        linked.write_text(trace(linked.read_text()))
        output = root / "desktop"
        subprocess.run([os.environ["NSH_CLI"], "build", host / "Lab.tsx", "-o", output],
                       check=True, timeout=120)
        verify(binary, output / "bundle.js", "bundled", ["--builtin"])


if __name__ == "__main__":
    main(*map(Path, sys.argv[1:]))
