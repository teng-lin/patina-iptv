#!/usr/bin/env python3
"""Stage, archive, extract, and launch an isolated Linux pilot package.

Opt-in local check only; never modifies tools/ci/package-linux.sh or shipping
packaging outputs. Mirrors package-linux.sh's /opt/patina layout into a
relocatable tarball, extracts into a fresh root, verifies ELF/bundle/desktop
invariants, and launches the extracted binary under a private Xvfb display,
private D-Bus session, disposable Secret Service, and disposable HOME.
"""
from __future__ import annotations

import argparse
import json
import mmap
import os
from pathlib import Path
import re
import runpy
import shutil
import subprocess
import sys
import tarfile
import tempfile

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))
from mixed.desktop_artifact import (
    SCREENS_ENTRY,
    SETTINGS_ENTRY,
    sha256_file,
    verify_bundle_file,
    verify_release_inputs,
)

RUNTIME_PIN = ROOT / "tools/mpv-runtime-unix/runtime-linux.json"
STARTUP_TIMEOUT_MS = 15000
APP_ID = "com.hantekllc.iptvrs"
DESKTOP_TEMPLATE = """[Desktop Entry]
Type=Application
Name=Patina
Comment=Patina IPTV player (mixed Settings pilot)
Exec=patina
Icon=com.hantekllc.iptvrs
Terminal=false
Categories=AudioVideo;Video;TV;
"""

LAUNCH_SCRIPT = """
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
    wait "$broker" 2>/dev/null || true
}
trap cleanup EXIT
gdbus wait --session --timeout 10 org.freedesktop.secrets
"$1" >"$2" 2>&1 &
app_pid=$!

require_running() {
    if ! kill -0 "$app_pid" 2>/dev/null; then
        status=0
        wait "$app_pid" || status=$?
        app_pid=""
        echo "Patina exited before completing the launch check (status $status)" >&2
        if [ "$status" -eq 0 ]; then
            exit 1
        fi
        exit "$status"
    fi
}

startup_complete() {
    [ -f "$1" ] &&
    grep -Fq "iptv startup: rust root" "$1" &&
    grep -Fq "iptv startup: settings loaded" "$1" &&
    grep -Fq "iptv startup: store opened" "$1" &&
    grep -Fq "iptv mpv: rendering through GTK's GL context" "$1" &&
    grep -Fq "iptv startup: splash hidden" "$1"
}

# Readiness and dwell have independent budgets: the startup splash can take
# longer than the default dwell to disappear.
elapsed=0
while ! startup_complete "$2"; do
    require_running
    if [ "$elapsed" -ge "$4" ]; then
        echo "Patina did not complete startup within the launch deadline" >&2
        exit 1
    fi
    sleep 0.25
    elapsed=$((elapsed + 250))
done

elapsed=0
while [ "$elapsed" -lt "$3" ]; do
    require_running
    sleep 0.25
    elapsed=$((elapsed + 250))
done
require_running
kill -TERM "$app_pid"
status=0
wait "$app_pid" || status=$?
app_pid=""
# TERM is the expected termination of the smoke-test process.
if [ "$status" -ne 0 ] && [ "$status" -ne 143 ]; then
    exit "$status"
fi
"""


def build_tsx_bundle(nsh_cli: Path, stage: Path, entry: str = SETTINGS_ENTRY) -> Path:
    if entry not in (SETTINGS_ENTRY, SCREENS_ENTRY):
        raise ValueError(f"Unsupported desktop entry: {entry!r}")
    subprocess.run([str(nsh_cli), "check", entry], cwd=ROOT, check=True)
    subprocess.run([str(nsh_cli), "build", entry, "-o", str(stage)], cwd=ROOT, check=True)
    bundle = stage / "bundle.js"
    if not bundle.is_file() or bundle.stat().st_size == 0:
        raise ValueError("nsh build did not produce a non-empty bundle.js")
    verify_bundle_file(bundle, screens=entry == SCREENS_ENTRY, subject="Linux")
    return bundle


