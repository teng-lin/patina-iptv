#!/usr/bin/env python3
"""Controls for the Android rollback package comparison. Synthetic archives only."""
from pathlib import Path
import runpy
import tempfile
import unittest
import warnings
import zipfile

CHECK = runpy.run_path(str(Path(__file__).with_name("rollback_check.py")))
ABIS = CHECK["ABIS"]
PIN = CHECK["digest"](b"previous")


class RollbackPackages(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)

    def apk(self, name, bundles, libraries=None):
        path = self.root / name
        libraries = {abi: b"\x7fELF" + abi.encode() for abi in ABIS} | (libraries or {})
        with warnings.catch_warnings(), zipfile.ZipFile(path, "w") as package:
            warnings.simplefilter("ignore")  # the duplicate entry is deliberate
            for bundle in bundles:
                package.writestr(CHECK["BUNDLE"], bundle)
            for abi, data in libraries.items():
                if data is not None:
                    package.writestr(f"lib/{abi}/libnsh.so", data)
        return path

    def compare(self, current, previous, abis=ABIS):
        return CHECK["compare"](current, previous, abis, PIN)

    def test_matching_pair_passes_for_every_abi(self):
        new, old = self.compare(self.apk("a", [b"current"]), self.apk("b", [b"previous"]))
        self.assertEqual(old["bundle"], PIN)
        self.assertNotEqual(new["bundle"], PIN)
        self.assertEqual(set(old["libraries"]), set(ABIS))

    def test_wrong_bundles_are_refused(self):
        good = self.apk("good", [b"previous"])
        for bundles, message in (([b"other"], "pinned"), ([], "exactly one"), ([b""], "empty"),
                                 ([b"previous", b"previous"], "exactly one")):
            with self.subTest(bundles=bundles), self.assertRaisesRegex(ValueError, message):
                self.compare(self.apk("a", [b"current"]), self.apk("b", bundles))
        with self.assertRaisesRegex(ValueError, "nothing to roll back"):
            self.compare(self.apk("a", [b"previous"]), good)

    def test_each_abi_must_match(self):
        current = self.apk("a", [b"current"])
        for abi in ABIS:
            for data, message in ((b"\x7fELFrebuilt", abi), (None, "exactly one"), (b"text", "not a native")):
                with self.subTest(abi=abi, data=data), self.assertRaisesRegex(ValueError, message):
                    self.compare(current, self.apk("b", [b"previous"], {abi: data}))

    def test_unchecked_abi_is_refused(self):
        with self.assertRaisesRegex(ValueError, "checked"):
            self.compare(self.apk("a", [b"current"]), self.apk("b", [b"previous"]), ABIS[:2])


if __name__ == "__main__":
    unittest.main()
