"""Exercise the public interview → review → build workflow in an isolated directory."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

import package_view

KIT = Path(__file__).resolve().parent


class GuideStudio(unittest.TestCase):
    def setUp(self):
        root = tempfile.TemporaryDirectory()
        self.addCleanup(root.cleanup)
        self.root = Path(root.name)
        self.session = self.root / "viewer study"

    def cli(self, *args, answers="", code=0, env=None):
        result = subprocess.run(
            [sys.executable, "-B", KIT / "design.py", *args], input=answers, text=True,
            cwd=self.root, env=env, capture_output=True, timeout=90)
        self.assertEqual(result.returncode, code, result.stderr)
        return result.stdout + result.stderr

    def interview(self):
        return self.cli("interview", self.session, "--input", "remote",
                        answers="compare\n\nlarge\namber\n")

    def build(self, layout, **kwargs):
        return self.cli("build", self.session, "--choose", layout, "--id", "local.study",
                        "--output", layout, **kwargs)

    def test_interview_and_two_designs_without_an_implicit_choice(self):
        log = self.interview()
        self.assertNotIn("Which control", log)
        self.assertEqual(log.count("Fit more rows"), 2)
        self.assertLess(log.index("#grid"), log.index("#panel"))
        self.assertIn("#ffca72", (self.session / "review.html").read_text())
        for name, expected in (("schedule", "false"), ("details", "true")):
            source = (self.session / (name + ".tsx")).read_text()
            self.assertIn('"details": ' + expected, source)
            self.assertIn('"bodySize": 21', source)
            self.assertIn("#ffca72", source)
        self.cli("build", self.session, "--id", "local.study", "--output", "out", code=2)
        self.assertFalse((self.root / "out").exists())

    def test_known_answers_and_cancellation(self):
        log = self.cli("interview", self.session, "--priority", "read", "--input", "touch",
                       "--density", "compact", "--accent", "system")
        self.assertLess(log.index("#panel"), log.index("#grid"))
        self.assertIn('"target": 52', (self.session / "details.tsx").read_text())
        self.assertNotIn("private-example",
                         self.cli("interview", "none", answers="private-example\n", code=2))
        self.cli("interview", "none", answers="read\n", code=2)
        self.assertFalse((self.root / "none").exists())

    def test_changed_guide_or_mockup_cannot_reach_the_compiler(self):
        self.interview()
        for name in ("review.html", "details.tsx", "brief.json", "styles.css"):
            path = self.session / name
            body = path.read_bytes()
            path.write_bytes(b"{}")
            self.build("details", code=1)
            self.assertFalse((self.root / "details").exists())
            path.write_bytes(body)

    def test_preserves_existing_files_and_discards_failed_build(self):
        self.interview()
        output = self.root / "details"
        output.write_text("keep")
        self.build("details", code=1)
        self.assertEqual(output.read_text(), "keep")
        self.build("schedule", code=1, env=dict(os.environ, NSH_CLI=str(self.root / "absent")))
        self.assertFalse((self.root / "schedule").exists())

    @unittest.skipUnless(os.environ.get("NSH_TSC"), "requires pinned offline NSH")
    def test_both_choices_verify_pack_and_match_the_reviewed_source(self):
        self.interview()
        digests = set()
        for layout in ("details", "schedule"):
            self.build(layout)
            folder = self.root / layout
            source = (self.session / (layout + ".tsx")).read_bytes()
            self.assertEqual((folder / "project/Plugin.tsx").read_bytes(), source)
            result = json.loads((folder / "selection.json").read_text())
            self.assertEqual(result["layout"], layout)
            self.assertEqual(json.loads((folder / "project/nsh.json").read_text())["id"], "local.study")
            self.assertEqual(result["sourceSha256"], hashlib.sha256(source).hexdigest())
            css = (folder / "project/styles.css").read_bytes()
            self.assertEqual(css, (self.session / "styles.css").read_bytes())
            self.assertEqual(result["stylesSha256"], hashlib.sha256(css).hexdigest())
            pin = (folder / "pin").read_text().strip()
            self.assertEqual(result["sha256"], pin)
            name, _ = package_view.load(folder / "view", pin)
            self.assertEqual(name, "local.study")
            digests.add(pin)
        self.assertEqual(len(digests), 2)
