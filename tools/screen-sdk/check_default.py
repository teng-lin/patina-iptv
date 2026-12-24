"""Require real calls across the API 7 split boundary, even when built-in renders identically."""
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

SDK = Path(__file__).resolve().parent
KIT = SDK / "kit"
EXAMPLE = SDK / "examples/default"
CASES = {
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
    if sorted(s.strip() for s in body.split(",") if s.strip()) != sorted(roles) or len(roles) != 22:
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


def main(binary, bundle):
    with tempfile.TemporaryDirectory() as scratch:
        root = Path(scratch)
        entry = root / "Plugin.tsx"
        entry.write_text(trace((EXAMPLE / entry.name).read_text()))
        package = root / "package"
        pin = subprocess.check_output(["bash", KIT / "pack.sh", entry, KIT / "patina-sdk",
                                       "local.default-test", package], text=True, timeout=120).strip()
        env = dict(os.environ, PATINA_LAB_SLOTS="1", PATINA_MIXED_BUNDLE=str(bundle.resolve()))
        for case, names in CASES.items():
            result = subprocess.run(
                [sys.executable, "-B", SDK / "launch_view.py", "--headless", "--package", package,
                 "--expect-sha256", pin, "--trust-local", "--", binary, "--exact", case,
                 "--test-threads=1", "--nocapture"], env=env, stdout=subprocess.PIPE,
                stderr=subprocess.STDOUT, text=True, timeout=150)
            seen = set(re.findall(r"^.*INFO +js\] DEFAULT_RENDER/(\w+)$", result.stdout, re.M))
            if (result.returncode or f"test {case} ... " not in result.stdout
                    or "test result: ok. 1 passed; 0 failed; 0 ignored;" not in result.stdout
                    or not seen.issuperset(names)):
                print(result.stdout, file=sys.stderr)
                raise SystemExit(f"Failed {case}, missing Default draws {set(names) - seen}")
            print(f"Default plugin verified {case}", flush=True)


if __name__ == "__main__":
    main(*map(Path, sys.argv[1:]))
