#!/usr/bin/env python3
"""Synthetic positive and fail-closed negative-control tests for mixed/windows/preflight.py.

Note: Passing these tests verifies portable contract and staged-artifact rules only.
Windows-native startup, LoadLibraryExW DLL probing, Inno Setup install/uninstall,
physical IME composition, and Windows accessibility remain UNVERIFIED on non-Windows hosts.
"""
from __future__ import annotations

import contextlib
from dataclasses import dataclass
import hashlib
import io
import json
import os
from pathlib import Path
import re
import shutil
import sys
import tempfile
import unittest
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import preflight

REPO_ROOT = Path(__file__).resolve().parents[2]
REAL_ICO = REPO_ROOT / "crates/iptv-app/icon.ico"

from mixed.desktop_artifact import REQUIRED_SCREENS_RENDERERS

STALE_SETTINGS_ONLY_BUNDLE = (
    b'/* synthetic retired settings-only bundle */ '
    b'nativeModule("patina/desktop"); SettingsBridge.frame(0); '
    b'MixedRoot({ profile: "tsx-root-mixed-ui-v1", '
    b'renderSettings: () => ["tsx-settings", "tsx-peer"] });'
)

VALID_SCREENS_BUNDLE = (
    b'/* synthetic screens bundle */ '
    b'nativeModule("patina/desktop"); SettingsBridge.frame(0); '
    b'MixedRoot({ profile: "tsx-root-mixed-screens-v1", '
    b'renderSettings: () => ["tsx-settings", "tsx-peer"], '
    + ", ".join(
        f'{prop}: () => "{marker}"' for prop, marker in REQUIRED_SCREENS_RENDERERS
    ).encode("utf-8")
    + b" });"
)

_STAGED_UI_REL = Path("target/release/build/iptv-app-0123456789abcdef/out/patina-ui.js")
_STAGED_UI_DEP = r"C:\src\target\release\build\iptv-app-0123456789abcdef\out\patina-ui.js"
_SETTINGS_VIEW_ROOT = r"C:\src\crates\iptv-app\src\screens\settings_view"
_SCREENS_SETTINGS_DEPS = tuple(
    rf"{_SETTINGS_VIEW_ROOT}\{part}.rs" for part in ("mixed", "device", r"model\contract")
)
_NATIVE_SETTINGS_DEPS = tuple(
    rf"{_SETTINGS_VIEW_ROOT}\{part}.rs" for part in ("view", "editors", "rows", "device", r"model\contract")
)
_NOTICE_FILES: dict[str, str] = {
    "libmpv/licenses/mpv.txt": "GPL",
    "libmpv/build-config/flags.txt": "-Dlibmpv=true",
    "THIRD-PARTY.html": "<html></html>",
    "components.json": "{}",
    "OFL.txt": "OFL",
    "NOTICE-pyatv.md": "pyatv",
    "MSVC-RUNTIME.txt": "MSVC",
    "nsh-tv/LICENSE": "MIT",
    "nsh-tv/README.md": "nsh-tv",
    "libmpv/sources.lock.json": "{}",
    "libmpv/SOURCE.txt": "src",
    "libmpv/NOTICE.txt": "notice",
}


