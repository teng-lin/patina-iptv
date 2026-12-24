#!/usr/bin/env python3
"""Run the Linux Screens TSX Settings headless smoke and isolated native controls.

Reuses the compiled `app` test binary from `IPTV_CI_HARNESSES` (built once by
`check-plan.py` with `iptv-app/mixed-pilot`) and a single compiled `mixed/Lab.tsx`
Screens bundle, proving exact test execution counts and fail-closed native
fallback controls with zero duplicate Cargo builds.
"""
from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
DEFAULT_NSH = ROOT.parent / "nsh-patina/target/release/nsh"

POSITIVE_TSX_SETTINGS_TESTS = (
    "desktop_workflows::mixed_settings_types_follow_registry",
    "cov_settings_screen::menus_favorites_and_settings",
    "cov_settings_screen::mixed_settings_editors_preserve_text_focus_validation_and_parity",
    "cov_settings_screen::mixed_text_editor_hardware_ok_commits_live_draft_across_focus_keyboard_and_remote",
    "cov_settings_screen::mixed_text_editor_remote_ok_commits_live_draft_without_stale_submission",
    "cov_settings_screen::mixed_tablet_touch_settings_rotation_draft_keyboard_and_stale_mount_safety",
    "cov_settings_screen::sports_layout_for_next_launch",
    "cov_settings_screen::sports_layout_catalog_offers_a_layout_patina_was_not_built_with",
    "cov_settings_screen::sports_layout_missing_from_the_catalog_keeps_the_saved_choice",
    "keyboard_remote_settings::a_touch_only_phone_has_no_keys_page",
    "keyboard_remote_settings::a_desktop_keeps_keyboard_settings_and_puts_zapping_in_advanced",
    "keyboard_remote_settings::a_tv_keeps_remote_settings_and_puts_zapping_in_advanced",
    "keyboard_remote_settings::a_hold_is_offered_where_keys_report_their_release",
    "device_settings::frame_rate_matching_is_an_android_tv_advanced_row_that_says_when_the_tv_forbids_it",
    "keyboard_remote_settings::handheld_replay_jumps_are_editable_in_advanced_without_connected_keys",
    "keyboard_remote_settings::tv_remote_dpad_repeat_focus_choice_and_back_in_settings",
    "keyboard_remote_settings::a_keyboard_attached_to_a_tablet_shows_keyboard_settings_at_once",
    "keyboard_remote_settings::a_d_pad_shows_remote_settings_with_every_key",
    # Every Settings page state.
    "page_states::settings_advanced_opens_on_its_page",
    "page_states::settings_font_size_updates_in_memory",
    "page_states::settings_general_can_open_appearance",
    "page_states::settings_history_can_cancel_confirmation",
    "page_states::settings_play_bar_opens_on_playback",
    "page_states::settings_sports_mappings_loads_provider_lists",
    "page_states::settings_sports_opens_on_its_page",
    # The fastest test of each other app setup that opens Settings.
    "combined_playlists::automatic_join_reloads_previous_source_whose_account_refresh_is_still_pending",
    "combined_resume::adding_playlist_reauthenticates_a_cached_portal_after_startup_auth_failed",
    "cov_data::a_file_playlists_quick_menu_offers_its_file",
    "cov_nav::keys_drive_the_guide_search_the_channel_list_and_multiview",
    "cov_nav_touch::pointer_and_touch_drive_search_the_channel_list_and_multiview",
    "cov_sources_assign::guide_assign_handoff_held_key_cover_ime_and_accessibility",
    "foundation_inspection::inspect_offscreen_source_and_unmatched_samples_without_changing_saved_choices",
    "guide_check_recovery::a_catalog_refresh_keeps_the_open_channel_menu_for_the_same_channel",
    "library_refresh::startup_and_periodic_refresh_skip_disabled_sources_and_failures_keep_the_cache",
    "pointer::clicks_reach_the_guide_under_the_hidden_layers",
    "secret_fields::editing_a_portal_masks_its_mac_address_while_typed",
    "vod_library::the_empty_state_covers_every_playlist_the_catalog_reads",
)
# Behavior the pinned previous UI does not have. Run only on the bundle built here.
CURRENT_UI_TESTS = (
    "keyboard_remote_settings::tv_remote_reaches_and_runs_the_ui_update_check",
    "keyboard_remote_settings::desktop_keys_reach_and_run_the_ui_update_check",
    "keyboard_remote_settings::a_tv_loads_the_builtin_layout_and_keeps_the_saved_one",
    "keyboard_remote_settings::a_saved_layout_waits_for_android_to_report_its_form",
    "keyboard_remote_settings::a_tablet_switches_the_layout",
    "keyboard_remote_settings::desktop_keys_and_pointer_switch_the_layout",
)
STRICT_CONTROL = "desktop_workflows::mixed_playlists_header_mounts_acts_and_fences_when_covered_by_sheet"
NATIVE_REJECT_CONTROL = (
    "cov_settings_screen::settings_renderer_assertion_rejects_native_fallback_when_tsx_expected"
)
FALLBACK_CONTROL_TEST = (
    "device_settings::frame_rate_matching_is_an_android_tv_advanced_row_that_says_when_the_tv_forbids_it"
)
SCREENS_ENTRY = "mixed/Lab.tsx"
FALLBACK_ERROR_MARKER = "expected production mixed TSX Settings renderer"
RENDER_SETTINGS_PROP = "renderSettings={settingsRenderer([main, peer, peer2, peer3])}"

