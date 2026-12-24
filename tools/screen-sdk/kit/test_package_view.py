"""Offline checks for the kit's two authoring surfaces."""
import json
from pathlib import Path
import subprocess
import tempfile
import unittest

import package_view

KIT = Path(__file__).resolve().parent


class PackageView(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.out = self.root / "view"

    def test_presentation_bundle(self):
        plugin = self.root / "Plugin.js"
        plugin.write_text("const a=7,p={DefaultGuideHeader:h};export{a as api,p as presentation}")
        api, digest = package_view.pack(plugin, "local.default", self.out)
        self.assertEqual(api, 7)
        self.assertEqual(package_view.load(self.out, digest), ("local.default", plugin.read_bytes()))
        with self.assertRaisesRegex(package_view.Refused, "approved build"):
            package_view.load(self.out, "0" * 64)

    def test_reject_nonliteral_or_mixed_presentation(self):
        for body in ("other", "Object.freeze({})", "{}; export const views={}"):
            with self.subTest(body=body), self.assertRaises(package_view.Refused):
                package_view.check_exports("export const api=7;export const presentation=" + body, 7)

    def test_reject_computed_api(self):
        with self.assertRaisesRegex(package_view.Refused, "literal api"):
            package_view.check_exports("export const api=7 + 1;export const presentation={}", 7)

    def test_pack_script(self):
        entry = self.root / "Plugin.tsx"
        for api, surface in ((6, "destinations"), (7, "presentation")):
            entry.write_text(
                'import { DefaultGuideHeader } from "patina-sdk";\n'
                f"export const api={api}; export const {surface}={{DefaultGuideHeader}};"
            )
            result = subprocess.run(
                ["bash", KIT / "pack.sh", entry, KIT / "patina-sdk", "local.demo", self.out],
                text=True, capture_output=True, timeout=180,
            )
            record = self.root / "view.nsh.sources.json"
            if api == 6:
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("refused:", result.stderr)
                self.assertFalse(self.out.exists())
                self.assertFalse(record.exists())
            else:
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertTrue(record.is_file())
                manifest = json.loads((self.out / "manifest.json").read_text())
                self.assertEqual(manifest, dict(api=7, id="local.demo", sha256=result.stdout.strip()))
