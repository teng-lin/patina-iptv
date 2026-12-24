"""Exercise the offline audit CLI with disposable synthetic reports."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

CLI = Path(__file__).resolve().with_name("design_audit.py")


class Audit(unittest.TestCase):
    def cli(self, arg, code):
        result = subprocess.run([sys.executable, "-B", CLI, arg], text=True,
                                capture_output=True, timeout=10)
        self.assertNotIn("Traceback", result.stderr)
        self.assertEqual(result.returncode, code, result.stderr)
        return result.stderr if code else result.stdout

    def setUp(self):
        tmp = tempfile.TemporaryDirectory(prefix="guide review ")
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.path = self.root / "review.json"
        self.report = json.loads(self.cli("--example", 0))
        self.journey = self.report["journeys"][0]
        self.after = self.journey["after"]

    def check(self, reason=None):
        self.path.write_text(json.dumps(self.report), encoding="utf-8")
        output = self.cli(self.path, 1 if reason else 0)
        self.assertIn(reason or "reported verified", output)

    def complete(self):
        (self.root / "notes").mkdir()
        for key in ("before", "after"):
            name = f"notes/{key}.txt"
            (self.root / name).write_text(f"Synthetic {key} route")
            self.journey[key].update(status="verified", evidence=[name],
                                     observed_exit=self.journey["expected_exit"],
                                     unintended_tune=False)

    def test_pending_then_complete(self):
        self.check("untested")
        self.complete()
        self.check()
        self.after["status"] = "manual"
        self.check("manual")

    def test_required_fields(self):
        self.complete()
        for obj, key, value in (
            (self.report, "task", " "), (self.report, "task", "TBD"), (self.report, "primary_input", None),
            (self.report, "journeys", []), (self.journey, "before", []),
            (self.journey, "expected_exit", ""), (self.after, "description", ""),
            (self.after, "status", "passed"), (self.after, "observed_exit", "Settings"),
            (self.after, "unintended_tune", True), (self.after, "unintended_tune", 0),
            (self.after, "evidence", []),
        ):
            with self.subTest(key=key, value=value):
                old = obj[key]
                obj[key] = value
                self.check(key)
                obj[key] = old

    def test_second_journey_needs_own_checks(self):
        self.complete()
        self.report["journeys"].append(dict(self.journey, name="Reverse", before={}))
        self.check("journeys[1].before")

    def test_evidence(self):
        self.complete()
        (self.root / "empty").touch()
        for name in ("missing", "notes", "empty", "review.json", "C:/x", r"..\x",
                     "notes/../notes/before.txt", str(self.path), "a\0b", None):
            with self.subTest(name=name):
                self.after["evidence"] = [name]
                self.check("evidence")

    @unittest.skipUnless(os.name == "posix", "requires symlink privileges")
    def test_linked_directory(self):
        self.complete()
        (self.root / "link").symlink_to("notes")
        self.after["evidence"] = ["link/after.txt"]
        self.check("evidence")

    def test_duplicate_status_cannot_hide_an_open_check(self):
        self.complete()
        data = json.dumps(self.report).replace(
            '"status": "verified"', '"status": "manual", "status": "verified"')
        self.path.write_text(data, encoding="utf-8")
        self.assertIn("duplicate", self.cli(self.path, 1))

    def test_bad_json(self):
        for data in (b"{", b"\xff", b'{"task":"one","task":"two"}'):
            self.path.write_bytes(data)
            self.assertTrue(self.cli(self.path, 1))


if __name__ == "__main__":
    unittest.main()
