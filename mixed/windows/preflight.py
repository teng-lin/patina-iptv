#!/usr/bin/env python3
"""Portable Windows packaging preflight and staged-artifact inspector.

Runs on macOS, Linux, or Windows without a Windows toolchain or Cargo build.
Explicitly separates portable contract/artifact checks from Windows-native
runtime behaviors (startup, LoadLibraryExW, Inno install/uninstall, IME, and
assistive technology) that remain UNVERIFIED until run on Windows.
"""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import struct
import sys

REPO_ROOT = Path(__file__).resolve().parents[2]
REQUIRED_ICON_SIZES = {16, 24, 32, 48, 64, 128, 256}

UNVERIFIED_WINDOWS_NATIVE_CHECKS = [
    "windows_native_startup_and_wm_close",
    "windows_dll_load_probe_libmpv_angle_iptv_tunnel",
    "windows_inno_setup_install_upgrade_uninstall_rollback",
    "windows_physical_ime_composition",
    "windows_accessibility_narrator_nvda",
]

REQUIRED_BASE_STAGE_FILES = (
    "Patina.exe",
    "patina-package",
    "icon.ico",
    "libmpv-2.dll",
    "vcruntime140.dll",
    "vcruntime140_1.dll",
    "LICENSE",
    "notices/THIRD-PARTY.html",
    "notices/components.json",
    "notices/OFL.txt",
    "notices/NOTICE-pyatv.md",
    "notices/MSVC-RUNTIME.txt",
    "notices/nsh-tv/LICENSE",
    "notices/nsh-tv/README.md",
    "notices/libmpv/components.json",
    "notices/libmpv/sources.lock.json",
    "notices/libmpv/SOURCE.txt",
    "notices/libmpv/NOTICE.txt",
)

REQUIRED_BASE_STAGE_DIRS = (
    "notices/libmpv/licenses",
    "notices/libmpv/build-config",
)

REQUIRED_VPN_FILES = (
    "iptv_tunnel.dll",
    "notices/native-crypto/BoringSSL-LICENSE.txt",
    "notices/native-crypto/AWS-LC-LICENSE.txt",
)


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 16), b""):
            h.update(chunk)
    return h.hexdigest()


def parse_ico_sizes(ico_bytes: bytes) -> set[int]:
    if len(ico_bytes) < 6:
        raise ValueError("icon.ico too small")
    reserved, kind, count = struct.unpack_from("<HHH", ico_bytes, 0)
    if reserved != 0 or kind != 1 or count == 0:
        raise ValueError(f"invalid ICO header (reserved={reserved}, kind={kind}, count={count})")
    if len(ico_bytes) < 6 + 16 * count:
        raise ValueError("truncated ICO directory")
    sizes: set[int] = set()
    for i in range(count):
        width, height, _colors, _res, _planes, _bits, length, offset = struct.unpack_from(
            "<BBBBHHII", ico_bytes, 6 + 16 * i
        )
        w = width or 256
        h = height or 256
        if w != h:
            raise ValueError(f"non-square icon entry {w}x{h}")
        if offset + length > len(ico_bytes) or length == 0:
            raise ValueError(f"truncated icon payload for {w}x{h}")
        sizes.add(w)
    return sizes


def _check_marker(repo_root: Path, rel: str, substring: str, errors: list[str]) -> None:
    path = repo_root / rel
    if not path.is_file():
        errors.append(f"missing required contract file: {rel}")
        return
    if substring not in path.read_text(encoding="utf-8"):
        errors.append(f"contract marker {substring!r} missing from {rel}")


