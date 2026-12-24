#!/usr/bin/env python3
"""Smoke-check Linux opt-in TSX -> previous TSX two-phase launch on local packages.

Opt-in local verification only; never touches default shipping scripts,
release branches, or user profiles. Packages both an opt-in embedded TSX binary
and a verified previous TSX binary into separate relocatable tarballs,
extracts them into fresh roots, and runs both sequentially against ONE shared
disposable synthetic profile (HOME, Xvfb, private D-Bus, disposable Secret
Service, no network) to check that both phases start cleanly without fatal
errors.

Scope limit: this script is a launch smoke check only. It does NOT import a
synthetic playlist, drive settings edits through either renderer, validate
persisted readback, restart the previous TSX renderer after editing, or decrypt and
verify SQLite store contents. It therefore NEVER emits positive
``mixed/rollout.py`` rollback evidence and NEVER claims migration, setting, or
store continuity.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import mmap
import os
from pathlib import Path
import runpy
import shutil
import subprocess
import sys
import tarfile
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import package_check  # noqa: E402
from tools.ci import verified_ui  # noqa: E402

ROOT = Path(__file__).resolve().parents[2]
MIN_SQLITE_PAGE_BYTES = 4096

# Admissible non-default synthetic seed (appearance.ui_transparency is 0..=80 step 5
# in crates/iptv-settings/src/catalog/guide.rs).
SYNTHETIC_SETTINGS = {
    "format": "iptv-rs.settings",
    "version": 7,
    "global": {
        "appearance.accent": "amber",
        "appearance.ui_transparency": 65,
        "search.show_history": False,
    },
    "playlists": {},
    "groups": {},
}


def validate_synthetic_settings(settings: dict) -> None:
    """Validate synthetic settings stay within admissible catalog bounds."""
    global_cfg = settings.get("global")
    if not isinstance(global_cfg, dict):
        raise ValueError("synthetic settings missing 'global' object")
    transparency = global_cfg.get("appearance.ui_transparency")
    if (
        isinstance(transparency, bool)
        or not isinstance(transparency, int)
        or not (0 <= transparency <= 80)
        or transparency % 5 != 0
    ):
        raise ValueError(
            f"synthetic settings appearance.ui_transparency={transparency!r} is outside "
            "the admissible 0..=80 (step 5) range"
        )

REQUIRED_STARTUP_MARKERS = (
    "iptv startup: rust root",
    "iptv startup: settings loaded",
    "iptv mpv: rendering through GTK's GL context",
    "iptv startup: store opened",
    "iptv startup: splash hidden",
)

TWO_PHASE_LAUNCH_SCRIPT = """
set -eu
head -c 32 /dev/urandom | base64 | gnome-keyring-daemon --foreground --unlock --components=secrets >/dev/null 2>&1 &
broker=$!
app_pid=""
cleanup() {
    if [ -n "$app_pid" ]; then
        kill -TERM "$app_pid" 2>/dev/null || true
        wait "$app_pid" 2>/dev/null || true
    fi
    kill "$broker" 2>/dev/null || true
}
trap cleanup EXIT
gdbus wait --session --timeout 10 org.freedesktop.secrets

run_phase() {
    launcher="$1"
    log_path="$2"
    dwell_ms="$3"
    "$launcher" >"$log_path" 2>&1 &
    app_pid=$!
    elapsed=0
    while [ "$elapsed" -lt "$dwell_ms" ]; do
        if ! kill -0 "$app_pid" 2>/dev/null; then
            wait "$app_pid"
            rc=$?
            app_pid=""
            return "$rc"
        fi
        sleep 0.25
        elapsed=$((elapsed + 250))
    done
    kill -TERM "$app_pid" 2>/dev/null || true
    wait "$app_pid" || true
    app_pid=""
    return 0
}

