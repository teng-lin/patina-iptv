"""Keep the offline design reference aligned with the local SDK and gallery."""
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import unittest

import design

KIT = Path(__file__).resolve().parent


class DesignTests(unittest.TestCase):
    def cli(self, *args, answers=""):
        with tempfile.TemporaryDirectory() as cwd:
            return subprocess.run([sys.executable, "-B", KIT / "design.py", *args],
                                  cwd=cwd, input=answers, text=True, capture_output=True, timeout=30)

    def test_personalize_recommends_but_respects_viewer_choice(self):
        for priority, mode, recommendation, choice, fragment in (
            ("compare", "remote", "Schedule", "details", "panel"),
            ("read", "touch", "Details", "schedule", "grid"),
        ):
            result = self.cli("personalize", "--priority", priority, "--input", mode,
                              "--preview", choice)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn("A · Schedule", result.stdout)
            self.assertIn("B · Details", result.stdout)
            self.assertIn("Start with " + recommendation, result.stdout)
            self.assertIn((KIT / "starter/guide-review.html").as_uri() + "#" + fragment, result.stdout)
            self.assertIn("controls " + mode, result.stdout)
            self.assertIn("Trial", result.stdout)
            self.assertIn("Rollback", result.stdout)
            self.assertIn("Built-in", result.stdout)
            self.assertIn("PATINA_GUIDE_SAFE_MODE=1", result.stdout)

    def test_personalize_prompts_only_for_missing_answers(self):
        result = self.cli("personalize", "--input", "keyboard", answers="read\ndetails\n")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("#panel", result.stdout)
        self.assertNotIn("Which input", result.stdout)
        self.assertLess(result.stdout.index("Start with Details"), result.stdout.index("Which preview"))

    def test_personalize_blank_answer_repeats_only_the_current_question(self):
        result = self.cli("personalize", answers="compare\nremote\n\n  \ndetails\n")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout.count("Which input"), 1)
        self.assertEqual(result.stdout.count("Which preview"), 3)
        self.assertIn("controls remote", result.stdout)
        self.assertIn("#panel", result.stdout)
        self.assertNotIn("#grid", result.stdout)

    def test_personalize_blank_then_eof_never_accepts_the_recommendation(self):
        result = self.cli("personalize", answers="compare\nremote\n\n")
        self.assertEqual(result.returncode, 2)
        self.assertIn("Interview cancelled", result.stderr)
        self.assertNotIn("file://", result.stdout)

    def test_personalize_rejects_private_text_and_incomplete_interview(self):
        for args, answers in ((["--priority", "private-example"], ""),
                              (["--private-example"], ""), ([], "private-example\n"),
                              ([], "compare\nmouse\n")):
            result = self.cli("personalize", *args, answers=answers)
            self.assertEqual(result.returncode, 2)
            output = result.stdout + result.stderr
            self.assertTrue("Interview cancelled" in output or "No private data" in output)
            self.assertNotIn("private-example", output)
            self.assertNotIn("Traceback", output)
            self.assertNotIn("file://", output)

    def test_component_reference_matches_public_controls(self):
        documented = set(design.sections("DESIGN.md")) - {"Themes", "Patterns", "Tokens"}
        sdk = KIT / "patina-sdk"
        public = (sdk / "index.ts").read_text()
        reexport = r'^export \* from "\./([\w-]+)";$'
        public_modules = set(re.findall(reexport, public, re.M))
        if "DefaultUI" in public_modules:
            public_modules.update(re.findall(reexport, (sdk / "DefaultUI.ts").read_text(), re.M))
        controls = set()
        for source in sdk.glob("*.tsx"):
            for name in re.findall(r"export function ([A-Z]\w*)(?:<[^>]+>)?\(", source.read_text()):
                if source.stem in public_modules or re.search(rf"\b{name}\b", public):
                    controls.add(name)
        self.assertIn("ChannelTile", controls)
        self.assertEqual(documented, controls)
        for name in controls:
            self.assertIn(f'import {{ {name} }} from "patina-sdk"', self.cli("component", name).stdout)
        self.assertNotEqual(self.cli("component", "Unknown").returncode, 0)

    def test_state_tokens_and_patterns(self):
        for topic in ("components", "patterns", "themes", "tokens"):
            self.assertTrue(self.cli(topic).stdout.strip())
        for token in ("playing", "focusRing", "selected", "nowIndicator", "live"):
            self.assertIn(token, self.cli("tokens").stdout)

    def test_each_input_has_a_discoverable_walkthrough(self):
        for mode, action in (("mouse", "Right-click"), ("keyboard", "Shift+F10"),
                             ("touch", "Drag vertically"), ("remote", "D-pad")):
            self.assertIn(action, self.cli("controls", mode).stdout)
            self.assertIn(action, self.cli("controls").stdout)
        self.assertEqual(self.cli("controls", "mobile").stdout, self.cli("controls", "touch").stdout)
        self.assertEqual(self.cli("controls", "tv").stdout, self.cli("controls", "remote").stdout)
        desktop = self.cli("controls", "desktop").stdout
        self.assertIn("Shift+F10", desktop)
        self.assertIn("Right-click", desktop)
        self.assertNotEqual(self.cli("controls", "unknown").returncode, 0)

    def test_audit_requires_observations(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "report.json"
            path.write_text(self.cli("audit", "--example").stdout)
            self.assertIn("incomplete", self.cli("audit", path).stderr)

    def test_gallery_and_starter_run_in_the_preview(self):
        for entry in ([], [KIT / "starter/Plugin.tsx"]):
            result = self.cli("preview", *entry)
            self.assertEqual(result.returncode, 0, result.stderr)
        subprocess.run(["bash", KIT / "gallery/smoke.sh"], check=True, timeout=90)