PASSED_LINE = re.compile(r"^test (\S+) \.\.\. ok$")
SUMMARY_LINE = re.compile(
    r"^test result: ok\. (\d+) passed; (\d+) failed; (\d+) ignored; \d+ measured; \d+ filtered out"
)


def verify_exact_libtest_run(output: str, expected_tests: tuple[str, ...] | list[str]) -> list[str]:
    """Prove libtest executed and passed every expected test with exact counts."""
    errors: list[str] = []
    expected = list(expected_tests)
    passed_names: list[str] = []
    summary_counts: tuple[int, int, int] | None = None
    for raw in output.splitlines():
        line = raw.strip()
        if match := PASSED_LINE.match(line):
            passed_names.append(match.group(1))
        elif match := SUMMARY_LINE.match(line):
            summary_counts = (int(match.group(1)), int(match.group(2)), int(match.group(3)))

    missing = [name for name in expected if name not in passed_names]
    extra = [name for name in passed_names if name not in expected]
    if missing:
        errors.append(f"missing expected passing test(s): {missing}")
    if extra:
        errors.append(f"unexpected passing test(s): {extra}")
    if len(passed_names) != len(set(passed_names)):
        errors.append(f"duplicate passing test entries: {passed_names}")
    if summary_counts is None:
        errors.append("missing libtest 'test result: ok.' summary line")
    else:
        passed, failed, ignored = summary_counts
        if passed != len(expected) or failed != 0 or ignored != 0:
            errors.append(
                f"expected {len(expected)} passed, 0 failed, 0 ignored; "
                f"got {passed} passed, {failed} failed, {ignored} ignored"
            )
    return errors


def _resolve_app_bin(app_bin: Path | None, manifest: Path | None) -> Path:
    if app_bin is not None:
        resolved = app_bin
    elif manifest is not None:
        data = json.loads(manifest.read_text(encoding="utf-8"))
        if "app" not in data or not data["app"]:
            raise ValueError(f"harness manifest {manifest} does not contain an 'app' executable")
        resolved = Path(data["app"])
    else:
        raise ValueError("either --app-bin or --harness-manifest is required")
    if not resolved.is_file():
        raise FileNotFoundError(f"app test executable not found: {resolved}")
    return resolved


def _clean_env(base_env: dict[str, str], **overrides: str) -> dict[str, str]:
    env = dict(base_env)
    for key in ("PATINA_MIXED_BUNDLE", "PATINA_NATIVE_SETTINGS", "PATINA_LAB_SLOTS",
                "PATINA_SCREENS_GATE_TEST", "PATINA_TEST_SPORTS_PLUGIN", "PATINA_STALE_PROBE",
                "PATINA_WRITE_TYPES", "IPTV_TEST_PLATFORM"):
        env.pop(key, None)
    env.update(overrides)
    return env


def _run_captured(argv: list[str], *, cwd: Path, env: dict[str, str], runner=subprocess.run):
    result = runner(
        argv,
        cwd=cwd,
        env=env,
        text=True,
        capture_output=True,
        check=False,
    )
    if result.stdout:
        print(result.stdout, end="", flush=True)
    if result.stderr:
        print(result.stderr, end="", file=sys.stderr, flush=True)
    return result


