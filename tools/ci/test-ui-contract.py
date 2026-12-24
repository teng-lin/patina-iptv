"""Synthetic host and publisher compatibility checks."""

import tempfile
import unittest
from pathlib import Path

from ui_contract import app_id


class ContractTests(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)
        self.bridge = self.root / "mixed/native.d.ts"
        self.pin = self.root / "tools/screen-sdk/kit/sdk.pin"
        self.rev = self.root / "nsh.rev"
        self.bridge.parent.mkdir()
        self.pin.parent.mkdir(parents=True)
        self.bridge.write_bytes(b"declare function play(): void;\n")
        self.pin.write_bytes(b"sha256:" + b"a" * 64 + b"\n")
        self.rev.write_bytes(b"b" * 40 + b"\n")

    def test_known_id_across_line_endings(self):
        expected = "com.patina.ui.desktop.vac70c15a8897dc531bc2e08fc97f227e"
        self.assertEqual(app_id("desktop", self.root), expected)
        for path in (self.bridge, self.pin, self.rev):
            path.write_bytes(path.read_bytes().replace(b"\n", b"\r\n"))
        self.assertEqual(app_id("desktop", self.root), expected)

    def test_platform_and_ui_only_changes(self):
        for platform, entry in (("desktop", "Lab.tsx"), ("android", "android/Screens.tsx")):
            host = app_id(platform, self.root)
            self.assertRegex(host, rf"^com\.patina\.ui\.{platform}\.v[0-9a-f]+$")
            source = self.root / "mixed" / entry
            source.parent.mkdir(exist_ok=True)
            source.write_text("export default 1;", encoding="utf-8")
            self.assertEqual(host, app_id(platform, self.root))
        with self.assertRaises(ValueError):
            app_id("ios", self.root)

    def test_stale_host(self):
        host = app_id("desktop", self.root)
        for path, replacement in (
            (self.bridge, b"declare function play(id: string): void;\n"),
            (self.pin, b"sha256:" + b"c" * 64 + b"\n"),
            (self.rev, b"d" * 40 + b"\n"),
        ):
            with self.subTest(path=path.name):
                original = path.read_bytes()
                path.write_bytes(replacement)
                self.assertNotEqual(host, app_id("desktop", self.root))
                path.write_bytes(original)
                self.assertEqual(host, app_id("desktop", self.root))

    def test_invalid_inputs(self):
        for path in (self.bridge, self.pin, self.rev):
            with self.subTest(path=path.name):
                original = path.read_bytes()
                path.write_bytes(b" " if path == self.bridge else b"invalid")
                with self.assertRaises(ValueError):
                    app_id("android", self.root)
                path.unlink()
                with self.assertRaises(FileNotFoundError):
                    app_id("android", self.root)
                path.write_bytes(original)


if __name__ == "__main__":
    unittest.main()
