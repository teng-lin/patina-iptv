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
import os
from pathlib import Path, PurePosixPath
import re
import struct
import subprocess
import sys
import tempfile

REPO_ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(REPO_ROOT))
from mixed.desktop_artifact import (
    REQUIRED_SCREENS_RENDERERS,
    SCREENS_PROFILE,
    SETTINGS_PROFILE,
    validate_release_mode,
    verify_bundle_payload,
    verify_metadata,
)
from mixed.build_desktop import SCREENS_BRIDGE_DEPS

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

EMBEDDED_UI_STAGED_FILENAME = "patina-ui.js"

DESKTOP_TSX_BUNDLE_MARKERS = (
    "patina/desktop",
    "SettingsBridge",
    "MixedRoot",
    "tsx-settings",
    "renderSettings",
    "tsx-peer",
)

SHARED_TSX_SOURCES = (
    "native.d.ts",
    "Settings.tsx",
    "SettingsPageView.tsx", "UiUpdates.tsx",
    "TextEditor.tsx",
    "Vpn.tsx",
    "editorIdentity.ts",
    "settingsTheme.ts",
)

SCREENS_TSX_SOURCES = (
    *SHARED_TSX_SOURCES,
    "Lab.tsx",
    "BundledDefault.ts",
    "DefaultActionToast.tsx",
    "DefaultChannelPreview.tsx",
    "DefaultChooser.tsx",
    "DefaultConfirmation.tsx",
    "DefaultCustomGroups.tsx",
    "DefaultFavorites.tsx",
    "DefaultGameCheck.tsx",
    "DefaultGuide.tsx",
    "DefaultGuideSources.tsx",
    "DefaultInfo.tsx",
    "DefaultInspect.tsx",
    "DefaultLibrary.tsx",
    "DefaultMedia.tsx",
    "DefaultMenu.tsx",
    "DefaultMissing.tsx",
    "DefaultMultiview.tsx",
    "DefaultOrganization.tsx",
    "DefaultPicker.tsx",
    "DefaultPip.tsx",
    "DefaultPlayback.tsx",
    "DefaultPlayerPanels.tsx",
    "DefaultPlaylists.tsx",
    "DefaultRail.tsx",
    "DefaultRecordings.tsx",
    "DefaultRecovery.tsx",
    "DefaultRemoteEditor.tsx",
    "DefaultSearch.tsx",
    "DefaultSettings.tsx",
    "DefaultSports.tsx",
    "DefaultSpotlight.tsx",
    "DefaultStatus.tsx",
    "DefaultToast.tsx",
    "DefaultTheme.ts",
    "DefaultUI.ts",
    "Recordings.tsx",
    "Search.tsx",
    "Sports.tsx",
    "SportsBoards.tsx",
    "SportsSlot.tsx",
    "SurfaceSlot.tsx",
    "ScreenSlot.tsx",
    "slotCommands.ts",
    "FullViews.tsx",
    "CatalogServices.ts",
    "GuideServices.ts",
    "GuideGallery.tsx",
    "BundledGuides.ts",
    "guides/cinema.js", "guides/uhf.js",
    "PluginReload.ts",
    "Presentation.ts",
    "ServiceSDK.ts",
    "WheelRows.ts",
    "navigation.ts",
    "playback.ts",
    "ScreenSDK.ts",
    "ViewSDK.ts",
    "DestinationSDK.ts",
    "Destinations.tsx",
    "NewsRoute.tsx",
    "NewsSetting.ts",
    "Pressroom.tsx",
    "SurfaceSDK.ts",
    "SlotSDK.ts",
    "Plugin.tsx",
    "Spotlight.tsx",
    "SpotlightAssets.ts",
    "SpotlightArt.tsx",
    "Updates.tsx",
    "Backup.tsx",
    "GuideInspect.tsx",
    "GuideRepair.tsx",
    "GuideSources.tsx",
    "LibraryPanel.tsx",
    "MissingFavorites.tsx",
    "Playlists.tsx",
    "Wizard.tsx",
    "CustomGroups.tsx",
    "PickerChrome.tsx",
    "RemoteEditor.tsx",
    "Menu.tsx",
    "Rail.tsx",
    "GuideHeader.tsx",
    "Favorites.tsx",
    "Organization.tsx",
    "Chooser.tsx",
    "DeviceSync.tsx",
    "Confirmation.tsx",
    "EditorButton.tsx",
    "GroupBrowser.tsx",
    "CastPairing.tsx",
    "ChannelPreview.tsx",
    "GameCheck.tsx",
    "Multiview.tsx",
    "Notifications.tsx",
    "ToastBubble.tsx",
    "Parental.tsx",
    "PlayBar.tsx",
    "PlayerPanels.tsx",
    "PlayerStatus.tsx",
    "PlayerInfo.tsx",
    "PipControls.tsx",
    "Recovery.tsx",
    "Vod.tsx",
    "VodBrowse.tsx",
)