def _sha(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def _dep_line(*tokens: str) -> str:
    return r"C:\src\target\release\iptv-app.exe: " + " ".join(tokens) + "\n"


def _release_manifest(exe_bytes: bytes, bundle_bytes: bytes) -> dict[str, object]:
    return {
        "profile": "release",
        "opt_level": "3",
        "debug_assertions": False,
        "features": ["mixed-screens"],
        "entry": "mixed/Lab.tsx",
        "binary": "patina.exe",
        "binary_sha256": _sha(exe_bytes),
        "bundle_sha256": _sha(bundle_bytes),
    }


@dataclass(frozen=True)
class _ScreensFixture:
    root: Path
    stage: Path
    pin: Path
    bundle: Path
    dep: Path
    manifest: Path
    staged_ui: Path
    base_dep_text: str


class WindowsPreflightTests(unittest.TestCase):
    def _assert_error(self, errors: list[str], *needles: str, context: str | None = None) -> None:
        matched = any(all(needle in err for needle in needles) for err in errors)
        detail = context if context is not None else f"expected {needles!r} in {errors!r}"
        self.assertTrue(matched, detail)

    def _run_cli_json(self, args: list[str]) -> tuple[int, dict[str, object]]:
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            rc = preflight.main(args)
        return rc, json.loads(buf.getvalue())

    def _build_synthetic_stage(
        self,
        root: Path,
        *,
        include_vpn: bool = True,
        include_angle: bool = True,
        bundle_bytes: bytes | None = None,
        native_dep_info: bool = False,
    ) -> tuple[Path, Path, Path | None, Path | None]:
        stage = root / "stage" / "Patina"
        stage.mkdir(parents=True)

        exe_payload = b"MZ\x90\x00synthetic-pe-image"
        bundle_path: Path | None = None
        dep_path: Path | None = None
        if bundle_bytes is not None:
            exe_payload += b"\x00" + bundle_bytes + b"\x00"
            bundle_path = root / "bundle.js"
            bundle_path.write_bytes(bundle_bytes)
            staged_ui = root / _STAGED_UI_REL
            staged_ui.parent.mkdir(parents=True, exist_ok=True)
            staged_ui.write_bytes(bundle_bytes)
            dep_path = root / "target" / "release" / "iptv-app.d"
            dep_path.write_text(_dep_line(*_SCREENS_SETTINGS_DEPS, _STAGED_UI_DEP), encoding="utf-8")
        elif native_dep_info:
            dep_path = root / "target" / "release" / "iptv-app.d"
            dep_path.parent.mkdir(parents=True, exist_ok=True)
            dep_path.write_text(_dep_line(*_NATIVE_SETTINGS_DEPS), encoding="utf-8")

        (stage / "Patina.exe").write_bytes(exe_payload)
        (stage / "patina-package").write_text("exe", encoding="utf-8")
        shutil.copy2(REAL_ICO, stage / "icon.ico")

        mpv_bytes = b"MZ-synthetic-libmpv-2"
        egl_bytes = b"MZ-synthetic-libEGL"
        gles_bytes = b"MZ-synthetic-libGLESv2"
        (stage / "libmpv-2.dll").write_bytes(mpv_bytes)
        if include_angle:
            (stage / "libEGL.dll").write_bytes(egl_bytes)
            (stage / "libGLESv2.dll").write_bytes(gles_bytes)

        (stage / "vcruntime140.dll").write_bytes(b"MZ-vcruntime140")
        (stage / "vcruntime140_1.dll").write_bytes(b"MZ-vcruntime140_1")
        (stage / "LICENSE").write_text("MIT\n", encoding="utf-8")

        notices = stage / "notices"
        for rel, content in _NOTICE_FILES.items():
            target = notices / rel
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_text(content, encoding="utf-8")

        build_meta: dict[str, object] = {
            "dll_sha256": _sha(mpv_bytes),
            "source_sha256": _sha(b"src"),
            "source_url": "https://example.invalid/mpv-runtime-sources.tar.gz",
            "tag": "mpv-runtime-synthetic",
        }
        if include_angle:
            build_meta["egl_dll_sha256"] = _sha(egl_bytes)
            build_meta["gles_dll_sha256"] = _sha(gles_bytes)
        pin_data: dict[str, object] = {"schema": 1, "sha256": _sha(b"zip"), **build_meta}

        pin_path = root / "runtime.json"
        pin_path.write_text(json.dumps(pin_data), encoding="utf-8")
        (notices / "libmpv/components.json").write_text(
            json.dumps({"schema": 1, "build": build_meta}), encoding="utf-8"
        )

        if include_vpn:
            (stage / "iptv_tunnel.dll").write_bytes(b"MZ-synthetic-iptv-tunnel")
            (notices / "native-crypto").mkdir(parents=True)
            (notices / "native-crypto/BoringSSL-LICENSE.txt").write_text("BoringSSL", encoding="utf-8")
            (notices / "native-crypto/AWS-LC-LICENSE.txt").write_text("AWS-LC", encoding="utf-8")

        return stage, pin_path, bundle_path, dep_path

    def _build_screens_stage(
        self,
        root: Path,
        *,
        include_vpn: bool = True,
        bundle_bytes: bytes = VALID_SCREENS_BUNDLE,
        bridge_deps: tuple[str, ...] = preflight.SCREENS_BRIDGE_DEPS,
    ) -> _ScreensFixture:
        stage, pin, bundle, dep = self._build_synthetic_stage(
            root, include_vpn=include_vpn, bundle_bytes=bundle_bytes
        )
        assert bundle is not None and dep is not None
        base_dep_text = dep.read_text(encoding="utf-8")
        dep.write_text(
            base_dep_text.rstrip()
            + " "
            + " ".join("C:/src/crates/iptv-app/src" + suffix for suffix in bridge_deps)
            + "\n",
            encoding="utf-8",
        )
        manifest = root / "artifact.json"
        manifest.write_text(
            json.dumps(_release_manifest((stage / "Patina.exe").read_bytes(), bundle_bytes)),
            encoding="utf-8",
        )
        return _ScreensFixture(
            root=root,
            stage=stage,
            pin=pin,
            bundle=bundle,
            dep=dep,
            manifest=manifest,
            staged_ui=root / _STAGED_UI_REL,
            base_dep_text=base_dep_text,
        )

    def _inspect_screens(self, fx: _ScreensFixture, **overrides: object) -> list[str]:
        kwargs: dict[str, object] = {
            "screens": True,
            "bundle_path": fx.bundle,
            "dep_info_path": fx.dep,
            "release_artifact_path": fx.manifest,
        }
        kwargs.update(overrides)
        return preflight.inspect_stage(fx.stage, fx.pin, REAL_ICO, **kwargs)  # type: ignore[arg-type]

    def _write_synthetic_tsx_sources(
        self, root: Path, bundle: Path, *, stale_name: str | None = None
    ) -> Path:
        src_dir = root / "mixed_src"
        src_dir.mkdir()
        older_ts = bundle.stat().st_mtime - 60
        newer_ts = bundle.stat().st_mtime + 60
        for name in preflight.SCREENS_TSX_SOURCES:
            p = src_dir / name
            p.parent.mkdir(exist_ok=True)
            p.write_text("// synthetic tsx\n", encoding="utf-8")
            ts = newer_ts if name == stale_name else older_ts
            os.utime(p, (ts, ts))
        return src_dir

    def test_real_repo_contracts_pass_and_report_unverified_native_boundary(self) -> None:
        rc, payload = self._run_cli_json(["contracts", "--json"])
        self.assertEqual(rc, 0)
        self.assertTrue(payload["ok"], payload["errors"])
        self.assertEqual(payload["evidence_class"], "portable-static-contract-audit")
        for marker in (
            "windows_physical_ime_composition",
            "windows_accessibility_narrator_nvda",
            "windows_native_startup_and_wm_close",
        ):
            self.assertIn(marker, payload["windows_native_unverified"])  # type: ignore[operator]

    def test_synthetic_rust_stage_passes_with_and_without_vpn(self) -> None:
        for include_vpn in (True, False):
            with self.subTest(include_vpn=include_vpn), tempfile.TemporaryDirectory() as tmp:
                stage, pin, _, dep = self._build_synthetic_stage(
                    Path(tmp), include_vpn=include_vpn, native_dep_info=True
                )
                unused_bundle = Path(tmp) / "retired-bundle.js"
                unused_bundle.write_bytes(VALID_SCREENS_BUNDLE)
                errors = preflight.inspect_stage(
                    stage,
                    pin,
                    REAL_ICO,
                    expect_vpn=include_vpn,
                    screens=False,
                    bundle_path=unused_bundle,
                    dep_info_path=dep,
                )
                self.assertEqual(errors, [], f"vpn={include_vpn}: {errors}")

    def test_synthetic_screens_stage_passes_inspection(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            fx = self._build_screens_stage(root)
            src_dir = self._write_synthetic_tsx_sources(root, fx.bundle)
            self.assertNotIn("App.tsx", preflight.SCREENS_TSX_SOURCES)
            self.assertFalse(hasattr(preflight, "DESKTOP_TSX_SOURCES"))
            errors = self._inspect_screens(fx, expect_vpn=True, tsx_source_dir=src_dir)
            self.assertEqual(errors, [], errors)

    def test_opt_in_release_stage_requires_matching_builder_evidence(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fx = self._build_screens_stage(Path(tmp))
            exe = fx.stage / "Patina.exe"
            release_bytes = exe.read_bytes()
            release = json.loads(fx.manifest.read_text(encoding="utf-8"))
            fx.manifest.unlink()
            args = [
                "inspect-stage", str(fx.stage), "--runtime-pin", str(fx.pin),
                "--expected-icon", str(REAL_ICO), "--screens", "--bundle", str(fx.bundle),
                "--dep-info", str(fx.dep), "--release-artifact", str(fx.manifest), "--json",
            ]

            def inspect(expected_error: str | None = None) -> None:
                code, payload = self._run_cli_json(args)
                self.assertEqual(payload["expected_profile"], "release")
                self.assertTrue(payload["expect_screens"])
                if expected_error is None:
                    self.assertEqual(code, 0, payload)
                    self.assertTrue(payload["ok"], payload)
                else:
                    self.assertEqual(code, 1, payload)
                    self.assertFalse(payload["ok"], payload)
                    self._assert_error(payload["errors"], expected_error, context=str(payload))  # type: ignore[arg-type]

            inspect("invalid JSON in release artifact manifest")
            fx.manifest.write_text(json.dumps(release), encoding="utf-8")
            inspect()

            # Retired --expect-mixed-ui CLI flag must be rejected.
            with contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit) as ctx:
                preflight.main(["inspect-stage", str(fx.stage), "--expect-mixed-ui"])
            self.assertNotEqual(ctx.exception.code, 0)

            # A debug build can embed the same bundle and have the same renderer dependencies.
            debug_bytes = release_bytes + b"synthetic debug build"
            exe.write_bytes(debug_bytes)
            inspect("Patina.exe SHA-256")
            fx.manifest.write_text(json.dumps(dict(
                release, profile="debug", opt_level="0", debug_assertions=True,
                binary_sha256=_sha(debug_bytes),
            )), encoding="utf-8")
            inspect("optimized release artifact")

            exe.write_bytes(release_bytes)
            for overrides, error in (
                ({"opt_level": "0"}, "optimized release artifact"),
                ({"debug_assertions": True}, "optimized release artifact"),
                ({"binary": "patina"}, "optimized release artifact"),
                ({"features": ["mixed-ui"]}, "mixed-screens"),
                ({"features": ["mixed-ui", "test-support"]}, "mixed-screens"),
                ({"entry": "mixed/App.tsx"}, "mixed/Lab.tsx"),
                ({"bundle_sha256": _sha(b"another bundle")}, "bundle.js SHA-256"),
            ):
                with self.subTest(overrides=overrides):
                    fx.manifest.write_text(json.dumps(release | overrides), encoding="utf-8")
                    inspect(error)

            fx.manifest.write_text(json.dumps(release), encoding="utf-8")
            fx.dep.unlink()
            inspect("requires --dep-info")

    def test_screens_release_requires_distinct_bundle_and_bridge_dependencies(self) -> None:
        from mixed.build_desktop import SCREENS_BRIDGE_DEPS

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            compiled = VALID_SCREENS_BUNDLE
            fx = self._build_screens_stage(root, bundle_bytes=compiled, bridge_deps=SCREENS_BRIDGE_DEPS)
            release = json.loads(fx.manifest.read_text(encoding="utf-8"))

            # Use the real source tree used by the Windows workflow, not a
            # synthetic directory invented by the inspector's source list.
            self.assertEqual(self._inspect_screens(fx, tsx_source_dir=REPO_ROOT / "mixed"), [])
            source_copy = root / "sources"
            source_copy.mkdir()
            shutil.copytree(REPO_ROOT / "mixed/guides", source_copy / "guides")
            for source in (REPO_ROOT / "mixed").glob("*.ts*"):
                if source.is_file():
                    shutil.copy2(source, source_copy / source.name)
            # Lab is the desktop entry; App.tsx is retired and never required.
            if (source_copy / "App.tsx").exists():
                (source_copy / "App.tsx").unlink()
            self.assertEqual(self._inspect_screens(fx, tsx_source_dir=source_copy), [])
            for name in (
                "LibraryPanel.tsx",
                "PickerChrome.tsx",
                "GuideHeader.tsx",
                "DefaultGuide.tsx",
                "DefaultInspect.tsx",
                "DefaultLibrary.tsx",
                "DefaultPicker.tsx",
                "DefaultPlaylists.tsx",
                "DefaultTheme.ts",
                "DefaultUI.ts",
                "PlayBar.tsx",
                "Vod.tsx",
                "MissingFavorites.tsx",
                "PlayerStatus.tsx",
                "PlayerInfo.tsx",
                "PipControls.tsx",
                "Recovery.tsx",
                "ToastBubble.tsx",
                "VodBrowse.tsx",
                "native.d.ts",
                "slotCommands.ts",
            ):
                with self.subTest(missing_source=name):
                    (source_copy / name).unlink()
                    self.assertIn(
                        f"missing desktop TSX source file: {name}",
                        self._inspect_screens(fx, tsx_source_dir=source_copy),
                    )
                    shutil.copy2(REPO_ROOT / "mixed" / name, source_copy / name)
            self.assertTrue(self._inspect_screens(fx, release_artifact_path=None))

            full_deps = fx.dep.read_text(encoding="utf-8")
            for bridge in ("updates.rs", "pip_controls.rs"):
                with self.subTest(missing_bridge=bridge):
                    fx.dep.write_text(
                        full_deps.replace(f"C:/src/crates/iptv-app/src/shell/mixed/{bridge}", ""),
                        encoding="utf-8",
                    )
                    self._assert_error(self._inspect_screens(fx), bridge)
            fx.dep.write_text(full_deps, encoding="utf-8")

            fx.manifest.write_text(json.dumps(release | {"features": ["mixed-ui"]}), encoding="utf-8")
            self._assert_error(self._inspect_screens(fx), "mixed-screens")
            fx.manifest.write_text(json.dumps(release), encoding="utf-8")

            fx.bundle.write_bytes(compiled + b' "tsx-root-mixed-ui-v1";')
            self._assert_error(self._inspect_screens(fx), "profile")
            # Missing required typed renderer or reintroduced stale slot prop must fail closed.
            for prop, _ in REQUIRED_SCREENS_RENDERERS:
                with self.subTest(omitted_renderer=prop):
                    fx.bundle.write_bytes(compiled.replace(prop.encode(), b"renderOther"))
                    self._assert_error(self._inspect_screens(fx), prop)
            fx.bundle.write_bytes(compiled + b" const x = { guideInspect: 1 };")
            self._assert_error(self._inspect_screens(fx), "stale Library slot prop")

            fx.bundle.write_bytes(compiled)
            fx.dep.write_text(fx.base_dep_text, encoding="utf-8")
            self._assert_error(self._inspect_screens(fx), "screens bridge")
            self.assertIn(
                "Rust-native Patina.exe still embeds TSX bundle bytes",
                preflight.inspect_stage(fx.stage, fx.pin, REAL_ICO, bundle_path=fx.bundle, dep_info_path=fx.dep),
            )

    def test_screens_tsx_sources_cover_all_transitive_lab_imports(self) -> None:
        mixed_dir = REPO_ROOT / "mixed"
        seen: set[str] = set()
        stack = ["Lab.tsx"]
        while stack:
            cur = stack.pop()
            if cur in seen:
                continue
            path = mixed_dir / cur
            if not path.is_file():
                continue
            seen.add(cur)
            source = path.read_text(encoding="utf-8")
            seen.update(re.findall(r'import\("\./([^"]+\.js)"\)', source))
            for mod in re.findall(r'from\s+"\.\/([^"]+)"', source):
                for ext in (".tsx", ".ts", ".d.ts"):
                    cand = mod + ext
                    if (mixed_dir / cand).is_file():
                        stack.append(cand)
                        break
        missing = sorted(seen - set(preflight.SCREENS_TSX_SOURCES))
        self.assertEqual(missing, [], f"Lab.tsx transitive imports missing from SCREENS_TSX_SOURCES: {missing}")

    def test_negative_control_missing_angle_dll_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            stage, pin, _, _ = self._build_synthetic_stage(Path(tmp))
            (stage / "libGLESv2.dll").unlink()
            self._assert_error(preflight.inspect_stage(stage, pin, REAL_ICO), "missing pinned ANGLE DLL: libGLESv2.dll")

    def test_negative_control_libmpv_hash_mismatch_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            stage, pin, _, _ = self._build_synthetic_stage(Path(tmp))
            (stage / "libmpv-2.dll").write_bytes(b"MZ-tampered-mpv")
            self._assert_error(preflight.inspect_stage(stage, pin, REAL_ICO), "libmpv-2.dll SHA-256")

    def test_negative_control_vpn_dll_missing_or_unexpected_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            stage, pin, _, _ = self._build_synthetic_stage(Path(tmp), include_vpn=True)
            (stage / "iptv_tunnel.dll").unlink()
            self._assert_error(preflight.inspect_stage(stage, pin, REAL_ICO, expect_vpn=True), "iptv_tunnel.dll")

        with tempfile.TemporaryDirectory() as tmp:
            stage, pin, _, _ = self._build_synthetic_stage(Path(tmp), include_vpn=False)
            (stage / "iptv_tunnel.dll").write_bytes(b"MZ-unexpected")
            self._assert_error(
                preflight.inspect_stage(stage, pin, REAL_ICO, expect_vpn=False),
                "unexpected iptv_tunnel.dll",
            )

    def test_negative_control_missing_vcruntime_or_notices_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            stage, pin, _, _ = self._build_synthetic_stage(Path(tmp))
            (stage / "vcruntime140_1.dll").unlink()
            (stage / "notices/THIRD-PARTY.html").unlink()
            errors = preflight.inspect_stage(stage, pin, REAL_ICO)
            self._assert_error(errors, "vcruntime140_1.dll")
            self._assert_error(errors, "THIRD-PARTY.html")

    def test_negative_control_bad_patina_package_marker_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            stage, pin, _, _ = self._build_synthetic_stage(Path(tmp))
            (stage / "patina-package").write_text("exe\n", encoding="utf-8")
            self._assert_error(preflight.inspect_stage(stage, pin, REAL_ICO), "patina-package marker")

    def test_negative_control_screens_missing_bundle_bytes_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fx = self._build_screens_stage(Path(tmp))
            fx.bundle.write_bytes(VALID_SCREENS_BUNDLE + b" /* rebuilt */")
            self._assert_error(self._inspect_screens(fx), "does not contain the compiled TSX bundle bytes")

    def test_negative_control_trivial_mz_or_stale_settings_only_bundle_fails_closed(self) -> None:
        for bad_bundle, expected in (
            (b"MZ", "missing required marker"),
            (b'nativeModule("patina/desktop"); SettingsBridge; MixedRoot; tsx-settings;', "missing required marker"),
            (VALID_SCREENS_BUNDLE.replace(b"renderSettings", b"peerSettings"), "missing required marker"),
            (VALID_SCREENS_BUNDLE.replace(b"tsx-peer", b"missing-peer"), "missing required marker"),
            (STALE_SETTINGS_ONLY_BUNDLE, "tsx-root-mixed-screens-v1"),
        ):
            with self.subTest(expected=expected, sample=bad_bundle[:32]), tempfile.TemporaryDirectory() as tmp:
                fx = self._build_screens_stage(Path(tmp), bundle_bytes=bad_bundle)
                errors = self._inspect_screens(fx)
                self._assert_error(
                    errors, expected, context=f"expected {expected!r} failure for {bad_bundle!r}, got {errors}"
                )

    def test_negative_control_stale_tsx_source_mtime_fails_closed(self) -> None:
        for stale_name in (
            "Settings.tsx", "editorIdentity.ts", "DefaultSettings.tsx", "DefaultTheme.ts",
            "DefaultInspect.tsx", "DefaultLibrary.tsx", "DefaultPicker.tsx", "DefaultPlaylists.tsx",
        ):
            with self.subTest(stale_name=stale_name), tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                fx = self._build_screens_stage(root)
                src_dir = self._write_synthetic_tsx_sources(root, fx.bundle, stale_name=stale_name)
                errors = self._inspect_screens(fx, tsx_source_dir=src_dir)
                self._assert_error(errors, f"stale TSX bundle: {stale_name} is newer")

    def test_negative_control_screens_dep_info_missing_bundle_or_has_test_support_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fx = self._build_screens_stage(Path(tmp))
            fx.dep.write_text(
                _dep_line(*_SCREENS_SETTINGS_DEPS, r"C:\src\crates\iptv-app\src\test_support.rs"),
                encoding="utf-8",
            )
            errors = self._inspect_screens(fx)
            self._assert_error(errors, "test_support fixture code")
            self._assert_error(errors, "patina-ui.js")

    def test_negative_control_screens_missing_or_stale_staged_patina_ui_fails_closed(self) -> None:
        cases = (
            ("missing_staged_ui", lambda fx: fx.staged_ui.unlink(), ("staged", "patina-ui.js")),
            (
                "stale_staged_ui",
                lambda fx: fx.staged_ui.write_bytes(VALID_SCREENS_BUNDLE + b" /* stale */"),
                ("patina-ui.js", "do not match"),
            ),
            (
                "external_bundle_dep",
                lambda fx: fx.dep.write_text(
                    _dep_line(*_SCREENS_SETTINGS_DEPS, r"C:\src\target\mixed-desktop\bundle.js"),
                    encoding="utf-8",
                ),
                ("patina-ui.js",),
            ),
            (
                "symlink_staged_ui",
                lambda fx: (fx.staged_ui.unlink(), fx.staged_ui.symlink_to(fx.bundle)),
                ("symlink", "patina-ui.js"),
            ),
            (
                "multiple_staged_ui",
                lambda fx: fx.dep.write_text(
                    fx.dep.read_text(encoding="utf-8").strip()
                    + r" C:\src\target\release\build\iptv-app-fedcba9876543210\out\patina-ui.js" + "\n",
                    encoding="utf-8",
                ),
                ("multiple", "patina-ui.js"),
            ),
        )
        for label, mutate, needles in cases:
            with self.subTest(case=label), tempfile.TemporaryDirectory() as tmp:
                fx = self._build_screens_stage(Path(tmp))
                mutate(fx)
                self._assert_error(self._inspect_screens(fx), *needles)

    def test_synthetic_screens_windows_paths_with_spaces_and_drive_case_pass(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fx = self._build_screens_stage(Path(tmp))
            prefix = r"C:\Users\Build\ Agent\patina"
            bridge_tokens = [
                rf"{prefix}\crates\iptv-app\src" + suffix.replace("/", "\\")
                for suffix in preflight.SCREENS_BRIDGE_DEPS
            ]
            staged_lower = r"c:\Users\Build\ Agent\patina\target\release\build\iptv-app-0123456789abcdef\out\patina-ui.js"
            fx.dep.write_text(
                rf"{prefix}\target\release\iptv-app.exe: "
                + " ".join(
                    [
                        *(rf"{prefix}\crates\iptv-app\src\screens\settings_view\{part}.rs"
                          for part in ("mixed", "device", r"model\contract")),
                        *bridge_tokens,
                        staged_lower,
                    ]
                )
                + f"\n{staged_lower}:\n",
                encoding="utf-8",
            )
            self.assertEqual(self._inspect_screens(fx), [])

    def test_negative_control_screens_leaked_rust_renderer_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fx = self._build_screens_stage(Path(tmp))
            fx.dep.write_text(
                fx.dep.read_text(encoding="utf-8") + rf" {_SETTINGS_VIEW_ROOT}\view.rs",
                encoding="utf-8",
            )
            self._assert_error(self._inspect_screens(fx), "unexpected Settings renderer dependency view")

    def test_negative_control_native_missing_native_renderer_or_still_embeds_tsx_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            stage, pin, bundle, dep = self._build_synthetic_stage(
                Path(tmp), bundle_bytes=STALE_SETTINGS_ONLY_BUNDLE
            )
            errors = preflight.inspect_stage(
                stage, pin, REAL_ICO, screens=False, bundle_path=bundle, dep_info_path=dep
            )
            for needle in (
                "missing native Settings renderer dependency view",
                "missing native Settings renderer dependency editors",
                "still embeds TSX bundle bytes",
                "still references staged TSX UI 'patina-ui.js'",
            ):
                self._assert_error(errors, needle)

        # Rollback dep-info referencing patina-ui.js must fail even without --bundle.
        with tempfile.TemporaryDirectory() as tmp:
            stage, pin, _, dep = self._build_synthetic_stage(Path(tmp), native_dep_info=True)
            assert dep is not None
            dep.write_text(dep.read_text(encoding="utf-8").strip() + f" {_STAGED_UI_DEP}\n", encoding="utf-8")
            errors = preflight.inspect_stage(stage, pin, REAL_ICO, screens=False, dep_info_path=dep)
            self._assert_error(errors, "still references staged TSX UI 'patina-ui.js'")

    def test_negative_control_non_pe_executable_or_dll_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            stage, pin, _, _ = self._build_synthetic_stage(Path(tmp))
            (stage / "Patina.exe").write_bytes(b"\x7fELF-not-windows")
            (stage / "vcruntime140.dll").write_bytes(b"not-a-pe-dll")
            errors = preflight.inspect_stage(stage, pin, REAL_ICO)
            self._assert_error(errors, "Patina.exe does not start with Windows PE MZ header")
            self._assert_error(errors, "vcruntime140.dll does not start with Windows PE MZ header")

    def test_negative_control_missing_expected_icon_corrupt_json_empty_dir_and_symlink_fail_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            stage, pin, _, _ = self._build_synthetic_stage(root)
            (stage / "notices/components.json").write_text("{corrupt", encoding="utf-8")
            (stage / "notices/libmpv/licenses/mpv.txt").unlink()
            outside = root / "outside.txt"
            outside.write_text("MIT\n", encoding="utf-8")
            (stage / "LICENSE").unlink()
            (stage / "LICENSE").symlink_to(outside)

            errors = preflight.inspect_stage(stage, pin, root / "missing.ico")
            for needle in (
                "expected icon file missing",
                "invalid JSON in notices/components.json",
                "staged directory is empty: notices/libmpv/licenses",
                "staged file must not be a symlink: LICENSE",
            ):
                self._assert_error(errors, needle)

    def test_negative_control_mutex_drift_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fake_repo = Path(tmp)
            iss = fake_repo / "tools/ci/windows-installer.iss"
            iss.parent.mkdir(parents=True)
            iss.write_text('#define PatinaMutex "Local\\wrong.mutex"\n', encoding="utf-8")
            self._assert_error(preflight.verify_contracts(fake_repo), "PatinaMutex")

    def test_inspect_installed_binary_mixed_screens_and_invalid_modes(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            screens_exe = root / "Patina-screens.exe"
            screens_bytes = b"MZ\x90\x00" + VALID_SCREENS_BUNDLE
            screens_exe.write_bytes(screens_bytes)

            manifest = root / "artifact.json"
            manifest.write_text(
                json.dumps(_release_manifest(screens_bytes, VALID_SCREENS_BUNDLE)),
                encoding="utf-8",
            )

            # Valid mixed-screens binary passes with and without artifact.json.
            self.assertEqual(preflight.inspect_installed_binary(screens_exe, "mixed-screens"), [])
            self.assertEqual(
                preflight.inspect_installed_binary(screens_exe, "mixed-screens", release_artifact_path=manifest),
                [],
            )

            # CLI exit code and JSON output for inspect-installed.
            rc, payload = self._run_cli_json(
                [
                    "inspect-installed", str(screens_exe), "--renderer", "mixed-screens",
                    "--release-artifact", str(manifest), "--json",
                ]
            )
            self.assertEqual(rc, 0)
            self.assertTrue(payload["ok"])
            self.assertEqual(payload["renderer"], "mixed-screens")

            # A native binary cannot pass screens inspection.
            rust_exe = root / "Patina-rust.exe"
            rust_exe.write_bytes(b"MZ\x90\x00native-only-binary")
            self._assert_error(
                preflight.inspect_installed_binary(rust_exe, "mixed-screens"),
                "missing profile marker 'tsx-root-mixed-screens-v1'",
            )

            # Settings-only binary fails closed under mixed-screens mode.
            settings_exe = root / "Patina-settings.exe"
            settings_exe.write_bytes(b"MZ\x90\x00" + STALE_SETTINGS_ONLY_BUNDLE)
            settings_errors = preflight.inspect_installed_binary(settings_exe, "mixed-screens")
            self._assert_error(settings_errors, "missing profile marker 'tsx-root-mixed-screens-v1'")
            self._assert_error(settings_errors, "Settings-only marker 'tsx-root-mixed-ui-v1'")

            # SHA-256 drift against artifact.json fails closed.
            tampered_exe = root / "Patina-tampered.exe"
            tampered_exe.write_bytes(screens_bytes + b"drift")
            self._assert_error(
                preflight.inspect_installed_binary(tampered_exe, "mixed-screens", release_artifact_path=manifest),
                "SHA-256 does not match release artifact manifest",
            )

            # Invalid renderer values fail closed.
            for bad in ("", "native", "mixed-ui", "rust", "RUST", "tsx"):
                with self.subTest(renderer=bad):
                    self._assert_error(
                        preflight.inspect_installed_binary(screens_exe, bad),
                        "PATINA_WINDOWS_RENDERER must be one of",
                    )

            # Test-support fixture marker fails closed even without --release-artifact
            # (e.g. fresh signed release verification).
            for mode, base_bytes in (("mixed-screens", screens_bytes), ("previous-tsx", screens_bytes)):
                with self.subTest(fixture_mode=mode):
                    fixture_exe = root / f"Patina-fixture-{mode}.exe"
                    fixture_exe.write_bytes(base_bytes + b"\x00PATINA_TEST_FIXTURE\x00")
                    self._assert_error(
                        preflight.inspect_installed_binary(fixture_exe, mode),
                        "PATINA_TEST_FIXTURE",
                    )

    def test_previous_tsx_requires_exact_verified_bytes_even_without_manifest(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            exe = root / "Patina.exe"
            manifest = root / "artifact.json"
            binary = b"MZ" + VALID_SCREENS_BUNDLE
            exe.write_bytes(binary)
            manifest.write_text(json.dumps(_release_manifest(binary, VALID_SCREENS_BUNDLE)))
            helper = root / "tools/ci/verified_ui.py"
            helper.parent.mkdir(parents=True)
            helper.write_text(
                "import sys, pathlib\n"
                "assert sys.argv[1:3] == ['restore', 'windows']\n"
                "with pathlib.Path(sys.argv[3]).open('xb') as f:\n"
                f"    f.write({VALID_SCREENS_BUNDLE!r})\n"
            )
            with mock.patch.object(preflight, "REPO_ROOT", root):
                def inspect(path=None):
                    return preflight.inspect_installed_binary(exe, "previous-tsx", release_artifact_path=path)

                self.assertEqual(inspect(), [])
                self.assertEqual(inspect(manifest), [])
                manifest.write_text(json.dumps(_release_manifest(binary, b"other")))
                self._assert_error(inspect(manifest), "verified bundle SHA-256")
                exe.write_bytes(b"MZ" + VALID_SCREENS_BUNDLE[:10] + b"changed" + VALID_SCREENS_BUNDLE[10:])
                self._assert_error(inspect(), "verified previous TSX bundle")
                exe.write_bytes(binary)
                helper.write_text("raise SystemExit(1)")
                self._assert_error(inspect(), "restore")
                helper.write_text("import sys, pathlib; pathlib.Path(sys.argv[3]).touch()")
                self._assert_error(inspect(), "empty")

    def test_negative_control_native_stage_without_bundle_rejects_embedded_marker(self) -> None:
        for stale_bytes in (VALID_SCREENS_BUNDLE, STALE_SETTINGS_ONLY_BUNDLE):
            with self.subTest(stale=stale_bytes[:40]), tempfile.TemporaryDirectory() as tmp:
                stage, pin, _, _ = self._build_synthetic_stage(Path(tmp), bundle_bytes=stale_bytes)
                self._assert_error(
                    preflight.inspect_stage(stage, pin, REAL_ICO, screens=False),
                    "still embeds a TSX UI profile marker",
                )

    def test_windows_release_scripts_wire_mixed_screens_default_and_previous_tsx(self) -> None:
        pkg = (REPO_ROOT / "tools/package-windows.ps1").read_text(encoding="utf-8")
        for needle in (
            "$renderer = if (Test-Path Env:PATINA_WINDOWS_RENDERER) { $env:PATINA_WINDOWS_RENDERER } else { 'mixed-screens' }",
            "validate_release_mode('Windows', sys.argv[1])",
            "if ($qualification -and $renderer -ceq 'previous-tsx')",
            "Stale Windows installer for another version exists in dist:",
            "Remove-Item -LiteralPath $targetInstaller -Force",
            "Mixed-screens Windows packaging cannot use -SkipBuild",
            "fetch-cli $env:NSH_CLI --platform Windows-X64",
            "NSH CLI does not match nsh.rev",
            '& python "$root/mixed/build_desktop.py" --release',
            "$buildArgs += '--previous-tsx'",
            "windows-notices.py\" $stage --screens",
            "$PSNativeCommandUseErrorActionPreference = $previousNativeErrorPreference",
            "inspect-installed (Join-Path $stage 'Patina.exe') --renderer $renderer",
        ):
            self.assertIn(needle, pkg)
        # Early setup: Perl PATH, pinned mpv runtime, and NSH CLI pin check must precede build_desktop.py.
        build_idx = pkg.index('& python "$root/mixed/build_desktop.py" --release')
        self.assertLess(pkg.index("C:/Strawberry/perl/bin/perl.exe"), build_idx)
        self.assertLess(pkg.index('& "$PSScriptRoot/fetch-mpv-windows.ps1"'), build_idx)
        self.assertLess(pkg.index("NSH CLI does not match nsh.rev"), build_idx)
        # No wildcard deletions in dist/.
        self.assertNotIn('Remove-Item -Path "$root/dist', pkg)
        self.assertNotIn("Remove-Item -LiteralPath $distDir", pkg)

        chk = (REPO_ROOT / "tools/ci/check-windows-package.ps1").read_text(encoding="utf-8")
        for needle in (
            "[switch]$SignedInstaller",
            "$renderer = if (Test-Path Env:PATINA_WINDOWS_RENDERER) { $env:PATINA_WINDOWS_RENDERER } else { 'mixed-screens' }",
            "validate_release_mode('Windows', sys.argv[2], {})",
            "if ($ScreensArtifact -and $renderer -ceq 'previous-tsx')",
            "if ($SignedInstaller -and $ScreensArtifact)",
            "if (!$SignedInstaller)",
            "Missing screens release manifest:",
            "Screens release manifest must be a regular file.",
            "'inspect-installed', (Join-Path $installed 'Patina.exe'), '--renderer', $renderer",
            "diagnostic-startup.json",
        ):
            self.assertIn(needle, chk)

        win_wf = (REPO_ROOT / ".github/workflows/windows-package-check.yml").read_text(encoding="utf-8")
        self.assertIn("previous-tsx", win_wf)
        self.assertNotIn("PATINA_WINDOWS_RENDERER = 'rust'", win_wf)
        self.assertNotIn('build-windows.ps1" -Release', pkg)
        for key in ("PATINA_COMPILED_UI", "PATINA_LINUX_RELEASE_HOST", "PATINA_MACOS_RELEASE_HOST", "PATINA_ANDROID_MIXED_UI"):
            with self.subTest(key=key), self.assertRaises(ValueError):
                preflight.validate_release_mode("Windows", "mixed-screens", {key: "1"})


if __name__ == "__main__":
    unittest.main()
