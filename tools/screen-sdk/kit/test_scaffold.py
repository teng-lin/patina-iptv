"""Offline controls. Run python3 -B test_scaffold.py beside starter/ and patina-sdk/."""
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent


class Scaffold(unittest.TestCase):
    def setUp(self):
        sandbox = tempfile.TemporaryDirectory()
        self.addCleanup(sandbox.cleanup)
        self.root = Path(sandbox.name)
        self.output = self.root / "Example guide"
        self.sdk = self.root / "local SDK"
        shutil.copytree(HERE / "patina-sdk", self.sdk)

    def invoke(self, expected="", *options):
        result = subprocess.run(
            [sys.executable, "-B", str(HERE / "scaffold.py"), str(self.output), "--sdk", str(self.sdk), *options],
            cwd=self.root, capture_output=True, text=True, timeout=260 if "--verify" in options else 30,
        )
        self.assertEqual(result.returncode, 2 if expected else 0, result.stderr)
        self.assertIn(expected, result.stderr)
        self.assertNotIn("Traceback", result.stderr)

    def test_spaces_and_existing_destination(self):
        self.invoke()
        plugin = self.output / "Plugin.tsx"
        self.assertEqual((self.output / "AGENTS.md").read_bytes(), (HERE / "starter/AGENTS.md").read_bytes())
        self.assertEqual((self.output / "guide-review.html").read_bytes(), (HERE / "starter/guide-review.html").read_bytes())
        self.assertEqual(plugin.read_bytes(), (HERE / "starter/Plugin.tsx").read_bytes())
        plugin.write_text("user edits", encoding="utf-8")
        self.invoke("already exists")
        self.assertEqual(plugin.read_text(), "user edits")

    def test_named_starter_matches_default(self):
        self.invoke("", "--template", "starter")
        for path in (HERE / "starter").iterdir():
            if path.is_file():
                self.assertEqual((self.output / path.name).read_bytes(), path.read_bytes())

    def test_timeline_project(self):
        self.invoke("", "--template", "timeline")
        plugin = (self.output / "Plugin.tsx").read_text()
        self.assertIn("<TimelineRuler", plugin)
        self.assertIn("<TimelineRow", plugin)
        self.assertIn("command={slot.select}", plugin)
        for demo in ("Summit", "pinned", "gallery-", "lab-"):
            self.assertNotIn(demo, plugin)
        tests = (self.output / "App.test.tsx").read_text()
        self.assertTrue(tests.startswith((HERE / "starter/App.test.tsx").read_text()))
        self.assertIn("id:schedule-0", tests)
        self.invoke("already exists", "--template", "starter")
        self.assertEqual((self.output / "Plugin.tsx").read_text(), plugin)

    @unittest.skipUnless(os.environ.get("NSH_TSC"), "requires the offline kit toolchain")
    def test_verify_timeline(self):
        self.invoke("", "--template", "timeline", "--verify")

    def test_unknown_template_does_not_create_output(self):
        self.invoke("invalid choice", "--template", "../gallery")
        self.assertFalse(self.output.exists())

    def test_missing_module_file(self):
        (self.sdk / "guide.ts").rename(self.root / "saved.ts")
        self.invoke("guide.ts")
        self.assertFalse(self.output.exists())

    def test_invalid_manifest(self):
        (self.sdk / "nsh.json").write_text("{", encoding="utf-8")
        self.invoke("Invalid")
        self.assertFalse(self.output.exists())

    def test_dependency_rejected(self):
        path = self.sdk / "nsh.json"
        manifest = json.loads(path.read_text(encoding="utf-8"))
        manifest["dependencies"] = {"external": "*"}
        path.write_text(json.dumps(manifest), encoding="utf-8")
        self.invoke("external dependencies")
        self.assertFalse(self.output.exists())

    def test_no_writes_in_sdk(self):
        self.output = self.sdk / "nested"
        self.invoke("outside")
        self.assertFalse(self.output.exists())


if __name__ == "__main__":
    unittest.main()
