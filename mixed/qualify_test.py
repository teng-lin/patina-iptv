#!/usr/bin/env python3
"""Positive and fail-closed negative-control tests for mixed/qualify.py.

Uses realistic temp-only stub suites and live-check scripts so unit tests
exercise subprocess execution, output parsing, CLI JSON formatting, rollout
inventory evaluation, and fail-closed negative controls without re-running the
real portable suites that `mixed/qualify.py` executes once in CI.
"""
from __future__ import annotations

import contextlib
import io
import json
import os
from pathlib import Path
import shutil
import sys
import tempfile
import unittest
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import qualify

REPO_ROOT = Path(__file__).resolve().parents[1]

STUB_PASSING_SUITE = (
    "import unittest\n"
    "class StubSuite(unittest.TestCase):\n"
    "    def test_ok(self):\n"
    "        self.assertTrue(True)\n"
    "if __name__ == '__main__':\n"
    "    unittest.main()\n"
)


def _stub_live_check(expected_args: tuple[str, ...]) -> str:
    return (
        "import sys\n"
        f"expected = {list(expected_args)!r}\n"
        "if sys.argv[1:] != expected:\n"
        "    print(f'unexpected args: {sys.argv[1:]!r} != {expected!r}', file=sys.stderr)\n"
        "    raise SystemExit(2)\n"
    )


