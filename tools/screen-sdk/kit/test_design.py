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
    def cli(self, *args):
        with tempfile.TemporaryDirectory() as cwd:
            return subprocess.run([sys.executable, "-B", KIT / "design.py", *args],
                                  cwd=cwd, text=True, capture_output=True, timeout=30)

    def test_component_reference_matches_public_controls(self):
        documented = set(design.sections("DESIGN.md")) - {"Themes", "Patterns", "Tokens"}
        sdk = KIT / "patina-sdk"
        public = (sdk / "index.ts").read_text()
        controls = set()
        for source in sdk.glob("*.tsx"):
            for name in re.findall(r"export function ([A-Z]\w*)\(", source.read_text()):
                if re.search(rf"\b{name}\b", public):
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