_HEX64 = set("0123456789abcdef")
_WINDOWS_DRIVE_RE = re.compile(r"^[A-Za-z]:/")


def _is_sha256(val: object) -> bool:
    return isinstance(val, str) and len(val) == 64 and all(c in _HEX64 for c in val)


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 16), b""):
            h.update(chunk)
    return h.hexdigest()


def _load_json_object(path: Path, label: str, errors: list[str]) -> dict | None:
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, UnicodeDecodeError, json.JSONDecodeError) as exc:
        errors.append(f"invalid JSON in {label}: {exc}")
        return None
    if not isinstance(data, dict):
        errors.append(f"{label} must contain a JSON object")
        return None
    return data


def _normalize_dep_path(raw_token: str) -> str:
    return raw_token.replace("\\ ", " ").replace("\\", "/")


def _is_windows_abs(path_str: str) -> bool:
    return bool(_WINDOWS_DRIVE_RE.match(path_str)) or path_str.startswith("//")


def _parse_dep_info(dep_info_path: Path) -> tuple[list[str], list[str]]:
    text = dep_info_path.read_text(encoding="utf-8")
    # Cargo .d files use makefile rules (`target: dep1 dep2 ...`), with `\ ` for spaces.
    targets: list[str] = []
    tokens: list[str] = []
    for line in text.splitlines():
        stripped = line.strip()
        if not stripped:
            continue
        parts = re.split(r":(?:\s+|$)", stripped, maxsplit=1)
        if len(parts) == 2:
            lhs, rhs = parts
            if not rhs.strip():
                # Empty phony target line (`dep:`) — no dependencies on RHS.
                continue
            for target_tok in re.split(r"(?<!\\)\s+", lhs.strip()):
                if target_tok:
                    targets.append(_normalize_dep_path(target_tok))
        else:
            rhs = stripped
        for tok in re.split(r"(?<!\\)\s+", rhs.strip()):
            if not tok:
                continue
            tokens.append(_normalize_dep_path(tok))
    return targets, tokens


def _parse_dep_info_tokens(dep_info_path: Path) -> list[str]:
    _, tokens = _parse_dep_info(dep_info_path)
    return tokens


def _dep_has_component(tokens: list[str], component: str) -> bool:
    suffix = f"/screens/settings_view/{component}.rs"
    exact = f"screens/settings_view/{component}.rs"
    return any(tok.endswith(suffix) or tok == exact for tok in tokens)


def _dep_has_test_support(tokens: list[str]) -> bool:
    return any(
        tok.endswith("/src/test_support.rs")
        or tok == "src/test_support.rs"
        or "/src/test_support/" in tok
        for tok in tokens
    )


def _dep_matching_files(tokens: list[str], filename: str) -> list[str]:
    suffix = f"/{filename}"
    seen: set[str] = set()
    matches: list[str] = []
    for tok in tokens:
        if tok.endswith(suffix) or tok == filename:
            key = tok.lower() if _is_windows_abs(tok) else tok
            if key not in seen:
                seen.add(key)
                matches.append(tok)
    return matches


def _dep_has_file(tokens: list[str], filename: str) -> bool:
    return bool(_dep_matching_files(tokens, filename))