def verify_contracts(repo_root: Path) -> list[str]:
    """Verify static Windows packaging, DLL, installer, and TSX preflight contracts."""
    errors: list[str] = []

    # 1. Core Windows build/package/workflow scripts and markers.
    markers = [
        ("tools/package-windows.ps1", "check-windows-icon.py"),
        ("tools/package-windows.ps1", "windows-notices.py"),
        ("tools/package-windows.ps1", "windows-installer.iss"),
        ("tools/package-windows.ps1", "'patina-package'), 'exe'"),
        ("tools/package-windows.ps1", "iptv_tunnel.dll"),
        ("tools/package-windows.ps1", "vcruntime140.dll"),
        ("tools/package-windows.ps1", "vcruntime140_1.dll"),
        ("tools/build-windows.ps1", "fetch-mpv-windows.ps1"),
        ("tools/build-windows.ps1", "libmpv-2.dll"),
        ("tools/ci/check-windows-package.ps1", "patina_tunnel_v1"),
        ("tools/ci/check-windows-package.ps1", "LoadLibraryExW(path, IntPtr.Zero, 0x1000 | 0x100)"),
        ("tools/ci/check-windows-package.ps1", "synthetic-settings.txt"),
        ("tools/ci/windows-installer.iss", '#define PatinaMutex "Local\\com.hantekllc.iptvrs.running"'),
        ("tools/ci/windows-installer.iss", "AppId=com.hantekllc.iptvrs"),
        ("tools/ci/windows-installer.iss", "PrivilegesRequired=lowest"),
        ("tools/ci/windows-installer.iss", "{param:PatinaUpdate|0}"),
        (".github/workflows/windows-package-check.yml", "./tools/package-windows.ps1"),
        (".github/workflows/windows-package-check.yml", "./tools/ci/check-windows-package.ps1"),
        (".github/workflows/unsigned-candidate.yml", "./tools/package-windows.ps1"),
        (".github/workflows/release.yml", "./tools/ci/check-windows-package.ps1"),
        ("crates/iptv-runtime/src/native/app_updates.rs", r'const INSTALL_MUTEX: &str = r"Local\com.hantekllc.iptvrs.running";'),
        ("crates/iptv-runtime/src/native/app_updates/windows.rs", '"/PatinaUpdate=1", "/NORESTART", "/NOCLOSEAPPLICATIONS"'),
        ("crates/iptv-app/src/main.rs", "iptv_app::hold_install_mutex();"),
        ("crates/iptv-app/src/main.rs", '#![cfg_attr(windows, windows_subsystem = "windows")]'),
        ("crates/iptv-app/build.rs", 'Ok("linux" | "macos" | "windows")'),
        ("crates/iptv-app/build.rs", 'embed_resource::compile_for("windows.rc"'),
        ("crates/iptv-app/windows.rc", '1 ICON "icon.ico"'),
        ("crates/iptv-app/src/host/native/credential_key/vpn/engine.rs", 'const WINDOWS_ENGINE: &str = "iptv_tunnel.dll";'),
        ("crates/iptv-app/src/host/native/credential_key/vpn/engine.rs", "LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR"),
        ("crates/iptv-app/src/host/native/credential_key/vpn/engine.rs", 'b"patina_tunnel_v1\\0"'),
        ("crates/iptv-player-mpv/src/mpv/ffi.rs", '#[cfg_attr(windows, link(name = "libmpv-2", kind = "raw-dylib"))]'),
        ("mixed/build_desktop.py", 'ext = ".exe" if host == "Windows" else ""'),
        ("mixed/build_desktop.py", '"mixed-ui"'),
    ]
    for rel, sub in markers:
        _check_marker(repo_root, rel, sub, errors)

    # 2. Pinned Windows mpv + ANGLE runtime manifest.
    pin_path = repo_root / "tools/mpv-runtime/runtime.json"
    if not pin_path.is_file():
        errors.append("missing tools/mpv-runtime/runtime.json")
    else:
        pin = json.loads(pin_path.read_text(encoding="utf-8"))
        if pin.get("schema") != 1:
            errors.append(f"unexpected runtime.json schema: {pin.get('schema')!r}")
        for key in ("sha256", "dll_sha256", "source_sha256"):
            val = pin.get(key)
            if not isinstance(val, str) or len(val) != 64 or any(c not in "0123456789abcdef" for c in val):
                errors.append(f"invalid {key} in tools/mpv-runtime/runtime.json")
        egl = pin.get("egl_dll_sha256")
        gles = pin.get("gles_dll_sha256")
        if bool(egl) != bool(gles):
            errors.append("incomplete ANGLE pins in tools/mpv-runtime/runtime.json")
        for key, val in (("egl_dll_sha256", egl), ("gles_dll_sha256", gles)):
            if val is not None and (
                not isinstance(val, str) or len(val) != 64 or any(c not in "0123456789abcdef" for c in val)
            ):
                errors.append(f"invalid {key} in tools/mpv-runtime/runtime.json")

    # 3. Source icon.ico contains all 7 required Windows icon sizes.
    ico_path = repo_root / "crates/iptv-app/icon.ico"
    if not ico_path.is_file():
        errors.append("missing crates/iptv-app/icon.ico")
    else:
        try:
            sizes = parse_ico_sizes(ico_path.read_bytes())
            if sizes != REQUIRED_ICON_SIZES:
                errors.append(f"crates/iptv-app/icon.ico sizes {sorted(sizes)} != {sorted(REQUIRED_ICON_SIZES)}")
        except ValueError as exc:
            errors.append(f"invalid crates/iptv-app/icon.ico: {exc}")

    # 4. Retirement inventory keeps Windows package rust-native and pilot unverified until proven.
    inv_path = repo_root / "mixed/retirement-inventory.json"
    if not inv_path.is_file():
        errors.append("missing mixed/retirement-inventory.json")
    else:
        inv = json.loads(inv_path.read_text(encoding="utf-8"))
        by_id = {e["id"]: e for e in inv.get("entries", [])}
        win_pkg = by_id.get("windows-package")
        win_pilot = by_id.get("windows-embedded-pilot")
        if not win_pkg or win_pkg.get("settings_renderer") != "rust-native" or win_pkg.get("retirement_ready"):
            errors.append("windows-package must remain rust-native and retirement_ready=false")
        if not win_pilot or win_pilot.get("settings_renderer") != "tsx-embedded":
            errors.append("windows-embedded-pilot missing or wrong renderer in retirement-inventory.json")
        elif win_pilot.get("retirement_ready"):
            errors.append("windows-embedded-pilot cannot be retirement_ready=true without Windows native evidence")

    return errors


