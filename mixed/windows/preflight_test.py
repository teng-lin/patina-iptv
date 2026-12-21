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
from pathlib import Path
import shutil
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import preflight

REPO_ROOT = Path(__file__).resolve().parents[2]
REAL_ICO = REPO_ROOT / "crates/iptv-app/icon.ico"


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
            dep_path = root / "iptv-app.d"
            dep_path.write_text(
                " ".join(
                    f"C:\\src\\crates\\iptv-app\\src\\screens\\settings_view\\{part}.rs"
                    for part in ("mixed", "device", "model\\contract")
                ),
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
        }
        build_meta: dict[str, object] = {"dll_sha256": _sha(mpv_bytes)}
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

    def test_synthetic_rust_stage_passes_with_and_without_vpn(self) -> None:
        for include_vpn in (True, False):
            with tempfile.TemporaryDirectory() as tmp:
                stage, pin, _, _ = self._build_synthetic_stage(
                    Path(tmp), include_vpn=include_vpn
                )
                errors = preflight.inspect_stage(
                    stage, pin, REAL_ICO, expect_vpn=include_vpn
                )
                self.assertEqual(errors, [], f"vpn={include_vpn}: {errors}")

    def test_synthetic_mixed_ui_stage_passes_inspection(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            stage, pin, bundle, dep = self._build_synthetic_stage(
                Path(tmp), bundle_bytes=b"/* synthetic tsx settings bundle */"
            )
            errors = preflight.inspect_stage(
                stage,
                pin,
                REAL_ICO,
                expect_vpn=True,
                expect_mixed_ui=True,
                bundle_path=bundle,
                dep_info_path=dep,
            )
            self.assertEqual(errors, [], errors)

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

    def test_negative_control_mixed_ui_missing_bundle_bytes_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            stage, pin, bundle, dep = self._build_synthetic_stage(
                Path(tmp), bundle_bytes=b"bundle-v1"
            )
            assert bundle is not None
            bundle.write_bytes(b"bundle-v2-not-embedded")
            errors = preflight.inspect_stage(
                stage,
                pin,
                REAL_ICO,
                expect_mixed_ui=True,
                bundle_path=bundle,
                dep_info_path=dep,
            )
            self.assertTrue(
                any("does not contain the compiled TSX bundle bytes" in e for e in errors),
                errors,
            )

    def test_negative_control_mixed_ui_leaked_rust_renderer_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            stage, pin, bundle, dep = self._build_synthetic_stage(
                Path(tmp), bundle_bytes=b"bundle-v1"
            )
            assert dep is not None
            dep.write_text(
                dep.read_text(encoding="utf-8")
                + " C:\\src\\crates\\iptv-app\\src\\screens\\settings_view\\view.rs",
                encoding="utf-8",
            )
            errors = preflight.inspect_stage(
                stage,
                pin,
                REAL_ICO,
                expect_mixed_ui=True,
                bundle_path=bundle,
                dep_info_path=dep,
            )
            self.assertTrue(
                any("unexpected Settings renderer dependency view" in e for e in errors),
                errors,
            )

    def test_negative_control_non_pe_executable_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            stage, pin, _, _ = self._build_synthetic_stage(Path(tmp))
            (stage / "Patina.exe").write_bytes(b"\x7fELF-not-windows")
            errors = preflight.inspect_stage(stage, pin, REAL_ICO)
            self.assertTrue(any("Windows PE MZ header" in e for e in errors), errors)

    def test_negative_control_mutex_drift_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fake_repo = Path(tmp)
            iss = fake_repo / "tools/ci/windows-installer.iss"
            iss.parent.mkdir(parents=True)
            iss.write_text('#define PatinaMutex "Local\\wrong.mutex"\n', encoding="utf-8")
            errors = preflight.verify_contracts(fake_repo)
            self.assertTrue(any("PatinaMutex" in e for e in errors), errors)


if __name__ == "__main__":
    unittest.main()
