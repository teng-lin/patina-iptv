#!/usr/bin/env python3
"""Exercise paired Settings checks without running the app or requiring NSH."""
import contextlib
import io
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import compare_ui
import verified_ui


class CompareSettingsTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.a = self.root / "built in.js"
        self.b = self.root / "update.js"
        self.app = self.root / "app"
        self.nsh = self.root / "nsh"
        verified_ui.restore('linux', self.a)
        for path in (self.b, self.app, self.nsh):
            path.write_text(path.name, encoding="utf-8")
        self.calls = []
        self.output = io.StringIO()

    def compare(self, fault=None):
        def runner(argv, *, env, cwd, **kwargs):
            self.calls.append((argv, env))
            if argv[0] == str(self.nsh):
                self.assertEqual(argv[1], "build")
                entry = Path(argv[2]).read_text(encoding="utf-8")
                self.assertIn("<MixedRoot", entry)
                self.assertNotIn(compare_ui.smoke.RENDER_SETTINGS_PROP, entry)
                (Path(argv[-1]) / "bundle.js").write_text("stripped", encoding="utf-8")
                if fault == "build" and "settings-baseline-" in argv[2]:
                    raise OSError("fixture build failed")
                return subprocess.CompletedProcess(argv, 0, "", "")

            self.assertEqual(argv[0], str(self.app))
            tests = argv[argv.index("--exact") + 1:]
            bundle = env.get("PATINA_MIXED_BUNDLE")
            if bundle and Path(bundle).name == "bundle.js":
                if not env.get("PATINA_NATIVE_SETTINGS") and not env.get("PATINA_SCREENS_GATE_TEST"):
                    if fault != "false pass":
                        return subprocess.CompletedProcess(
                            argv, 101, "", compare_ui.smoke.FALLBACK_ERROR_MARKER
                        )
            if bundle == str(self.b) and fault == "skipped":
                tests = tests[:-1]
            if bundle == str(self.a) and fault == "baseline":
                return subprocess.CompletedProcess(argv, 101, "", "failed")
            output = "".join(f"test {name} ... ok\n" for name in tests)
            output += f"test result: ok. {len(tests)} passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n"
            return subprocess.CompletedProcess(argv, 0, output, "")

        with patch.dict(os.environ, {"PATINA_NATIVE_SETTINGS": "1", "XDG_DATA_HOME": "stale"}), \
                contextlib.redirect_stdout(self.output), contextlib.redirect_stderr(self.output):
            return compare_ui.main([
                "--baseline", str(self.a), "--candidate", str(self.b),
                "--app-bin", str(self.app), "--nsh", str(self.nsh),
            ], runner=runner)

    def test_same_contract_in_disjoint_profiles(self):
        self.assertEqual(self.compare(), 0)
        positives = [(args, env) for args, env in self.calls
                     if env.get("PATINA_SCREENS_GATE_TEST") == "present"]
        self.assertEqual([env["PATINA_MIXED_BUNDLE"] for _, env in positives],
                         [str(self.a), str(self.b)])
        self.assertEqual(positives[0][0], positives[1][0])
        self.assertEqual(tuple(positives[0][0][3:]), compare_ui.smoke.POSITIVE_TSX_SETTINGS_TESTS)
        for key in ("HOME", "XDG_DATA_HOME", "TMPDIR"):
            paths = [Path(env[key]) for _, env in positives]
            self.assertNotEqual(*paths)
            for path in paths:
                self.assertTrue(path.is_absolute())
                self.assertFalse(path.exists())
        for _, env in positives:
            self.assertNotIn("PATINA_NATIVE_SETTINGS", env)
        self.assertEqual(sum(env.get("PATINA_SCREENS_GATE_TEST") == "missing:renderSettings"
                             for _, env in self.calls), 2)

    def test_candidate_missing_one_pass_even_with_exit_zero(self):
        self.assertNotEqual(self.compare("skipped"), 0)
        self.assertIn("candidate=FAIL", self.output.getvalue())
        self.assertIn("missing expected passing test", self.output.getvalue())

    def test_failing_baseline_does_not_mask_candidate(self):
        self.assertNotEqual(self.compare("baseline"), 0)
        self.assertIn("baseline=FAIL candidate=PASS", self.output.getvalue())

    def test_stripped_renderer_must_fail(self):
        self.assertNotEqual(self.compare("false pass"), 0)
        self.assertIn("NEGATIVE CONTROL FAILED", self.output.getvalue())

    def test_control_build_error_is_scoped_to_its_side(self):
        self.assertNotEqual(self.compare("build"), 0)
        self.assertIn("baseline smoke error: fixture build failed", self.output.getvalue())
        self.assertIn("baseline=FAIL candidate=PASS", self.output.getvalue())

    def test_invalid_pair_never_starts(self):
        self.b.write_bytes(b"")
        for candidate in (self.b, self.root / "missing", self.a):
            self.b = candidate
            self.assertNotEqual(self.compare(), 0)
            self.assertEqual(self.calls, [])


if __name__ == "__main__":
    unittest.main()
