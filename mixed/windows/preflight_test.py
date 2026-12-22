#!/usr/bin/env python3
"""Synthetic positive and fail-closed negative-control tests for mixed/windows/preflight.py.

Note: Passing these tests verifies portable contract and staged-artifact rules only.
Windows-native startup, LoadLibraryExW DLL probing, Inno Setup install/uninstall,
physical IME composition, and Windows accessibility remain UNVERIFIED on non-Windows hosts.
"""
from __future__ import annotations

import contextlib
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


def _sha(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


class WindowsPreflightTests(unittest.TestCase):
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
            target_release = root / "target" / "release"
            staged_ui = target_release / "build" / "iptv-app-0123456789abcdef" / "out" / "patina-ui.js"
            staged_ui.parent.mkdir(parents=True, exist_ok=True)
            staged_ui.write_bytes(bundle_bytes)
            dep_path = target_release / "iptv-app.d"
            dep_tokens = [
                f"C:\\src\\crates\\iptv-app\\src\\screens\\settings_view\\{part}.rs"
                for part in ("mixed", "device", "model\\contract")
            ]
            dep_tokens.append(
                "C:\\src\\target\\release\\build\\iptv-app-0123456789abcdef\\out\\patina-ui.js"
            )
            dep_path.write_text(
                "C:\\src\\target\\release\\iptv-app.exe: " + " ".join(dep_tokens) + "\n",
                encoding="utf-8",
            )
        elif native_dep_info:
            dep_path = root / "target" / "release" / "iptv-app.d"
            dep_path.parent.mkdir(parents=True, exist_ok=True)
            dep_tokens = [
                f"C:\\src\\crates\\iptv-app\\src\\screens\\settings_view\\{part}.rs"
                for part in ("view", "editors", "device", "model\\contract")
            ]
            dep_path.write_text(
                "C:\\src\\target\\release\\iptv-app.exe: " + " ".join(dep_tokens) + "\n",
                encoding="utf-8",
            )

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
        (notices / "nsh-tv").mkdir(parents=True)
        (notices / "libmpv/licenses").mkdir(parents=True)
        (notices / "libmpv/build-config").mkdir(parents=True)
        (notices / "libmpv/licenses/mpv.txt").write_text("GPL", encoding="utf-8")
        (notices / "libmpv/build-config/flags.txt").write_text("-Dlibmpv=true", encoding="utf-8")
        (notices / "THIRD-PARTY.html").write_text("<html></html>", encoding="utf-8")
        (notices / "components.json").write_text("{}", encoding="utf-8")
        (notices / "OFL.txt").write_text("OFL", encoding="utf-8")
        (notices / "NOTICE-pyatv.md").write_text("pyatv", encoding="utf-8")
        (notices / "MSVC-RUNTIME.txt").write_text("MSVC", encoding="utf-8")
        (notices / "nsh-tv/LICENSE").write_text("MIT", encoding="utf-8")
        (notices / "nsh-tv/README.md").write_text("nsh-tv", encoding="utf-8")
        (notices / "libmpv/sources.lock.json").write_text("{}", encoding="utf-8")
        (notices / "libmpv/SOURCE.txt").write_text("src", encoding="utf-8")
        (notices / "libmpv/NOTICE.txt").write_text("notice", encoding="utf-8")

        pin_data: dict[str, object] = {
            "schema": 1,
            "sha256": _sha(b"zip"),
            "dll_sha256": _sha(mpv_bytes),
            "source_sha256": _sha(b"src"),
            "source_url": "https://example.invalid/mpv-runtime-sources.tar.gz",
            "tag": "mpv-runtime-synthetic",
        }
        build_meta: dict[str, object] = {
            "dll_sha256": _sha(mpv_bytes),
            "source_sha256": _sha(b"src"),
            "source_url": "https://example.invalid/mpv-runtime-sources.tar.gz",
            "tag": "mpv-runtime-synthetic",
        }
        if include_angle:
            pin_data["egl_dll_sha256"] = _sha(egl_bytes)
            pin_data["gles_dll_sha256"] = _sha(gles_bytes)
            build_meta["egl_dll_sha256"] = _sha(egl_bytes)
            build_meta["gles_dll_sha256"] = _sha(gles_bytes)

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

    def test_real_repo_contracts_pass_and_report_unverified_native_boundary(self) -> None:
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            rc = preflight.main(["contracts", "--json"])
        self.assertEqual(rc, 0)
        payload = json.loads(buf.getvalue())
        self.assertTrue(payload["ok"], payload["errors"])
        self.assertEqual(payload["evidence_class"], "portable-static-contract-audit")
        self.assertIn("windows_physical_ime_composition", payload["windows_native_unverified"])
        self.assertIn("windows_accessibility_narrator_nvda", payload["windows_native_unverified"])
        self.assertIn("windows_native_startup_and_wm_close", payload["windows_native_unverified"])

    def _build_screens_stage(
        self,
        root: Path,
        *,
        include_vpn: bool = True,
        bundle_bytes: bytes = VALID_SCREENS_BUNDLE,
    ) -> tuple[Path, Path, Path, Path, Path]:
        stage, pin, bundle, dep = self._build_synthetic_stage(
            root, include_vpn=include_vpn, bundle_bytes=bundle_bytes
        )
        assert bundle is not None and dep is not None
        dep.write_text(
            dep.read_text(encoding="utf-8").rstrip()
            + " "
            + " ".join(
                "C:/src/crates/iptv-app/src" + suffix for suffix in preflight.SCREENS_BRIDGE_DEPS
            )
            + "\n",
            encoding="utf-8",
        )
        manifest = root / "artifact.json"
        manifest.write_text(
            json.dumps(
                {
                    "profile": "release",
                    "opt_level": "3",
                    "debug_assertions": False,
                    "features": ["mixed-ui", "mixed-screens"],
                    "entry": "mixed/Lab.tsx",
                    "binary": "patina.exe",
                    "binary_sha256": _sha((stage / "Patina.exe").read_bytes()),
                    "bundle_sha256": _sha(bundle_bytes),
                }
            ),
            encoding="utf-8",
        )
        return stage, pin, bundle, dep, manifest

    def test_synthetic_rust_stage_passes_with_and_without_vpn(self) -> None:
        for include_vpn in (True, False):
            with tempfile.TemporaryDirectory() as tmp:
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
            stage, pin, bundle, dep, manifest = self._build_screens_stage(root)
            src_dir = root / "mixed_src"
            src_dir.mkdir()
            older_ts = bundle.stat().st_mtime - 60
            for name in preflight.SCREENS_TSX_SOURCES:
                p = src_dir / name
                p.write_text("// synthetic tsx\n", encoding="utf-8")
                os.utime(p, (older_ts, older_ts))
            self.assertNotIn("App.tsx", preflight.SCREENS_TSX_SOURCES)
            self.assertFalse(hasattr(preflight, "DESKTOP_TSX_SOURCES"))
            errors = preflight.inspect_stage(
                stage,
                pin,
                REAL_ICO,
                expect_vpn=True,
                screens=True,
                bundle_path=bundle,
                dep_info_path=dep,
                tsx_source_dir=src_dir,
                release_artifact_path=manifest,
            )
            self.assertEqual(errors, [], errors)

    def test_opt_in_release_stage_requires_matching_builder_evidence(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            stage, pin, bundle, dep, manifest = self._build_screens_stage(root)
            exe = stage / "Patina.exe"
            release_bytes = exe.read_bytes()
            release = json.loads(manifest.read_text(encoding="utf-8"))
            manifest.unlink()
            args = [
                "inspect-stage", str(stage), "--runtime-pin", str(pin),
                "--expected-icon", str(REAL_ICO), "--screens", "--bundle", str(bundle),
                "--dep-info", str(dep), "--release-artifact", str(manifest), "--json",
            ]

            def inspect(expected_error: str | None = None) -> None:
                with contextlib.redirect_stdout(io.StringIO()) as output:
                    code = preflight.main(args)
                payload = json.loads(output.getvalue())
                self.assertEqual(payload["expected_profile"], "release")
                self.assertTrue(payload["expect_screens"])
                if expected_error is None:
                    self.assertEqual(code, 0, payload)
                    self.assertTrue(payload["ok"], payload)
                else:
                    self.assertEqual(code, 1, payload)
                    self.assertFalse(payload["ok"], payload)
                    self.assertTrue(any(expected_error in e for e in payload["errors"]), payload)

            inspect("invalid JSON in release artifact manifest")
            manifest.write_text(json.dumps(release), encoding="utf-8")
            inspect()

            # Retired --expect-mixed-ui CLI flag must be rejected.
            with contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit) as ctx:
                preflight.main(["inspect-stage", str(stage), "--expect-mixed-ui"])
            self.assertNotEqual(ctx.exception.code, 0)

            # A debug build can embed the same bundle and have the same renderer dependencies.
            debug_bytes = release_bytes + b"synthetic debug build"
            exe.write_bytes(debug_bytes)
            inspect("Patina.exe SHA-256")
            manifest.write_text(json.dumps(dict(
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
                    manifest.write_text(json.dumps(release | overrides), encoding="utf-8")
                    inspect(error)

            manifest.write_text(json.dumps(release), encoding="utf-8")
            dep.unlink()
            inspect("requires --dep-info")

    def test_screens_release_requires_distinct_bundle_and_bridge_dependencies(self) -> None:
        from mixed.build_desktop import SCREENS_BRIDGE_DEPS

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            compiled = VALID_SCREENS_BUNDLE
            stage, pin, bundle, dep = self._build_synthetic_stage(root, bundle_bytes=compiled)
            assert dep is not None
            original = dep.read_text()
            dep.write_text(original.rstrip() + " " + " ".join(
                "C:/src/crates/iptv-app/src" + suffix for suffix in SCREENS_BRIDGE_DEPS
            ) + "\n")
            manifest = root / "artifact.json"
            release = {
                "profile": "release", "opt_level": "3", "debug_assertions": False,
                "features": ["mixed-ui", "mixed-screens"], "entry": "mixed/Lab.tsx",
                "binary": "patina.exe", "binary_sha256": _sha((stage / "Patina.exe").read_bytes()),
                "bundle_sha256": _sha(compiled),
            }
            manifest.write_text(json.dumps(release))

            def inspect(**kwargs):
                return preflight.inspect_stage(stage, pin, REAL_ICO, screens=True,
                    bundle_path=bundle, dep_info_path=dep, **kwargs)

            # Use the real source tree used by the Windows workflow, not a
            # synthetic directory invented by the inspector's source list.
            self.assertEqual(inspect(release_artifact_path=manifest,
                                     tsx_source_dir=REPO_ROOT / "mixed"), [])
            source_copy = root / "sources"
            source_copy.mkdir()
            for source in (REPO_ROOT / "mixed").glob("*.ts*"):
                if source.is_file():
                    shutil.copy2(source, source_copy / source.name)
            # Lab is the desktop entry; App.tsx is retired and never required.
            if (source_copy / "App.tsx").exists():
                (source_copy / "App.tsx").unlink()
            self.assertEqual(inspect(release_artifact_path=manifest, tsx_source_dir=source_copy), [])
            for name in (
                "LibraryPanel.tsx",
                "PickerChrome.tsx",
                "GuideHeader.tsx",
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
            ):
                with self.subTest(missing_source=name):
                    (source_copy / name).unlink()
                    self.assertIn(f"missing desktop TSX source file: {name}", inspect(
                        release_artifact_path=manifest, tsx_source_dir=source_copy,
                    ))
                    shutil.copy2(REPO_ROOT / "mixed" / name, source_copy / name)
            self.assertTrue(inspect())
            full_deps = dep.read_text()
            for bridge in ("updates.rs", "pip_controls.rs"):
                with self.subTest(missing_bridge=bridge):
                    dep.write_text(full_deps.replace(f"C:/src/crates/iptv-app/src/shell/mixed/{bridge}", ""))
                    errors = inspect(release_artifact_path=manifest)
                    self.assertTrue(any(bridge in error for error in errors), errors)
            dep.write_text(full_deps)
            release["features"] = ["mixed-ui"]
            manifest.write_text(json.dumps(release))
            self.assertTrue(any("mixed-screens" in e for e in inspect(release_artifact_path=manifest)))
            release["features"] = ["mixed-ui", "mixed-screens"]
            manifest.write_text(json.dumps(release))
            assert bundle is not None
            bundle.write_bytes(compiled + b' "tsx-root-mixed-ui-v1";')
            self.assertTrue(any("profile" in e for e in inspect(release_artifact_path=manifest)))
            # Missing required typed renderer or reintroduced stale slot prop must fail closed.
            for prop, _ in REQUIRED_SCREENS_RENDERERS:
                with self.subTest(omitted_renderer=prop):
                    bundle.write_bytes(compiled.replace(prop.encode(), b"renderOther"))
                    self.assertTrue(any(prop in e for e in inspect(release_artifact_path=manifest)))
            bundle.write_bytes(compiled + b" const x = { guideInspect: 1 };")
            self.assertTrue(any("stale Library slot prop" in e for e in inspect(release_artifact_path=manifest)))
            bundle.write_bytes(compiled)
            dep.write_text(original)
            self.assertTrue(any("screens bridge" in e for e in inspect(release_artifact_path=manifest)))
            self.assertIn("Rust-native/rollback Patina.exe still embeds TSX bundle bytes",
                preflight.inspect_stage(stage, pin, REAL_ICO, bundle_path=bundle, dep_info_path=dep))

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
            for mod in re.findall(r'from\s+"\.\/([^"]+)"', path.read_text(encoding="utf-8")):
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
            errors = preflight.inspect_stage(stage, pin, REAL_ICO)
            self.assertTrue(
                any("missing pinned ANGLE DLL: libGLESv2.dll" in e for e in errors),
                errors,
            )

    def test_negative_control_libmpv_hash_mismatch_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            stage, pin, _, _ = self._build_synthetic_stage(Path(tmp))
            (stage / "libmpv-2.dll").write_bytes(b"MZ-tampered-mpv")
            errors = preflight.inspect_stage(stage, pin, REAL_ICO)
            self.assertTrue(
                any("libmpv-2.dll SHA-256" in e for e in errors),
                errors,
            )

    def test_negative_control_vpn_dll_missing_or_unexpected_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            stage, pin, _, _ = self._build_synthetic_stage(Path(tmp), include_vpn=True)
            (stage / "iptv_tunnel.dll").unlink()
            errors = preflight.inspect_stage(stage, pin, REAL_ICO, expect_vpn=True)
            self.assertTrue(any("iptv_tunnel.dll" in e for e in errors), errors)

        with tempfile.TemporaryDirectory() as tmp:
            stage, pin, _, _ = self._build_synthetic_stage(Path(tmp), include_vpn=False)
            (stage / "iptv_tunnel.dll").write_bytes(b"MZ-unexpected")
            errors = preflight.inspect_stage(stage, pin, REAL_ICO, expect_vpn=False)
            self.assertTrue(
                any("unexpected iptv_tunnel.dll" in e for e in errors),
                errors,
            )

    def test_negative_control_missing_vcruntime_or_notices_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            stage, pin, _, _ = self._build_synthetic_stage(Path(tmp))
            (stage / "vcruntime140_1.dll").unlink()
            (stage / "notices/THIRD-PARTY.html").unlink()
            errors = preflight.inspect_stage(stage, pin, REAL_ICO)
            self.assertTrue(any("vcruntime140_1.dll" in e for e in errors), errors)
            self.assertTrue(any("THIRD-PARTY.html" in e for e in errors), errors)

    def test_negative_control_bad_patina_package_marker_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            stage, pin, _, _ = self._build_synthetic_stage(Path(tmp))
            (stage / "patina-package").write_text("exe\n", encoding="utf-8")
            errors = preflight.inspect_stage(stage, pin, REAL_ICO)
            self.assertTrue(any("patina-package marker" in e for e in errors), errors)

    def test_negative_control_screens_missing_bundle_bytes_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            stage, pin, bundle, dep, manifest = self._build_screens_stage(Path(tmp))
            bundle.write_bytes(VALID_SCREENS_BUNDLE + b" /* rebuilt */")
            errors = preflight.inspect_stage(
                stage,
                pin,
                REAL_ICO,
                screens=True,
                bundle_path=bundle,
                dep_info_path=dep,
                release_artifact_path=manifest,
            )
            self.assertTrue(
                any("does not contain the compiled TSX bundle bytes" in e for e in errors),
                errors,
            )

    def test_negative_control_trivial_mz_or_stale_settings_only_bundle_fails_closed(self) -> None:
        for bad_bundle, expected in (
            (b"MZ", "missing required marker"),
            (b'nativeModule("patina/desktop"); SettingsBridge; MixedRoot; tsx-settings;', "missing required marker"),
            (VALID_SCREENS_BUNDLE.replace(b"renderSettings", b"peerSettings"), "missing required marker"),
            (VALID_SCREENS_BUNDLE.replace(b"tsx-peer", b"missing-peer"), "missing required marker"),
            (STALE_SETTINGS_ONLY_BUNDLE, "tsx-root-mixed-screens-v1"),
        ):
            with tempfile.TemporaryDirectory() as tmp:
                stage, pin, bundle, dep, manifest = self._build_screens_stage(
                    Path(tmp), bundle_bytes=bad_bundle
                )
                errors = preflight.inspect_stage(
                    stage,
                    pin,
                    REAL_ICO,
                    screens=True,
                    bundle_path=bundle,
                    dep_info_path=dep,
                    release_artifact_path=manifest,
                )
                self.assertTrue(
                    any(expected in e for e in errors),
                    f"expected {expected!r} failure for {bad_bundle!r}, got {errors}",
                )

    def test_negative_control_stale_tsx_source_mtime_fails_closed(self) -> None:
        for stale_name in ("Settings.tsx", "editorIdentity.ts"):
            with self.subTest(stale_name=stale_name), tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                stage, pin, bundle, dep, manifest = self._build_screens_stage(root)
                src_dir = root / "mixed_src"
                src_dir.mkdir()
                older_ts = bundle.stat().st_mtime - 60
                newer_ts = bundle.stat().st_mtime + 60
                for name in preflight.SCREENS_TSX_SOURCES:
                    p = src_dir / name
                    p.write_text("// synthetic tsx\n", encoding="utf-8")
                    ts = newer_ts if name == stale_name else older_ts
                    os.utime(p, (ts, ts))
                errors = preflight.inspect_stage(
                    stage,
                    pin,
                    REAL_ICO,
                    screens=True,
                    bundle_path=bundle,
                    dep_info_path=dep,
                    tsx_source_dir=src_dir,
                    release_artifact_path=manifest,
                )
                self.assertTrue(
                    any(f"stale TSX bundle: {stale_name} is newer" in e for e in errors),
                    errors,
                )

    def test_negative_control_screens_dep_info_missing_bundle_or_has_test_support_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            stage, pin, bundle, dep, manifest = self._build_screens_stage(Path(tmp))
            dep.write_text(
                "C:\\src\\target\\release\\iptv-app.exe: "
                "C:\\src\\crates\\iptv-app\\src\\screens\\settings_view\\mixed.rs "
                "C:\\src\\crates\\iptv-app\\src\\screens\\settings_view\\device.rs "
                "C:\\src\\crates\\iptv-app\\src\\screens\\settings_view\\model\\contract.rs "
                "C:\\src\\crates\\iptv-app\\src\\test_support.rs\n",
                encoding="utf-8",
            )
            errors = preflight.inspect_stage(
                stage,
                pin,
                REAL_ICO,
                screens=True,
                bundle_path=bundle,
                dep_info_path=dep,
                release_artifact_path=manifest,
            )
            self.assertTrue(any("test_support fixture code" in e for e in errors), errors)
            self.assertTrue(any("patina-ui.js" in e for e in errors), errors)

    def test_negative_control_screens_missing_or_stale_staged_patina_ui_fails_closed(self) -> None:
        # 1. Staged OUT_DIR/patina-ui.js referenced in .d is missing on disk.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            stage, pin, bundle, dep, manifest = self._build_screens_stage(root)
            staged_ui = (
                root / "target" / "release" / "build" / "iptv-app-0123456789abcdef" / "out" / "patina-ui.js"
            )
            staged_ui.unlink()
            errors = preflight.inspect_stage(
                stage,
                pin,
                REAL_ICO,
                screens=True,
                bundle_path=bundle,
                dep_info_path=dep,
                release_artifact_path=manifest,
            )
            self.assertTrue(any("staged" in e and "patina-ui.js" in e for e in errors), errors)

        # 2. Staged OUT_DIR/patina-ui.js bytes are stale/different from supplied --bundle.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            stage, pin, bundle, dep, manifest = self._build_screens_stage(root)
            staged_ui = (
                root / "target" / "release" / "build" / "iptv-app-0123456789abcdef" / "out" / "patina-ui.js"
            )
            staged_ui.write_bytes(VALID_SCREENS_BUNDLE + b" /* stale */")
            errors = preflight.inspect_stage(
                stage,
                pin,
                REAL_ICO,
                screens=True,
                bundle_path=bundle,
                dep_info_path=dep,
                release_artifact_path=manifest,
            )
            self.assertTrue(any("patina-ui.js" in e and "do not match" in e for e in errors), errors)

        # 3. Dep-info referencing external bundle.js instead of staged patina-ui.js is rejected.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            stage, pin, bundle, dep, manifest = self._build_screens_stage(root)
            dep.write_text(
                "C:\\src\\target\\release\\iptv-app.exe: "
                "C:\\src\\crates\\iptv-app\\src\\screens\\settings_view\\mixed.rs "
                "C:\\src\\crates\\iptv-app\\src\\screens\\settings_view\\device.rs "
                "C:\\src\\crates\\iptv-app\\src\\screens\\settings_view\\model\\contract.rs "
                "C:\\src\\target\\mixed-desktop\\bundle.js\n",
                encoding="utf-8",
            )
            errors = preflight.inspect_stage(
                stage,
                pin,
                REAL_ICO,
                screens=True,
                bundle_path=bundle,
                dep_info_path=dep,
                release_artifact_path=manifest,
            )
            self.assertTrue(any("patina-ui.js" in e for e in errors), errors)

        # 4. Symlinked staged patina-ui.js is rejected.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            stage, pin, bundle, dep, manifest = self._build_screens_stage(root)
            staged_ui = (
                root / "target" / "release" / "build" / "iptv-app-0123456789abcdef" / "out" / "patina-ui.js"
            )
            staged_ui.unlink()
            staged_ui.symlink_to(bundle)
            errors = preflight.inspect_stage(
                stage,
                pin,
                REAL_ICO,
                screens=True,
                bundle_path=bundle,
                dep_info_path=dep,
                release_artifact_path=manifest,
            )
            self.assertTrue(any("symlink" in e and "patina-ui.js" in e for e in errors), errors)

        # 5. Multiple distinct patina-ui.js entries in .d are rejected.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            stage, pin, bundle, dep, manifest = self._build_screens_stage(root)
            dep.write_text(
                dep.read_text(encoding="utf-8").strip()
                + " C:\\src\\target\\release\\build\\iptv-app-fedcba9876543210\\out\\patina-ui.js\n",
                encoding="utf-8",
            )
            errors = preflight.inspect_stage(
                stage,
                pin,
                REAL_ICO,
                screens=True,
                bundle_path=bundle,
                dep_info_path=dep,
                release_artifact_path=manifest,
            )
            self.assertTrue(any("multiple" in e and "patina-ui.js" in e for e in errors), errors)

    def test_synthetic_screens_windows_paths_with_spaces_and_drive_case_pass(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            stage, pin, bundle, dep, manifest = self._build_screens_stage(root)
            bridge_tokens = " ".join(
                "C:\\Users\\Build\\ Agent\\patina\\crates\\iptv-app\\src" + suffix.replace("/", "\\")
                for suffix in preflight.SCREENS_BRIDGE_DEPS
            )
            dep.write_text(
                "C:\\Users\\Build\\ Agent\\patina\\target\\release\\iptv-app.exe: "
                "C:\\Users\\Build\\ Agent\\patina\\crates\\iptv-app\\src\\screens\\settings_view\\mixed.rs "
                "C:\\Users\\Build\\ Agent\\patina\\crates\\iptv-app\\src\\screens\\settings_view\\device.rs "
                "C:\\Users\\Build\\ Agent\\patina\\crates\\iptv-app\\src\\screens\\settings_view\\model\\contract.rs "
                f"{bridge_tokens} "
                "c:\\Users\\Build\\ Agent\\patina\\target\\release\\build\\iptv-app-0123456789abcdef\\out\\patina-ui.js\n"
                "c:\\Users\\Build\\ Agent\\patina\\target\\release\\build\\iptv-app-0123456789abcdef\\out\\patina-ui.js:\n",
                encoding="utf-8",
            )
            errors = preflight.inspect_stage(
                stage,
                pin,
                REAL_ICO,
                screens=True,
                bundle_path=bundle,
                dep_info_path=dep,
                release_artifact_path=manifest,
            )
            self.assertEqual(errors, [])

    def test_negative_control_screens_leaked_rust_renderer_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            stage, pin, bundle, dep, manifest = self._build_screens_stage(Path(tmp))
            dep.write_text(
                dep.read_text(encoding="utf-8")
                + " C:\\src\\crates\\iptv-app\\src\\screens\\settings_view\\view.rs",
                encoding="utf-8",
            )
            errors = preflight.inspect_stage(
                stage,
                pin,
                REAL_ICO,
                screens=True,
                bundle_path=bundle,
                dep_info_path=dep,
                release_artifact_path=manifest,
            )
            self.assertTrue(
                any("unexpected Settings renderer dependency view" in e for e in errors),
                errors,
            )

    def test_negative_control_rollback_missing_native_renderer_or_still_embeds_tsx_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            stage, pin, bundle, dep = self._build_synthetic_stage(
                Path(tmp), bundle_bytes=STALE_SETTINGS_ONLY_BUNDLE
            )
            errors = preflight.inspect_stage(
                stage,
                pin,
                REAL_ICO,
                screens=False,
                bundle_path=bundle,
                dep_info_path=dep,
            )
            self.assertTrue(
                any("missing native Settings renderer dependency view" in e for e in errors),
                errors,
            )
            self.assertTrue(
                any("missing native Settings renderer dependency editors" in e for e in errors),
                errors,
            )
            self.assertTrue(
                any("still embeds TSX bundle bytes" in e for e in errors),
                errors,
            )
            self.assertTrue(
                any("still references staged TSX UI 'patina-ui.js'" in e for e in errors),
                errors,
            )

        # Rollback dep-info referencing patina-ui.js must fail even without --bundle.
        with tempfile.TemporaryDirectory() as tmp:
            stage, pin, _, dep = self._build_synthetic_stage(
                Path(tmp), native_dep_info=True
            )
            assert dep is not None
            dep.write_text(
                dep.read_text(encoding="utf-8").strip()
                + " C:\\src\\target\\release\\build\\iptv-app-0123456789abcdef\\out\\patina-ui.js\n",
                encoding="utf-8",
            )
            errors = preflight.inspect_stage(
                stage,
                pin,
                REAL_ICO,
                screens=False,
                dep_info_path=dep,
            )
            self.assertTrue(
                any("still references staged TSX UI 'patina-ui.js'" in e for e in errors),
                errors,
            )

    def test_negative_control_non_pe_executable_or_dll_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            stage, pin, _, _ = self._build_synthetic_stage(Path(tmp))
            (stage / "Patina.exe").write_bytes(b"\x7fELF-not-windows")
            (stage / "vcruntime140.dll").write_bytes(b"not-a-pe-dll")
            errors = preflight.inspect_stage(stage, pin, REAL_ICO)
            self.assertTrue(any("Patina.exe does not start with Windows PE MZ header" in e for e in errors), errors)
            self.assertTrue(any("vcruntime140.dll does not start with Windows PE MZ header" in e for e in errors), errors)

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
            self.assertTrue(any("expected icon file missing" in e for e in errors), errors)
            self.assertTrue(any("invalid JSON in notices/components.json" in e for e in errors), errors)
            self.assertTrue(any("staged directory is empty: notices/libmpv/licenses" in e for e in errors), errors)
            self.assertTrue(any("staged file must not be a symlink: LICENSE" in e for e in errors), errors)

    def test_negative_control_mutex_drift_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fake_repo = Path(tmp)
            iss = fake_repo / "tools/ci/windows-installer.iss"
            iss.parent.mkdir(parents=True)
            iss.write_text('#define PatinaMutex "Local\\wrong.mutex"\n', encoding="utf-8")
            errors = preflight.verify_contracts(fake_repo)
            self.assertTrue(any("PatinaMutex" in e for e in errors), errors)

    def test_inspect_installed_binary_mixed_screens_rust_and_invalid_modes(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            screens_exe = root / "Patina-screens.exe"
            screens_bytes = b"MZ\x90\x00" + VALID_SCREENS_BUNDLE
            screens_exe.write_bytes(screens_bytes)

            manifest = root / "artifact.json"
            manifest.write_text(
                json.dumps(
                    {
                        "profile": "release",
                        "entry": "mixed/Lab.tsx",
                        "opt_level": "3",
                        "debug_assertions": False,
                        "features": ["mixed-ui", "mixed-screens"],
                        "binary": "patina.exe",
                        "bundle_sha256": _sha(VALID_SCREENS_BUNDLE),
                        "binary_sha256": _sha(screens_bytes),
                    }
                ),
                encoding="utf-8",
            )

            # Valid mixed-screens binary passes with and without artifact.json.
            self.assertEqual(
                preflight.inspect_installed_binary(screens_exe, "mixed-screens"),
                [],
            )
            self.assertEqual(
                preflight.inspect_installed_binary(
                    screens_exe, "mixed-screens", release_artifact_path=manifest
                ),
                [],
            )

            # CLI exit code and JSON output for inspect-installed.
            buf = io.StringIO()
            with contextlib.redirect_stdout(buf):
                rc = preflight.main(
                    [
                        "inspect-installed",
                        str(screens_exe),
                        "--renderer",
                        "mixed-screens",
                        "--release-artifact",
                        str(manifest),
                        "--json",
                    ]
                )
            self.assertEqual(rc, 0)
            payload = json.loads(buf.getvalue())
            self.assertTrue(payload["ok"])
            self.assertEqual(payload["renderer"], "mixed-screens")

            # Clean Rust-native binary passes rust mode and fails mixed-screens mode.
            rust_exe = root / "Patina-rust.exe"
            rust_exe.write_bytes(b"MZ\x90\x00native-only-binary")
            self.assertEqual(preflight.inspect_installed_binary(rust_exe, "rust"), [])
            screens_errors = preflight.inspect_installed_binary(rust_exe, "mixed-screens")
            self.assertTrue(
                any("missing profile marker 'tsx-root-mixed-screens-v1'" in e for e in screens_errors),
                screens_errors,
            )

            # Embedded screens binary fails closed under rust fallback mode.
            rust_leak = preflight.inspect_installed_binary(screens_exe, "rust")
            self.assertTrue(
                any("unexpectedly embeds a TSX UI profile marker" in e for e in rust_leak),
                rust_leak,
            )

            # Settings-only binary fails closed under mixed-screens mode.
            settings_exe = root / "Patina-settings.exe"
            settings_exe.write_bytes(b"MZ\x90\x00" + STALE_SETTINGS_ONLY_BUNDLE)
            settings_errors = preflight.inspect_installed_binary(settings_exe, "mixed-screens")
            self.assertTrue(
                any("missing profile marker 'tsx-root-mixed-screens-v1'" in e for e in settings_errors),
                settings_errors,
            )
            self.assertTrue(
                any("Settings-only marker 'tsx-root-mixed-ui-v1'" in e for e in settings_errors),
                settings_errors,
            )

            # SHA-256 drift against artifact.json fails closed.
            tampered_exe = root / "Patina-tampered.exe"
            tampered_exe.write_bytes(screens_bytes + b"drift")
            tampered_errors = preflight.inspect_installed_binary(
                tampered_exe, "mixed-screens", release_artifact_path=manifest
            )
            self.assertTrue(
                any("SHA-256 does not match release artifact manifest" in e for e in tampered_errors),
                tampered_errors,
            )

            # Invalid renderer values fail closed.
            for bad in ("", "native", "mixed-ui", "RUST", "tsx"):
                with self.subTest(renderer=bad):
                    bad_errors = preflight.inspect_installed_binary(screens_exe, bad)
                    self.assertTrue(
                        any("PATINA_WINDOWS_RENDERER must be one of" in e for e in bad_errors),
                        bad_errors,
                    )

            # Rust mode cannot accept --release-artifact.
            artifact_conflict = preflight.inspect_installed_binary(
                rust_exe, "rust", release_artifact_path=manifest
            )
            self.assertTrue(
                any("cannot use --release-artifact" in e for e in artifact_conflict),
                artifact_conflict,
            )

            # Test-support fixture marker fails closed even without --release-artifact
            # (e.g. fresh signed release verification).
            for mode, base_bytes in (("mixed-screens", screens_bytes), ("rust", b"MZ\x90\x00native")):
                with self.subTest(fixture_mode=mode):
                    fixture_exe = root / f"Patina-fixture-{mode}.exe"
                    fixture_exe.write_bytes(base_bytes + b"\x00PATINA_TEST_FIXTURE\x00")
                    fixture_errors = preflight.inspect_installed_binary(fixture_exe, mode)
                    self.assertTrue(
                        any("PATINA_TEST_FIXTURE" in e for e in fixture_errors),
                        fixture_errors,
                    )

    def test_negative_control_rollback_stage_without_bundle_rejects_embedded_marker(self) -> None:
        for stale_bytes in (VALID_SCREENS_BUNDLE, STALE_SETTINGS_ONLY_BUNDLE):
            with self.subTest(stale=stale_bytes[:40]), tempfile.TemporaryDirectory() as tmp:
                stage, pin, _, _ = self._build_synthetic_stage(
                    Path(tmp), bundle_bytes=stale_bytes
                )
                errors = preflight.inspect_stage(stage, pin, REAL_ICO, screens=False)
                self.assertTrue(
                    any("still embeds a TSX UI profile marker" in e for e in errors),
                    errors,
                )

    def test_windows_release_scripts_wire_mixed_screens_default_and_rust_fallback(self) -> None:
        pkg = (REPO_ROOT / "tools/package-windows.ps1").read_text(encoding="utf-8")
        for needle in (
            "$renderer = if (Test-Path Env:PATINA_WINDOWS_RENDERER) { $env:PATINA_WINDOWS_RENDERER } else { 'mixed-screens' }",
            "validate_release_mode('Windows', sys.argv[1])",
            "if ($qualification -and $renderer -ceq 'rust')",
            "Stale Windows installer for another version exists in dist:",
            "Remove-Item -LiteralPath $targetInstaller -Force",
            "Mixed-screens Windows packaging cannot use -SkipBuild",
            "fetch-cli $env:NSH_CLI --platform Windows-X64",
            "NSH CLI does not match nsh.rev",
            '& python "$root/mixed/build_desktop.py" --release --screens',
            "$exe = Join-Path $targetDir 'release/iptv-app.exe'",
            "if ($screens) { $noticeArgs += '--screens' }",
            "$PSNativeCommandUseErrorActionPreference = $previousNativeErrorPreference",
            "inspect-installed (Join-Path $stage 'Patina.exe') --renderer rust",
        ):
            self.assertIn(needle, pkg)
        # Early setup: Perl PATH, pinned mpv runtime, and NSH CLI pin check must precede build_desktop.py.
        build_idx = pkg.index('& python "$root/mixed/build_desktop.py" --release --screens')
        self.assertLess(pkg.index("C:/Strawberry/perl/bin/perl.exe"), build_idx)
        self.assertLess(pkg.index('& "$PSScriptRoot/fetch-mpv-windows.ps1"'), build_idx)
        self.assertLess(pkg.index("NSH CLI does not match nsh.rev"), build_idx)
        # No wildcard deletions in dist/.
        self.assertNotIn("Remove-Item -Path \"$root/dist", pkg)
        self.assertNotIn("Remove-Item -LiteralPath $distDir", pkg)

        chk = (REPO_ROOT / "tools/ci/check-windows-package.ps1").read_text(encoding="utf-8")
        for needle in (
            "[switch]$SignedInstaller",
            "$renderer = if (Test-Path Env:PATINA_WINDOWS_RENDERER) { $env:PATINA_WINDOWS_RENDERER } else { 'mixed-screens' }",
            "validate_release_mode('Windows', sys.argv[2], {})",
            "if ($ScreensArtifact -and $renderer -ceq 'rust')",
            "if ($SignedInstaller -and $ScreensArtifact)",
            "if ($renderer -ceq 'mixed-screens' -and !$SignedInstaller)",
            "Missing screens release manifest:",
            "Screens release manifest must be a regular file.",
            "'inspect-installed', (Join-Path $installed 'Patina.exe'), '--renderer', $renderer",
            "if ($renderer -ceq 'mixed-screens')",
        ):
            self.assertIn(needle, chk)

        handoff = (REPO_ROOT / "tools/ci/candidate-handoff.ps1").read_text(encoding="utf-8")
        self.assertIn("$env:PATINA_WINDOWS_RENDERER = 'rust'", handoff)

        win_wf = (REPO_ROOT / ".github/workflows/windows-package-check.yml").read_text(encoding="utf-8")
        self.assertIn("if ($env:UI_MODE -eq 'native') { $env:PATINA_WINDOWS_RENDERER = 'rust' }", win_wf)
        for key in ("PATINA_COMPILED_UI", "PATINA_LINUX_RELEASE_HOST", "PATINA_MACOS_RELEASE_HOST", "PATINA_ANDROID_MIXED_UI"):
            with self.subTest(key=key), self.assertRaises(ValueError):
                preflight.validate_release_mode("Windows", "mixed-screens", {key: "1"})


if __name__ == "__main__":
    unittest.main()
