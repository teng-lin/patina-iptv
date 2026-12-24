"""Offline controls for the Android validation package boundary."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest import mock
import zipfile

import build_guides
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


# Stands in for the NSH CLI: records the call and writes the files a real build leaves in out/.
FAKE_CLI = """#!{python}
import os, sys
from pathlib import Path
work = Path.cwd()
with open(os.environ["FAKE_LOG"], "a") as log:
    log.write(sys.argv[1] + "\\n")
if sys.argv[1] == os.environ["FAKE_FAIL"]:
    raise SystemExit(3)
if sys.argv[1] == "build":
    assert (work / "android/screens/Screens.tsx").read_text().endswith('import "../Guides";\\n')
    out = work / "out"
    out.mkdir()
    (out / "bundle.js").write_text(os.environ["FAKE_BUNDLE"])
    (out / "bundle.nshc").write_bytes(b"guide-bytecode")
"""


@unittest.skipIf(os.name == "nt", "the synthetic NSH CLI needs a shebang")
class GuideOverlay(unittest.TestCase):
    """build() writes the overlay asset only from verified guides and a complete compile."""
    MARKERS = "renderGuideLineup customSurfaces cinema-home-guide uhf-home-guide"

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.packages = self.root / "packages"
        self.packages.mkdir()
        plugins = []
        for name in ("cinema", "uhf"):
            code = f"export const api = 5; // {name}".encode()
            manifest = dict(id="lab." + name, api=5, sha256=hashlib.sha256(code).hexdigest())
            path = self.packages / (name + ".zip")
            with zipfile.ZipFile(path, "w") as archive:
                archive.writestr("manifest.json", json.dumps(manifest))
                archive.writestr("Plugin.js", code)
            raw = path.read_bytes()
            plugins.append(dict(manifest, file=path.name, bytes=len(raw),
                                archiveSha256=hashlib.sha256(raw).hexdigest()))
        gallery = self.root / "repo/tools/screen-sdk/dev/gallery.json"
        gallery.parent.mkdir(parents=True)
        gallery.write_text(json.dumps({"plugins": plugins}))
        cli = self.root / "nsh"
        cli.write_text(FAKE_CLI.format(python=sys.executable))
        cli.chmod(0o755)
        self.log = self.root / "calls"
        self.output = self.root / "generated/nsh/bundle.nshc"
        self.staged = []

    def build(self, bundle=MARKERS, fail=""):
        work = Path(tempfile.mkdtemp(dir=self.root))
        environment = {"NSH_CLI": str(self.root / "nsh"), "NSH_TSC": "unused", "FAKE_LOG": str(self.log),
                       "FAKE_BUNDLE": bundle, "FAKE_FAIL": fail}
        # The stock slot markers have their own tests (build_android_test.py).
        with mock.patch.dict(os.environ, environment), \
                mock.patch.object(build_guides, "ROOT", self.root / "repo"), \
                mock.patch.object(build_guides, "check_bundle_stage", self.staged.append):
            build_guides.build(self.packages, self.output, work)
        return work

    def test_verified_guides_become_the_overlay(self):
        work = self.build()
        self.assertEqual(self.output.read_bytes(), b"guide-bytecode")
        self.assertEqual(self.log.read_text().split(), ["build", "check"])
        self.assertEqual(self.staged, [work / "out"])
        self.assertIn("// uhf", (work / "android/uhf.js").read_text())
        self.assertNotIn("rust", json.loads((work / "android/screens/nsh.json").read_text()))

    def test_interrupted_update_preserves_previous_overlay_and_can_retry(self):
        self.output.parent.mkdir(parents=True)
        self.output.write_bytes(b"previous")
        copyfile = build_guides.shutil.copyfile

        def interrupted_copy(source, target):
            if source.name == "bundle.nshc":
                target.write_bytes(b"partial")
                raise OSError("interrupted copy")
            return copyfile(source, target)

        with mock.patch.object(build_guides.shutil, "copyfile", interrupted_copy):
            with self.assertRaisesRegex(OSError, "interrupted copy"):
                self.build()
        self.assertEqual(self.output.read_bytes(), b"previous")
        self.assertEqual(list(self.output.parent.iterdir()), [self.output])
        self.build()
        self.assertEqual(self.output.read_bytes(), b"guide-bytecode")

    def test_a_changed_archive_never_reaches_the_compiler(self):
        path = self.packages / "uhf.zip"
        path.write_bytes(path.read_bytes()[::-1])
        with self.assertRaisesRegex(ValueError, "archive"):
            self.build()
        self.assertFalse(self.log.exists())
        self.assertFalse(self.output.exists())

    def test_a_failed_compile_or_type_check_writes_no_overlay(self):
        for step in ("build", "check"):
            with self.subTest(step=step):
                with self.assertRaises(subprocess.CalledProcessError):
                    self.build(fail=step)
                self.assertFalse(self.output.exists())

    def test_every_guide_and_surface_marker_is_required(self):
        for marker in self.MARKERS.split():
            with self.subTest(marker=marker):
                with self.assertRaisesRegex(ValueError, marker):
                    self.build(bundle=self.MARKERS.replace(marker, ""))
                self.assertFalse(self.output.exists())


if __name__ == "__main__":
    unittest.main()
