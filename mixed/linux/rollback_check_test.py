"""Unit and fail-before negative-control tests for mixed/linux/rollback_check.py."""
from __future__ import annotations

import contextlib
import hashlib
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import package_check  # noqa: E402
import rollback_check  # noqa: E402
from mixed import rollout  # noqa: E402
from mixed.desktop_artifact import REQUIRED_SCREENS_RENDERERS, SCREENS_PROFILE, SETTINGS_PROFILE  # noqa: E402
from tools.ci import verified_ui  # noqa: E402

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

    def test_previous_requires_distinct_verified_js(self):
        with tempfile.TemporaryDirectory() as tmp, mock.patch.object(
            subprocess, "check_output", return_value=READELF_OK
        ):
            binary = Path(tmp) / "patina"
            current = Path(tmp) / "bundle.js"
            current.write_bytes(SCREENS_BUNDLE)
            previous = verified_ui.verified_files("linux")["js"]
            for payload in (b"native", SETTINGS_BUNDLE, SCREENS_BUNDLE,
                            previous[:-1], previous + SCREENS_BUNDLE):
                with self.subTest(size=len(payload)), self.assertRaises(ValueError):
                    binary.write_bytes(b"\x7fELF" + payload)
                    rollback_check.verify_previous_binary(binary, current)
            binary.write_bytes(b"\x7fELF" + previous)
            self.assertEqual(
                rollback_check.verify_previous_binary(binary, current),
                hashlib.sha256(previous).hexdigest(),
            )
            with mock.patch.object(verified_ui, "verified_files", side_effect=ValueError("bad pin")):
                with self.assertRaisesRegex(ValueError, "bad pin"):
                    rollback_check.verify_previous_binary(binary, current)
            current.write_bytes(previous)
            with self.assertRaisesRegex(ValueError, "identical"):
                rollback_check.verify_previous_binary(binary, current)

    def test_screens_prepare_verifies_release_artifact_and_rejects_mismatched_artifacts(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            pub = root / "mixed-desktop-screens-release"
            pub.mkdir()
            mixed_bin = pub / "patina"
            mixed_bytes = b"\x7fELF-screens-release-" + SCREENS_BUNDLE
            mixed_bin.write_bytes(mixed_bytes)
            previous_bin = root / "previous-patina"
            previous_bin.write_bytes(b"\x7fELF" + verified_ui.verified_files("linux")["js"])

            manifest_path = pub / "artifact.json"
            valid_manifest = {
                "profile": "release",
                "entry": package_check.SCREENS_ENTRY,
                "opt_level": "3",
                "debug_assertions": False,
                "features": ["mixed-screens"],
                "binary": "patina",
                "binary_sha256": hashlib.sha256(mixed_bytes).hexdigest(),
                "bundle_sha256": hashlib.sha256(SCREENS_BUNDLE).hexdigest(),
            }
            manifest_path.write_text(json.dumps(valid_manifest), encoding="utf-8")

            def fake_build(_cli, stage):
                out = stage / "bundle.js"
                out.write_bytes(SCREENS_BUNDLE)
                return out

            with (
                mock.patch.object(package_check, "build_tsx_bundle", side_effect=fake_build) as mock_build,
                mock.patch.object(package_check.subprocess, "check_output", return_value=READELF_OK),
            ):
                # 1. Valid screens release artifact passes and returns verified snapshot.
                work_ok = root / "work-ok"
                work_ok.mkdir()
                verified_mixed, verified_previous, bundle = rollback_check.prepare_binaries(
                    work_ok, mixed_bin, previous_bin, Path("/fake/nsh")
                )
                self.assertEqual(verified_mixed, work_ok / "verified-mixed-patina")
                self.assertEqual(verified_previous.read_bytes(), previous_bin.read_bytes())
                # A concurrent install can replace the source after verification.
                # Staging must use the exact previous bytes already verified.
                previous_bytes = previous_bin.read_bytes()
                previous_bin.write_bytes(b"\x7fELF" + SCREENS_BUNDLE)
                self.assertEqual(verified_previous.read_bytes(), previous_bytes)
                self.assertEqual(verified_previous, work_ok / "verified-previous-patina")
                previous_bin.write_bytes(previous_bytes)
                self.assertTrue(bundle.is_file())
                mock_build.assert_called_with(Path("/fake/nsh"), work_ok / "tsx")

                # 2. Mismatched Settings-only manifest is rejected.
                manifest_path.write_text(
                    json.dumps({**valid_manifest, "entry": "mixed/App.tsx", "features": ["mixed-ui"]}),
                    encoding="utf-8",
                )
                with self.assertRaisesRegex(ValueError, "mixed-screens"):
                    rollback_check.prepare_binaries(
                        root / "work-bad-features", mixed_bin, previous_bin, Path("/fake/nsh")
                    )

                # 3. Mismatched binary digest is rejected.
                manifest_path.write_text(
                    json.dumps({**valid_manifest, "binary_sha256": "0" * 64}),
                    encoding="utf-8",
                )
                with self.assertRaisesRegex(ValueError, "binary SHA-256"):
                    rollback_check.prepare_binaries(
                        root / "work-bad-sha", mixed_bin, previous_bin, Path("/fake/nsh")
                    )

                # 4. Non-release / test-support manifest is rejected.
                manifest_path.write_text(
                    json.dumps({**valid_manifest, "profile": "debug", "debug_assertions": True}),
                    encoding="utf-8",
                )
                with self.assertRaisesRegex(ValueError, "optimized release"):
                    rollback_check.prepare_binaries(
                        root / "work-debug", mixed_bin, previous_bin, Path("/fake/nsh")
                    )

                # 5. Missing sibling artifact.json is rejected.
                manifest_path.unlink()
                with self.assertRaisesRegex(ValueError, "Cannot read release evidence"):
                    rollback_check.prepare_binaries(
                        root / "work-missing-manifest", mixed_bin, previous_bin, Path("/fake/nsh")
                    )

                # 6. Obsolete screens=False keyword selector is rejected.
                with self.assertRaises(TypeError):
                    rollback_check.prepare_binaries(
                        root / "work-settings", mixed_bin, previous_bin, Path("/fake/nsh"), screens=False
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
            rollback_check.validate_phase_log("phase2-previous-tsx", broken_log)

    def test_rejects_broken_candidate_with_panic(self):
        panicked_log = (
            "\n".join(rollback_check.REQUIRED_STARTUP_MARKERS)
            + "\nthread 'main' panicked at foo.rs:1\n"
        )
        with self.assertRaisesRegex(ValueError, "fatal error marker 'panicked at'"):
            rollback_check.validate_phase_log("phase2-previous-tsx", panicked_log)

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
            self.assertEqual(report["renderer"], "previous-tsx")
            self.assertFalse(report["same_profile_restart_verified"])
            self.assertFalse(report["isolated_package_fallback_verified"])
            self.assertFalse(report["setting_continuity_verified"])
            self.assertFalse(report["migration_continuity_verified"])
            self.assertFalse(report["store_continuity_verified"])
            self.assertTrue(report["unverified_requirements"])
            self.assertNotIn("evidence_paths", report)

            report_path.write_text(json.dumps(report), encoding="utf-8")
            accepted, blockers = rollout._check_rollback_evidence(
                rollback_check.ROOT, "linux", report_path
            )
            self.assertFalse(accepted)
            self.assertTrue(any("tested=true" in reason for reason in blockers))

    def test_cli_requires_previous_binary_without_native_fallback(self):
        for args, message in (
            ([], "provide --previous-binary"),
            (["--native-binary", "old"], "unrecognized arguments: --native-binary"),
            (["--screens"], "unrecognized arguments: --screens"),
        ):
            with (
                self.subTest(args=args),
                mock.patch.dict(os.environ, {"PATINA_LINUX_NATIVE_BINARY": "old"}, clear=True),
                mock.patch("sys.argv", ["rollback_check.py", *args]),
                mock.patch.object(rollback_check, "prepare_binaries") as prepare,
                contextlib.redirect_stderr(io.StringIO()) as stderr,
            ):
                with self.assertRaises(SystemExit) as error:
                    rollback_check.main()
                self.assertEqual(error.exception.code, 2)
                self.assertIn(message, stderr.getvalue())
                prepare.assert_not_called()

    def test_cli_previous_input_and_verification_failure_stop_before_staging(self):
        for args, expected in (([], "env"), (["--previous-binary", "cli"], "cli")):
            with (
                self.subTest(args=args),
                mock.patch.dict(os.environ, {"PATINA_LINUX_PREVIOUS_BINARY": "env"}),
                mock.patch("sys.argv", ["rollback_check.py", *args]),
                mock.patch.object(
                    rollback_check, "prepare_binaries", side_effect=ValueError("bad pin")
                ) as prepare,
                mock.patch.object(package_check, "stage_package") as stage,
            ):
                with self.assertRaisesRegex(ValueError, "bad pin"):
                    rollback_check.main()
                self.assertEqual(prepare.call_args.args[2], Path(expected))
                stage.assert_not_called()


if __name__ == "__main__":
    unittest.main()