def _prepare_bundle(
    nsh: Path,
    bundle_dir: Path,
    reuse_bundle: Path | None,
    *,
    root: Path,
    env: dict[str, str],
    runner=subprocess.run,
) -> Path:
    if reuse_bundle is not None:
        if not reuse_bundle.is_file() or reuse_bundle.stat().st_size == 0:
            raise FileNotFoundError(f"reused bundle missing or empty: {reuse_bundle}")
        return reuse_bundle
    if not nsh.is_file():
        raise FileNotFoundError(f"nsh CLI not found: {nsh}")
    bundle_dir.mkdir(parents=True, exist_ok=True)
    for argv in (
        [str(nsh), "check", SCREENS_ENTRY],
        [str(nsh), "build", SCREENS_ENTRY, "-o", str(bundle_dir)],
    ):
        res = _run_captured(argv, cwd=root, env=env, runner=runner)
        if res.returncode != 0:
            raise RuntimeError(f"command failed ({res.returncode}): {' '.join(argv)}")
    bundle = bundle_dir / "bundle.js"
    if not bundle.is_file() or bundle.stat().st_size == 0:
        raise FileNotFoundError(f"built bundle missing or empty: {bundle}")
    return bundle


def _build_stripped_fallback_bundle(
    nsh: Path,
    bundle_dir: Path,
    *,
    root: Path,
    env: dict[str, str],
    runner=subprocess.run,
) -> Path:
    if not nsh.is_file():
        raise FileNotFoundError(f"nsh CLI not found: {nsh}")
    lab_tsx = (root / SCREENS_ENTRY).read_text(encoding="utf-8")
    if RENDER_SETTINGS_PROP not in lab_tsx:
        raise ValueError(f"expected {RENDER_SETTINGS_PROP!r} in {SCREENS_ENTRY}")
    fallback_dir = bundle_dir / "fallback-src"
    fallback_dir.mkdir(parents=True, exist_ok=True)
    # Build inside a temp copy next to mixed/ sources so relative imports resolve.
    entry_name = Path(SCREENS_ENTRY).name
    for path in (root / "mixed").iterdir():
        if path.is_file() and path.suffix in (".ts", ".tsx", ".json"):
            target = fallback_dir / path.name
            if path.name == entry_name:
                target.write_text(lab_tsx.replace(RENDER_SETTINGS_PROP, ""), encoding="utf-8")
            else:
                target.write_text(path.read_text(encoding="utf-8"), encoding="utf-8")
    guides = root / "mixed/guides"
    if guides.is_dir():
        shutil.copytree(guides, fallback_dir / "guides", dirs_exist_ok=True)
    out_dir = bundle_dir / "fallback-out"
    out_dir.mkdir(parents=True, exist_ok=True)
    argv = [str(nsh), "build", str(fallback_dir / entry_name), "-o", str(out_dir)]
    res = _run_captured(argv, cwd=root, env=env, runner=runner)
    if res.returncode != 0:
        raise RuntimeError(f"failed to build stripped fallback bundle ({res.returncode})")
    bundle = out_dir / "bundle.js"
    if not bundle.is_file() or bundle.stat().st_size == 0:
        raise FileNotFoundError(f"stripped fallback bundle missing or empty: {bundle}")
    return bundle