def _resolve_dep_path(
    dep_token: str,
    dep_info_path: Path,
    dep_targets: list[str],
) -> Path | None:
    # 1. Direct path on the current OS (Windows drive/UNC on nt; POSIX abs/relative everywhere).
    if _is_windows_abs(dep_token):
        if os.name == "nt":
            direct = Path(dep_token)
            if direct.exists() or direct.is_symlink():
                return direct
    else:
        direct = Path(dep_token)
        if direct.is_absolute():
            if direct.exists() or direct.is_symlink():
                return direct
        else:
            rel_path = PurePosixPath(dep_token)
            if ".." not in rel_path.parts:
                candidate = dep_info_path.parent / Path(*rel_path.parts)
                if candidate.exists() or candidate.is_symlink():
                    return candidate

    # 2. Cross-OS / relocated Cargo target dir: map dep_token relative to the .d rule's target dir.
    for target in dep_targets:
        parent = str(PurePosixPath(target).parent)
        if not parent or parent == ".":
            continue
        prefix = parent.rstrip("/") + "/"
        if _is_windows_abs(target) and _is_windows_abs(dep_token):
            if not dep_token.lower().startswith(prefix.lower()):
                continue
            rel = dep_token[len(prefix) :]
        else:
            if not dep_token.startswith(prefix):
                continue
            rel = dep_token[len(prefix) :]
        rel_path = PurePosixPath(rel)
        if not rel or rel_path.is_absolute() or ".." in rel_path.parts:
            continue
        candidate = dep_info_path.parent / Path(*rel_path.parts)
        if candidate.exists() or candidate.is_symlink():
            return candidate

    return None


def _check_pe_magic(path: Path, label: str, errors: list[str]) -> None:
    if not path.is_file() or path.is_symlink():
        return
    with path.open("rb") as f:
        header = f.read(2)
    if header != b"MZ":
        errors.append(f"{label} does not start with Windows PE MZ header")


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
        ("tools/package-windows.ps1", "PATINA_WINDOWS_RENDERER"),
        ("tools/package-windows.ps1", "mixed/build_desktop.py"),
        ("tools/package-windows.ps1", "mixed/windows/preflight.py"),
        ("tools/package-windows.ps1", "check-windows-icon.py"),
        ("tools/package-windows.ps1", "windows-notices.py"),
        ("tools/package-windows.ps1", "windows-installer.iss"),
        ("tools/package-windows.ps1", "'patina-package'), 'exe'"),
        ("tools/package-windows.ps1", "iptv_tunnel.dll"),
        ("tools/package-windows.ps1", "vcruntime140.dll"),
        ("tools/package-windows.ps1", "vcruntime140_1.dll"),
        ("tools/build-windows.ps1", "fetch-mpv-windows.ps1"),
        ("tools/build-windows.ps1", "libmpv-2.dll"),
        ("tools/ci/check-windows-package.ps1", "PATINA_WINDOWS_RENDERER"),
        ("tools/ci/check-windows-package.ps1", "inspect-installed"),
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
        ("crates/iptv-app/src/main.rs", '"/patina-ui.js"'),
        ("crates/iptv-app/build.rs", 'Ok("linux" | "macos" | "windows")'),
        ("crates/iptv-app/build.rs", '"patina-ui.js"'),
        ("crates/iptv-app/build.rs", 'embed_resource::compile_for("windows.rc"'),
        ("crates/iptv-app/windows.rc", '1 ICON "icon.ico"'),
        ("crates/iptv-app/src/host/native/credential_key/vpn/engine.rs", 'const WINDOWS_ENGINE: &str = "iptv_tunnel.dll";'),
        ("crates/iptv-app/src/host/native/credential_key/vpn/engine.rs", "LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR"),
        ("crates/iptv-app/src/host/native/credential_key/vpn/engine.rs", 'b"patina_tunnel_v1\\0"'),
        ("crates/iptv-player-mpv/src/mpv/ffi.rs", '#[cfg_attr(windows, link(name = "libmpv-2", kind = "raw-dylib"))]'),
        ("mixed/build_desktop.py", 'ext = ".exe" if host == "Windows" else ""'),
        ("mixed/build_desktop.py", '"mixed-screens"'),
    ]
    for rel, sub in markers:
        _check_marker(repo_root, rel, sub, errors)

    # 2. Pinned Windows mpv + ANGLE runtime manifest.
    pin_path = repo_root / "tools/mpv-runtime/runtime.json"
    if not pin_path.is_file():
        errors.append("missing tools/mpv-runtime/runtime.json")
    else:
        pin = _load_json_object(pin_path, "tools/mpv-runtime/runtime.json", errors)
        if pin is not None:
            if pin.get("schema") != 1:
                errors.append(f"unexpected runtime.json schema: {pin.get('schema')!r}")
            for key in ("sha256", "dll_sha256", "source_sha256"):
                if not _is_sha256(pin.get(key)):
                    errors.append(f"invalid {key} in tools/mpv-runtime/runtime.json")
            egl = pin.get("egl_dll_sha256")
            gles = pin.get("gles_dll_sha256")
            if bool(egl) != bool(gles):
                errors.append("incomplete ANGLE pins in tools/mpv-runtime/runtime.json")
            for key, val in (("egl_dll_sha256", egl), ("gles_dll_sha256", gles)):
                if val is not None and not _is_sha256(val):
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

    # 4. Retirement inventory tracks the embedded Windows package and pilot unverified until proven.
    inv_path = repo_root / "mixed/retirement-inventory.json"
    if not inv_path.is_file():
        errors.append("missing mixed/retirement-inventory.json")
    else:
        inv = _load_json_object(inv_path, "mixed/retirement-inventory.json", errors)
        if inv is not None:
            entries = inv.get("entries")
            if not isinstance(entries, list):
                errors.append("mixed/retirement-inventory.json entries must be a list")
            else:
                by_id = {e["id"]: e for e in entries if isinstance(e, dict) and "id" in e}
                win_pkg = by_id.get("windows-package")
                win_pilot = by_id.get("windows-embedded-pilot")
                if not win_pkg or win_pkg.get("settings_renderer") != "tsx-embedded" or win_pkg.get("retirement_ready"):
                    errors.append("windows-package must select tsx-embedded and retirement_ready=false")
                if not win_pilot or win_pilot.get("settings_renderer") != "tsx-embedded":
                    errors.append("windows-embedded-pilot missing or wrong renderer in retirement-inventory.json")
                elif win_pilot.get("retirement_ready"):
                    errors.append("windows-embedded-pilot cannot be retirement_ready=true without Windows native evidence")

    return errors


