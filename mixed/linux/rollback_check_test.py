"""Unit and fail-before negative-control tests for mixed/linux/rollback_check.py."""
from __future__ import annotations

import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import rollback_check  # noqa: E402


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
