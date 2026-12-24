"""Offline controls for the Android validation package boundary."""
import hashlib
import json
from pathlib import Path
import tempfile
import unittest
import zipfile

from build_guides import verified_plugin


class GuidePackages(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.path = self.root / "cinema.zip"
        self.code = b"export const api = 5;"
        self.manifest = dict(id="lab.cinema", api=5, sha256=hashlib.sha256(self.code).hexdigest())
        with zipfile.ZipFile(self.path, "w") as archive:
            archive.writestr("manifest.json", json.dumps(self.manifest))
            archive.writestr("Plugin.js", self.code)
        raw = self.path.read_bytes()
        self.item = dict(self.manifest, file=self.path.name, bytes=len(raw),
                         archiveSha256=hashlib.sha256(raw).hexdigest())
        self.catalog = {"plugins": [self.item]}

    def test_only_verified_bytes_reach_compiler(self):
        self.assertEqual(verified_plugin(self.root, self.catalog, "cinema"), self.code)
        self.path.write_bytes(self.path.read_bytes()[::-1])
        with self.assertRaisesRegex(ValueError, "archive"):
            verified_plugin(self.root, self.catalog, "cinema")

    def test_reject_hidden_even_if_pinned(self):
        self.item.update(id="lab.harbor", file="harbor.zip")
        with self.assertRaisesRegex(ValueError, "unsupported"):
            verified_plugin(self.root, self.catalog, "harbor")

    def test_reject_wrong_manifest_and_duplicate_pin(self):
        self.item["sha256"] = "0" * 64
        with self.assertRaisesRegex(ValueError, "manifest"):
            verified_plugin(self.root, self.catalog, "cinema")
        self.catalog["plugins"].append(self.item)
        with self.assertRaises(ValueError):
            verified_plugin(self.root, self.catalog, "cinema")

    def test_reject_code_even_if_archive_matches(self):
        with zipfile.ZipFile(self.path, "w") as archive:
            archive.writestr("manifest.json", json.dumps(self.manifest))
            archive.writestr("Plugin.js", b"changed")
        raw = self.path.read_bytes()
        self.item.update(bytes=len(raw), archiveSha256=hashlib.sha256(raw).hexdigest())
        with self.assertRaisesRegex(ValueError, "code"):
            verified_plugin(self.root, self.catalog, "cinema")


if __name__ == "__main__":
    unittest.main()
