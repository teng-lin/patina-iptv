"""Offline gallery tests. Run python3 test_gallery.py beside gallery.py."""
import hashlib
import importlib.util
import io
import json
import os
from pathlib import Path
import runpy
import stat
import sys
import tempfile
import unittest
from unittest.mock import patch
import zipfile

SCRIPT = Path(__file__).with_name("gallery.py")
spec = importlib.util.spec_from_file_location("gallery", SCRIPT)
gallery = importlib.util.module_from_spec(spec)
spec.loader.exec_module(gallery)

CODE = b"export const title = 'Test';\n"
REQUEST = "Gallery-test-guide.js"


def digest(data):
    return hashlib.sha256(data).hexdigest()


def zipped(files, compression=zipfile.ZIP_DEFLATED):
    data = io.BytesIO()
    with zipfile.ZipFile(data, "w", compression) as archive:
        for name, content in files.items():
            archive.writestr(name, content)
    return data.getvalue()


class GalleryTests(unittest.TestCase):
    def setUp(self):
        self.data = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.root = self.data / "iptv-rs" / "guide-gallery"
        self.target = self.root / (digest(CODE) + ".js")
        self.manifest = {"id": "lab.test-guide", "api": 5, "sha256": digest(CODE)}
        self.item = dict(self.manifest, name="Test-News", file="guide.zip", bytes=len(CODE))
        self.catalog = {"schema": 1, "plugins": [self.item]}
        self.members = {"Plugin.js": CODE, "manifest.json": json.dumps(self.manifest)}
        self.enterContext(patch.object(gallery, "URL", "https://gallery.invalid/example.zip"))
        self.enterContext(patch.object(gallery, "ARTIFACT", None))
        self.fetch = self.enterContext(patch("urllib.request.urlopen"))
        self.package(zipped(self.members))

    def package(self, package):
        # Re-pin both envelopes so member tests reach the intended check.
        self.item["archiveSha256"] = digest(package)
        self.artifact(zipped({self.item["file"]: package}))

    def artifact(self, data):
        gallery.ARTIFACT = digest(data)
        self.fetch.return_value = io.BytesIO(data)

    def serve(self, request=REQUEST):
        return gallery.serve(request, self.catalog, self.root)

    def index(self):
        source = self.serve("Gallery-index.js")
        prefix = b"export const entries = "
        self.assertTrue(source.startswith(prefix) and source.endswith(b";"))
        return json.loads(source[len(prefix):-1])

    def rejected(self, error):
        with self.assertRaises(error):
            self.serve()
        self.assertFalse(self.target.exists())
        self.assertEqual(list(self.root.glob("*")), [])

    def test_cache_only_never_downloads_or_opens_a_pipe(self):
        self.root.mkdir(parents=True)
        os.mkfifo(self.target)
        with self.assertRaises(ValueError):
            self.serve("Gallery-cached-test-guide.js")
        self.target.unlink()
        self.target.symlink_to(self.root / "missing")
        with self.assertRaises(ValueError):
            self.serve("Gallery-cached-test-guide.js")
        self.fetch.assert_not_called()

    def test_install_then_offline_cache_hit(self):
        self.assertEqual(self.serve(), CODE)
        self.fetch.assert_called_once_with(gallery.URL, timeout=20)
        self.assertTrue(self.fetch.return_value.closed)
        self.assertEqual(list(self.root.iterdir()), [self.target])
        self.assertEqual(self.target.read_bytes(), CODE)
        self.assertEqual(stat.S_IMODE(self.root.stat().st_mode), 0o700)
        self.assertEqual(stat.S_IMODE(self.target.stat().st_mode), 0o600)
        self.fetch.side_effect = AssertionError("cache hit fetched data")
        self.assertEqual(self.serve(), CODE)

    def test_index_verifies_each_entry_without_installing(self):
        other = dict(self.item, id="lab.other", name="Other", sha256=digest(b"other"))
        self.catalog["plugins"].append(other)
        rows = [{"id": "test-guide", "title": "Test + Pressroom", "installed": False},
                {"id": "other", "title": "Other", "installed": False}]
        self.assertEqual(self.index(), rows)
        self.assertFalse(self.root.exists())
        self.root.mkdir(parents=True)
        self.target.write_bytes(CODE)
        rows[0]["installed"] = True
        self.assertEqual(self.index(), rows)
        self.target.write_bytes(b"bad")
        rows[0]["installed"] = False
        self.assertEqual(self.index(), rows)
        self.fetch.assert_not_called()

    def test_outer_digest(self):
        gallery.ARTIFACT = digest(b"another artifact")
        self.rejected(ValueError)

    def test_archive_digest(self):
        self.item["archiveSha256"] = digest(b"another package")
        self.rejected(ValueError)

    def test_plugin_digest(self):
        self.package(zipped({**self.members, "Plugin.js": CODE + b"changed"}))
        self.rejected(ValueError)

    def test_corrupt_zip_member_crc(self):
        package = zipped(self.members, zipfile.ZIP_STORED)
        self.assertEqual(package.count(CODE), 1)
        self.package(package.replace(CODE, b"!" + CODE[1:]))
        self.rejected(zipfile.BadZipFile)

    def test_manifest_must_match_catalog_exactly(self):
        for change in ({"id": "lab.other"}, {"api": 4}, {"sha256": digest(b"other")},
                       {"extra": True}):
            with self.subTest(change=change):
                manifest = json.dumps({**self.manifest, **change})
                self.package(zipped({**self.members, "manifest.json": manifest}))
                self.rejected(ValueError)

    def test_missing_or_invalid_members(self):
        for name in self.members:
            with self.subTest(missing=name):
                members = self.members.copy()
                members.pop(name)
                self.package(zipped(members))
                self.rejected(KeyError)
        self.package(zipped({**self.members, "manifest.json": "{"}))
        self.rejected(ValueError)

    def test_malformed_archives_and_missing_package(self):
        self.artifact(b"invalid zip")
        self.rejected(zipfile.BadZipFile)
        self.artifact(zipped({"different.zip": zipped(self.members)}))
        self.rejected(KeyError)
        self.package(b"invalid zip")
        self.rejected(zipfile.BadZipFile)

    def test_download_read_is_bounded(self):
        with patch.object(gallery, "MAX_BYTES", 16):
            self.rejected(ValueError)

    def test_unknown_and_malformed_requests_never_fetch(self):
        for name in ("Gallery-missing.js", "Gallery-../test-guide.js", "Gallery-test-guideXjs",
                     REQUEST + "\n", "Plugin.js", "Gallery-INDEX.js"):
            with self.subTest(name=name), self.assertRaises((ValueError, KeyError)):
                self.serve(name)
        self.fetch.assert_not_called()
        self.assertFalse(self.root.exists())

    def test_corrupt_cache_fails_offline_then_recovers(self):
        self.root.mkdir(parents=True)
        self.target.write_bytes(b"damaged")
        self.fetch.side_effect = TimeoutError
        with self.assertRaises(TimeoutError):
            self.serve()
        self.assertFalse(self.index()[0]["installed"])
        self.fetch.side_effect = None
        self.assertEqual(self.serve(), CODE)
        self.assertEqual(self.target.read_bytes(), CODE)
        self.assertTrue(self.index()[0]["installed"])

    def test_failed_publication_leaves_no_partial_install(self):
        with patch.object(Path, "replace", side_effect=PermissionError):
            self.rejected(PermissionError)
        self.assertFalse(self.index()[0]["installed"])

    def test_script_returns_only_verified_bytes_from_xdg_cache(self):
        self.root.mkdir(parents=True)
        self.target.write_bytes(CODE)
        output = io.BytesIO()
        self.fetch.side_effect = AssertionError("unexpected download")
        with patch.dict(os.environ, XDG_DATA_HOME=str(self.data)), \
                patch.object(sys, "argv", [str(SCRIPT), REQUEST, json.dumps(self.catalog)]), \
                patch.object(sys, "stdout") as stdout:
            stdout.buffer = output
            runpy.run_path(str(SCRIPT), run_name="__main__")
        self.assertEqual(output.getvalue(), CODE)
        self.fetch.assert_not_called()


if __name__ == "__main__":
    unittest.main()