def snapshot_release_binary(
    binary: Path, bundle: Path, snapshot: Path, *, screens: bool = False
) -> Path:
    """Check builder evidence against a private copy of the exact input bytes."""
    # The builder can replace the published executable while verification runs.
    # Verify the private copy and use that same copy for the package.
    shutil.copy2(binary, snapshot)
    verify_release_inputs(binary, snapshot, bundle, screens=screens)
    verify_bundle_file(bundle, screens=screens, subject="Linux")
    return snapshot


def verify_embedded_binary(
    binary: Path, bundle: Path, *, screens: bool | None = None
) -> list[str]:
    """Verify ELF executable embeds the exact bundle and leaks no build RUNPATH."""
    if not binary.is_file():
        raise ValueError(f"Missing binary: {binary}")
    bundle_bytes = bundle.read_bytes()
    with binary.open("rb") as fh:
        if fh.read(4) != b"\x7fELF":
            raise ValueError(f"Not an ELF executable: {binary}")
        with mmap.mmap(fh.fileno(), 0, access=mmap.ACCESS_READ) as image:
            if not bundle_bytes or image.find(bundle_bytes) == -1:
                raise ValueError("Executable does not embed the compiled TSX bundle")
    if screens is not None:
        verify_bundle_file(bundle, screens=screens, subject="Linux")
    dyn = subprocess.check_output(["readelf", "-d", str(binary)], text=True)
    needed = re.findall(r"\(NEEDED\)\s+Shared library:\s+\[([^\]]+)\]", dyn)
    for required in ("libmpv.so.2", "libgtk-4.so.1", "libdbus-1.so.3"):
        if required not in needed:
            raise ValueError(f"Expected NEEDED library missing: {required}")
    for line in dyn.splitlines():
        if "(RUNPATH)" in line or "(RPATH)" in line:
            match = re.search(r"\[([^\]]+)\]", line)
            rpath = match.group(1) if match else ""
            if rpath not in ("$ORIGIN/lib", "$ORIGIN/../lib"):
                raise ValueError(f"Unexpected build-machine RUNPATH/RPATH: {rpath}")
    return needed


def verify_pinned_mpv(library: Path) -> None:
    """Check the library bytes against the repository pin, not its directory."""
    if not library.is_file():
        raise ValueError(f"Pinned libmpv.so.2 not found at {library}")
    manifest = json.loads(RUNTIME_PIN.read_text(encoding="utf-8"))
    digest = sha256_file(library)
    if digest != manifest["library_sha256"]:
        raise ValueError(f"Pinned libmpv.so.2 checksum mismatch: {library}")


def stage_package(
    binary: Path,
    mpv_lib_dir: Path,
    stage_root: Path,
    archive_path: Path,
) -> Path:
    """Stage package-linux.sh's /opt/patina layout and archive into a tarball."""
    libmpv = mpv_lib_dir / "libmpv.so.2"
    verify_pinned_mpv(libmpv)

    opt_dir = stage_root / "opt" / "patina"
    lib_dir = opt_dir / "lib"
    bin_dir = stage_root / "usr" / "bin"
    apps_dir = stage_root / "usr" / "share" / "applications"
    icon_dir = stage_root / "usr" / "share" / "icons" / "hicolor" / "256x256" / "apps"
    for d in (lib_dir, bin_dir, apps_dir, icon_dir):
        d.mkdir(parents=True, exist_ok=True)

    staged_bin = opt_dir / "patina"
    shutil.copy2(binary, staged_bin)
    staged_bin.chmod(0o755)
    shutil.copy2(libmpv, lib_dir / "libmpv.so.2")
    verify_pinned_mpv(lib_dir / "libmpv.so.2")
    if shutil.which("patchelf"):
        subprocess.run(["patchelf", "--set-rpath", "$ORIGIN/lib", str(staged_bin)], check=True)

    shutil.copy2(ROOT / "LICENSE", opt_dir / "LICENSE")
    shutil.copy2(ROOT / "crates/iptv-app/fonts/OFL.txt", opt_dir / "OFL.txt")
    (opt_dir / "patina-package").write_text("mixed-tarball\n", encoding="utf-8")

    launcher = bin_dir / "patina"
    launcher.write_text(
        "#!/bin/sh\n"
        "set -eu\n"
        'ROOT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)\n'
        'export MALLOC_ARENA_MAX="${MALLOC_ARENA_MAX:-2}"\n'
        'export LD_LIBRARY_PATH="$ROOT_DIR/opt/patina/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"\n'
        'export IPTV_RS_MPV_LIB_DIR="$ROOT_DIR/opt/patina/lib"\n'
        'cd "$ROOT_DIR/opt/patina"\n'
        'exec "./patina" "$@"\n',
        encoding="utf-8",
    )
    launcher.chmod(0o755)

    desktop_file = apps_dir / f"{APP_ID}.desktop"
    desktop_file.write_text(DESKTOP_TEMPLATE, encoding="utf-8")
    if shutil.which("desktop-file-validate"):
        subprocess.run(["desktop-file-validate", str(desktop_file)], check=True)
    shutil.copy2(ROOT / "art/icon/play-512.png", icon_dir / f"{APP_ID}.png")

    with tarfile.open(archive_path, "w:gz") as tar:
        for entry in sorted(stage_root.iterdir()):
            tar.add(entry, arcname=entry.name)
    return archive_path


