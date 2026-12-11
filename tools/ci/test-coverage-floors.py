#!/usr/bin/env python3
"""Tests for check-coverage-floors.py."""
from contextlib import redirect_stderr, redirect_stdout
import importlib.util
from io import StringIO
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location("check_coverage_floors", Path(__file__).with_name("check-coverage-floors.py"))
checker = importlib.util.module_from_spec(spec)
spec.loader.exec_module(checker)
ROOT = Path(__file__).resolve().parents[2]
PARSE_FLOORS = {"iptv-core": 94.0, "iptv-nav": 97.0, "nsh-tv": 90.0}

SYNTHETIC_SUMMARY = """
home/runner/work/patina/patina/crates/iptv-core/src/browse.rs    100 2 98.00% 10 0 100.00% 50 1 98.00% 0 0 -
home/runner/work/patina/patina/crates/iptv-core/src/guide.rs     200 4 98.00% 20 0 100.00% 50 4 92.00% 0 0 -
home/runner/work/patina/patina/crates/iptv-nav/src/action.rs     100 0 100.00% 10 0 100.00% 100 1 99.00% 0 0 -
"""


def workspace(root, crates):
    (root / "Cargo.toml").write_text(f"[workspace]\nmembers = {list(crates)!r}\n")
    for crate in crates:
        (root / crate).mkdir()
        (root / crate / "Cargo.toml").write_text(f'[package]\nname = "{crate}"\n')


def row(crate, total, missed):
    return f"{crate}/src/generated.rs 100 0 100% 10 0 100% {total} {missed} 0% 0 0 -\n"


REPORT_END = "TOTAL 100 0 100% 10 0 100% 100 0 100% 0 0 -\n"


