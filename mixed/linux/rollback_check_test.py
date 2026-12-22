"""Unit and fail-before negative-control tests for mixed/linux/rollback_check.py."""
from __future__ import annotations

import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import package_check  # noqa: E402
import rollback_check  # noqa: E402
from mixed.desktop_artifact import REQUIRED_SCREENS_RENDERERS, SCREENS_PROFILE, SETTINGS_PROFILE  # noqa: E402

READELF_OK = (
    " 0x0000000000000001 (NEEDED) Shared library: [libmpv.so.2]\n"
    " 0x0000000000000001 (NEEDED) Shared library: [libgtk-4.so.1]\n"
    " 0x0000000000000001 (NEEDED) Shared library: [libdbus-1.so.3]\n"
)

SETTINGS_BUNDLE = f'/* synthetic settings */ "{SETTINGS_PROFILE}";'.encode("utf-8")
SCREENS_BUNDLE = (
    f'/* synthetic screens */ "{SCREENS_PROFILE}"; '
    + "MixedRoot({ "
    + ", ".join(f'{prop}: () => "{marker}"' for prop, marker in REQUIRED_SCREENS_RENDERERS)
    + " });"
).encode("utf-8")


class RollbackCheckNegativeControls(unittest.TestCase):
    def test_synthetic_settings_fixture_is_admissible(self):
        transparency = rollback_check.SYNTHETIC_SETTINGS["global"]["appearance.ui_transparency"]
        self.assertIsInstance(transparency, int)
        self.assertNotIsInstance(transparency, bool)
        self.assertGreaterEqual(transparency, 0)
        self.assertLessEqual(transparency, 80)
        self.assertEqual(transparency % 5, 0)
        rollback_check.validate_synthetic_settings(rollback_check.SYNTHETIC_SETTINGS)

    def test_rejects_out_of_range_ui_transparency_seed(self):
        invalid = {
            **rollback_check.SYNTHETIC_SETTINGS,
            "global": {
                **rollback_check.SYNTHETIC_SETTINGS["global"],
                "appearance.ui_transparency": 85,
            },
        }
        with self.assertRaisesRegex(ValueError, "appearance.ui_transparency"):
            rollback_check.validate_synthetic_settings(invalid)

    def test_rejects_tsx_binary_passed_as_native_rollback_target(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bundle = root / "bundle.js"
            bundle.write_text("/* embedded mixed bundle */", encoding="utf-8")
            mixed_elf = root / "patina"
            mixed_elf.write_bytes(b"\x7fELF" + bundle.read_bytes())
            with self.assertRaisesRegex(ValueError, "unexpectedly embeds"):
                rollback_check.verify_native_binary(mixed_elf, bundle)

    def test_rejects_either_tsx_profile_marker_as_native_rollback_target(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            settings_bundle = root / "app-bundle.js"
            settings_bundle.write_bytes(SETTINGS_BUNDLE)
            screens_bundle = root / "lab-bundle.js"
            screens_bundle.write_bytes(SCREENS_BUNDLE)

            # A Settings-only TSX binary must be rejected even when checking --screens.
            settings_elf = root / "settings-patina"
            settings_elf.write_bytes(b"\x7fELF" + SETTINGS_BUNDLE)
            with self.assertRaisesRegex(ValueError, SETTINGS_PROFILE):
                rollback_check.verify_native_binary(settings_elf, screens_bundle)

            # A Screens TSX binary must be rejected even when checking Settings-only.
            screens_elf = root / "screens-patina"
            screens_elf.write_bytes(b"\x7fELF" + SCREENS_BUNDLE)
            with self.assertRaisesRegex(ValueError, SCREENS_PROFILE):
                rollback_check.verify_native_binary(screens_elf, settings_bundle)

    def test_screens_prepare_verifies_release_artifact_and_rejects_mismatched_artifacts(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            pub = root / "mixed-desktop-screens-release"
            pub.mkdir()
            mixed_bin = pub / "patina"
            mixed_bytes = b"\x7fELF-screens-release-" + SCREENS_BUNDLE
            mixed_bin.write_bytes(mixed_bytes)
            native_bin = root / "native-patina"
            native_bin.write_bytes(b"\x7fELF-pure-rust-native-binary")

            manifest_path = pub / "artifact.json"
            valid_manifest = {
                "profile": "release",
                "entry": package_check.SCREENS_ENTRY,
                "opt_level": "3",
                "debug_assertions": False,
                "features": ["mixed-ui", "mixed-screens"],
                "binary": "patina",
                "binary_sha256": hashlib.sha256(mixed_bytes).hexdigest(),
                "bundle_sha256": hashlib.sha256(SCREENS_BUNDLE).hexdigest(),
            }
            manifest_path.write_text(json.dumps(valid_manifest), encoding="utf-8")

            def fake_build(_cli, stage, entry=package_check.SETTINGS_ENTRY):
                out = stage / "bundle.js"
                out.write_bytes(
                    SCREENS_BUNDLE if entry == package_check.SCREENS_ENTRY else SETTINGS_BUNDLE
                )
                return out

            with (
                mock.patch.object(package_check, "build_tsx_bundle", side_effect=fake_build) as mock_build,
                mock.patch.object(package_check.subprocess, "check_output", return_value=READELF_OK),
                mock.patch.object(rollback_check.subprocess, "check_output", return_value=READELF_OK),
            ):
                # 1. Valid screens release artifact passes and returns verified snapshot.
                work_ok = root / "work-ok"
                work_ok.mkdir()
                verified_mixed, verified_native, bundle = rollback_check.prepare_binaries(
                    work_ok, mixed_bin, native_bin, Path("/fake/nsh"), screens=True
                )
                self.assertEqual(verified_mixed, work_ok / "verified-mixed-patina")
                self.assertEqual(verified_native.read_bytes(), native_bin.read_bytes())
                # A concurrent install can replace the source after verification.
                # Staging must use the exact native bytes already verified.
                native_bytes = native_bin.read_bytes()
                native_bin.write_bytes(b"\x7fELF" + SCREENS_BUNDLE)
                self.assertEqual(verified_native.read_bytes(), native_bytes)
                self.assertEqual(verified_native, work_ok / "verified-native-patina")
                native_bin.write_bytes(native_bytes)
                self.assertTrue(bundle.is_file())
                mock_build.assert_called_with(
                    Path("/fake/nsh"), work_ok / "tsx", entry=package_check.SCREENS_ENTRY
                )

                # 2. Mismatched Settings-only manifest is rejected under --screens.
                manifest_path.write_text(
                    json.dumps({**valid_manifest, "entry": package_check.SETTINGS_ENTRY, "features": ["mixed-ui"]}),
                    encoding="utf-8",
                )
                with self.assertRaisesRegex(ValueError, "mixed-screens"):
                    rollback_check.prepare_binaries(
                        root / "work-bad-features", mixed_bin, native_bin, Path("/fake/nsh"), screens=True
                    )

                # 3. Mismatched binary digest is rejected under --screens.
                manifest_path.write_text(
                    json.dumps({**valid_manifest, "binary_sha256": "0" * 64}),
                    encoding="utf-8",
                )
                with self.assertRaisesRegex(ValueError, "binary SHA-256"):
                    rollback_check.prepare_binaries(
                        root / "work-bad-sha", mixed_bin, native_bin, Path("/fake/nsh"), screens=True
                    )

                # 4. Non-release / test-support manifest is rejected under --screens.
                manifest_path.write_text(
                    json.dumps({**valid_manifest, "profile": "debug", "debug_assertions": True}),
                    encoding="utf-8",
                )
                with self.assertRaisesRegex(ValueError, "optimized release"):
                    rollback_check.prepare_binaries(
                        root / "work-debug", mixed_bin, native_bin, Path("/fake/nsh"), screens=True
                    )

                # 5. Missing sibling artifact.json is rejected under --screens.
                manifest_path.unlink()
                with self.assertRaisesRegex(ValueError, "Cannot read release evidence"):
                    rollback_check.prepare_binaries(
                        root / "work-missing-manifest", mixed_bin, native_bin, Path("/fake/nsh"), screens=True
                    )

                # 6. Settings-only mode (screens=False) still verifies mixed/App.tsx without artifact.json.
                settings_bin = root / "settings-patina"
                settings_bin.write_bytes(b"\x7fELF-settings-" + SETTINGS_BUNDLE)
                work_settings = root / "work-settings"
                work_settings.mkdir()
                vm, vn, _ = rollback_check.prepare_binaries(
                    work_settings, settings_bin, native_bin, Path("/fake/nsh"), screens=False
                )
                self.assertEqual(vm, work_settings / "verified-mixed-patina")
                self.assertEqual(vn, work_settings / "verified-native-patina")
                self.assertEqual(vm.read_bytes(), settings_bin.read_bytes())
                self.assertEqual(vn.read_bytes(), native_bin.read_bytes())
                settings_bytes = settings_bin.read_bytes()
                settings_bin.write_bytes(b"\x7fELF" + SCREENS_BUNDLE)
                self.assertEqual(vm.read_bytes(), settings_bytes)
                mock_build.assert_called_with(
                    Path("/fake/nsh"), work_settings / "tsx", entry=package_check.SETTINGS_ENTRY
                )

    def test_rejects_broken_candidate_missing_store_opened(self):
        broken_log = (
            "iptv startup: rust root +150 ms\n"
            "iptv startup: settings loaded +160 ms\n"
            "iptv mpv: rendering through GTK's GL context\n"
            "iptv startup: splash hidden +200 ms\n"
        )
        with self.assertRaisesRegex(
            ValueError, "missing required startup marker 'iptv startup: store opened'"
        ):
            rollback_check.validate_phase_log("phase2-native", broken_log)

    def test_rejects_broken_candidate_with_panic(self):
        panicked_log = (
            "\n".join(rollback_check.REQUIRED_STARTUP_MARKERS)
            + "\nthread 'main' panicked at foo.rs:1\n"
        )
        with self.assertRaisesRegex(ValueError, "fatal error marker 'panicked at'"):
            rollback_check.validate_phase_log("phase2-native", panicked_log)

    def test_rejects_lost_setting_after_smoke(self):
        with tempfile.TemporaryDirectory() as tmp:
            data_dir = Path(tmp)
            mutated = {
                **rollback_check.SYNTHETIC_SETTINGS,
                "global": {
                    **rollback_check.SYNTHETIC_SETTINGS["global"],
                    "appearance.accent": "blue",
                },
            }
            (data_dir / "settings.json").write_text(json.dumps(mutated), encoding="utf-8")
            (data_dir / "iptv.sqlite").write_bytes(b"\x00" * 4096)
            with self.assertRaisesRegex(ValueError, "global.appearance.accent mismatch"):
                rollback_check.verify_smoke_profile_artifacts(
                    data_dir, rollback_check.SYNTHETIC_SETTINGS
                )

    def test_rejects_missing_or_undersized_sqlite_store_after_smoke(self):
        with tempfile.TemporaryDirectory() as tmp:
            data_dir = Path(tmp)
            (data_dir / "settings.json").write_text(
                json.dumps(rollback_check.SYNTHETIC_SETTINGS), encoding="utf-8"
            )
            with self.assertRaisesRegex(ValueError, "iptv.sqlite"):
                rollback_check.verify_smoke_profile_artifacts(
                    data_dir, rollback_check.SYNTHETIC_SETTINGS
                )

            # Negative control: arbitrary 26-byte invalid database must be rejected.
            (data_dir / "iptv.sqlite").write_bytes(b"not a valid sqlite catalog")
            with self.assertRaisesRegex(ValueError, "smaller than one SQLite page"):
                rollback_check.verify_smoke_profile_artifacts(
                    data_dir, rollback_check.SYNTHETIC_SETTINGS
                )

    def test_smoke_profile_artifacts_reports_unverified_continuity_honestly(self):
        with tempfile.TemporaryDirectory() as tmp:
            data_dir = Path(tmp)
            (data_dir / "settings.json").write_text(
                json.dumps(rollback_check.SYNTHETIC_SETTINGS), encoding="utf-8"
            )
            (data_dir / "iptv.sqlite").write_bytes(b"\x00" * 4096)
            summary = rollback_check.verify_smoke_profile_artifacts(
                data_dir, rollback_check.SYNTHETIC_SETTINGS
            )
            self.assertTrue(summary["seeded_settings_unchanged"])
            self.assertFalse(summary["setting_continuity_verified"])
            self.assertFalse(summary["migration_continuity_verified"])
            self.assertFalse(summary["store_continuity_verified"])

    def test_smoke_only_check_cannot_emit_positive_rollout_evidence(self):
        self.assertFalse(hasattr(rollback_check, "build_rollout_evidence"))
        with tempfile.TemporaryDirectory() as tmp:
            report_path = Path(tmp) / "linux-smoke-report.json"
            report = rollback_check.build_smoke_report()
            self.assertEqual(report["platform"], "linux")
            self.assertEqual(report["kind"], "launch-smoke-only")
            self.assertFalse(report["tested"])
            self.assertFalse(report["reverted_to_rust_renderer"])
            self.assertFalse(report["isolated_package_fallback_verified"])
            self.assertFalse(report["setting_continuity_verified"])
            self.assertFalse(report["migration_continuity_verified"])
            self.assertFalse(report["store_continuity_verified"])
            self.assertTrue(report["unverified_requirements"])
            self.assertNotIn("evidence_paths", report)

            report_path.write_text(json.dumps(report), encoding="utf-8")
            res = subprocess.run(
                [
                    sys.executable,
                    str(rollback_check.ROOT / "mixed/rollout.py"),
                    "--platform",
                    "linux",
                    "--rollback-evidence",
                    str(report_path),
                    "--json",
                ],
                cwd=rollback_check.ROOT,
                text=True,
                capture_output=True,
                check=True,
            )
            rollout = json.loads(res.stdout)
            linux = rollout["platforms"][0]
            self.assertEqual(linux["platform"], "linux")
            self.assertTrue(linux["rollback_target_intact"])
            self.assertFalse(linux["rollback_tested"])
            self.assertFalse(linux["eligible"])
            self.assertEqual(linux["recommendation"], "hold-rust-default")


if __name__ == "__main__":
    unittest.main()
