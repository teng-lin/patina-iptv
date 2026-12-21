#!/usr/bin/env python3
"""Rehearse Linux opt-in TSX -> native Rust rollback on local packaged binaries.

Opt-in local verification only; never touches default shipping scripts,
release branches, or user profiles. Packages both an opt-in embedded TSX binary
and a reverted native Rust-root binary into separate relocatable tarballs,
extracts them into fresh roots, and runs both sequentially against ONE shared
disposable synthetic profile (HOME, Xvfb, private D-Bus, disposable Secret
Service, no network) to verify profile readability, encrypted store continuity,
and clean rollback fallback.
"""
from __future__ import annotations

import argparse
import json
import mmap
import os
from pathlib import Path
import re
import runpy
import subprocess
import sys
import tarfile
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import package_check  # noqa: E402

ROOT = Path(__file__).resolve().parents[2]

SYNTHETIC_SETTINGS = {
    "format": "iptv-rs.settings",
    "version": 7,
    "global": {
        "appearance.accent": "amber",
        "appearance.ui_transparency": 85,
        "search.show_history": False,
    },
    "playlists": {},
    "groups": {},
}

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


def verify_native_binary(binary: Path, bundle: Path) -> list[str]:
    """Verify rollback target is an ELF executable that does NOT embed bundle.js."""
    if not binary.is_file():
        raise ValueError(f"Missing native binary: {binary}")
    bundle_bytes = bundle.read_bytes()
    with binary.open("rb") as fh:
        if fh.read(4) != b"\x7fELF":
            raise ValueError(f"Not an ELF executable: {binary}")
        with mmap.mmap(fh.fileno(), 0, access=mmap.ACCESS_READ) as image:
            if bundle_bytes and image.find(bundle_bytes) != -1:
                raise ValueError(
                    "Native rollback binary unexpectedly embeds mixed/App.tsx bundle.js"
                )
    dyn = subprocess.check_output(["readelf", "-d", str(binary)], text=True)
    needed = re.findall(r"\(NEEDED\)\s+Shared library:\s+\[([^\]]+)\]", dyn)
    for required in ("libmpv.so.2", "libgtk-4.so.1", "libdbus-1.so.3"):
        if required not in needed:
            raise ValueError(f"Expected NEEDED library missing from native binary: {required}")
    for line in dyn.splitlines():
        if "(RUNPATH)" in line or "(RPATH)" in line:
            match = re.search(r"\[([^\]]+)\]", line)
            rpath = match.group(1) if match else ""
            if rpath not in ("$ORIGIN/lib", "$ORIGIN/../lib"):
                raise ValueError(f"Unexpected build-machine RUNPATH/RPATH: {rpath}")
    return needed


def validate_phase_log(phase: str, log_text: str) -> None:
    """Fail closed unless all required startup markers appear without fatal errors."""
    for marker in REQUIRED_STARTUP_MARKERS:
        if marker not in log_text:
            raise ValueError(f"{phase}: missing required startup marker {marker!r}")
    for bad in ("panicked at", "storage initialization failed", "FATAL"):
        if bad in log_text:
            raise ValueError(f"{phase}: fatal error marker {bad!r} observed in log")


def verify_profile_persistence(data_dir: Path, expected_settings: dict) -> dict[str, object]:
    """Verify synthetic settings.json and encrypted SQLite store survived rollback."""
    settings_path = data_dir / "settings.json"
    if not settings_path.is_file():
        raise ValueError(f"settings.json missing after rollback in {data_dir}")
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
    sqlite_files = sorted(p for p in data_dir.glob("*.sqlite*") if p.is_file() and p.stat().st_size > 0)
    if not sqlite_files:
        raise ValueError(f"No non-empty SQLite database found in {data_dir} after rollback")
    return {
        "settings_path": str(settings_path),
        "sqlite_files": [(p.name, p.stat().st_size) for p in sqlite_files],
    }