class MixedQualificationRunnerTests(unittest.TestCase):
    def _stage_stub_repo(self, tmp: Path) -> Path:
        """Stage a temp-only repo mirroring mixed/ with realistic stub suites and checks."""
        shutil.copytree(REPO_ROOT / "mixed", tmp / "mixed")
        for name in ("crates", "hosts", "tools", ".github", "Cargo.toml", "nsh.rev"):
            src = REPO_ROOT / name
            if src.exists():
                (tmp / name).symlink_to(src)
        for spec in qualify.TEST_SUITES:
            target = tmp / spec.path
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_text(STUB_PASSING_SUITE, encoding="utf-8")
        for spec in qualify.LIVE_CHECKS:
            target = tmp / spec.path
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_text(_stub_live_check(spec.args), encoding="utf-8")
        return tmp

    def test_real_repo_declares_existing_suites_and_checks_without_unlisted_tests(self) -> None:
        expected = {spec.path for spec in qualify.TEST_SUITES}
        for spec in qualify.TEST_SUITES:
            self.assertTrue((REPO_ROOT / spec.path).is_file(), spec.path)
        for spec in qualify.LIVE_CHECKS:
            self.assertTrue((REPO_ROOT / spec.path).is_file(), spec.path)
        discovered = qualify._discover_mixed_tests(REPO_ROOT)
        self.assertEqual(sorted(discovered - expected), [])
        self.assertEqual(discovered, expected)

    def test_qualification_report_and_cli_json_never_claim_unrun_host_passes(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = self._stage_stub_repo(Path(tmp))
            result = qualify.run_qualification(root, host_os="Linux")
            self.assertTrue(result["ok"], result["errors"])
            self.assertEqual(result["total_tests_run"], len(qualify.TEST_SUITES))
            self.assertFalse(result["global_rust_renderer_deletable"])
            self.assertEqual(result["unlisted_tests"], [])
            for suite in result["test_suites"]:
                self.assertEqual(suite["status"], "passed", suite)
                self.assertEqual(suite["tests_run"], 1, suite)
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
                rc = qualify.main(["--repo-root", str(root), "--json"])
            self.assertEqual(rc, 0)
            parsed = json.loads(buf.getvalue())
            self.assertTrue(parsed["ok"])
            self.assertEqual(parsed["total_tests_run"], len(qualify.TEST_SUITES))
            self.assertEqual(len(parsed["test_suites"]), len(qualify.TEST_SUITES))
            self.assertEqual(len(parsed["live_checks"]), len(qualify.LIVE_CHECKS))

    def test_negative_control_missing_test_suite_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = self._stage_stub_repo(Path(tmp))
            (root / "mixed" / "linux" / "package_check_test.py").unlink()
            result = qualify.run_qualification(root, host_os="Linux")
            self.assertFalse(result["ok"])
            self.assertTrue(
                any("missing test suite: mixed/linux/package_check_test.py" in e for e in result["errors"]),
                result["errors"],
            )

    def test_negative_control_zero_test_suite_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = self._stage_stub_repo(Path(tmp))
            (root / "mixed" / "build_desktop_test.py").write_text(
                "import unittest\nprint('zero-test detail')\nif __name__ == '__main__': unittest.main()\n",
                encoding="utf-8",
            )
            result = qualify.run_qualification(root, host_os="Linux")
            self.assertFalse(result["ok"])
            self.assertTrue(
                any("executed 0 tests" in e for e in result["errors"]),
                result["errors"],
            )
        target = next(r for r in result["test_suites"] if r["path"] == "mixed/build_desktop_test.py")
        self.assertEqual(target["status"], "zero-tests")
        self.assertIn("zero-test detail", target["output"])
        self.assertIn("Ran 0 tests", target["output"])
        err = io.StringIO()
        with (
            mock.patch.object(qualify, "run_qualification", return_value=result),
            contextlib.redirect_stdout(io.StringIO()),
            contextlib.redirect_stderr(err),
        ):
            self.assertEqual(qualify.main([]), 1)
        self.assertIn("zero-test detail", err.getvalue())

    def _run_stub(self, source: str) -> tuple[dict, dict]:
        """Run one stub through both the suite runner and the live-check runner."""
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "stub.py").write_text(source, encoding="utf-8")
            return (
                qualify._run_test_suite(root, qualify.TestSuiteSpec("stub.py", "stub", ("linux",))),
                qualify._run_live_check(root, qualify.CommandCheckSpec("stub", "stub.py", (), "stub", ("linux",))),
            )

    def test_undecodable_output_neither_crashes_the_runner_nor_hides_the_failure(self) -> None:
        # 0x81 is invalid in both UTF-8 and the Windows-1252 locale encoding.
        source = (
            "import sys\nsys.stderr.buffer.write(b'bad \\x81 byte\\nRan 1 test in 0.1s\\nroot cause\\n')\n"
            "raise SystemExit({code})\n"
        )
        for result in self._run_stub(source.format(code=1)):
            self.assertEqual(result["status"], "failed")
            self.assertIn("bad \\x81 byte", result["output"])
            self.assertIn("root cause (exit code 1)", result["error"])
        for result in self._run_stub(source.format(code=0)):
            self.assertEqual(result["status"], "passed")

    @unittest.skipUnless(os.name == "posix", "needs POSIX signals")
    def test_killed_process_reports_its_signal(self) -> None:
        for result in self._run_stub(
            "import os, signal\nprint('test_x ... ok', flush=True)\nos.kill(os.getpid(), signal.SIGKILL)\n"
        ):
            self.assertEqual(result["status"], "failed")
            self.assertEqual(result["returncode"], -9)
            self.assertIn("test_x ... ok (killed by SIGKILL)", result["error"])

    def test_negative_control_failing_test_suite_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = self._stage_stub_repo(Path(tmp))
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

    def test_failing_suite_and_check_print_their_full_output(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = self._stage_stub_repo(Path(tmp))
            (root / "mixed" / "build_desktop_test.py").write_text(
                "import sys, unittest\n"
                "class Boom(unittest.TestCase):\n"
                "    def test_errors(self):\n"
                "        print('suite stdout detail')\n"
                "        raise OSError('suite root cause')\n"
                "if __name__ == '__main__': unittest.main()\n",
                encoding="utf-8",
            )
            (root / "mixed" / "parity.py").write_text(
                "import sys\nprint('check stdout detail')\n"
                "print('check root cause', file=sys.stderr)\n"
                "print('check last line', file=sys.stderr)\nraise SystemExit(1)\n",
                encoding="utf-8",
            )
            (root / "mixed" / "parity_test.py").write_text(
                STUB_PASSING_SUITE.replace("self.assertTrue(True)", "print('passing suite noise')"),
                encoding="utf-8",
            )
            details = (
                "suite stdout detail", "test_errors", "Traceback (most recent call last)",
                "OSError: suite root cause", "FAILED (errors=1)",
                "check stdout detail", "check root cause", "check last line",
            )
            result = qualify.run_qualification(root, host_os="Linux")

        # Render the same completed run in both formats.
        with mock.patch.object(qualify, "run_qualification", return_value=result):
            out, err = io.StringIO(), io.StringIO()
            with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
                rc = qualify.main([])
            self.assertEqual(rc, 1)
            for detail in details:
                self.assertIn(detail, err.getvalue())
            self.assertIn("FAIL: mixed/build_desktop_test.py: FAILED (errors=1) (exit code 1)", err.getvalue())
            self.assertIn("output of mixed/build_desktop_test.py (failed, exit code 1)", err.getvalue())
            self.assertNotIn("passing suite noise", out.getvalue() + err.getvalue())

            out = io.StringIO()
            with contextlib.redirect_stdout(out):
                rc = qualify.main(["--json"])
            self.assertEqual(rc, 1)
            report = json.loads(out.getvalue())
            outputs = "".join(r.get("output", "") for r in report["test_suites"] + report["live_checks"])
            for detail in details:
                self.assertIn(detail, outputs)
            self.assertNotIn("passing suite noise", outputs)

    def test_negative_control_failing_live_check_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = self._stage_stub_repo(Path(tmp))
            (root / "mixed" / "parity.py").write_text(
                "import sys\nprint('deliberate parity failure', file=sys.stderr)\nraise SystemExit(1)\n",
                encoding="utf-8",
            )
            result = qualify.run_qualification(root, host_os="Linux")
            self.assertFalse(result["ok"])
            target = next(r for r in result["live_checks"] if r["id"] == "parity-inventory")
            self.assertEqual(target["status"], "failed")
            self.assertTrue(any("deliberate parity failure" in e for e in result["errors"]), result["errors"])

    def test_negative_control_unlisted_test_suite_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = self._stage_stub_repo(Path(tmp))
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