def run_smoke(
    *,
    app_bin: Path,
    bundle_dir: Path,
    nsh: Path = DEFAULT_NSH,
    reuse_bundle: Path | None = None,
    test_threads: int = 1,
    root: Path = ROOT,
    base_env: dict[str, str] | None = None,
    runner=subprocess.run,
) -> int:
    env = _clean_env(os.environ if base_env is None else base_env)
    bundle = _prepare_bundle(nsh, bundle_dir, reuse_bundle, root=root, env=env, runner=runner)

    # 1. Normal Screens TSX Settings positive smoke (exact count + names).
    tests = POSITIVE_TSX_SETTINGS_TESTS + (CURRENT_UI_TESTS if reuse_bundle is None else ())
    print("==> Screens TSX Settings positive smoke", flush=True)
    tsx_argv = [
        str(app_bin),
        f"--test-threads={test_threads}",
        "--exact",
        *tests,
    ]
    tsx_res = _run_captured(
        tsx_argv,
        cwd=root,
        env=_clean_env(env, PATINA_MIXED_BUNDLE=str(bundle), PATINA_LAB_SLOTS="1", PATINA_SCREENS_GATE_TEST="present"),
        runner=runner,
    )
    if tsx_res.returncode != 0:
        print(f"TSX Settings positive smoke failed (exit {tsx_res.returncode})", file=sys.stderr)
        return tsx_res.returncode or 1
    if errors := verify_exact_libtest_run(tsx_res.stdout, tests):
        for err in errors:
            print(f"TSX Settings execution proof failed: {err}", file=sys.stderr)
        return 1

    # 2. Isolated native control: TSX renderer assertion rejects native fallback.
    print("==> Isolated native control (reject native fallback)", flush=True)
    native_argv = [str(app_bin), "--test-threads=1", "--exact", NATIVE_REJECT_CONTROL]
    native_res = _run_captured(native_argv, cwd=root, env=_clean_env(env), runner=runner)
    if native_res.returncode != 0:
        print(f"Native reject control failed (exit {native_res.returncode})", file=sys.stderr)
        return native_res.returncode or 1
    if errors := verify_exact_libtest_run(native_res.stdout, (NATIVE_REJECT_CONTROL,)):
        for err in errors:
            print(f"Native reject control execution proof failed: {err}", file=sys.stderr)
        return 1

    # 3. Stripped bundle negative control + explicit PATINA_NATIVE_SETTINGS=1 control.
    print("==> Stripped bundle negative control & explicit native fallback", flush=True)
    fallback_bundle = _build_stripped_fallback_bundle(
        nsh, bundle_dir, root=root, env=env, runner=runner
    )
    control_argv = [str(app_bin), "--test-threads=1", "--exact", FALLBACK_CONTROL_TEST]
    neg_res = _run_captured(
        control_argv,
        cwd=root,
        env=_clean_env(env, PATINA_MIXED_BUNDLE=str(fallback_bundle), PATINA_LAB_SLOTS="1"),
        runner=runner,
    )
    combined_neg = f"{neg_res.stdout}\n{neg_res.stderr}"
    if neg_res.returncode == 0:
        print(
            "NEGATIVE CONTROL FAILED: stripped bundle without renderSettings unexpectedly passed",
            file=sys.stderr,
        )
        return 1
    if FALLBACK_ERROR_MARKER not in combined_neg:
        print(
            f"NEGATIVE CONTROL FAILED: expected diagnostic {FALLBACK_ERROR_MARKER!r} not found",
            file=sys.stderr,
        )
        return 1

    optin_res = _run_captured(
        control_argv,
        cwd=root,
        env=_clean_env(
            env,
            PATINA_MIXED_BUNDLE=str(fallback_bundle),
            PATINA_LAB_SLOTS="1",
            PATINA_NATIVE_SETTINGS="1",
        ),
        runner=runner,
    )
    if optin_res.returncode != 0:
        print(
            f"Explicit native fallback control failed (exit {optin_res.returncode})",
            file=sys.stderr,
        )
        return optin_res.returncode or 1
    if errors := verify_exact_libtest_run(optin_res.stdout, (FALLBACK_CONTROL_TEST,)):
        for err in errors:
            print(f"Explicit native fallback execution proof failed: {err}", file=sys.stderr)
        return 1

    # The shipping registry must reject the stripped entry before mounting.
    strict = _run_captured(
        [str(app_bin), "--test-threads=1", "--exact", STRICT_CONTROL],
        cwd=root,
        env=_clean_env(env, PATINA_MIXED_BUNDLE=str(fallback_bundle),
                       PATINA_SCREENS_GATE_TEST="missing:renderSettings"),
        runner=runner,
    )
    errors = verify_exact_libtest_run(strict.stdout, (STRICT_CONTROL,))
    if strict.returncode or errors:
        print(f"Strict renderer omission control failed: {errors}", file=sys.stderr)
        return strict.returncode or 1

    print(
        f"TSX Settings smoke OK: {len(tests)} TSX positive + "
        "1 native reject control + 1 stripped-bundle negative control + "
        "1 explicit native fallback control + 1 strict omission control.",
        flush=True,
    )
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--harness-manifest", type=Path, help="IPTV_CI_HARNESSES JSON manifest")
    parser.add_argument("--app-bin", type=Path, help="Direct path to compiled app test binary")
    parser.add_argument(
        "--bundle-dir",
        type=Path,
        required=True,
        help="Directory for compiled Screens TSX bundle and fallback control artifacts",
    )
    parser.add_argument(
        "--bundle",
        type=Path,
        default=None,
        help="Reuse a compiled bundle.js, such as the pinned previous UI. Skips tests of current-only behavior",
    )
    parser.add_argument("--nsh", type=Path, default=DEFAULT_NSH, help="Pinned nsh CLI executable")
    parser.add_argument("--test-threads", type=int, default=1)
    args = parser.parse_args(argv)
    if args.test_threads < 1:
        parser.error("--test-threads must be positive")
    try:
        app_bin = _resolve_app_bin(args.app_bin, args.harness_manifest)
        return run_smoke(
            app_bin=app_bin,
            bundle_dir=args.bundle_dir,
            nsh=args.nsh,
            reuse_bundle=args.bundle,
            test_threads=args.test_threads,
        )
    except (OSError, ValueError, RuntimeError) as error:
        print(f"mixed-settings-smoke error: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