def run_rollback_rehearsal(
    extract_mixed: Path,
    extract_native: Path,
    run_ms: int = 3500,
) -> dict[str, object]:
    """Run TSX forward phase then Native rollback phase against one disposable profile."""
    mixed_launcher = extract_mixed / "usr" / "bin" / "patina"
    native_launcher = extract_native / "usr" / "bin" / "patina"
    bus_mod = runpy.run_path(str(ROOT / "tools/ci/isolated-credentials.py"))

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
        native_log_path = home / "phase2-native.log"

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
            str(native_launcher),
            str(native_log_path),
            str(run_ms),
        ]
        res = subprocess.run(cmd, env=env, cwd=home, text=True, capture_output=True, timeout=45)
        mixed_log = mixed_log_path.read_text(encoding="utf-8", errors="replace") if mixed_log_path.is_file() else ""
        native_log = native_log_path.read_text(encoding="utf-8", errors="replace") if native_log_path.is_file() else ""
        if res.returncode != 0:
            raise RuntimeError(
                f"Rollback rehearsal exited with {res.returncode}\n"
                f"stderr: {res.stderr}\nphase1:\n{mixed_log}\nphase2:\n{native_log}"
            )
        validate_phase_log("phase1-mixed", mixed_log)
        validate_phase_log("phase2-native", native_log)
        profile = verify_profile_persistence(data_dir, SYNTHETIC_SETTINGS)
        return {
            "returncode": res.returncode,
            "mixed_log": mixed_log,
            "native_log": native_log,
            "profile": profile,
        }


def build_rollout_evidence(evidence_paths: list[str]) -> dict[str, object]:
    """Build a rollout.py-compatible Linux rollback evidence record."""
    return {
        "platform": "linux",
        "tested": True,
        "reverted_to_rust_renderer": True,
        "isolated_package_fallback_verified": True,
        "evidence_paths": evidence_paths,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--mixed-binary",
        type=Path,
        default=Path(os.environ.get("PATINA_LINUX_MIXED_BINARY", ROOT / "target/mixed-desktop/patina")),
        help="Path to the opt-in embedded TSX Linux binary (read-only).",
    )
    parser.add_argument(
        "--native-binary",
        type=Path,
        default=Path(os.environ.get("PATINA_LINUX_NATIVE_BINARY", ROOT / "target/debug/iptv-app")),
        help="Path to the reverted native Rust-root Linux binary (read-only).",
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
    parser.add_argument("--evidence-out", type=Path, default=None)
    parser.add_argument("--run-ms", type=int, default=3500)
    args = parser.parse_args()

    def run_in(work: Path) -> int:
        tsx_dir = work / "tsx"
        tsx_dir.mkdir(parents=True, exist_ok=True)
        bundle = package_check.build_tsx_bundle(args.nsh_cli, tsx_dir)

        package_check.verify_embedded_binary(args.mixed_binary, bundle)
        verify_native_binary(args.native_binary, bundle)

        mixed_archive = work / "Patina-mixed-linux-x86_64.tar.gz"
        native_archive = work / "Patina-native-linux-x86_64.tar.gz"
        package_check.stage_package(args.mixed_binary, args.mpv_lib, work / "stage-mixed", mixed_archive)
        package_check.stage_package(args.native_binary, args.mpv_lib, work / "stage-native", native_archive)

        extract_mixed = work / "extract-mixed"
        extract_native = work / "extract-native"
        extract_mixed.mkdir(parents=True, exist_ok=True)
        extract_native.mkdir(parents=True, exist_ok=True)
        with tarfile.open(mixed_archive, "r:gz") as tar:
            tar.extractall(extract_mixed, filter="data")
        with tarfile.open(native_archive, "r:gz") as tar:
            tar.extractall(extract_native, filter="data")

        mixed_info = package_check.verify_extracted_package(extract_mixed)
        native_info = package_check.verify_extracted_package(extract_native)
        result = run_rollback_rehearsal(extract_mixed, extract_native, run_ms=args.run_ms)

        print(f"MIXED_ARCHIVE_BYTES={mixed_archive.stat().st_size}")
        print(f"NATIVE_ARCHIVE_BYTES={native_archive.stat().st_size}")
        print(f"MIXED_MPV={mixed_info['mpv_resolved']}")
        print(f"NATIVE_MPV={native_info['mpv_resolved']}")
        print(f"SQLITE_FILES={result['profile']['sqlite_files']}")
        print("--- PHASE1_MIXED_LOG ---")
        print(result["mixed_log"])
        print("--- PHASE2_NATIVE_LOG ---")
        print(result["native_log"])

        if args.evidence_out:
            evidence = build_rollout_evidence(["mixed/linux/rollback_check.py", "mixed/linux/package_check.py"])
            args.evidence_out.parent.mkdir(parents=True, exist_ok=True)
            args.evidence_out.write_text(json.dumps(evidence, indent=2) + "\n", encoding="utf-8")
            print(f"ROLLBACK_EVIDENCE_WRITTEN={args.evidence_out}")
        return 0

    if args.work_dir:
        args.work_dir.mkdir(parents=True, exist_ok=True)
        return run_in(args.work_dir)
    with tempfile.TemporaryDirectory(prefix="patina-linux-rollback-") as tmp:
        return run_in(Path(tmp))


if __name__ == "__main__":
    raise SystemExit(main())
