#!/usr/bin/env python3
"""Positive and fail-closed negative-control tests for mixed/qualify.py."""
from __future__ import annotations

import contextlib
import io
import json
from pathlib import Path
import shutil
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import qualify

REPO_ROOT = Path(__file__).resolve().parents[1]


class MixedQualificationRunnerTests(unittest.TestCase):
    def _stage_minimal_repo(self, tmp: Path) -> Path:
        """Copy mixed/ and link read-only repo trees so negative controls isolate one failure."""
        shutil.copytree(REPO_ROOT / "mixed", tmp / "mixed")
        for name in ("crates", "hosts", "tools", ".github", "Cargo.toml", "nsh.rev"):
            src = REPO_ROOT / name
            if src.exists():
                (tmp / name).symlink_to(src)
        return tmp

    def test_real_repo_qualifies_fixtures_without_claiming_unrun_host_passes(self) -> None:
        result = qualify.run_qualification(REPO_ROOT, host_os="Linux")
        self.assertTrue(result["ok"], result["errors"])
        self.assertGreater(result["total_tests_run"], 50)
        self.assertFalse(result["global_rust_renderer_deletable"])
        self.assertEqual(result["unlisted_tests"], [])
        for suite in result["test_suites"]:
            self.assertEqual(suite["status"], "passed", suite)
            self.assertGreater(suite["tests_run"], 0, suite)
        for check in result["live_checks"]:
            self.assertEqual(check["status"], "passed", check)

        by_host = {h["platform"]: h for h in result["hosts"]}
        self.assertEqual(by_host["linux"]["actual_host_gate_status"], "unrun")
        for other in ("macos", "windows", "android", "ios"):
            self.assertEqual(by_host[other]["actual_host_gate_status"], "unsupported-on-host")
        for h in by_host.values():
            self.assertNotEqual(h["actual_host_gate_status"], "passed")
            self.assertFalse(h["release_switch_eligible"])

        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            rc = qualify.main(["--json"])
        self.assertEqual(rc, 0)
        parsed = json.loads(buf.getvalue())
        self.assertTrue(parsed["ok"])

    def test_negative_control_missing_test_suite_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = self._stage_minimal_repo(Path(tmp))
            (root / "mixed" / "linux" / "package_check_test.py").unlink()
            result = qualify.run_qualification(root, host_os="Linux")
            self.assertFalse(result["ok"])
            self.assertTrue(
                any("missing test suite: mixed/linux/package_check_test.py" in e for e in result["errors"]),
                result["errors"],
            )

    def test_negative_control_zero_test_suite_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = self._stage_minimal_repo(Path(tmp))
            (root / "mixed" / "build_desktop_test.py").write_text(
                "import unittest\nif __name__ == '__main__': unittest.main()\n",
                encoding="utf-8",
            )
            result = qualify.run_qualification(root, host_os="Linux")
            self.assertFalse(result["ok"])
            self.assertTrue(
                any("executed 0 tests" in e for e in result["errors"]),
                result["errors"],
            )

    def test_negative_control_failing_test_suite_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = self._stage_minimal_repo(Path(tmp))
            (root / "mixed" / "build_desktop_test.py").write_text(
                "import unittest\n"
                "class Boom(unittest.TestCase):\n"
                "    def test_fail(self):\n"
                "        self.fail('deliberate negative control')\n"
                "if __name__ == '__main__': unittest.main()\n",
                encoding="utf-8",
            )
            result = qualify.run_qualification(root, host_os="Linux")
            self.assertFalse(result["ok"])
            target = next(r for r in result["test_suites"] if r["path"] == "mixed/build_desktop_test.py")
            self.assertEqual(target["status"], "failed")

    def test_negative_control_unlisted_test_suite_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = self._stage_minimal_repo(Path(tmp))
            extra = root / "mixed" / "ios" / "smoke_test.py"
            extra.parent.mkdir(parents=True, exist_ok=True)
            extra.write_text("import unittest\n", encoding="utf-8")
            result = qualify.run_qualification(root, host_os="Linux")
            self.assertFalse(result["ok"])
            self.assertIn("mixed/ios/smoke_test.py", result["unlisted_tests"])
            self.assertTrue(
                any("unlisted mixed test suite" in e for e in result["errors"]),
                result["errors"],
            )


if __name__ == "__main__":
    unittest.main()