def verify_extracted_package(extract_root: Path) -> dict[str, str]:
    """Verify extracted package layout and libmpv resolution via ldd."""
    launcher = extract_root / "usr" / "bin" / "patina"
    binary = extract_root / "opt" / "patina" / "patina"
    lib_dir = extract_root / "opt" / "patina" / "lib"
    libmpv = lib_dir / "libmpv.so.2"
    desktop = extract_root / "usr" / "share" / "applications" / f"{APP_ID}.desktop"

    for p in (launcher, binary, libmpv, desktop, extract_root / "opt/patina/LICENSE"):
        if not p.is_file():
            raise ValueError(f"Extracted package missing required file: {p}")

    verify_pinned_mpv(libmpv)
    if shutil.which("desktop-file-validate"):
        subprocess.run(["desktop-file-validate", str(desktop)], check=True)

    env = dict(os.environ, LD_LIBRARY_PATH=str(lib_dir.resolve()))
    ldd_out = subprocess.check_output(["ldd", str(binary)], env=env, text=True)
    mpv_line = next((line.strip() for line in ldd_out.splitlines() if "libmpv.so.2" in line), "")
    expected_resolved = str(libmpv.resolve())
    mapped = re.fullmatch(r"libmpv\.so\.2\s+=>\s+(.+)\s+\(0x[0-9a-fA-F]+\)", mpv_line)
    if not mapped or Path(mapped[1]).resolve() != libmpv.resolve():
        raise ValueError(
            f"libmpv.so.2 did not resolve to packaged runtime ({expected_resolved}): {mpv_line}"
        )
    if "not found" in ldd_out:
        missing = [l.strip() for l in ldd_out.splitlines() if "not found" in l]
        raise ValueError(f"Unresolved shared libraries in extracted package: {missing}")
    return {"mpv_resolved": mpv_line, "launcher": str(launcher)}


