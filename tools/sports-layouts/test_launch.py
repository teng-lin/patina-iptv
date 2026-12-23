"""Exercise the launcher with generated packages and a synchronous fake app."""

import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

import launch


class Launcher(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        base = Path(temp.name)
        self.app = base / "app"
        self.choice = base / "choice"
        self.catalog = base / "index.json"
        self.root = base / "downloads"
        self.folder = self.root / "custom"
        self.folder.mkdir(parents=True)
        self.code = b"// reviewed"
        manifest = dict(
            id="synthetic.list", api=2, geometry="list", sha256=hashlib.sha256(self.code).hexdigest()
        )
        self.entry = dict(name="New layout", bytes=len(self.code), manifest=manifest)
        self.catalog.write_text(json.dumps(dict(schema=1, layouts={"custom": self.entry})))
        (self.folder / "manifest.json").write_text(json.dumps(manifest))
        (self.folder / "Plugin.js").write_bytes(self.code)
        (self.root / "layouts.tsv").write_text("forged\tIgnore me\n")
        self.app.write_text(f"""#!{sys.executable}
import json, os
from pathlib import Path
env = os.environ
path = env["PATINA_LOCAL_VIEW"]
if path:
    (Path(__file__).parent / "downloads/custom/Plugin.js").write_bytes(b"changed after review")
print(json.dumps([
    env["PATINA_SPORTS_GEOMETRY"], env["PATINA_TRUST_LOCAL_VIEW"],
    Path(path).read_text() if path else "",
    Path(env["PATINA_VIEW_CATALOG_FILE"]).read_text(),
    Path(env["PATINA_VIEW_CHOICE_FILE"]).read_text(),
]))
""")
        self.app.chmod(0o700)

    def invoke(self, trust=True, reject=False):
        command = [
            sys.executable,
            launch.__file__,
            "--app",
            str(self.app),
            "--catalog",
            str(self.catalog),
            "--packages",
            str(self.root),
            "--choice",
            str(self.choice),
        ]
        if trust:
            command.append("--trust-local-code")
        env = os.environ | {
            "PATINA_TRUST_LOCAL_VIEW": "1",
            "PATINA_LOCAL_VIEW": "stale",
            "PATINA_SPORTS_GEOMETRY": "lanes",
        }
        result = subprocess.run(command, env=env, capture_output=True, text=True, timeout=10)
        self.assertEqual(result.returncode, 2 if reject else 0, result.stderr)
        if reject:
            self.assertNotIn("Traceback", result.stderr)
            self.assertFalse(result.stdout)
            return
        return json.loads(result.stdout)

    def test_settings_restart_and_captured_bytes(self):
        rows = "matchday\tMatchday\ncustom\tNew layout\n"
        self.assertEqual(self.invoke(), ["grid", "0", "", rows, "matchday\n"])
        self.choice.write_text("classic\n")
        self.assertEqual(self.invoke(), ["", "0", "", rows, "classic\n"])
        self.choice.write_text("custom\n")
        self.assertEqual(self.invoke(), ["list", "1", "// reviewed", rows, "custom\n"])
        # The fake app replaced the download before reading its private copy.
        self.assertEqual(self.invoke(), ["", "0", "", "matchday\tMatchday\n", "custom\n"])

    def test_no_trust_or_missing_package_preserves_choice(self):
        self.choice.write_text("custom\n")
        fallback = ["", "0", "", "matchday\tMatchday\n", "custom\n"]
        self.assertEqual(self.invoke(trust=False), fallback)
        self.folder.rename(self.root / "elsewhere")
        self.assertEqual(self.invoke(), fallback)

    def test_digest_and_manifest_must_match_independent_index(self):
        self.choice.write_text("custom\n")
        fallback = ["", "0", "", "matchday\tMatchday\n", "custom\n"]
        (self.folder / "Plugin.js").write_bytes(b"x" * len(self.code))
        self.assertEqual(self.invoke(), fallback)
        (self.folder / "Plugin.js").write_bytes(self.code)
        for fields in ({"geometry": "cards"}, {"id": "different"}, {"api": 2.0}):
            with self.subTest(fields=fields):
                (self.folder / "manifest.json").write_text(json.dumps(self.entry["manifest"] | fields))
                self.assertEqual(self.invoke(), fallback)

    def test_debug_hook_and_separate_catalog_required(self):
        self.catalog = self.catalog.rename(self.root / "index.json")
        self.invoke(reject=True)
        self.catalog = self.catalog.rename(self.root.parent / "index.json")
        self.app.write_text("#!/bin/sh\nexit 0\n")
        self.invoke(reject=True)

    def test_embedded_matchday_wins_even_with_a_download(self):
        self.folder.rename(self.root / "matchday")
        self.catalog.write_text(json.dumps(dict(schema=1, layouts={"matchday": self.entry})))
        self.assertEqual(self.invoke(), ["grid", "0", "", "matchday\tMatchday\n", "matchday\n"])

    def test_untrusted_catalog_rows_cannot_inject_options(self):
        self.entry["name"] = "Custom\nextra\tExtra"
        self.catalog.write_text(json.dumps(dict(schema=1, layouts={"custom": self.entry})))
        self.invoke(reject=True)

    def test_supported_geometries(self):
        self.assertTrue(launch.compatible(1, "lanes"))
        self.assertTrue(launch.compatible(2, "rows:0|0,2"))
        for value in ("grid", "rows:1", "rows:0,0", "rows:0|8"):
            self.assertFalse(launch.compatible(2, value))