def _check_release_artifact(
    manifest_path: Path, exe_bytes: bytes, bundle_bytes: bytes, errors: list[str]
) -> None:
    manifest = _load_json_object(manifest_path, "release artifact manifest", errors)
    if manifest is None:
        return
    try:
        verify_metadata(manifest, "patina.exe")
    except ValueError as exc:
        errors.append(str(exc))
    if hashlib.sha256(exe_bytes).hexdigest() != manifest.get("binary_sha256"):
        errors.append("staged Patina.exe SHA-256 does not match release artifact manifest")
    if hashlib.sha256(bundle_bytes).hexdigest() != manifest.get("bundle_sha256"):
        errors.append("compiled bundle.js SHA-256 does not match release artifact manifest")


def inspect_stage(
    stage_dir: Path,
    runtime_pin_path: Path,
    expected_ico_path: Path,
    *,
    expect_vpn: bool = True,
    bundle_path: Path | None = None,
    dep_info_path: Path | None = None,
    tsx_source_dir: Path | None = None,
    expected_package_marker: str = "exe",
    release_artifact_path: Path | None = None,
    screens: bool = False,
) -> list[str]:
    """Inspect a staged Windows package directory (portable across OSes)."""
    errors: list[str] = []
    if not stage_dir.is_dir() or stage_dir.is_symlink():
        return [f"stage directory does not exist or is a symlink: {stage_dir}"]

    for rel in REQUIRED_BASE_STAGE_FILES:
        p = stage_dir / rel
        if p.is_symlink():
            errors.append(f"staged file must not be a symlink: {rel}")
        elif not p.is_file() or p.stat().st_size == 0:
            errors.append(f"missing or empty staged file: {rel}")

    for rel in REQUIRED_BASE_STAGE_DIRS:
        p = stage_dir / rel
        if p.is_symlink():
            errors.append(f"staged directory must not be a symlink: {rel}")
        elif not p.is_dir():
            errors.append(f"missing staged directory: {rel}")
        elif not any(p.iterdir()):
            errors.append(f"staged directory is empty: {rel}")

    # Exact patina-package marker (no trailing newline).
    marker_path = stage_dir / "patina-package"
    if marker_path.is_file() and not marker_path.is_symlink():
        actual_marker = marker_path.read_text(encoding="utf-8")
        if actual_marker != expected_package_marker:
            errors.append(
                f"patina-package marker {actual_marker!r} != expected {expected_package_marker!r}"
            )

    # PE magic check on Patina.exe and base DLLs.
    exe_path = stage_dir / "Patina.exe"
    exe_bytes = b""
    if exe_path.is_file() and not exe_path.is_symlink():
        exe_bytes = exe_path.read_bytes()
        if not exe_bytes.startswith(b"MZ"):
            errors.append("Patina.exe does not start with Windows PE MZ header")
    for dll_name in ("libmpv-2.dll", "vcruntime140.dll", "vcruntime140_1.dll"):
        _check_pe_magic(stage_dir / dll_name, dll_name, errors)

    # Icon bytes and size check (fail closed if expected_ico_path is missing).
    if not expected_ico_path.is_file():
        errors.append(f"expected icon file missing: {expected_ico_path}")
    else:
        staged_ico = stage_dir / "icon.ico"
        if staged_ico.is_file() and not staged_ico.is_symlink():
            ico_bytes = staged_ico.read_bytes()
            if ico_bytes != expected_ico_path.read_bytes():
                errors.append("staged icon.ico differs from crates/iptv-app/icon.ico")
            try:
                sizes = parse_ico_sizes(ico_bytes)
                if sizes != REQUIRED_ICON_SIZES:
                    errors.append(f"staged icon.ico sizes {sorted(sizes)} != {sorted(REQUIRED_ICON_SIZES)}")
            except ValueError as exc:
                errors.append(f"invalid staged icon.ico: {exc}")

    # Validate notices JSON files are parseable JSON objects.
    for rel in ("notices/components.json", "notices/libmpv/sources.lock.json"):
        p = stage_dir / rel
        if p.is_file() and not p.is_symlink():
            _load_json_object(p, rel, errors)

    # Pinned libmpv and optional ANGLE DLL hashes against runtime.json and components.json.
    pin = _load_json_object(runtime_pin_path, str(runtime_pin_path), errors)
    comp_path = stage_dir / "notices/libmpv/components.json"
    inventory = (
        _load_json_object(comp_path, "notices/libmpv/components.json", errors)
        if comp_path.is_file() and not comp_path.is_symlink()
        else None
    )
    build_meta: dict = {}
    if inventory is not None:
        if inventory.get("schema") != 1:
            errors.append(f"unexpected notices/libmpv/components.json schema: {inventory.get('schema')!r}")
        raw_build = inventory.get("build")
        if isinstance(raw_build, dict):
            build_meta = raw_build
        else:
            errors.append("notices/libmpv/components.json missing 'build' object")

    if pin is not None:
        if pin.get("schema") != 1:
            errors.append(f"unexpected runtime.json schema: {pin.get('schema')!r}")
        expected_mpv = pin.get("dll_sha256")
        if not _is_sha256(expected_mpv):
            errors.append("invalid dll_sha256 in runtime.json")
        else:
            mpv_dll = stage_dir / "libmpv-2.dll"
            if mpv_dll.is_file() and not mpv_dll.is_symlink():
                actual = sha256_file(mpv_dll)
                if actual != expected_mpv or actual != build_meta.get("dll_sha256"):
                    errors.append("staged libmpv-2.dll SHA-256 does not match pinned runtime/components inventory")

        for prov_key in ("tag", "source_url", "source_sha256"):
            if prov_key in pin and build_meta and build_meta.get(prov_key) != pin.get(prov_key):
                errors.append(f"notices/libmpv/components.json build.{prov_key} mismatches runtime.json")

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
                if not _is_sha256(expected):
                    errors.append(f"invalid {key} in runtime.json")
                elif dll_path.is_symlink():
                    errors.append(f"staged ANGLE DLL must not be a symlink: {dll_name}")
                elif not dll_path.is_file():
                    errors.append(f"missing pinned ANGLE DLL: {dll_name}")
                else:
                    _check_pe_magic(dll_path, dll_name, errors)
                    actual = sha256_file(dll_path)
                    if actual != expected or actual != build_meta.get(key):
                        errors.append(f"staged {dll_name} SHA-256 does not match pinned runtime/components inventory")
            elif dll_path.exists() or dll_path.is_symlink():
                errors.append(f"unexpected unpinned {dll_name} in stage")

    # VPN engine DLL + native crypto notices.
    vpn_dll = stage_dir / "iptv_tunnel.dll"
    if expect_vpn:
        for rel in REQUIRED_VPN_FILES:
            p = stage_dir / rel
            if p.is_symlink():
                errors.append(f"VPN engine file must not be a symlink: {rel}")
            elif not p.is_file() or p.stat().st_size == 0:
                errors.append(f"missing or empty VPN engine file: {rel}")
        _check_pe_magic(vpn_dll, "iptv_tunnel.dll", errors)
    elif vpn_dll.exists() or vpn_dll.is_symlink():
        errors.append("unexpected iptv_tunnel.dll in stage built with --no-vpn")

    # Both TSX release modes use screens checks. Native inspection is a negative control.
    expect_screens = screens or release_artifact_path is not None
    if expect_screens and release_artifact_path is None:
        errors.append("mixed-screens inspection requires --release-artifact")
    if expect_screens:
        bundle_bytes: bytes | None = None
        if not bundle_path or not bundle_path.is_file():
            errors.append("mixed-screens inspection requires --bundle pointing to compiled bundle.js")
        else:
            raw_bundle_bytes = bundle_path.read_bytes()
            if not raw_bundle_bytes:
                errors.append("compiled bundle.js is empty")
            else:
                bundle_bytes = raw_bundle_bytes
                try:
                    bundle_text = bundle_bytes.decode("utf-8")
                except UnicodeDecodeError:
                    errors.append("compiled bundle.js is not valid UTF-8")
                    bundle_text = ""
                for marker in DESKTOP_TSX_BUNDLE_MARKERS:
                    if marker not in bundle_text:
                        errors.append(f"compiled desktop bundle.js missing required marker {marker!r}")
                try:
                    verify_bundle_payload(bundle_text, subject="Windows")
                except ValueError as exc:
                    errors.append(str(exc))
                if bundle_bytes not in exe_bytes:
                    errors.append("Patina.exe does not contain the compiled TSX bundle bytes")
                if tsx_source_dir is not None:
                    if not tsx_source_dir.is_dir():
                        errors.append(f"tsx source directory does not exist: {tsx_source_dir}")
                    else:
                        bundle_mtime = bundle_path.stat().st_mtime
                        for src_name in SCREENS_TSX_SOURCES:
                            src_path = tsx_source_dir / src_name
                            if not src_path.is_file():
                                errors.append(f"missing desktop TSX source file: {src_name}")
                            elif src_path.stat().st_mtime > bundle_mtime:
                                errors.append(
                                    f"stale TSX bundle: {src_name} is newer than {bundle_path.name}"
                                )
        if release_artifact_path is not None and bundle_bytes is not None:
            _check_release_artifact(release_artifact_path, exe_bytes, bundle_bytes, errors)
        if not dep_info_path or not dep_info_path.is_file():
            errors.append("mixed-screens inspection requires --dep-info pointing to Cargo .d file")
        else:
            dep_targets, tokens = _parse_dep_info(dep_info_path)
            if _dep_has_test_support(tokens):
                errors.append("mixed-screens build must not compile test_support fixture code")
            for suffix in SCREENS_BRIDGE_DEPS:
                if not any(token.endswith(suffix) for token in tokens):
                    errors.append(f"missing screens bridge dependency: {suffix}")
            staged_ui_tokens = _dep_matching_files(tokens, EMBEDDED_UI_STAGED_FILENAME)
            if not staged_ui_tokens:
                errors.append(
                    f"Cargo .d dep-info does not reference staged embedded UI {EMBEDDED_UI_STAGED_FILENAME!r}"
                )
            elif len(staged_ui_tokens) > 1:
                errors.append(
                    f"Cargo .d dep-info references multiple {EMBEDDED_UI_STAGED_FILENAME!r} dependencies: "
                    f"{staged_ui_tokens}"
                )
            else:
                staged_ui_token = staged_ui_tokens[0]
                staged_ui_path = _resolve_dep_path(staged_ui_token, dep_info_path, dep_targets)
                if staged_ui_path is None:
                    errors.append(
                        f"staged embedded UI dependency from Cargo .d does not exist: {staged_ui_token}"
                    )
                elif staged_ui_path.is_symlink():
                    errors.append(
                        f"staged embedded UI dependency must not be a symlink: {staged_ui_token}"
                    )
                elif not staged_ui_path.is_file():
                    errors.append(
                        f"staged embedded UI dependency is not a regular file: {staged_ui_token}"
                    )
                elif bundle_bytes is not None and staged_ui_path.read_bytes() != bundle_bytes:
                    assert bundle_path is not None
                    errors.append(
                        f"staged {EMBEDDED_UI_STAGED_FILENAME!r} bytes do not match supplied bundle "
                        f"{bundle_path.name!r}"
                    )
            for component in ("mixed", "device", "model/contract", "view", "editors", "rows"):
                present = _dep_has_component(tokens, component)
                expected_present = component not in ("view", "editors", "rows")
                if present != expected_present:
                    errors.append(
                        f"unexpected Settings renderer dependency {component} "
                        f"(present={present}, expected={expected_present})"
                    )
    else:
        # Native developer stage and negative-control checks.
        if dep_info_path is not None:
            if not dep_info_path.is_file():
                errors.append(f"native dep-info file does not exist: {dep_info_path}")
            else:
                tokens = _parse_dep_info_tokens(dep_info_path)
                if _dep_has_test_support(tokens):
                    errors.append("Rust-native build must not compile test_support fixture code")
                for component in ("view", "editors", "rows"):
                    if not _dep_has_component(tokens, component):
                        errors.append(
                            f"Rust-native build missing native Settings renderer dependency {component}"
                        )
                if _dep_has_file(tokens, EMBEDDED_UI_STAGED_FILENAME):
                    errors.append(
                        f"Rust-native Cargo .d dep-info still references staged TSX UI "
                        f"{EMBEDDED_UI_STAGED_FILENAME!r}"
                    )
                if bundle_path and _dep_has_file(tokens, bundle_path.name):
                    errors.append(
                        f"Rust-native Cargo .d dep-info still references TSX bundle {bundle_path.name!r}"
                    )
        if bundle_path is not None:
            if not bundle_path.is_file():
                errors.append(f"native check bundle file does not exist: {bundle_path}")
            else:
                bundle_bytes = bundle_path.read_bytes()
                if not bundle_bytes:
                    errors.append("native check bundle.js is empty")
                elif bundle_bytes in exe_bytes:
                    errors.append(
                        "Rust-native Patina.exe still embeds TSX bundle bytes"
                    )
        elif exe_bytes and (
            SCREENS_PROFILE.encode("utf-8") in exe_bytes
            or SETTINGS_PROFILE.encode("utf-8") in exe_bytes
        ):
            errors.append("Rust-native Patina.exe still embeds a TSX UI profile marker")

    return errors