def launch_extracted_isolated(extract_root: Path, run_ms: int = 3500) -> tuple[int, str]:
    """Launch the extracted package under private Xvfb, D-Bus, keyring, and HOME."""
    if run_ms <= 0:
        raise ValueError("Launch dwell time must be positive")
    launcher = extract_root / "usr" / "bin" / "patina"
    bus_mod = runpy.run_path(str(ROOT / "tools/ci/isolated-credentials.py"))
    with tempfile.TemporaryDirectory(prefix="patina-linux-pkg-home-") as tmp:
        home = Path(tmp).resolve()
        bus_conf = home / "bus.conf"
        bus_conf.write_text(bus_mod["BUS_CONFIG"], encoding="utf-8")
        runtime_dir = home / "run"
        runtime_dir.mkdir(mode=0o700)
        log_file = home / "launch.log"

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
            XDG_DATA_HOME=str(home / "data"),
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
            LAUNCH_SCRIPT,
            "patina-pkg-launch",
            str(launcher),
            str(log_file),
            str(run_ms),
            str(STARTUP_TIMEOUT_MS),
        ]
        verify_pinned_mpv(extract_root / "opt/patina/lib/libmpv.so.2")
        # Account for D-Bus readiness, startup, the requested dwell and cleanup.
        timeout = 10 + (STARTUP_TIMEOUT_MS + run_ms) / 1000 + 5
        res = subprocess.run(cmd, env=env, cwd=home, text=True, capture_output=True, timeout=timeout)
        log_text = log_file.read_text(encoding="utf-8", errors="replace") if log_file.is_file() else ""
        if res.stderr:
            log_text = f"{log_text}\n--- wrapper stderr ---\n{res.stderr}".strip()
        return res.returncode, log_text


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--binary",
        type=Path,
        default=None,
        help="Path to the opt-in embedded Linux binary (read-only).",
    )
    parser.add_argument(
        "--profile", choices=("debug", "release"), default="debug",
        help="Release requires an explicit --binary and matching builder artifact.json.",
    )
    parser.add_argument(
        "--screens", action="store_true",
        help="Verify the opt-in mixed/Lab.tsx release artifact built with mixed-screens.",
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
    parser.add_argument(
        "--work-dir",
        type=Path,
        default=None,
        help="Optional working directory (cleaned automatically if omitted).",
    )
    parser.add_argument("--run-ms", type=int, default=3500, help="Post-startup isolated launch dwell time in ms.")
    parser.add_argument("--skip-launch", action="store_true", help="Verify package/extract only.")
    args = parser.parse_args()
    if args.screens and args.profile != "release":
        parser.error("--screens requires --profile release")
    if args.profile == "release" and args.binary is None:
        parser.error("--profile release requires explicit --binary")
    if args.binary is None:
        args.binary = Path(os.environ.get("PATINA_LINUX_MIXED_BINARY", ROOT / "target/mixed-desktop/patina"))
    if not args.skip_launch and args.run_ms <= 0:
        parser.error("--run-ms must be positive")

    entry = SCREENS_ENTRY if args.screens else SETTINGS_ENTRY

    def run_in(work: Path) -> int:
        tsx_dir = work / "tsx"
        stage_dir = work / "stage"
        extract_dir = work / "extract"
        archive_name = "Patina-mixed-linux-x86_64.tar.gz"
        if args.profile == "release":
            mode = "mixed-screens" if args.screens else "mixed"
            archive_name = f"Patina-{mode}-release-linux-x86_64.tar.gz"
        archive_path = work / archive_name
        tsx_dir.mkdir(parents=True, exist_ok=True)
        extract_dir.mkdir(parents=True, exist_ok=True)

        bundle = build_tsx_bundle(args.nsh_cli, tsx_dir, entry)
        binary = args.binary
        if args.profile == "release":
            binary = snapshot_release_binary(binary, bundle, work / "release-input", screens=args.screens)
        needed = verify_embedded_binary(binary, bundle, screens=args.screens)
        stage_package(binary, args.mpv_lib, stage_dir, archive_path)
        archive_bytes = archive_path.stat().st_size

        with tarfile.open(archive_path, "r:gz") as tar:
            tar.extractall(extract_dir, filter="data")

        if args.profile == "release":
            verify_embedded_binary(extract_dir / "opt/patina/patina", bundle, screens=args.screens)
        extracted = verify_extracted_package(extract_dir)
        if args.profile == "release":
            print("VERIFIED_PROFILE=release")
            print(f"VERIFIED_ENTRY={entry}")
            print(f"ARCHIVE_PATH={archive_path}")
        print(f"EMBEDDED_BUNDLE_BYTES={bundle.stat().st_size}")
        print(f"NEEDED_COUNT={len(needed)}")
        print(f"ARCHIVE_BYTES={archive_bytes}")
        print(f"MPV_RESOLVED={extracted['mpv_resolved']}")

        if not args.skip_launch:
            rc, log_text = launch_extracted_isolated(extract_dir, run_ms=args.run_ms)
            print(f"LAUNCH_RC={rc}")
            print("--- LAUNCH_LOG ---")
            print(log_text)
            if rc != 0:
                return rc
        return 0

    if args.work_dir:
        args.work_dir.mkdir(parents=True, exist_ok=True)
        if args.profile == "release":
            # Never reuse a previous verification's stage, bundle or extraction.
            return run_in(Path(tempfile.mkdtemp(prefix="release-", dir=args.work_dir)))
        return run_in(args.work_dir)
    with tempfile.TemporaryDirectory(prefix="patina-linux-pkg-") as tmp:
        return run_in(Path(tmp))


if __name__ == "__main__":
    raise SystemExit(main())