def inspect_stage(
    stage_dir: Path,
    runtime_pin_path: Path,
    expected_ico_path: Path,
    *,
    expect_vpn: bool = True,
    expect_mixed_ui: bool = False,
    bundle_path: Path | None = None,
    dep_info_path: Path | None = None,
    expected_package_marker: str = "exe",
) -> list[str]:
    """Inspect a staged Windows package directory (portable across OSes)."""
    errors: list[str] = []
    if not stage_dir.is_dir():
        return [f"stage directory does not exist: {stage_dir}"]

    for rel in REQUIRED_BASE_STAGE_FILES:
        p = stage_dir / rel
        if not p.is_file() or p.stat().st_size == 0:
            errors.append(f"missing or empty staged file: {rel}")

    for rel in REQUIRED_BASE_STAGE_DIRS:
        p = stage_dir / rel
        if not p.is_dir():
            errors.append(f"missing staged directory: {rel}")

    # Exact patina-package marker (no trailing newline).
    marker_path = stage_dir / "patina-package"
    if marker_path.is_file():
        actual_marker = marker_path.read_text(encoding="utf-8")
        if actual_marker != expected_package_marker:
            errors.append(
                f"patina-package marker {actual_marker!r} != expected {expected_package_marker!r}"
            )

    # PE magic check on Patina.exe.
    exe_path = stage_dir / "Patina.exe"
    exe_bytes = b""
    if exe_path.is_file():
        exe_bytes = exe_path.read_bytes()
        if not exe_bytes.startswith(b"MZ"):
            errors.append("Patina.exe does not start with Windows PE MZ header")

    # Icon bytes and size check.
    staged_ico = stage_dir / "icon.ico"
    if staged_ico.is_file() and expected_ico_path.is_file():
        ico_bytes = staged_ico.read_bytes()
        if ico_bytes != expected_ico_path.read_bytes():
            errors.append("staged icon.ico differs from crates/iptv-app/icon.ico")
        try:
            sizes = parse_ico_sizes(ico_bytes)
            if sizes != REQUIRED_ICON_SIZES:
                errors.append(f"staged icon.ico sizes {sorted(sizes)} != {sorted(REQUIRED_ICON_SIZES)}")
        except ValueError as exc:
            errors.append(f"invalid staged icon.ico: {exc}")

    # Pinned libmpv and optional ANGLE DLL hashes against runtime.json and components.json.
    pin = json.loads(runtime_pin_path.read_text(encoding="utf-8"))
    comp_path = stage_dir / "notices/libmpv/components.json"
    inventory = json.loads(comp_path.read_text(encoding="utf-8")) if comp_path.is_file() else {}
    build_meta = inventory.get("build", {})

    mpv_dll = stage_dir / "libmpv-2.dll"
    if mpv_dll.is_file():
        actual = sha256_file(mpv_dll)
        if actual != pin.get("dll_sha256") or actual != build_meta.get("dll_sha256"):
            errors.append("staged libmpv-2.dll SHA-256 does not match pinned runtime/components inventory")

    egl_expected = pin.get("egl_dll_sha256")
    gles_expected = pin.get("gles_dll_sha256")
    if bool(egl_expected) != bool(gles_expected):
        errors.append("incomplete ANGLE pins in runtime.json")
    for dll_name, expected, key in (
        ("libEGL.dll", egl_expected, "egl_dll_sha256"),
        ("libGLESv2.dll", gles_expected, "gles_dll_sha256"),
    ):
        dll_path = stage_dir / dll_name
        if expected:
            if not dll_path.is_file():
                errors.append(f"missing pinned ANGLE DLL: {dll_name}")
            else:
                actual = sha256_file(dll_path)
                if actual != expected or actual != build_meta.get(key):
                    errors.append(f"staged {dll_name} SHA-256 does not match pinned runtime/components inventory")
        elif dll_path.exists():
            errors.append(f"unexpected unpinned {dll_name} in stage")

    # VPN engine DLL + native crypto notices.
    vpn_dll = stage_dir / "iptv_tunnel.dll"
    if expect_vpn:
        for rel in REQUIRED_VPN_FILES:
            p = stage_dir / rel
            if not p.is_file() or p.stat().st_size == 0:
                errors.append(f"missing or empty VPN engine file: {rel}")
    elif vpn_dll.exists():
        errors.append("unexpected iptv_tunnel.dll in stage built with --no-vpn")

    # Optional TSX mixed-ui verification (bundle bytes embedded + .d dep-info excludes Rust renderer).
    if expect_mixed_ui:
        if not bundle_path or not bundle_path.is_file():
            errors.append("mixed-ui inspection requires --bundle pointing to compiled bundle.js")
        else:
            bundle_bytes = bundle_path.read_bytes()
            if not bundle_bytes:
                errors.append("compiled bundle.js is empty")
            elif bundle_bytes not in exe_bytes:
                errors.append("Patina.exe does not contain the compiled TSX bundle bytes")
        if not dep_info_path or not dep_info_path.is_file():
            errors.append("mixed-ui inspection requires --dep-info pointing to Cargo .d file")
        else:
            inputs = dep_info_path.read_text(encoding="utf-8").replace("\\", "/")
            for component in ("mixed", "device", "model/contract", "view", "editors"):
                present = f"/screens/settings_view/{component}.rs" in inputs
                expected_present = component not in ("view", "editors")
                if present != expected_present:
                    errors.append(
                        f"unexpected Settings renderer dependency {component} "
                        f"(present={present}, expected={expected_present})"
                    )

    return errors


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="cmd")

    p_contracts = sub.add_parser("contracts", help="Audit Windows packaging/TSX contracts in the repo")
    p_contracts.add_argument("--json", action="store_true", help="Emit JSON output")

    p_stage = sub.add_parser("inspect-stage", help="Inspect a staged Windows package directory")
    p_stage.add_argument("stage_dir", type=Path, help="Path to staged Patina directory")
    p_stage.add_argument("--runtime-pin", type=Path, default=REPO_ROOT / "tools/mpv-runtime/runtime.json")
    p_stage.add_argument("--expected-icon", type=Path, default=REPO_ROOT / "crates/iptv-app/icon.ico")
    p_stage.add_argument("--no-vpn", action="store_true", help="Expect PATINA_VPN=0 layout without iptv_tunnel.dll")
    p_stage.add_argument("--expect-mixed-ui", action="store_true", help="Require embedded TSX bundle and no Rust renderer deps")
    p_stage.add_argument("--bundle", type=Path, default=None, help="Compiled bundle.js for --expect-mixed-ui")
    p_stage.add_argument("--dep-info", type=Path, default=None, help="Cargo .d dep-info for --expect-mixed-ui")
    p_stage.add_argument("--package-marker", default="exe", help="Expected patina-package marker content")
    p_stage.add_argument("--json", action="store_true", help="Emit JSON output")

    args = parser.parse_args(argv)
    cmd = args.cmd or "contracts"
    as_json = getattr(args, "json", False)

    if cmd == "contracts":
        errors = verify_contracts(REPO_ROOT)
        payload = {
            "mode": "contracts",
            "evidence_class": "portable-static-contract-audit",
            "ok": len(errors) == 0,
            "errors": errors,
            "windows_native_unverified": UNVERIFIED_WINDOWS_NATIVE_CHECKS,
        }
    else:
        errors = inspect_stage(
            args.stage_dir,
            args.runtime_pin,
            args.expected_icon,
            expect_vpn=not args.no_vpn,
            expect_mixed_ui=args.expect_mixed_ui,
            bundle_path=args.bundle,
            dep_info_path=args.dep_info,
            expected_package_marker=args.package_marker,
        )
        payload = {
            "mode": "inspect-stage",
            "evidence_class": "portable-artifact-inspection",
            "stage_dir": str(args.stage_dir),
            "expect_vpn": not args.no_vpn,
            "expect_mixed_ui": args.expect_mixed_ui,
            "ok": len(errors) == 0,
            "errors": errors,
            "windows_native_unverified": UNVERIFIED_WINDOWS_NATIVE_CHECKS,
        }

    if as_json:
        print(json.dumps(payload, indent=2))
    else:
        if errors:
            for err in errors:
                print(f"FAIL: {err}", file=sys.stderr)
        else:
            print(f"Windows preflight ({cmd}) OK [{payload['evidence_class']}].")
            print(
                "UNVERIFIED ON NON-WINDOWS HOST: "
                + ", ".join(UNVERIFIED_WINDOWS_NATIVE_CHECKS)
            )
    return 0 if not errors else 1


if __name__ == "__main__":
    raise SystemExit(main())
