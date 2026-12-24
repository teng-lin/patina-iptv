"""Offline checks of the validation-only Android asset overlay."""
import base64
import json
from pathlib import Path
import tempfile
import unittest

from android_ui_updater import stage


class OverlayTest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        root = Path(temp.name)
        self.output = root / "overlay"
        self.app = root / "app.json"
        self.app.write_text('{"id":"stock","schemes":["test"]}', encoding="utf-8")
        self.source = root / "config.json"
        self.identity = "com.patina.ui.android.v" + "a" * 32
        self.config = {
            "id": self.identity, "version": "1.0.0", "build": 3,
            "url": "https://example.invalid/latest.json",
            "publicKey": base64.b64encode(bytes(range(32))).decode(),
            "packages": {"roots": [base64.b64encode(bytes(reversed(range(32)))).decode()]},
        }

    def generate(self, **changes):
        self.source.write_text(json.dumps(self.config | changes), encoding="utf-8")
        stage(self.source, self.app, self.output, self.identity)

    def test_only_debug_overlay_changes(self):
        original = self.app.read_bytes()
        self.generate()
        self.assertEqual(original, self.app.read_bytes())
        app = json.loads((self.output / "nsh/app.json").read_bytes())
        self.assertEqual(app, {"id": self.identity, "schemes": ["test"]})
        updater = self.output / "nsh/assets/nsh-updater.json"
        self.assertEqual(json.loads(updater.read_bytes()), self.config)
        self.generate(build=4)
        self.assertEqual(json.loads(updater.read_bytes())["build"], 4)

    def test_refuse_invalid_or_incompatible_verifier(self):
        for change in (
            dict(id="com.patina.ui.desktop.v123"), dict(id=self.identity + "0"),
            dict(publicKey="bad"), dict(packages={"roots": []}),
            dict(packages={"roots": ["bad"]}), dict(packages=None),
            dict(build=True), dict(build=0), dict(build=2**64),
            dict(url="http://example.invalid"), dict(url="https://"),
            dict(allowHttp=True), dict(version=""), dict(version="next"),
            dict(url="https://example.invalid/ui.json"), dict(url="https://example.invalid/latest.json?token=a"),
        ):
            with self.subTest(change=change), self.assertRaises(ValueError):
                self.generate(**change)
            self.assertFalse(self.output.exists())


if __name__ == "__main__":
    unittest.main()