run_phase "$1" "$2" "$5"
run_phase "$3" "$4" "$5"
"""


def verify_previous_binary(binary: Path, current_bundle: Path) -> str:
    """Check the independently pinned Linux JS and reject ambiguous rollback targets."""
    previous = verified_ui.verified_files("linux")["js"]
    current = current_bundle.read_bytes()
    if not current or current == previous:
        raise ValueError("Current TSX bundle is empty or identical to previous-tsx")
    with tempfile.TemporaryDirectory(prefix="patina-previous-") as tmp:
        bundle = Path(tmp) / "bundle.js"
        bundle.write_bytes(previous)
        package_check.verify_embedded_binary(binary, bundle)
    with binary.open("rb") as fh, mmap.mmap(fh.fileno(), 0, access=mmap.ACCESS_READ) as image:
        if image.find(current) != -1:
            raise ValueError("Previous TSX binary also embeds the current bundle")
    return hashlib.sha256(previous).hexdigest()


def validate_phase_log(phase: str, log_text: str) -> None:
    """Fail closed unless all required startup markers appear without fatal errors."""
    for marker in REQUIRED_STARTUP_MARKERS:
        if marker not in log_text:
            raise ValueError(f"{phase}: missing required startup marker {marker!r}")
    for bad in ("panicked at", "storage initialization failed", "FATAL"):
        if bad in log_text:
            raise ValueError(f"{phase}: fatal error marker {bad!r} observed in log")


def verify_smoke_profile_artifacts(data_dir: Path, expected_settings: dict) -> dict[str, object]:
    """Check seeded settings.json and catalog file presence after launch smoke.

    This is a smoke-only artifact check: because the smoke script does not drive
    UI settings edits or decrypt/query the catalog, continuity flags are always
    reported as unverified (False).
    """
    validate_synthetic_settings(expected_settings)
    settings_path = data_dir / "settings.json"
    if not settings_path.is_file():
        raise ValueError(f"settings.json missing after smoke launch in {data_dir}")
    actual = json.loads(settings_path.read_text(encoding="utf-8"))
    if actual.get("format") != expected_settings.get("format"):
        raise ValueError(
            f"settings.json format mismatch: expected {expected_settings.get('format')!r}, "
            f"got {actual.get('format')!r}"
        )
    actual_global = actual.get("global")
    if not isinstance(actual_global, dict):
        raise ValueError("settings.json lost 'global' section")
    for key, expected_val in expected_settings["global"].items():
        if actual_global.get(key) != expected_val:
            raise ValueError(
                f"settings.json global.{key} mismatch: "
                f"expected {expected_val!r}, got {actual_global.get(key)!r}"
            )
    catalog_db = data_dir / "iptv.sqlite"
    if not catalog_db.is_file():
        raise ValueError(f"Expected catalog database iptv.sqlite missing in {data_dir} after smoke")
    catalog_size = catalog_db.stat().st_size
    if catalog_size < MIN_SQLITE_PAGE_BYTES:
        raise ValueError(
            f"Catalog database {catalog_db} is {catalog_size} bytes "
            f"(smaller than one SQLite page of {MIN_SQLITE_PAGE_BYTES} bytes)"
        )
    sqlite_files = sorted(p for p in data_dir.glob("*.sqlite*") if p.is_file() and p.stat().st_size > 0)
    return {
        "settings_path": str(settings_path),
        "sqlite_files": [(p.name, p.stat().st_size) for p in sqlite_files],
        "seeded_settings_unchanged": True,
        "setting_continuity_verified": False,
        "migration_continuity_verified": False,
        "store_continuity_verified": False,
    }


def run_rollback_rehearsal(
    extract_mixed: Path,
    extract_previous: Path,
    run_ms: int = 3500,
) -> dict[str, object]:
    """Run TSX forward phase then previous TSX rollback phase against one disposable profile."""
    mixed_launcher = extract_mixed / "usr" / "bin" / "patina"
    previous_launcher = extract_previous / "usr" / "bin" / "patina"
    bus_mod = runpy.run_path(str(ROOT / "tools/ci/isolated-credentials.py"))

    validate_synthetic_settings(SYNTHETIC_SETTINGS)
    with tempfile.TemporaryDirectory(prefix="patina-linux-rollback-home-") as tmp:
        home = Path(tmp).resolve()
        data_dir = home / ".local" / "share" / "iptv-rs"
        data_dir.mkdir(parents=True, mode=0o700)
        (data_dir / "settings.json").write_text(
            json.dumps(SYNTHETIC_SETTINGS, indent=2) + "\n", encoding="utf-8"
        )
        bus_conf = home / "bus.conf"
        bus_conf.write_text(bus_mod["BUS_CONFIG"], encoding="utf-8")
        runtime_dir = home / "run"
        runtime_dir.mkdir(mode=0o700)
        mixed_log_path = home / "phase1-mixed.log"
        previous_log_path = home / "phase2-previous-tsx.log"

        env = {
            k: v
            for k, v in os.environ.items()
            if not k.startswith(("DBUS_", "GNOME_KEYRING_", "PATINA_", "IPTV_"))
            and k
            not in (
                "DISPLAY",
                "WAYLAND_DISPLAY",
                "XAUTHORITY",
                "SESSION_MANAGER",
                "XDG_CURRENT_DESKTOP",
                "DESKTOP_SESSION",
                "XDG_SESSION_TYPE",
                "XDG_SESSION_ID",
                "LD_LIBRARY_PATH",
                "LD_PRELOAD",
            )
        }
        env.update(
            HOME=str(home),
            XDG_RUNTIME_DIR=str(runtime_dir),
            XDG_CONFIG_HOME=str(home / "config"),
            XDG_DATA_HOME=str(home / ".local" / "share"),
            XDG_CACHE_HOME=str(home / "cache"),
            XDG_STATE_HOME=str(home / "state"),
            GIO_USE_VFS="local",
            GDK_BACKEND="x11",
            LIBGL_ALWAYS_SOFTWARE="1",
            RUST_LOG="info",
            NO_AT_BRIDGE="1",
        )
        cmd = [
            "xvfb-run",
            "-a",
            "-s",
            "-screen 0 1280x720x24",
            "dbus-run-session",
            f"--config-file={bus_conf}",
            "--",
            "bash",
            "-c",
            TWO_PHASE_LAUNCH_SCRIPT,
            "patina-rollback-rehearsal",
            str(mixed_launcher),
            str(mixed_log_path),
            str(previous_launcher),
            str(previous_log_path),
            str(run_ms),
        ]
        res = subprocess.run(cmd, env=env, cwd=home, text=True, capture_output=True, timeout=45)
        mixed_log = mixed_log_path.read_text(encoding="utf-8", errors="replace") if mixed_log_path.is_file() else ""
        previous_log = previous_log_path.read_text(encoding="utf-8", errors="replace") if previous_log_path.is_file() else ""
        if res.returncode != 0:
            raise RuntimeError(
                f"Rollback rehearsal exited with {res.returncode}\n"
                f"stderr: {res.stderr}\nphase1:\n{mixed_log}\nphase2:\n{previous_log}"
            )
        validate_phase_log("phase1-mixed", mixed_log)
        validate_phase_log("phase2-previous-tsx", previous_log)
        profile = verify_smoke_profile_artifacts(data_dir, SYNTHETIC_SETTINGS)
        return {
            "returncode": res.returncode,
            "mixed_log": mixed_log,
            "previous_log": previous_log,
            "profile": profile,
        }


def build_smoke_report(run_artifacts: list[str] | None = None) -> dict[str, object]:
    """Build an honest smoke-only report that NEVER qualifies for rollout.py.

    All rollout/continuity flags remain False so passing this file to
    ``mixed/rollout.py --rollback-evidence`` fails closed until the full
    interactive/persisted rollback scenario in ``mixed/rollout.md`` is run.
    """
    return {
        "platform": "linux",
        "kind": "launch-smoke-only",
        "tested": False,
        "renderer": "previous-tsx",
        "same_profile_restart_verified": False,
        "isolated_package_fallback_verified": False,
        "setting_continuity_verified": False,
        "migration_continuity_verified": False,
        "store_continuity_verified": False,
        "unverified_requirements": [
            "synthetic playlist import",
            "forward renderer settings edit and persisted readback",
            "previous TSX renderer settings readback, edit, and post-edit restart",
            "decrypted store content continuity across rollback",
        ],
        "run_artifacts": list(run_artifacts or []),
    }


def prepare_binaries(
    work: Path,
    mixed_binary: Path,
    previous_binary: Path,
    nsh_cli: Path,
) -> tuple[Path, Path, Path]:
    """Build the Screens TSX bundle and verify both current and previous TSX binaries."""
    tsx_dir = work / "tsx"
    tsx_dir.mkdir(parents=True, exist_ok=True)
    bundle = package_check.build_tsx_bundle(nsh_cli, tsx_dir)

    verified_mixed = work / "verified-mixed-patina"
    package_check.snapshot_release_binary(mixed_binary, bundle, verified_mixed)
    package_check.verify_embedded_binary(verified_mixed, bundle)

    # The installed previous candidate can be replaced by an updater between
    # verification and packaging. Stage only the private copy we inspected.
    verified_previous = work / "verified-previous-patina"
    shutil.copy2(previous_binary, verified_previous)
    verify_previous_binary(verified_previous, bundle)
    return verified_mixed, verified_previous, bundle


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--mixed-binary",
        type=Path,
        default=None,
        help="Path to the opt-in embedded TSX Linux binary (read-only).",
    )
    parser.add_argument(
        "--previous-binary",
        type=Path,
        default=os.environ.get("PATINA_LINUX_PREVIOUS_BINARY") or None,
        help="Path to the verified previous TSX Linux binary (read-only).",
    )
    parser.add_argument(
        "--mpv-lib",
        type=Path,
        default=Path(os.environ.get("PATINA_MPV_LIB", ROOT / "target/mpv-runtime-linux/lib")),
        help="Directory containing pinned libmpv.so.2.",
    )
    parser.add_argument(
        "--nsh-cli",
        type=Path,
        default=Path(os.environ.get("NSH_CLI", ROOT.parent / "nsh-patina/target/release/nsh")),
        help="Path to the pinned nsh CLI.",
    )
    parser.add_argument("--work-dir", type=Path, default=None)
    parser.add_argument(
        "--smoke-report-out",
        type=Path,
        default=None,
        help=(
            "Write a smoke-only JSON summary (all rollout/continuity flags remain "
            "False; never valid as mixed/rollout.py --rollback-evidence)."
        ),
    )
    parser.add_argument("--run-ms", type=int, default=3500)
    args = parser.parse_args()
    if args.previous_binary is None:
        parser.error("provide --previous-binary or PATINA_LINUX_PREVIOUS_BINARY")
    if args.mixed_binary is None:
        env_mixed = os.environ.get("PATINA_LINUX_MIXED_BINARY")
        if env_mixed:
            args.mixed_binary = Path(env_mixed)
        else:
            args.mixed_binary = ROOT / "target/mixed-desktop-screens-release/patina"

    def run_in(work: Path) -> int:
        verified_mixed, verified_previous, bundle = prepare_binaries(
            work,
            args.mixed_binary,
            args.previous_binary,
            args.nsh_cli,
        )

        mixed_archive = work / "Patina-mixed-screens-release-linux-x86_64.tar.gz"
        previous_archive = work / "Patina-previous-linux-x86_64.tar.gz"
        package_check.stage_package(verified_mixed, args.mpv_lib, work / "stage-mixed", mixed_archive)
        package_check.stage_package(verified_previous, args.mpv_lib, work / "stage-previous", previous_archive)

        extract_mixed = work / "extract-mixed"
        extract_previous = work / "extract-previous"
        extract_mixed.mkdir(parents=True, exist_ok=True)
        extract_previous.mkdir(parents=True, exist_ok=True)
        with tarfile.open(mixed_archive, "r:gz") as tar:
            tar.extractall(extract_mixed, filter="data")
        with tarfile.open(previous_archive, "r:gz") as tar:
            tar.extractall(extract_previous, filter="data")

        package_check.verify_embedded_binary(extract_mixed / "opt/patina/patina", bundle)
        previous_sha = verify_previous_binary(extract_previous / "opt/patina/patina", bundle)
        mixed_info = package_check.verify_extracted_package(extract_mixed)
        previous_info = package_check.verify_extracted_package(extract_previous)
        result = run_rollback_rehearsal(extract_mixed, extract_previous, run_ms=args.run_ms)

        print(f"MIXED_ARCHIVE_BYTES={mixed_archive.stat().st_size}")
        print(f"PREVIOUS_BUNDLE_SHA256={previous_sha}")
        print(f"PREVIOUS_ARCHIVE_BYTES={previous_archive.stat().st_size}")
        print(f"MIXED_MPV={mixed_info['mpv_resolved']}")
        print(f"PREVIOUS_MPV={previous_info['mpv_resolved']}")
        print(f"SQLITE_FILES={result['profile']['sqlite_files']}")
        print("--- PHASE1_MIXED_LOG ---")
        print(result["mixed_log"])
        print("--- PHASE2_PREVIOUS_TSX_LOG ---")
        print(result["previous_log"])

        if args.smoke_report_out:
            report = build_smoke_report()
            args.smoke_report_out.parent.mkdir(parents=True, exist_ok=True)
            args.smoke_report_out.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
            print(f"SMOKE_REPORT_WRITTEN={args.smoke_report_out}")
        return 0

    if args.work_dir:
        args.work_dir.mkdir(parents=True, exist_ok=True)
        return run_in(Path(tempfile.mkdtemp(prefix="rollback-", dir=args.work_dir.resolve())))
    with tempfile.TemporaryDirectory(prefix="patina-linux-rollback-") as tmp:
        return run_in(Path(tmp))


if __name__ == "__main__":
    raise SystemExit(main())