def inspect_installed_binary(
    exe_path: Path,
    renderer: str,
    *,
    release_artifact_path: Path | None = None,
) -> list[str]:
    """Verify an installed Windows Patina.exe matches the requested renderer mode."""
    errors: list[str] = []
    try:
        validate_release_mode("Windows", renderer, {})
    except ValueError as exc:
        return [str(exc)]
    if exe_path.is_symlink() or not exe_path.is_file():
        return [f"installed executable missing or symlink: {exe_path}"]
    exe_bytes = exe_path.read_bytes()
    if not exe_bytes.startswith(b"MZ"):
        errors.append("Patina.exe does not start with Windows PE MZ header")
    if b"PATINA_TEST_FIXTURE" in exe_bytes:
        errors.append("installed Patina.exe contains test-support fixture marker 'PATINA_TEST_FIXTURE'")

    screens_marker = SCREENS_PROFILE.encode("utf-8")
    settings_marker = SETTINGS_PROFILE.encode("utf-8")
    manifest = None
    if screens_marker not in exe_bytes:
        errors.append(f"installed {renderer} Patina.exe missing profile marker {SCREENS_PROFILE!r}")
    if settings_marker in exe_bytes:
        errors.append(f"installed {renderer} Patina.exe contains Settings-only marker {SETTINGS_PROFILE!r}")
    for prop, marker in REQUIRED_SCREENS_RENDERERS:
        if marker.encode("utf-8") not in exe_bytes:
            errors.append(f"installed {renderer} Patina.exe missing required renderer marker {marker!r} ({prop})")
    if release_artifact_path is not None:
        manifest = _load_json_object(release_artifact_path, "release artifact manifest", errors)
        if manifest is not None:
            try:
                verify_metadata(manifest, "patina.exe")
            except ValueError as exc:
                errors.append(str(exc))
            if hashlib.sha256(exe_bytes).hexdigest() != manifest.get("binary_sha256"):
                errors.append("installed Patina.exe SHA-256 does not match release artifact manifest")
    if renderer == "previous-tsx" and not errors:
        try:
            with tempfile.TemporaryDirectory() as tmp:
                bundle = Path(tmp) / "bundle.js"
                subprocess.run([sys.executable, REPO_ROOT / "tools/ci/verified_ui.py",
                                "restore", "windows", bundle], check=True, stdout=subprocess.DEVNULL)
                verified = bundle.read_bytes()
        except (OSError, subprocess.CalledProcessError) as exc:
            return [f"cannot restore verified previous TSX bundle: {exc}"]
        if not verified:
            errors.append("verified previous TSX bundle is empty")
        elif verified not in exe_bytes:
            errors.append("installed Patina.exe lacks verified previous TSX bundle")
        elif manifest is not None and hashlib.sha256(verified).hexdigest() != manifest.get("bundle_sha256"):
            errors.append("verified bundle SHA-256 does not match release artifact manifest")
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
    p_stage.add_argument("--screens", action="store_true", help="Require the optimized mixed-screens artifact")
    p_stage.add_argument(
        "--release-artifact",
        type=Path,
        help="Require mixed-screens checks and match Patina.exe and bundle.js to the builder's release artifact.json",
    )
    p_stage.add_argument("--bundle", type=Path, default=None, help="Compiled bundle.js (embedded for mixed-screens; forbidden for native controls)")
    p_stage.add_argument("--dep-info", type=Path, default=None, help="Cargo .d dep-info for renderer verification")
    p_stage.add_argument("--tsx-source-dir", type=Path, default=None, help="Optional mixed/ source dir for stale-TSX mtime check")
    p_stage.add_argument("--package-marker", default="exe", help="Expected patina-package marker content")
    p_stage.add_argument("--json", action="store_true", help="Emit JSON output")

    p_installed = sub.add_parser("inspect-installed", help="Inspect an installed Windows Patina.exe for the selected renderer")
    p_installed.add_argument("exe_path", type=Path, help="Path to installed Patina.exe")
    p_installed.add_argument("--renderer", required=True, help="Expected renderer mode (mixed-screens or previous-tsx)")
    p_installed.add_argument("--release-artifact", type=Path, default=None, help="Optional release artifact.json for SHA-256 and metadata verification")
    p_installed.add_argument("--json", action="store_true", help="Emit JSON output")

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
    elif cmd == "inspect-installed":
        errors = inspect_installed_binary(
            args.exe_path,
            args.renderer,
            release_artifact_path=args.release_artifact,
        )
        payload = {
            "mode": "inspect-installed",
            "evidence_class": "portable-artifact-inspection",
            "exe_path": str(args.exe_path),
            "renderer": args.renderer,
            "ok": len(errors) == 0,
            "errors": errors,
            "windows_native_unverified": UNVERIFIED_WINDOWS_NATIVE_CHECKS,
        }
    else:
        expect_screens = args.screens or args.release_artifact is not None
        errors = inspect_stage(
            args.stage_dir,
            args.runtime_pin,
            args.expected_icon,
            expect_vpn=not args.no_vpn,
            bundle_path=args.bundle,
            dep_info_path=args.dep_info,
            tsx_source_dir=args.tsx_source_dir,
            expected_package_marker=args.package_marker,
            release_artifact_path=args.release_artifact,
            screens=args.screens,
        )
        payload = {
            "mode": "inspect-stage",
            "evidence_class": "portable-artifact-inspection",
            "stage_dir": str(args.stage_dir),
            "expect_vpn": not args.no_vpn,
            "expect_screens": expect_screens,
            "ok": len(errors) == 0,
            "errors": errors,
            "windows_native_unverified": UNVERIFIED_WINDOWS_NATIVE_CHECKS,
        }
        if args.release_artifact is not None:
            payload["expected_profile"] = "release"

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
