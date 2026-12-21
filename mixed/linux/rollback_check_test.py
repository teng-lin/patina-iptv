"""Unit and fail-before negative-control tests for mixed/linux/rollback_check.py."""
from __future__ import annotations

import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import rollback_check  # noqa: E402


class RollbackCheckNegativeControls(unittest.TestCase):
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
        with self.assertRaisesRegex(ValueError, "missing required startup marker 'iptv startup: store opened'"):
            rollback_check.validate_phase_log("phase2-native", broken_log)

    def test_rejects_broken_candidate_with_panic(self):
        panicked_log = "\n".join(rollback_check.REQUIRED_STARTUP_MARKERS) + "\nthread 'main' panicked at foo.rs:1\n"
        with self.assertRaisesRegex(ValueError, "fatal error marker 'panicked at'"):
            rollback_check.validate_phase_log("phase2-native", panicked_log)

    def test_rejects_lost_setting_after_rollback(self):
        with tempfile.TemporaryDirectory() as tmp:
            data_dir = Path(tmp)
            mutated = {
                **rollback_check.SYNTHETIC_SETTINGS,
                "global": {
                    **rollback_check.SYNTHETIC_SETTINGS["global"],
                    "appearance.accent": "blue",
                },
            }
            (data_dir / "settings.json").write_text(
                json.dumps(mutated),
                encoding="utf-8",
            )
            (data_dir / "iptv.sqlite").write_bytes(b"SQLite format 3\x00" + b"\x00" * 64)
            with self.assertRaisesRegex(ValueError, "global.appearance.accent mismatch"):
                rollback_check.verify_profile_persistence(data_dir, rollback_check.SYNTHETIC_SETTINGS)

    def test_rejects_missing_sqlite_store_after_rollback(self):
        with tempfile.TemporaryDirectory() as tmp:
            data_dir = Path(tmp)
            (data_dir / "settings.json").write_text(
                json.dumps(rollback_check.SYNTHETIC_SETTINGS), encoding="utf-8"
            )
            with self.assertRaisesRegex(ValueError, "No non-empty SQLite database"):
                rollback_check.verify_profile_persistence(data_dir, rollback_check.SYNTHETIC_SETTINGS)

    def test_rollout_py_preserves_not_eligible_ground_truth_even_with_rollback_evidence(self):
        with tempfile.TemporaryDirectory() as tmp:
            evidence_path = Path(tmp) / "linux-rollback.json"
            evidence = rollback_check.build_rollout_evidence(
                ["mixed/linux/rollback_check.py", "mixed/linux/package_check.py"]
            )
            evidence_path.write_text(json.dumps(evidence), encoding="utf-8")
            res = subprocess.run(
                [
                    sys.executable,
                    str(rollback_check.ROOT / "mixed/rollout.py"),
                    "--platform",
                    "linux",
                    "--rollback-evidence",
                    str(evidence_path),
                    "--json",
                ],
                cwd=rollback_check.ROOT,
                text=True,
                capture_output=True,
                check=True,
            )
            report = json.loads(res.stdout)
            linux = report["platforms"][0]
            self.assertEqual(linux["platform"], "linux")
            self.assertTrue(linux["rollback_target_intact"])
            self.assertTrue(linux["rollback_tested"])
            self.assertFalse(linux["eligible"])
            self.assertEqual(linux["recommendation"], "hold-rust-default")


if __name__ == "__main__":
    unittest.main()