class CoverageFloors(unittest.TestCase):
    def test_current_workspace_has_explicit_policy_for_every_crate(self):
        self.assertTrue(checker.read_floors(ROOT))

    def test_new_stale_and_ambiguous_policy_entries_fail(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            workspace(root, ["generated"])
            checker.validate_inventory(root, {"generated": 90}, {})
            checker.validate_inventory(root, {}, {"generated": "isolated process"})
            for floors, exemptions in (({}, {}), ({"stale": 90}, {}),
                                      ({"generated": 90}, {"generated": "reason"}),
                                      ({}, {"generated": ""}), ({"generated": 89.99}, {})):
                with self.assertRaises(ValueError):
                    checker.validate_inventory(root, floors, exemptions)

    def test_parse_summary(self):
        totals = checker.parse_summary(SYNTHETIC_SUMMARY, PARSE_FLOORS)
        self.assertEqual(totals["iptv-core"], [100, 5])
        self.assertEqual(totals["iptv-nav"], [100, 1])

    def test_shortened_and_windows_paths_keep_the_same_totals(self):
        shortened = "\n".join(line.split("crates/")[-1] for line in SYNTHETIC_SUMMARY.splitlines())
        expected = checker.parse_summary(SYNTHETIC_SUMMARY, PARSE_FLOORS)
        self.assertEqual(checker.parse_summary(shortened, PARSE_FLOORS), expected)
        self.assertEqual(checker.parse_summary(shortened.replace("/", "\\"), PARSE_FLOORS), expected)

    def test_checkout_under_src_does_not_shadow_the_crate_path(self):
        expected = checker.parse_summary(SYNTHETIC_SUMMARY, PARSE_FLOORS)
        nested = SYNTHETIC_SUMMARY.replace("home/runner/work", "home/generated/src/my worktrees")
        self.assertEqual(checker.parse_summary(nested, PARSE_FLOORS), expected)
        self.assertEqual(checker.parse_summary(nested.replace("/", "\\"), PARSE_FLOORS), expected)

    def test_parse_summary_includes_the_vendored_tv_adapter(self):
        for filename in ("vendor/nsh-tv/src/key.rs", "nsh-tv/src/key.rs", r"vendor\nsh-tv\src\key.rs"):
            with self.subTest(filename=filename):
                summary = f"{filename} 100 8 92.00% 10 0 100.00% 100 8 92.00% 0 0 -"
                self.assertEqual(checker.parse_summary(summary, PARSE_FLOORS), {"nsh-tv": [100, 8]})

    def test_failure_message_agrees_with_the_comparison_near_the_floor(self):
        for missed, code, shown in ((9999, 0, "90.00%"), (10000, 0, "90.00%"), (10004, 1, "89.99%")):
            with self.subTest(missed=missed), redirect_stdout(StringIO()) as out, redirect_stderr(StringIO()) as err:
                self.assertEqual(checker.check({"iptv-core": [100000, missed]}, {"iptv-core": 90.0}), code)
                self.assertIn(shown, out.getvalue())
                if code:
                    self.assertIn("89.99% < floor 90.0% (89996/100000 lines)", err.getvalue())
                else:
                    self.assertEqual(err.getvalue(), "")

    def test_missing_coverage_fails_even_at_a_zero_floor(self):
        with redirect_stdout(StringIO()), redirect_stderr(StringIO()) as err:
            self.assertEqual(checker.check({}, {"iptv-core": 0.0}), 1)
        self.assertIn("iptv-core: no measured lines", err.getvalue())

    def test_ratchet_only_raises_floors_with_half_a_point_of_headroom(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            workspace(root, ["generated", "other", "exact", "iptv-test-headless"])
            policy = root / checker.FLOOR_PATH
            policy.parent.mkdir(parents=True)
            policy.write_text("# Policy\ngenerated = 89.0  # Keep this comment\nother = 95.0\nexact = 89.0\n")
            summary = row("generated", 10000, 982) + row("other", 10000, 501) + row("exact", 10000, 940) + REPORT_END
            self.assertEqual(checker.ratchet(root, summary), {"generated": 89.6, "exact": 90.1})
            self.assertEqual(policy.read_text(),
                             "# Policy\ngenerated = 89.6  # Keep this comment\nother = 95.0\nexact = 90.1\n")
            self.assertEqual(checker.ratchet(root, summary), {})

    def test_ratchet_locks_the_policy_before_reading_coverage(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            workspace(root, ["generated", "iptv-test-headless"])
            policy = root / checker.FLOOR_PATH
            policy.parent.mkdir(parents=True)
            policy.write_text("generated = 90.0\n")
            read_floors = checker.read_floors

            def read_under_lock(root):
                with (root / "target/coverage-floors.lock").open("r+b") as second:
                    with self.assertRaises(OSError):
                        if sys.platform == "win32":
                            import msvcrt

                            msvcrt.locking(second.fileno(), msvcrt.LK_NBLCK, 1)
                        else:
                            import fcntl

                            fcntl.flock(second, fcntl.LOCK_EX | fcntl.LOCK_NB)
                return read_floors(root)

            with patch.object(checker, "read_floors", side_effect=read_under_lock):
                self.assertEqual(checker.ratchet(root, row("generated", 100, 1) + REPORT_END), {"generated": 98.5})

    def test_cli_ratchet_requires_a_complete_report_and_explicit_inventory(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            workspace(root, ["generated", "iptv-test-headless"])
            policy = root / checker.FLOOR_PATH
            policy.parent.mkdir(parents=True)
            script = policy.with_name("check-coverage-floors.py")
            shutil.copyfile(Path(checker.__file__), script)
            summary = root / "summary.txt"

            def ratchet():
                return subprocess.run([sys.executable, str(script), "--ratchet", str(summary)],
                                      capture_output=True, text=True)

            summary.write_text(row("generated", 100, 5) + row("retired", 100, 0) + REPORT_END)
            policy.write_text("retired = 88.0\n")
            result = ratchet()
            self.assertEqual(result.returncode, 1)
            self.assertIn("missing=['generated'], stale=['retired']", result.stderr)
            self.assertEqual(policy.read_text(), "retired = 88.0\n")

            policy.write_text("generated = 88.0\n")
            result = ratchet()
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(policy.read_text(), "generated = 94.5\n")

            summary.write_text(row("generated", 100, 0))
            result = ratchet()
            self.assertEqual(result.returncode, 1)
            self.assertIn("missing TOTAL row", result.stderr)
            self.assertEqual(policy.read_text(), "generated = 94.5\n")

            for total, missed, error in ((0, 0, "no measured lines"), (1, 2, "invalid coverage line counts")):
                summary.write_text(row("generated", total, missed) + REPORT_END)
                result = ratchet()
                self.assertEqual(result.returncode, 1)
                self.assertIn(error, result.stderr)
                self.assertEqual(policy.read_text(), "generated = 94.5\n")


if __name__ == "__main__":
    unittest.main()
