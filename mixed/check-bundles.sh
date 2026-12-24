#!/usr/bin/env bash
# Run after run.sh, using the same compiled test binary.
set -euo pipefail
cd "$(dirname "$0")/.."
source mixed/env.sh
unset PATINA_LAB_SLOTS PATINA_NATIVE_PLAYER_INFO PATINA_NATIVE_CHANNEL_PREVIEW PATINA_NATIVE_SETTINGS
bin=$(snapshot_app_binary "$PWD/target/mixed/build.jsonl")
trap 'unlink "$bin"' EXIT
dir="$PWD/target/pilot-results"
mkdir -p "$dir"
settings=desktop_workflows::secondary_window_opens_settings_and_syncs_preferences_independently
channels=desktop_workflows::window_full_screen_resizing_and_display_scale_keep_the_stream_and_the_channel

# Copy TSX helper modules beside mutated Lab.tsx variants so relative imports resolve.
cp mixed/*.ts mixed/*.tsx "$dir/"

# Desktop PiP's native hover controls remain usable without the typed renderer.
pip_workflow=cov_mpv_pip_window::the_pip_windows_controls_follow_the_pointer
check_workflows "$bin" "$pip_workflow"
sed '/^[[:space:]]*renderPipControls={/d' mixed/Lab.tsx >"$dir/Lab-no-pip-controls.tsx"
"$cli" build "$dir/Lab-no-pip-controls.tsx" -o "$dir/no-pip-controls"
if PATINA_LAB_SLOTS=1 PATINA_MIXED_BUNDLE="$dir/no-pip-controls/bundle.js" \
    "$bin" --exact "$pip_workflow" >"$dir/no-pip-controls.log" 2>&1; then
    echo "Missing renderPipControls escaped mounted PiP verification" >&2
    exit 1
fi
grep -Fq "\`id:tsx-pip-controls >> id:pip-back\` showing never happened" "$dir/no-pip-controls.log"
# Use the strict Screens registry here. Only desktop artifact staging requires PiP.
PATINA_SCREENS_GATE_TEST=present PATINA_MIXED_BUNDLE="$dir/no-pip-controls/bundle.js" \
    "$bin" --exact "$pip_workflow"

# An older Screens bundle can still supply the renderer without advertising
# persistent badge support. Both the hover controls and badge stay native.
pip_badge=multiview_heard::one_of_the_main_player_and_its_windows_is_heard_and_each_shows_it
check_workflows "$bin" "$pip_badge"
sed '/^[[:space:]]*supportsPipSoundBadge={/d' mixed/Lab.tsx >"$dir/Lab-legacy-pip.tsx"
"$cli" build "$dir/Lab-legacy-pip.tsx" -o "$dir/legacy-pip"
PATINA_SCREENS_GATE_TEST=present PATINA_MIXED_BUNDLE="$dir/legacy-pip/bundle.js" \
    "$bin" --exact "$pip_workflow" "$pip_badge" --test-threads=1

# A badge which intercepts the pointer can still bubble hover to the overlay.
# The mounted pointer-props check must reject it.
grep -Fq 'pointerEvents: "none"' mixed/DefaultPip.tsx
sed 's/pointerEvents: "none"/pointerEvents: "auto"/' mixed/DefaultPip.tsx >"$dir/DefaultPip.tsx"
cp mixed/Lab.tsx "$dir/Lab-pip-intercepts.tsx"
"$cli" build "$dir/Lab-pip-intercepts.tsx" -o "$dir/pip-intercepts"
cp mixed/DefaultPip.tsx "$dir/"
if PATINA_LAB_SLOTS=1 PATINA_MIXED_BUNDLE="$dir/pip-intercepts/bundle.js" \
    "$bin" --exact "$pip_badge" >"$dir/pip-intercepts.log" 2>&1; then
    echo "An intercepting PiP badge escaped mounted pointer verification" >&2
    exit 1
fi
grep -Fq "PiP sound badge must be pointer-transparent" "$dir/pip-intercepts.log"

# 1. Layout tweak bundle (positive control: pagesWidth 230 -> 248, columnsGap 14 -> 12).
sed 's/pagesWidth: 230/pagesWidth: 248/;s/columnsGap: 14/columnsGap: 12/' mixed/DefaultTheme.ts >"$dir/DefaultTheme.ts"
grep -q 'pagesWidth: 248' "$dir/DefaultTheme.ts"
cp mixed/Lab.tsx "$dir/layout.tsx"
"$cli" build "$dir/layout.tsx" -o "$dir/layout"
PATINA_LAB_SLOTS=1 PATINA_MIXED_BUNDLE="$dir/layout/bundle.js" "$bin" --exact "$settings" "$channels" --test-threads=1
cp mixed/DefaultTheme.ts "$dir/DefaultTheme.ts"

# 2. Disconnected switch bundle (negative control: main window ignores resume_last_channel).
sed 's/SettingsBridge.send({/if (panel.surface === 0 \&\& _id === "row-general.resume_last_channel") return; SettingsBridge.send({/' mixed/Settings.tsx >"$dir/Settings.tsx"
grep -q 'row-general.resume_last_channel' "$dir/Settings.tsx"
"$cli" build "$dir/Lab.tsx" -o "$dir/broken"
cp mixed/Settings.tsx "$dir/"
if PATINA_LAB_SLOTS=1 PATINA_MIXED_BUNDLE="$dir/broken/bundle.js" "$bin" --exact "$settings" --nocapture >"$dir/broken.log" 2>&1; then
    echo "The disconnected switch escaped detection" >&2
    exit 1
fi
grep -F 'settings.json persists general.resume_last_channel never happened' "$dir/broken.log"

# 3. Production type checking must reject a missing Settings renderer. Also
# exercise the deliberate Rust fallback when renderSettings is omitted.
mkdir -p "$dir/required"
cp mixed/*.ts mixed/*.tsx mixed/tsconfig.json "$dir/required/"
sed '/^[[:space:]]*renderSettings={/d' mixed/Lab.tsx >"$dir/required/Lab.tsx"
if "$cli" check "$dir/required/Lab.tsx" >"$dir/missing-renderSettings.log" 2>&1; then
    echo "Missing renderSettings escaped bundle validation" >&2
    exit 1
fi
grep -Fq "Property 'renderSettings' is missing" "$dir/missing-renderSettings.log"
sed '/^[[:space:]]*renderSettings={/d' mixed/Lab.tsx >"$dir/fallback.tsx"
"$cli" build "$dir/fallback.tsx" -o "$dir/fallback"
fallback_settings=cov_settings_screen::menus_favorites_and_settings
check_workflows "$bin" "$fallback_settings"
if PATINA_LAB_SLOTS=1 PATINA_MIXED_BUNDLE="$dir/fallback/bundle.js" "$bin" --exact "$fallback_settings" \
    >"$dir/fallback-settings.log" 2>&1; then
    echo "Missing renderSettings escaped mounted Settings verification" >&2
    exit 1
fi
grep -Fq 'expected production mixed TSX Settings renderer' "$dir/fallback-settings.log"
# The same omitted bundle must still complete the explicitly native journey.
PATINA_NATIVE_SETTINGS=1 PATINA_LAB_SLOTS=1 PATINA_MIXED_BUNDLE="$dir/fallback/bundle.js" \
    "$bin" --exact "$fallback_settings"

# 4. Explicit stale/misrouted command probe bundle.
python3 mixed/probe.py "$dir/Settings.tsx"
"$cli" build "$dir/Lab.tsx" -o "$dir/probe"
cp mixed/Settings.tsx "$dir/"
PATINA_STALE_PROBE=1 PATINA_LAB_SLOTS=1 PATINA_MIXED_BUNDLE="$dir/probe/bundle.js" "$bin" --exact "$settings" \
    desktop_workflows::mixed_settings_pages_route_other_and_cancel_vpn_import --test-threads=1

# Native performance surfaces remain usable with both optional slots omitted.
sed '/guide={<NativeGuideGrid/d; /channels={<NativeChannelList/d' mixed/Lab.tsx >"$dir/no-native-slots.tsx"
"$cli" build "$dir/no-native-slots.tsx" -o "$dir/no-native-slots"
PATINA_LAB_SLOTS=1 PATINA_MIXED_BUNDLE="$dir/no-native-slots/bundle.js" "$bin" --exact "$settings" desktop_workflows::the_wheel_right_click_and_hover_never_tune_and_context_menus_target_their_rows --test-threads=1

# The same mounted journey requires the typed copy and the native omission fallback.
preview_workflow=touch_zap::channel_preview_copy_follows_swipe_and_list_lifetimes
check_workflows "$bin" "$preview_workflow"
sed '/^[[:space:]]*renderChannelPreview={/d' mixed/Lab.tsx >"$dir/no-channel-preview.tsx"
"$cli" build "$dir/no-channel-preview.tsx" -o "$dir/no-channel-preview"
if PATINA_LAB_SLOTS=1 PATINA_MIXED_BUNDLE="$dir/no-channel-preview/bundle.js" \
    "$bin" --exact "$preview_workflow" >"$dir/no-channel-preview.log" 2>&1; then
    echo "Missing renderChannelPreview escaped mounted preview verification" >&2
    exit 1
fi
grep -Fq 'id:swipe-preview >> id:tsx-channel-preview >> text:/Zap Channel 4$/` showing never happened' "$dir/no-channel-preview.log"
PATINA_NATIVE_CHANNEL_PREVIEW=1 PATINA_LAB_SLOTS=1 PATINA_MIXED_BUNDLE="$dir/no-channel-preview/bundle.js" \
    "$bin" --exact "$preview_workflow"
if env -u PATINA_LAB_SLOTS PATINA_MIXED_BUNDLE="$PWD/target/mixed/lab/bundle.js" \
    "$bin" --exact "$preview_workflow" >"$dir/false-native-channel-preview.log" 2>&1; then
    echo "Mounted channel preview passed as a native fallback" >&2
    exit 1
fi
grep -Fq "swipe preview renderer admission" "$dir/false-native-channel-preview.log"

# Search rows. The mounted journey needs the typed renderer, the native list
# survives without it (as in an older bundle), and a renderer that ignores the
# host's badge color fails the theme check.
search_rows=desktop_workflows::search_rows_keep_native_styling_focus_and_presses_across_two_windows
check_workflows "$bin" "$search_rows"
sed '/^[[:space:]]*renderSearchRow={/d' mixed/Lab.tsx >"$dir/no-search-row.tsx"
"$cli" build "$dir/no-search-row.tsx" -o "$dir/no-search-row"
if PATINA_LAB_SLOTS=1 PATINA_MIXED_BUNDLE="$dir/no-search-row/bundle.js" \
    "$bin" --exact "$search_rows" >"$dir/no-search-row.log" 2>&1; then
    echo "Missing renderSearchRow escaped mounted Search verification" >&2
    exit 1
fi
grep -Fq "search row renderer admission" "$dir/no-search-row.log"
PATINA_NATIVE_SEARCH_ROWS=1 PATINA_LAB_SLOTS=1 PATINA_MIXED_BUNDLE="$dir/no-search-row/bundle.js" \
    "$bin" --exact "$search_rows"
grep -Fq 'color: row.badgeColor' mixed/DefaultSearch.tsx
sed 's/color: row.badgeColor/color: row.detailColor/' mixed/DefaultSearch.tsx >"$dir/DefaultSearch.tsx"
cp mixed/Lab.tsx "$dir/dull-search-badge.tsx"
"$cli" build "$dir/dull-search-badge.tsx" -o "$dir/dull-search-badge"
cp mixed/DefaultSearch.tsx "$dir/"
if PATINA_LAB_SLOTS=1 PATINA_MIXED_BUNDLE="$dir/dull-search-badge/bundle.js" \
    "$bin" --exact "$search_rows" >"$dir/dull-search-badge.log" 2>&1; then
    echo "A badge without its window's accent escaped Search verification" >&2
    exit 1
fi
grep -Fq "live badge color in id:app-ui" "$dir/dull-search-badge.log"

# Legacy header callbacks did not render the schedule or the recording notice.
# Leave the callbacks mounted but fail if either is asked to render new sections.
sed -e '/supportsSportsSchedule=/d' -e '/supportsRecordingSections=/d' \
    -e 's/renderSports={sportsChrome}/renderSports={() => null}/' \
    -e 's/renderRecordings={recordingsChrome}/renderRecordings={() => null}/' \
    mixed/Lab.tsx >"$dir/legacy-sections.tsx"
"$cli" build "$dir/legacy-sections.tsx" -o "$dir/legacy-sections"
legacy_sections=(
    sports_pl_clubs::a_certified_empty_week_jumps_to_the_next_fixture_day
    recorder_startup::the_first_launch_after_upgrading_runs_nothing_scheduled_and_tells_the_viewer_once
)
check_workflows "$bin" "${legacy_sections[@]}"
env -u PATINA_LAB_SLOTS PATINA_MIXED_BUNDLE="$dir/legacy-sections/bundle.js" \
    "$bin" --test-threads=1 --exact "${legacy_sections[@]}"

# A schedule-only callback must never receive a Watch or consent question.
sed '/supportsSportsDialogs=/d' mixed/Lab.tsx >"$dir/schedule-only.tsx"
"$cli" build "$dir/schedule-only.tsx" -o "$dir/schedule-only"
native_questions=(
    sports_ui::fixture_browsing_starts_enabled_and_back_returns_to_setup
    sports_playback::late_join_watch_live_opens_full_screen_and_back_restores_the_game
)
check_workflows "$bin" "${native_questions[@]}"
env -u PATINA_LAB_SLOTS PATINA_MIXED_BUNDLE="$dir/schedule-only/bundle.js" \
    "$bin" --test-threads=1 --exact "${native_questions[@]}"

# Replay a captured TSX menu press after its tile's player slot has been reused.
# Use the native Sports hub to reach its context menu's Add to multiview.
python3 mixed/multiview_probe.py "$dir/Multiview.tsx"
sed '/renderSports={/d' mixed/Lab.tsx >"$dir/multiview-probe.tsx"
"$cli" build "$dir/multiview-probe.tsx" -o "$dir/multiview-probe"
multiview=(
    multiview_heard::mixed_multiview_menu_routes_focus_sound_and_rejects_a_reused_tile_command
    sports_watch::admission_pins::mixed_multiview_menu_hands_sound_to_a_sports_tile
)
check_workflows "$bin" "${multiview[@]}"
PATINA_LAB_SLOTS=1 PATINA_MULTIVIEW_PROBE=1 PATINA_MIXED_BUNDLE="$dir/multiview-probe/bundle.js" \
    "$bin" --exact "${multiview[@]}" --test-threads=1
cp mixed/Multiview.tsx "$dir/"

# The toolbar's rapid presses and captured tile commands use the real TSX transport.
mkdir -p "$dir/test-fixtures"
cp mixed/test-fixtures/MultiviewControlsProbe.tsx "$dir/test-fixtures/"
sed -e '1i\
import { multiviewControlsProbe } from "./test-fixtures/MultiviewControlsProbe";
' -e 's/renderMultiviewControls={MultiviewControls}/renderMultiviewControls={multiviewControlsProbe}/' \
    mixed/Lab.tsx >"$dir/multiview-controls-probe.tsx"
"$cli" build "$dir/multiview-controls-probe.tsx" -o "$dir/multiview-controls-probe"
controls_workflows=(
    multiview_heard::mixed_multiview_controls_reject_rapid_and_retired_actions
    multiview_heard::mixed_multiview_exit_survives_a_channel_label_refresh
    multiview_heard::multiview_exit_stays_available_beside_an_update_notice
)
check_workflows "$bin" "${controls_workflows[@]}"
PATINA_LAB_SLOTS=1 PATINA_MULTIVIEW_CONTROLS_PROBE=1 PATINA_SCREENS_GATE_TEST=present \
    PATINA_MIXED_BUNDLE="$dir/multiview-controls-probe/bundle.js" \
    "$bin" --exact "${controls_workflows[@]}" --test-threads=1

# A mounted choice outside the scroll viewport is unusable by keyboard.
sed 's/node.reveal({ vertical, animated: false });/\/\/ Deliberately omit scrolling./' \
    mixed/SettingsPageView.tsx >"$dir/SettingsPageView.tsx"
grep -q 'Deliberately omit scrolling' "$dir/SettingsPageView.tsx"
"$cli" build "$dir/Lab.tsx" -o "$dir/no-reveal"
appearance=desktop_workflows::mixed_appearance_distinguishes_focused_and_saved_colors_across_windows
if PATINA_LAB_SLOTS=1 PATINA_MIXED_BUNDLE="$dir/no-reveal/bundle.js" "$bin" --exact "$appearance" --nocapture >"$dir/no-reveal.log" 2>&1; then
    echo "Missing keyboard reveal escaped detection" >&2
    exit 1
fi
grep -F 'last accent visible after keyboard navigation never happened' "$dir/no-reveal.log"

# Exercise the TSX Sports settings against the complete native hub.
# The pilot hub only renders a subset of the native fixture states.
cp mixed/SettingsPageView.tsx "$dir/"
sed '/^[[:space:]]*renderSports={/d' mixed/Lab.tsx >"$dir/native-hub.tsx"
"$cli" build "$dir/native-hub.tsx" -o "$dir/native-hub"
sports=sports_ui::sports_master_setting_defaults_off_and_updates_the_live_rail
"$bin" --list --exact "$sports" | grep -Fx "$sports: test"
PATINA_MIXED_BUNDLE="$dir/native-hub/bundle.js" "$bin" --exact "$sports"

# Inserting Keyboard must preserve the identity of later tabs.
sed 's/key={(p: Item) => p.id}/key={(p: Item) => p.action}/' \
    mixed/SettingsPageView.tsx >"$dir/SettingsPageView.tsx"
grep -Fq 'key={(p: Item) => p.action}' "$dir/SettingsPageView.tsx"
"$cli" build "$dir/Lab.tsx" -o "$dir/unstable-tabs"
keyboard=keyboard_remote_settings::a_keyboard_attached_to_a_tablet_shows_keyboard_settings_at_once
if PATINA_LAB_SLOTS=1 PATINA_MIXED_BUNDLE="$dir/unstable-tabs/bundle.js" "$bin" --exact "$keyboard" --nocapture >"$dir/unstable-tabs.log" 2>&1; then
    echo "Unstable tab identity escaped detection" >&2
    exit 1
fi
grep -F "assertion \`left == right\` failed" "$dir/unstable-tabs.log"

# A long press and the More button cannot substitute for desktop right-click.
cp mixed/SettingsPageView.tsx "$dir/"
grep -Fq 'onContextMenu={hold}' mixed/DefaultSettings.tsx
sed '/onContextMenu={hold}/d' mixed/DefaultSettings.tsx >"$dir/DefaultSettings.tsx"
"$cli" build "$dir/Lab.tsx" -o "$dir/no-context"
playlist=desktop_workflows::settings_secondary_click_opens_playlist_actions_without_toggling_visibility
if PATINA_LAB_SLOTS=1 PATINA_MIXED_BUNDLE="$dir/no-context/bundle.js" "$bin" --exact "$playlist" --nocapture >"$dir/no-context.log" 2>&1; then
    echo "Missing playlist context action escaped detection" >&2
    exit 1
fi
grep -Fq 'playlist-menu-panel' "$dir/no-context.log"

# The two hardware confirmation paths must reach the mounted TSX draft.
cp mixed/DefaultSettings.tsx "$dir/"
sed 's/^      onCommit(true);/      \/\/ Dropped hardware request./' mixed/TextEditor.tsx >"$dir/TextEditor.tsx"
grep -q 'Dropped hardware request' "$dir/TextEditor.tsx"
"$cli" build "$dir/Lab.tsx" -o "$dir/no-submit"
if PATINA_LAB_SLOTS=1 PATINA_MIXED_BUNDLE="$dir/no-submit/bundle.js" "$bin" --exact \
    cov_settings_screen::mixed_text_editor_hardware_ok_commits_live_draft_across_focus_keyboard_and_remote \
    cov_settings_screen::mixed_text_editor_remote_ok_commits_live_draft_without_stale_submission \
    --test-threads=1 >"$dir/no-submit.log" 2>&1; then
    echo "Dropped keyboard/remote request escaped detection" >&2
    exit 1
fi
test "$(grep -Fc 'id:tsx-settings >> id:settings-editor` gone never happened' "$dir/no-submit.log")" = 2

# A dim tab can still explain why its settings are unavailable. Render all
# tabs with that visual state while keeping their real action identities.
cp mixed/TextEditor.tsx "$dir/"
sed 's/const { read, sender, probeSlot } = props;/const { sender, probeSlot } = props; const read = () => ({ ...props.read(), pages: props.read().pages.map(p => ({...p, disabled: true})) });/' \
    mixed/SettingsPageView.tsx >"$dir/SettingsPageView.tsx"
grep -Fq 'disabled: true' "$dir/SettingsPageView.tsx"
"$cli" build "$dir/Lab.tsx" -o "$dir/dim-tabs"
PATINA_LAB_SLOTS=1 PATINA_MIXED_BUNDLE="$dir/dim-tabs/bundle.js" "$bin" --exact \
    desktop_workflows::mixed_settings_pages_route_other_and_cancel_vpn_import

# Removing a migrated library slot must fail its mounted Lab and mobile
# workflows at the TSX control. Keep the other slots intact in each control.
library_dir="$dir/library-slots"
mkdir -p "$library_dir/ios" "$library_dir/android"
cp mixed/*.ts mixed/*.tsx mixed/tsconfig.json "$library_dir/"
cp mixed/ios/Screens.tsx "$library_dir/ios/"
cp mixed/android/Screens.tsx "$library_dir/android/"
library_fallbacks=()
while IFS='|' read -r slot workflow selector; do
    library_fallbacks+=("$workflow")
    sed "/^[[:space:]]*$slot={/d" mixed/Lab.tsx >"$library_dir/Lab.tsx"
    sed -E \
        -e "/^[[:space:]]*$slot=\{\$/,/^[[:space:]]*\}\$/d" \
        -e "/^[[:space:]]*$slot=\{.+\}$/d" \
        mixed/MobileScreens.tsx >"$library_dir/MobileScreens.tsx"
    entries=(Lab.tsx ios/Screens.tsx)
    if [[ "$slot" == renderBackup || "$slot" == renderWizard || "$slot" == renderGuideRepair ||
          "$slot" == renderPlaylists || "$slot" == renderPlaylistsModal ]]; then
        entries+=(android/Screens.tsx)
    fi
    for entry in "${entries[@]}"; do
        label=${entry%.tsx}
        omitted="$library_dir/no-$slot-${label//\//-}"
        "$cli" build "$library_dir/$entry" -o "$omitted"
        if PATINA_LAB_SLOTS=1 PATINA_MIXED_BUNDLE="$omitted/bundle.js" \
            "$bin" --exact "$workflow" >"$omitted.log" 2>&1; then
            echo "Missing $slot escaped $entry mounted workflow verification" >&2
            exit 1
        fi
        grep -Fq "\`$selector\` showing never happened" "$omitted.log"
    done
done <<'LIBRARY_SLOTS'
renderBackup|backup_restore::backup_export_cancel_restore_and_restart_preserve_personalized_library|id:tsx-backup >> id:restore-review >> id:backup-schedule
renderPlaylists|desktop_workflows::mixed_playlists_header_mounts_acts_and_fences_when_covered_by_sheet|id:tsx-playlists >> id:playlists-pilot-header
renderPlaylistsModal|desktop_workflows::mixed_playlists_header_mounts_acts_and_fences_when_covered_by_sheet|id:tsx-playlists >> id:playlists-pilot-header
renderWizard|desktop_workflows::wizard_entry_add_back_and_cancellation|id:tsx-wizard >> id:wizard-welcome
renderGuideRepair|foundation_repair::inspected_candidate_applies_verifies_and_undoes_during_uninterrupted_viewer_playback|id:guide-repair-screen >> id:tsx-guide-repair >> id:guide-repair-pilot-panel
renderGuideInspect|foundation_inspection::mixed_guide_inspect_renders_tsx_info_navigation_covered_and_remount|id:guide-inspection-screen >> id:tsx-guide-inspect >> id:guide-inspect-title
guideSources|foundation_inspection::mixed_guide_sources_renders_tsx_header_actions_modal_cover_and_dismissal|id:app-ui >> id:guide-sources-screen >> id:tsx-guide-sources >> id:guide-sources-title
guideSourcesModal|foundation_inspection::mixed_guide_sources_renders_tsx_header_actions_modal_cover_and_dismissal|id:app-ui >> id:guide-sources-screen >> id:tsx-guide-sources >> id:guide-sources-title
LIBRARY_SLOTS

# Use the shared startup contract, which excludes desktop-only packaging bindings.
# Boot the real entries, then remove each binding in isolation.
gate_dir="$dir/screens-gate"
mkdir -p "$gate_dir"/{ios,android,test-fixtures}
cp mixed/*.ts mixed/*.tsx mixed/tsconfig.json "$gate_dir/"
cp mixed/ios/Screens.tsx "$gate_dir/ios/"
cp mixed/android/Screens.tsx "$gate_dir/android/"
cp mixed/test-fixtures/PlaylistsGateProbe.tsx "$gate_dir/test-fixtures/"
gate_workflow=desktop_workflows::mixed_playlists_header_mounts_acts_and_fences_when_covered_by_sheet
strict_vod_desktop=vod_library::mixed_vod_detail_header_preserves_native_fallback_and_updates_in_mounted_tsx_lab_slot
strict_vod_tablet=vod_library::tablet_vod_browse_survives_resize_and_opens_details
check_workflows "$bin" "$gate_workflow" "$strict_vod_desktop" "$strict_vod_tablet"
required=$(python3 -c 'from mixed.desktop_artifact import SHARED_SCREENS_RENDERERS; print("\n".join(prop for prop, _ in SHARED_SCREENS_RENDERERS))')
all_missing=$(paste -sd "|" - <<<"$required")
all_missing=${all_missing//|/, }

# A payload that keeps only renderSettings (all shared Screens renderers omitted)
# must report every missing Screens binding in the Screens host.
settings_workflow=desktop_workflows::mixed_settings_reopen_after_cancel_and_save
check_workflows "$bin" "$gate_workflow" "$settings_workflow"
cp mixed/Lab.tsx "$gate_dir/missing-all-screens.tsx"
while IFS= read -r slot; do
    sed "/^[[:space:]]*$slot={/d" "$gate_dir/missing-all-screens.tsx" >"$gate_dir/missing-all-screens.tmp"
    mv "$gate_dir/missing-all-screens.tmp" "$gate_dir/missing-all-screens.tsx"
done <<<"$required"
"$cli" build "$gate_dir/missing-all-screens.tsx" -o "$gate_dir/missing-all-screens"
env -u PATINA_SCREENS_GATE_TEST -u IPTV_TEST_PLATFORM PATINA_MIXED_BUNDLE="$gate_dir/missing-all-screens/bundle.js" \
    "$bin" --exact "$settings_workflow"
PATINA_SCREENS_GATE_TEST="missing:$all_missing" PATINA_MIXED_BUNDLE="$gate_dir/missing-all-screens/bundle.js" \
    "$bin" --exact "$gate_workflow"

for platform in desktop ipad android; do
    entry=Lab.tsx
    source=Lab.tsx
    device_env=(env -u IPTV_TEST_PLATFORM)
    if [ "$platform" = ipad ]; then
        entry=ios/Screens.tsx
        source=MobileScreens.tsx
        device_env+=(IPTV_TEST_PLATFORM=ipad)
    elif [ "$platform" = android ]; then
        entry=android/Screens.tsx
        source=MobileScreens.tsx
        device_env+=(IPTV_TEST_PLATFORM=android)
    fi
    "$cli" build "$gate_dir/$entry" -o "$gate_dir/$platform-bundle"
    "${device_env[@]}" PATINA_SCREENS_GATE_TEST=present \
        PATINA_MIXED_BUNDLE="$gate_dir/$platform-bundle/bundle.js" "$bin" --exact "$gate_workflow"
    vod_workflow="$strict_vod_desktop"
    if [ "$platform" != desktop ]; then
        vod_workflow="$strict_vod_tablet"
    fi
    "${device_env[@]}" IPTV_TEST_DEVICE_SIGNALS=1 PATINA_SCREENS_GATE_TEST=present PATINA_LAB_SLOTS=1 \
        PATINA_MIXED_BUNDLE="$gate_dir/$platform-bundle/bundle.js" "$bin" --exact "$vod_workflow"
    while IFS= read -r slot; do
        if [ "$slot" = renderSettings ] && [ "$source" = MobileScreens.tsx ]; then
            sed '/^        renderSettings={/,/^        }$/d' "mixed/$source" >"$gate_dir/$source"
        else
            sed "/^[[:space:]]*$slot={/d" "mixed/$source" >"$gate_dir/$source"
        fi
        omitted="$gate_dir/$platform-no-$slot"
        "$cli" build "$gate_dir/$entry" -o "$omitted"
        "${device_env[@]}" PATINA_SCREENS_GATE_TEST="missing:$slot" \
            PATINA_MIXED_BUNDLE="$omitted/bundle.js" "$bin" --exact "$gate_workflow"
    done <<<"renderSettings"$'\n'"$required"

    # Keep the open actions sheet usable when either live callback is removed.
    sed -e '1i\
import { playlistsGateProbe } from "./test-fixtures/PlaylistsGateProbe";
' -e '/mount(() => {/a\
    const playlistsProbe = playlistsGateProbe();
' -e 's/{playlistsHeaderChrome}/{playlistsProbe.header()}/; s/{playlistsModalChrome}/{playlistsProbe.modal()}/' \
        "mixed/$source" >"$gate_dir/$source"
    "$cli" build "$gate_dir/$entry" -o "$gate_dir/$platform-drop"
    for drop in drop-header drop-modal; do
        "${device_env[@]}" PATINA_SCREENS_GATE_TEST="$drop" \
            PATINA_MIXED_BUNDLE="$gate_dir/$platform-drop/bundle.js" "$bin" --exact "$gate_workflow"
    done
    cp "mixed/$source" "$gate_dir/"
done

# Updates is optional; a peer without its slot still opens the native card.
sed '/^[[:space:]]*peerUpdates={/d' mixed/Lab.tsx >"$gate_dir/Lab.tsx"
"$cli" build "$gate_dir/Lab.tsx" -o "$gate_dir/no-peer-updates"
env -u IPTV_TEST_PLATFORM PATINA_SCREENS_GATE_TEST=present PATINA_UPDATES_MISSING_PEER=1 \
    PATINA_MIXED_BUNDLE="$gate_dir/no-peer-updates/bundle.js" "$bin" --exact \
    app_updates::mounted_updates_uses_native_fallback_when_peer_slot_is_absent

# Keep the retired window's actual typed command in JS after its view is gone.
# The normal Lab and mobile bundles never import this fixture.
peer_library_dir="$dir/peer-library"
mkdir -p "$peer_library_dir/test-fixtures"
cp mixed/*.ts mixed/*.tsx mixed/tsconfig.json "$peer_library_dir/"
cp mixed/test-fixtures/PeerLibraryProbe.tsx "$peer_library_dir/test-fixtures/"
sed -e '/^import { nativeModule }/a\
import { peerLibraryProbes } from "./test-fixtures/PeerLibraryProbe";
' -e '/^mount(() => {/a\
  const peerLibrary = peerLibraryProbes();
' -e 's/{renderBackup}/{peerLibrary.backup}/; s/{renderWizard}/{peerLibrary.wizard}/' \
    mixed/Lab.tsx >"$peer_library_dir/Lab.tsx"
"$cli" build "$peer_library_dir/Lab.tsx" -o "$peer_library_dir/bundle"
PATINA_LAB_SLOTS=1 PATINA_PEER_LIBRARY_REPLAY=1 PATINA_MIXED_BUNDLE="$peer_library_dir/bundle/bundle.js" \
    "$bin" --exact desktop_workflows::peer_wizard_renderer_is_window_local_and_rejects_a_retired_mount \
    desktop_workflows::peer_backup_renderer_is_window_local_and_rejects_a_retired_mount --test-threads=1

# Replay a captured confirmation after Cancel or surface reuse, and Return during confirmation.
recordings_probe="$dir/recordings-confirm-probe"
mkdir -p "$recordings_probe/test-fixtures"
cp mixed/*.ts mixed/*.tsx mixed/tsconfig.json "$recordings_probe/"
cp mixed/test-fixtures/RecordingsConfirmProbe.tsx "$recordings_probe/test-fixtures/"
sed -e 's|import { recordingsChrome } from "./Recordings";|import { recordingsConfirmProbe } from "./test-fixtures/RecordingsConfirmProbe";|' \
    -e '/^mount(() => {/a\
  const recordingsChrome = recordingsConfirmProbe();
' mixed/Lab.tsx >"$recordings_probe/Lab.tsx"
"$cli" build "$recordings_probe/Lab.tsx" -o "$recordings_probe/bundle"
recordings_peers=(
    desktop_workflows::recordings_controls_follow_the_reused_surface_and_close_only_their_own_window_panel
    desktop_workflows::mixed_recording_return_banner_preserves_native_list_and_player
    desktop_workflows::recordings_replacement_window_rejects_the_retired_confirmation
)
check_workflows "$bin" "${recordings_peers[@]}"
PATINA_LAB_SLOTS=1 PATINA_RECORDINGS_REPLAY=1 PATINA_MIXED_BUNDLE="$recordings_probe/bundle/bundle.js" \
    "$bin" --exact --test-threads=1 "${recordings_peers[@]}"

# The mobile entry is also valid with its optional library slots omitted.
# The four-window inspection journey also proves that Settings is native in
# peer windows, despite the mobile renderer being mounted in the main window.
peer_inspection=foundation_inspection::guide_inspect_composition_is_window_local_and_survives_surface_reuse
check_workflows "$bin" "$peer_inspection" "${library_fallbacks[@]}"
sed -E '/^[[:space:]]*(guideSources|guideSourcesModal)=\{$/,/^[[:space:]]*\}$/d; /render(Backup|GuideInspect|GuideRepair|Playlists|PlaylistsModal|Wizard)=/d' \
    mixed/MobileScreens.tsx >"$library_dir/MobileScreens.tsx"
for platform in ios android; do
    fallback="$library_dir/native-library-$platform"
    "$cli" build "$library_dir/$platform/Screens.tsx" -o "$fallback"
    env -u PATINA_LAB_SLOTS PATINA_MIXED_BUNDLE="$fallback/bundle.js" \
        "$bin" --exact "${library_fallbacks[@]}" "$peer_inspection" --test-threads=1
done

# Disprove the primary-surface capability with a mounted renderer that would
# claim peer Settings. Observe whether the native peer tab mounts.
cp "$library_dir/MobileScreens.tsx" "$library_dir/MobileScreens.native.tsx"
sed 's/primarySettingsOnly={true}/primarySettingsOnly={false}/' "$library_dir/MobileScreens.native.tsx" >"$library_dir/MobileScreens.tsx"
grep -Fq 'primarySettingsOnly={false}' "$library_dir/MobileScreens.tsx"
for platform in ios android; do
    bad="$library_dir/peer-settings-$platform"
    "$cli" build "$library_dir/$platform/Screens.tsx" -o "$bad"
    if env -u PATINA_LAB_SLOTS PATINA_MIXED_BUNDLE="$bad/bundle.js" \
        "$bin" --exact "$peer_inspection" >"$bad.log" 2>&1; then
        echo "Missing primary Settings capability escaped $platform mounted peer verification" >&2
        exit 1
    fi
    grep -Fq "\`id:auxiliary-player-1 >> id:settings-content >> role:tab[Playlists]\` showing never happened" "$bad.log"
done

# Both mobile wrappers must detect omitted editor and Sports chrome.
# Reuse each omitted bundle to exercise the corresponding native controls.
editor_dir="$dir/editor-slots"
mkdir -p "$editor_dir/ios" "$editor_dir/android"
cp mixed/*.ts mixed/*.tsx mixed/tsconfig.json "$editor_dir/"
cp mixed/ios/Screens.tsx "$editor_dir/ios/"
cp mixed/android/Screens.tsx "$editor_dir/android/"
while IFS='|' read -r slot workflow selector; do
    sed "/^[[:space:]]*$slot={/d" \
        mixed/MobileScreens.tsx >"$editor_dir/MobileScreens.tsx"
    for platform in ipad android; do
        entry=ios/Screens.tsx
        if [ "$platform" = android ]; then entry=android/Screens.tsx; fi
        omitted="$editor_dir/no-$slot-$platform"
        "$cli" build "$editor_dir/$entry" -o "$omitted"
        if IPTV_TEST_PLATFORM="$platform" IPTV_TEST_DEVICE_SIGNALS=1 \
            PATINA_LAB_SLOTS=1 PATINA_MIXED_BUNDLE="$omitted/bundle.js" \
            "$bin" --exact "$workflow" >"$omitted.log" 2>&1; then
            echo "Missing $slot escaped $platform mounted workflow verification" >&2
            exit 1
        fi
        grep -Fq "\`$selector\` showing never happened" "$omitted.log"
        env -u PATINA_LAB_SLOTS IPTV_TEST_PLATFORM="$platform" IPTV_TEST_DEVICE_SIGNALS=1 \
            PATINA_MIXED_BUNDLE="$omitted/bundle.js" "$bin" --exact "$workflow"
    done
done <<'MOBILE_CHROME'
renderGuideAssignActions|cov_sources_assign::choosing_a_channels_guide_data|id:tsx-guide-assign-actions >> role:option[Showing every guide channel]
renderChannelPickerActions|multiview_menu::changing_picker_group_or_query_reveals_selection_after_touch_scrolling|id:tsx-channel-picker-actions >> role:button[Clear]
renderCustomGroups|personalization_groups::custom_groups_filter_select_copy_move_rename_delete_and_restore_focus|id:custom-groups-screen >> id:tsx-custom-groups >> role:button[New group]
renderRemoteEditor|keyboard_remote_settings::a_keyboard_attached_to_a_tablet_shows_keyboard_settings_at_once|id:tsx-remote-editor
renderSports|sports_watch::mixed_sports_renders_events_and_routes_score_visibility|id:tsx-sports >> id:sports-header
MOBILE_CHROME

# Check the actual confirmation in both intact mobile Screens entries.
recordings_workflow=recordings::tablet_lists_cancels_and_deletes_scheduled_jobs_without_editing_them
check_workflows "$bin" "$recordings_workflow"
IPTV_TEST_PLATFORM=ipad IPTV_TEST_DEVICE_SIGNALS=1 PATINA_LAB_SLOTS=1 PATINA_SCREENS_GATE_TEST=present \
    PATINA_MIXED_BUNDLE="$PWD/target/mixed/mobile/bundle.js" "$bin" --exact "$recordings_workflow"
IPTV_TEST_PLATFORM=android IPTV_TEST_DEVICE_SIGNALS=1 PATINA_LAB_SLOTS=1 PATINA_SCREENS_GATE_TEST=present \
    PATINA_MIXED_BUNDLE="$PWD/target/mixed/android/bundle.js" "$bin" --exact "$recordings_workflow"

# Exercise the native fallback in the permissive headless registry. The strict
# Screens startup loop above rejects absent mandatory renderers.

# Dropping a typed renderer must select the complete native implementation.
# Use the same bundle for the failed TSX selector and the native journey.
tablet_vod=vod_library::tablet_vod_browse_survives_resize_and_opens_details
check_workflows "$bin" "$tablet_vod"
while IFS='|' read -r slot workflow selector; do
    check_workflows "$bin" "$workflow"
    sed "/^[[:space:]]*$slot={/d" mixed/MobileScreens.tsx >"$editor_dir/MobileScreens.tsx"
    for platform in ipad android; do
        entry=ios/Screens.tsx
        if [ "$platform" = android ]; then entry=android/Screens.tsx; fi
        omitted="$editor_dir/no-$slot-$platform"
        "$cli" build "$editor_dir/$entry" -o "$omitted"
        if IPTV_TEST_PLATFORM="$platform" IPTV_TEST_DEVICE_SIGNALS=1 \
            PATINA_LAB_SLOTS=1 PATINA_MIXED_BUNDLE="$omitted/bundle.js" \
            "$bin" --exact "$workflow" >"$omitted.log" 2>&1; then
            echo "Missing $slot escaped $platform mounted workflow verification" >&2
            exit 1
        fi
        grep -Fq "\`$selector\` showing never happened" "$omitted.log"
        env -u PATINA_LAB_SLOTS IPTV_TEST_PLATFORM="$platform" IPTV_TEST_DEVICE_SIGNALS=1 \
            PATINA_MIXED_BUNDLE="$omitted/bundle.js" "$bin" --exact "$workflow"
        if [ "$slot" = renderVodBrowse ]; then
            IPTV_TEST_PLATFORM="$platform" IPTV_TEST_DEVICE_SIGNALS=1 \
                PATINA_LAB_SLOTS=1 PATINA_VOD_BROWSE_NATIVE=1 PATINA_MIXED_BUNDLE="$omitted/bundle.js" \
                "$bin" --exact "$tablet_vod"
        fi
    done
done <<'RENDERERS'
renderRecordings|recordings::tablet_lists_cancels_and_deletes_scheduled_jobs_without_editing_them|id:tsx-recordings >> id:recording-delete-confirmation
renderGuideInspect|foundation_inspection::mixed_guide_inspect_renders_tsx_info_navigation_covered_and_remount|id:guide-inspection-screen >> id:tsx-guide-inspect >> id:guide-inspect-title
renderMissingFavoritesBanner|combined_playlists::mixed_missing_favorites_banner_renders_tsx_and_removes_or_falls_back|id:tsx-missing-favorites-banner >> id:missing-favorites-banner
renderPlayerStatus|play_bar_controls::mixed_mobile_player_status_mounts_fences_and_falls_back|id:tsx-player-status >> id:player-retry
renderSearchControls|search_history::search_clear_cancels_a_replacement_with_the_mounted_renderer|id:search-screen >> id:tsx-search-clear
renderVodBrowse|vod_library::sports_stays_on_both_catalog_rails_and_right_reopens_it_from_live_tv|id:tsx-vod-browse-nav
RENDERERS

# Use the same tablet journey to prove each navigation slot is exercised.
navigation=tablet_journey::tablet_welcome_rail_and_menu_route_through_the_primary_surface
playlist_navigation=combined_playlists::guide_playlist_checkbox_keeps_a_second_press_during_the_first_save
while IFS='|' read -r slot workflow control; do
    sed "/^[[:space:]]*$slot={/d" mixed/MobileScreens.tsx >"$editor_dir/MobileScreens.tsx"
    omitted="$editor_dir/no-navigation-$slot"
    "$cli" build "$editor_dir/ios/Screens.tsx" -o "$omitted"
    if IPTV_TEST_PLATFORM=ipad PATINA_LAB_SLOTS=1 PATINA_MIXED_BUNDLE="$omitted/bundle.js" \
        "$bin" --exact "$workflow" >"$omitted.log" 2>&1; then
        echo "Missing $slot escaped mounted mobile navigation verification" >&2
        exit 1
    fi
    grep -Fq "\`$control\` showing never happened" "$omitted.log"
done <<NAVIGATION_SLOTS
rail|$navigation|id:navigation-rail >> id:tsx-navigation-rail >> role:tab[Search]
renderMenu|$navigation|id:menu-panel >> id:tsx-menu >> text:Add to favorites
renderPlaylistMenu|$playlist_navigation|id:menu-panel >> id:tsx-playlist-menu >> role:checkbox[Alpha]
NAVIGATION_SLOTS

# Playback slots have native fallbacks. Both mobile wrappers must mount the
# scoped controls and toast. Omitting each slot must fail its mixed selector.
playback_dir="$dir/playback-slots"
mkdir -p "$playback_dir/ios" "$playback_dir/android"
cp mixed/*.ts mixed/*.tsx mixed/tsconfig.json "$playback_dir/"
cp mixed/ios/Screens.tsx "$playback_dir/ios/"
cp mixed/android/Screens.tsx "$playback_dir/android/"
workflow=play_bar_controls::mixed_mobile_playback_controls_keep_the_native_player_and_overlays
for platform in ipad android; do
    entry=ios/Screens.tsx
    if [ "$platform" = android ]; then entry=android/Screens.tsx; fi
    for slot in playBar playerPanel toast; do
        sed "/^[[:space:]]*$slot={/d" mixed/MobileScreens.tsx >"$playback_dir/MobileScreens.tsx"
        omitted="$playback_dir/no-$slot-$platform"
        "$cli" build "$playback_dir/$entry" -o "$omitted"
        if IPTV_TEST_PLATFORM="$platform" IPTV_TEST_DEVICE_SIGNALS=1 \
            PATINA_LAB_SLOTS=1 PATINA_MIXED_BUNDLE="$omitted/bundle.js" \
            "$bin" --exact "$workflow" >"$omitted.log" 2>&1; then
            echo "Missing $slot escaped $platform mounted workflow verification" >&2
            exit 1
        fi
        selector='id:tsx-play-bar >> id:play-bar-play-pause'
        if [ "$slot" = playerPanel ]; then selector='id:tsx-player-panel >> role:button[More controls]'; fi
        if [ "$slot" = toast ]; then selector='id:tsx-toast-host >> id:tsx-toast >> text:9'; fi
        grep -Fq "\`$selector\` showing never happened" "$omitted.log"
    done
    sed '/^[[:space:]]*renderPlayerInfo={/d' mixed/MobileScreens.tsx >"$playback_dir/MobileScreens.tsx"
    omitted="$playback_dir/no-renderPlayerInfo-$platform"
    "$cli" build "$playback_dir/$entry" -o "$omitted"
    if IPTV_TEST_PLATFORM="$platform" IPTV_TEST_DEVICE_SIGNALS=1 \
        PATINA_LAB_SLOTS=1 PATINA_MIXED_BUNDLE="$omitted/bundle.js" \
        "$bin" --exact "$workflow" >"$omitted.log" 2>&1; then
        echo "Missing renderPlayerInfo escaped $platform mounted workflow verification" >&2
        exit 1
    fi
    grep -Fq "\`id:tsx-player-info-header\` showing never happened" "$omitted.log"
    IPTV_TEST_PLATFORM="$platform" IPTV_TEST_DEVICE_SIGNALS=1 PATINA_NATIVE_PLAYER_INFO=1 \
        PATINA_LAB_SLOTS=1 PATINA_MIXED_BUNDLE="$omitted/bundle.js" "$bin" --exact "$workflow"
    # A full bundle with the lab expectation cleared is not a native
    # fallback. Require the explicit renderer-absence assertion to reject it.
    full="$PWD/target/mixed/mobile/bundle.js"
    if [ "$platform" = android ]; then full="$PWD/target/mixed/android/bundle.js"; fi
    if env -u PATINA_LAB_SLOTS IPTV_TEST_PLATFORM="$platform" IPTV_TEST_DEVICE_SIGNALS=1 \
        PATINA_MIXED_BUNDLE="$full" "$bin" --exact "$workflow" >"$playback_dir/false-native-$platform.log" 2>&1; then
        echo "Mounted TSX passed as native fallback on $platform" >&2
        exit 1
    fi
    grep -Fq 'native fallback must not mount TSX play bar' "$playback_dir/false-native-$platform.log"
    sed '/^[[:space:]]*playBar={/d; /^[[:space:]]*playerPanel={/d; /^[[:space:]]*renderPlayerInfo={/d; /^[[:space:]]*toast={/d' mixed/MobileScreens.tsx >"$playback_dir/MobileScreens.tsx"
    omitted="$playback_dir/native-$platform"
    "$cli" build "$playback_dir/$entry" -o "$omitted"
    env -u PATINA_LAB_SLOTS IPTV_TEST_PLATFORM="$platform" IPTV_TEST_DEVICE_SIGNALS=1 \
        PATINA_MIXED_BUNDLE="$omitted/bundle.js" "$bin" --exact "$workflow"
done

# The original Play Bar action slot works without the optional display renderer.
play_header_dir=$(mktemp -d "$PWD/target/mixed/play-header.XXXXXX")
cp mixed/*.ts mixed/*.tsx mixed/tsconfig.json "$play_header_dir/"
sed '/^[[:space:]]*renderPlayBarHeader={/d' mixed/Lab.tsx >"$play_header_dir/Lab.tsx"
"$cli" build "$play_header_dir/Lab.tsx" -o "$play_header_dir/bundle"
PATINA_LAB_SLOTS=1 PATINA_PLAY_HEADER_MISSING=1 PATINA_MIXED_BUNDLE="$play_header_dir/bundle/bundle.js" \
    "$bin" --exact play_bar_controls::mixed_play_bar_header_shows_current_next_and_pause_without_duplicate_metadata

# The mobile bundle still routes Welcome and typed Search with native navigation.
sed -E '/^[[:space:]]*(rail|renderMenu|renderPlaylistMenu)=\{/d' mixed/MobileScreens.tsx >"$editor_dir/MobileScreens.tsx"
for platform in ipad android; do
    entry=ios/Screens.tsx
    if [ "$platform" = android ]; then entry=android/Screens.tsx; fi
    fallback="$editor_dir/native-navigation-$platform"
    "$cli" build "$editor_dir/$entry" -o "$fallback"
    env -u PATINA_LAB_SLOTS IPTV_TEST_PLATFORM="$platform" \
        PATINA_MIXED_BUNDLE="$fallback/bundle.js" "$bin" --exact --test-threads=1 "$navigation" "$playlist_navigation"
done

# Exercise the remaining reachable mobile slots through their native entry points.
tablet_navigation=tablet_journey::touch_alone_plays_a_channel_and_a_past_program_and_returns
favorites=cov_settings_screen::favorites_bulk_removal_keeps_other_lists
organization=personalization_groups::guide_group_controls_and_channel_visibility_work_without_a_pin
sync=device_sync::a_pasted_text_that_is_no_code_says_so_and_closing_returns_to_the_welcome_page
check_workflows "$bin" "$tablet_navigation" "$favorites" "$organization" "$sync"
while IFS='|' read -r slot workflow selector; do
    sed "/^[[:space:]]*$slot={/d" mixed/MobileScreens.tsx >"$editor_dir/MobileScreens.tsx"
    omitted="$editor_dir/no-parity-$slot"
    "$cli" build "$editor_dir/ios/Screens.tsx" -o "$omitted"
    if IPTV_TEST_PLATFORM=ipad IPTV_TEST_DEVICE_SIGNALS=1 PATINA_LAB_SLOTS=1 \
        PATINA_MIXED_BUNDLE="$omitted/bundle.js" "$bin" --exact "$workflow" >"$omitted.log" 2>&1; then
        echo "Missing $slot escaped mounted mobile parity verification" >&2
        exit 1
    fi
    grep -Fq "\`$selector\` showing never happened" "$omitted.log"
done <<PARITY_SLOTS
renderDescription|$tablet_navigation|id:description-layer >> id:tsx-description-card >> text:Gala Evening
renderGuideHeader|$tablet_navigation|id:tsx-guide-header-details >> id:guide-header-channel
renderGuideRuler|$tablet_navigation|id:tsx-guide-ruler-label >> id:guide-ruler-datetime
renderGuideEmpty|$tablet_navigation|id:tsx-guide-empty-state >> text:/No favorite channels yet/
chooserItems|$tablet_navigation|id:tsx-chooser-items >> role:option[/Stretch to fill/]
favoritesHeader|$favorites|id:favorites-editor >> id:tsx-favorites-header
favoritesMenu|$favorites|id:favorites-clear-confirmation >> id:tsx-favorites-menu
organizationHeader|$organization|id:tsx-organization-header >> text:Show in guide
organizationControls|$organization|id:tsx-organization-header >> text:Show in guide
organizationModal|$organization|id:tsx-organization-header >> text:Show in guide
deviceSync|$sync|id:device-sync-pilot >> id:sync-failure
PARITY_SLOTS

# Keep the mobile bundle mounted and verify the same routes with their Rust controls.
sed -E '/^[[:space:]]*(renderDescription|renderGuideHeader|renderGuideRuler|renderGuideEmpty|chooserItems|favoritesHeader|favoritesMenu|organizationHeader|organizationControls|organizationModal|deviceSync)=\{/d' \
    mixed/MobileScreens.tsx >"$editor_dir/MobileScreens.tsx"
for platform in ipad android; do
    entry=ios/Screens.tsx
    if [ "$platform" = android ]; then entry=android/Screens.tsx; fi
    fallback="$editor_dir/native-parity-$platform"
    "$cli" build "$editor_dir/$entry" -o "$fallback"
    env -u PATINA_LAB_SLOTS IPTV_TEST_PLATFORM="$platform" IPTV_TEST_DEVICE_SIGNALS=1 \
        PATINA_MIXED_BUNDLE="$fallback/bundle.js" "$bin" --exact --test-threads=1 \
        "$tablet_navigation" "$favorites" "$organization" "$sync"
done
# The other primary slots use their existing focused workflows. For the
# Android TV display controls, iPad/tablet capability checks are covered
# separately by the Android tablet rate-match and mobile play-bar scenarios.
while IFS='|' read -r slot workflow selector; do
    for platform in ipad android; do
        entry=ios/Screens.tsx
        if [ "$platform" = android ]; then entry=android/Screens.tsx; fi
        case "$slot:$platform" in
            rateMatchWarning:ipad|pictureModeTrial:ipad) continue ;;
        esac
        case "$slot" in
            castPairing|parental)
                sed "/^[[:space:]]*$slot={$/,/^[[:space:]]*}$/d" mixed/MobileScreens.tsx >"$playback_dir/MobileScreens.tsx"
                ;;
            *)
                sed "/^[[:space:]]*$slot={/d" mixed/MobileScreens.tsx >"$playback_dir/MobileScreens.tsx"
                ;;
        esac
        omitted="$playback_dir/no-$slot-$platform"
        "$cli" build "$playback_dir/$entry" -o "$omitted"
        if PATINA_LAB_SLOTS=1 PATINA_MIXED_BUNDLE="$omitted/bundle.js" \
            "$bin" --exact "$workflow" >"$omitted.log" 2>&1; then
            echo "Missing $slot escaped $platform primary-slot verification" >&2
            exit 1
        fi
        grep -Fq "\`$selector\` showing never happened" "$omitted.log"
        if [ "$slot" = renderVodDetail ]; then
            PATINA_LAB_SLOTS=1 PATINA_VOD_DETAIL_NATIVE=1 PATINA_MIXED_BUNDLE="$omitted/bundle.js" \
                "$bin" --exact "$workflow"
            IPTV_TEST_PLATFORM="$platform" IPTV_TEST_DEVICE_SIGNALS=1 \
                PATINA_LAB_SLOTS=1 PATINA_VOD_DETAIL_NATIVE=1 PATINA_MIXED_BUNDLE="$omitted/bundle.js" \
                "$bin" --exact "$tablet_vod"
        fi
    done
done <<'PLAYBACK_SLOTS'
multiviewMenu|multiview_heard::mixed_multiview_menu_routes_focus_sound_and_rejects_a_reused_tile_command|id:tsx-multiview-menu >> role:menuitem[Listen to this]
gameCheck|sports_watch::mixed_game_check_routes_typed_answers_and_replaces_candidate_safely|id:tsx-game-check >> id:game-check-no
castPairing|casting::pairing_cancel_keeps_local_playback_and_retry_preserves_leading_zeroes|id:tsx-cast-pairing-card
parental|parental::guide_data_mutations_wait_for_pin_and_cancel_keeps_the_store|id:tsx-parental-chrome
renderVodDetail|vod_library::mixed_vod_detail_header_preserves_native_fallback_and_updates_in_mounted_tsx_lab_slot|id:tsx-vod-detail >> id:vod-pilot-detail-header
rateMatchWarning|rate_match::a_switch_after_the_dwell_and_its_trial|id:rate-match-notice >> id:tsx-toast >> text:/Back cancels/
pictureModeTrial|rate_match::mixed_rate_match_trial_countdown_accepts_keep_across_ticks|id:tsx-rate-match >> id:keep-picture-mode
PLAYBACK_SLOTS

# The desktop entry must also detect a missing detail renderer while retaining
# the independently mounted browse renderer, then complete its native fallback.
vod_workflow=vod_library::mixed_vod_detail_header_preserves_native_fallback_and_updates_in_mounted_tsx_lab_slot
check_workflows "$bin" "$vod_workflow"
sed '/^[[:space:]]*renderVodDetail={/d' mixed/Lab.tsx >"$playback_dir/Lab.tsx"
"$cli" build "$playback_dir/Lab.tsx" -o "$playback_dir/no-vod-Lab"
if PATINA_LAB_SLOTS=1 PATINA_MIXED_BUNDLE="$playback_dir/no-vod-Lab/bundle.js" \
    "$bin" --exact "$vod_workflow" >"$playback_dir/no-vod-Lab.log" 2>&1; then
    echo "Missing VOD detail renderer escaped mounted Lab workflow" >&2
    exit 1
fi
grep -Fq "\`id:tsx-vod-detail >> id:vod-pilot-detail-header\` showing never happened" "$playback_dir/no-vod-Lab.log"
PATINA_LAB_SLOTS=1 PATINA_VOD_DETAIL_NATIVE=1 PATINA_MIXED_BUNDLE="$playback_dir/no-vod-Lab/bundle.js" \
    "$bin" --exact "$vod_workflow"

# Reintroduce main-only rendering to disprove the peer placement assertions.
sed 's/renderVodDetail={renderVodDetail}/renderVodDetail={(frame) => frame.surface === 0 ? renderVodDetail(frame) : null}/' \
    mixed/Lab.tsx >"$playback_dir/Lab.tsx"
"$cli" build "$playback_dir/Lab.tsx" -o "$playback_dir/primary-vod-only"
if PATINA_LAB_SLOTS=1 PATINA_MIXED_BUNDLE="$playback_dir/primary-vod-only/bundle.js" \
    "$bin" --exact "$vod_workflow" >"$playback_dir/primary-vod-only.log" 2>&1; then
    echo "Primary-only VOD detail renderer escaped peer verification" >&2
    exit 1
fi
grep -Fq "\`id:auxiliary-player-1 >> id:tsx-vod-detail >> id:vod-pilot-detail-header >> text:Generated Aurora\` showing never happened" "$playback_dir/primary-vod-only.log"

# Omitting Browse must keep the independently mounted Detail renderer usable.
sed '/^[[:space:]]*renderVodBrowse={/d' mixed/Lab.tsx >"$playback_dir/Lab.tsx"
"$cli" build "$playback_dir/Lab.tsx" -o "$playback_dir/no-vod-browse-Lab"
if PATINA_LAB_SLOTS=1 PATINA_MIXED_BUNDLE="$playback_dir/no-vod-browse-Lab/bundle.js" \
    "$bin" --exact "$vod_workflow" >"$playback_dir/no-vod-browse-Lab.log" 2>&1; then
    echo "Missing VOD browse renderer escaped mounted Lab workflow" >&2
    exit 1
fi
grep -Fq "\`id:auxiliary-player-1 >> id:tsx-vod-browse-heading\` showing never happened" "$playback_dir/no-vod-browse-Lab.log"
PATINA_LAB_SLOTS=1 PATINA_VOD_BROWSE_NATIVE=1 PATINA_MIXED_BUNDLE="$playback_dir/no-vod-browse-Lab/bundle.js" \
    "$bin" --exact "$vod_workflow"

# Capture a genuine VOD command and replay after cover, close, and reuse.
mkdir -p "$playback_dir/test-fixtures"
cp mixed/test-fixtures/VodDetailProbe.tsx "$playback_dir/test-fixtures/"
for source in Lab MobileScreens; do
    sed -e '/^import { renderVodDetail }/a\
import { vodDetailProbe } from "./test-fixtures/VodDetailProbe";
' -e '/^[[:space:]]*mount(() => {/a\
    const vodProbe = vodDetailProbe();
' -e 's/renderVodDetail={renderVodDetail}/renderVodDetail={vodProbe}/' \
        "mixed/$source.tsx" >"$playback_dir/$source.tsx"
done
for entry in Lab.tsx ios/Screens.tsx android/Screens.tsx; do
    label=${entry%.tsx}
    probe="$playback_dir/vod-probe-${label//\//-}"
    "$cli" build "$playback_dir/$entry" -o "$probe"
    PATINA_LAB_SLOTS=1 PATINA_VOD_REPLAY=1 PATINA_MIXED_BUNDLE="$probe/bundle.js" \
        "$bin" --exact "$vod_workflow"
done
cp mixed/MobileScreens.tsx "$playback_dir/MobileScreens.tsx"

workflow=play_bar_controls::mixed_mobile_playback_controls_keep_the_native_player_and_overlays
# The Android-only exit toast and ordinary primary notification are independent.
# Reuse the omitted notification bundle above and omit only the exit renderer
# for the inverse check. Native Back fallback must still complete the journey.
exit_workflow=tv_remote_journey::double_back_arms_only_at_the_rail_and_resets_on_timeout_or_navigation
check_workflows "$bin" "$exit_workflow" "$workflow"
PATINA_LAB_SLOTS=1 PATINA_MIXED_BUNDLE="$playback_dir/no-toast-android/bundle.js" \
    "$bin" --exact "$exit_workflow"
cp mixed/MobileScreens.tsx "$playback_dir/MobileScreens.tsx"
sed '/renderExitConfirmation: ExitConfirmation,/d' mixed/android/Screens.tsx >"$playback_dir/android/Screens.tsx"
omitted="$playback_dir/no-exit-android"
"$cli" build "$playback_dir/android/Screens.tsx" -o "$omitted"
if PATINA_LAB_SLOTS=1 PATINA_MIXED_BUNDLE="$omitted/bundle.js" \
    "$bin" --exact "$exit_workflow" >"$omitted.log" 2>&1; then
    echo "Missing exit renderer escaped mounted Android verification" >&2
    exit 1
fi
grep -Fq "\`id:exit-confirmation >> id:tsx-exit-confirmation\` showing never happened" "$omitted.log"
env -u PATINA_LAB_SLOTS PATINA_MIXED_BUNDLE="$omitted/bundle.js" "$bin" --exact "$exit_workflow"
IPTV_TEST_PLATFORM=android PATINA_LAB_SLOTS=1 PATINA_MIXED_BUNDLE="$omitted/bundle.js" "$bin" --exact "$workflow"

# Omitting only Android Updates must expose the native card and fail the TSX gate.
update_workflows=(
    app_updates::delayed_android_distribution_does_not_cache_the_wrong_package_channel
    app_updates::android_store_report_releases_startup_check_without_offering_a_direct_apk
)
check_workflows "$bin" "${update_workflows[@]}"
sed '/^  renderUpdates: () => ($/,/^  ),$/d' mixed/android/Screens.tsx >"$playback_dir/android/Screens.tsx"
omitted="$playback_dir/no-updates-android"
"$cli" build "$playback_dir/android/Screens.tsx" -o "$omitted"
for update in "${update_workflows[@]}"; do
    if PATINA_LAB_SLOTS=1 PATINA_MIXED_BUNDLE="$omitted/bundle.js" \
        "$bin" --exact "$update" >"$omitted-${update##*::}.log" 2>&1; then
        echo "Missing Updates slot escaped mounted Android verification" >&2
        exit 1
    fi
    grep -Fq "\`id:app-ui >> id:tsx-update-panel >> id:app-update-panel\` showing never happened" \
        "$omitted-${update##*::}.log"
done
env -u PATINA_LAB_SLOTS PATINA_MIXED_BUNDLE="$omitted/bundle.js" \
    "$bin" --test-threads=1 --exact "${update_workflows[@]}"

# Omitting Cast Pairing or Parental chrome from Lab.tsx must fail the mounted TSX
# assertions and fall back cleanly to the native sensitive PIN/pairing flows.
pinpair_dir="$dir/pinpair-slots"
mkdir -p "$pinpair_dir"
cp mixed/*.ts mixed/*.tsx mixed/tsconfig.json "$pinpair_dir/"
while IFS='|' read -r slot workflow selector; do
    sed -E "/^        $slot=\{\$/,/^[ ]{8}\}\$/d" mixed/Lab.tsx >"$pinpair_dir/Lab.tsx"
    omitted="$pinpair_dir/no-$slot"
    "$cli" build "$pinpair_dir/Lab.tsx" -o "$omitted"
    if PATINA_LAB_SLOTS=1 PATINA_MIXED_BUNDLE="$omitted/bundle.js" \
        "$bin" --exact "$workflow" >"$omitted.log" 2>&1; then
        echo "Missing $slot escaped mounted Lab workflow verification" >&2
        exit 1
    fi
    grep -Fq "\`$selector\` showing never happened" "$omitted.log"
    env -u PATINA_LAB_SLOTS PATINA_MIXED_BUNDLE="$omitted/bundle.js" \
        "$bin" --exact "$workflow"
done <<'PINPAIR_SLOTS'
castPairing|casting::pairing_cancel_keeps_local_playback_and_retry_preserves_leading_zeroes|id:tsx-cast-pairing-card
parental|parental::parental_setting_without_pin_requires_setup_under_default_policy|id:tsx-parental-chrome
PINPAIR_SLOTS

# Recovery remains usable without its optional Lab renderer. A mounted Lab
# workflow must detect that omission, and reject a command from before Retry.
recovery=corrupt_library_recovery::wrong_key_shows_credential_store_retry_and_never_offers_start_fresh
check_workflows "$bin" "$recovery"
recovery_dir="$dir/startup-recovery"
mkdir -p "$recovery_dir"
cp mixed/*.ts mixed/*.tsx "$recovery_dir/"
sed '/renderStartupRecovery={startupRecoveryChrome}/d' mixed/Lab.tsx >"$recovery_dir/no-startup-recovery.tsx"
"$cli" build "$recovery_dir/no-startup-recovery.tsx" -o "$recovery_dir/no-startup-recovery"
if PATINA_LAB_SLOTS=1 PATINA_MIXED_BUNDLE="$recovery_dir/no-startup-recovery/bundle.js" \
    "$bin" --exact "$recovery" >"$recovery_dir/no-startup-recovery.log" 2>&1; then
    echo "Missing startup recovery renderer escaped detection" >&2
    exit 1
fi
grep -Fq 'id:tsx-startup-recovery >> id:store-recovery-retry` showing never happened' "$recovery_dir/no-startup-recovery.log"
PATINA_MIXED_BUNDLE="$recovery_dir/no-startup-recovery/bundle.js" "$bin" --exact "$recovery"

python3 mixed/recovery-probe.py "$recovery_dir/Recovery.tsx"
"$cli" build "$recovery_dir/Lab.tsx" -o "$recovery_dir/replay"
PATINA_STALE_RECOVERY_PROBE=1 PATINA_LAB_SLOTS=1 PATINA_MIXED_BUNDLE="$recovery_dir/replay/bundle.js" \
    "$bin" --exact "$recovery"

# Exercise both mobile entry points with the same omission and stale-command probes.
for platform in ipad android; do
    entry=ios
    if [ "$platform" = android ]; then
        entry=android
    fi
    mobile_dir="$recovery_dir/$entry"
    mkdir -p "$mobile_dir"
    cp "mixed/$entry/Screens.tsx" "$mobile_dir/"
    "$cli" build "$mobile_dir/Screens.tsx" -o "$mobile_dir/replay"
    IPTV_TEST_PLATFORM="$platform" PATINA_STALE_RECOVERY_PROBE=1 PATINA_LAB_SLOTS=1 \
        PATINA_MIXED_BUNDLE="$mobile_dir/replay/bundle.js" "$bin" --exact "$recovery"
done
cp mixed/Recovery.tsx "$recovery_dir/"
sed '/renderStartupRecovery={startupRecoveryChrome}/d; /recoveryDialog={<View>/d' \
    mixed/MobileScreens.tsx >"$recovery_dir/MobileScreens.tsx"
for platform in ipad android; do
    entry=ios
    if [ "$platform" = android ]; then
        entry=android
    fi
    mobile_dir="$recovery_dir/$entry"
    "$cli" build "$mobile_dir/Screens.tsx" -o "$mobile_dir/no-startup-recovery"
    if IPTV_TEST_PLATFORM="$platform" PATINA_LAB_SLOTS=1 \
        PATINA_MIXED_BUNDLE="$mobile_dir/no-startup-recovery/bundle.js" \
        "$bin" --exact "$recovery" >"$mobile_dir/no-startup-recovery.log" 2>&1; then
        echo "Missing mobile startup recovery renderer escaped detection ($platform)" >&2
        exit 1
    fi
    grep -Fq 'id:tsx-startup-recovery >> id:store-recovery-retry` showing never happened' \
        "$mobile_dir/no-startup-recovery.log"
    IPTV_TEST_PLATFORM="$platform" PATINA_MIXED_BUNDLE="$mobile_dir/no-startup-recovery/bundle.js" \
        "$bin" --exact "$recovery"
done

# Omitting desktop renderDescription must fail mounted Lab assertions and fall back cleanly.
sed '/^[[:space:]]*renderDescription={/d' mixed/Lab.tsx >"$editor_dir/Lab.tsx"
"$cli" build "$editor_dir/Lab.tsx" -o "$editor_dir/no-description"
if PATINA_LAB_SLOTS=1 PATINA_MIXED_BUNDLE="$editor_dir/no-description/bundle.js" \
    "$bin" --exact recordings::upcoming_guide_menu_and_search_open_the_same_airing_details \
    >"$editor_dir/no-description.log" 2>&1; then
    echo "Missing renderDescription escaped desktop Lab verification" >&2
    exit 1
fi
grep -Fq "\`id:description-layer >> id:tsx-description-card\` showing never happened" "$editor_dir/no-description.log"
env -u PATINA_LAB_SLOTS PATINA_MIXED_BUNDLE="$editor_dir/no-description/bundle.js" \
    "$bin" --exact recordings::upcoming_guide_menu_and_search_open_the_same_airing_details

# The desktop peer must exercise the typed Sports renderer. With the prop
# omitted the same window workflow must work through its native header.
peer_sports=sports_watch::mixed_sports_keeps_peer_navigation_local_and_survives_surface_reuse
sed '/^[[:space:]]*renderSports={sportsChrome}/d' mixed/Lab.tsx >"$dir/native-sports-peer.tsx"
"$cli" build "$dir/native-sports-peer.tsx" -o "$dir/native-sports-peer"
peer_bundle="$dir/native-sports-peer/bundle.js"
if PATINA_LAB_SLOTS=1 PATINA_MIXED_BUNDLE="$peer_bundle" \
    "$bin" --exact "$peer_sports" >"$dir/no-typed-sports-peer.log" 2>&1; then
    echo "Missing Sports renderer escaped the mounted peer verification" >&2
    exit 1
fi
grep -Fq 'id:auxiliary-player-1 >> id:sports-screen >> id:tsx-sports >> text:Show scores` showing never happened' \
    "$dir/no-typed-sports-peer.log"
env -u PATINA_LAB_SLOTS PATINA_MIXED_BUNDLE="$peer_bundle" "$bin" --exact "$peer_sports"

# Omitting wide Sports preview or rail renderers must fail mounted Lab assertions
# and fall back cleanly to their native Rust implementations.
while IFS='|' read -r prop selector; do
    sed "/^[[:space:]]*$prop={/d" mixed/Lab.tsx >"$dir/no-$prop.tsx"
    "$cli" build "$dir/no-$prop.tsx" -o "$dir/no-$prop"
    if PATINA_LAB_SLOTS=1 PATINA_MIXED_BUNDLE="$dir/no-$prop/bundle.js" \
        "$bin" --exact "$peer_sports" >"$dir/no-$prop.log" 2>&1; then
        echo "Missing $prop escaped mounted Sports wide verification" >&2
        exit 1
    fi
    grep -Fq "\`$selector\` showing never happened" "$dir/no-$prop.log"
    env -u PATINA_LAB_SLOTS PATINA_MIXED_BUNDLE="$dir/no-$prop/bundle.js" \
        "$bin" --exact "$peer_sports"
done <<'SPORTS_WIDE'
renderSportsPreview|id:auxiliary-player-1 >> id:sports-screen >> id:tsx-sports-preview >> id:sports-preview
renderSportsRail|id:auxiliary-player-1 >> id:sports-screen >> id:tsx-sports-rail >> id:sports-navigation-rail >> role:tab[Sports hub]
SPORTS_WIDE
