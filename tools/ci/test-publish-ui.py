"""Offline integration checks with the pinned CLI and disposable signing keys."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import publish_ui

import ui_contract

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = Path(__file__).with_name("publish_ui.py").resolve()


class Staging(unittest.TestCase):
    def test_only_entry_sources_and_fresh_config(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            mixed = root / "mixed"
            (mixed / "android/screens").mkdir(parents=True)
            (mixed / "guides").mkdir()
            for name in ("Lab.tsx", "native.d.ts", "android/Screens.tsx",
                         "android/screens/Screens.tsx", "android/nsh.json", "nsh.json",
                         "tsconfig.json", "release.secret", "guides/cinema.js",
                         "guides/cinema.d.ts", "guides/guides.json"):
                (mixed / name).write_text(name)
            for platform, path, grants in (
                ("desktop", "Lab.tsx", {"windows": {}, "application": True}),
                ("android", "android/Screens.tsx", {}),
            ):
                stage = root / platform
                with patch.object(publish_ui, "ROOT", root):
                    entry = publish_ui.stage_sources(stage, platform)
                self.assertEqual(entry, stage / path)
                self.assertEqual(entry.read_text(), path)
                self.assertEqual(list(stage.rglob("nsh.json")), [entry.parent / "nsh.json"])
                config = json.loads((entry.parent / "nsh.json").read_text())
                self.assertEqual(config, {
                    "name": "Patina", "entry": entry.name, "capabilities": grants,
                })
                self.assertFalse((stage / "android/screens").exists())
                self.assertFalse((stage / "release.secret").exists())
                self.assertEqual(sorted(f.name for f in (stage / "guides").iterdir()),
                                 ["cinema.d.ts", "cinema.js"])


@unittest.skipUnless(os.getenv("NSH_CLI") and os.getenv("NSH_TSC"),
                     "set NSH_CLI and NSH_TSC for offline signing tests")
class PublishUI(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.work = Path(temp.name)
        self.cli = Path(os.environ["NSH_CLI"]).resolve()
        tsc = Path(os.environ["NSH_TSC"]).resolve()
        self.env = dict(os.environ, HOME=temp.name, NSH_CLI=str(self.cli), NSH_TSC=str(tsc))
        for name in ("root", "release"):
            self.command(self.cli, "keygen", name)
        self.command(self.cli, "certify", "--root", "root.secret", "--key", "release.pub",
                     "--apps", ui_contract.app_id("desktop", ROOT),
                     "--apps", ui_contract.app_id("android", ROOT), "--out", "release.cert")

    def command(self, *args, success=True):
        result = subprocess.run(
            args, cwd=self.work, env=self.env, capture_output=True, text=True, timeout=180,
        )
        self.assertEqual(result.returncode == 0, success, result.stdout + result.stderr)
        return result.stderr

    def publish(self, platform, *, key="release.secret", build="42", version="1.2.3", success=True):
        return self.command(sys.executable, "-B", SCRIPT, "--platform", platform,
                            "--key", key, "--cert", "release.cert", "--build", build,
                            "--version", version, "--out", "ui.nshpkg", success=success)

    def test_build_rejects_private_key_in_host_config(self):
        self.command(sys.executable, "-B", SCRIPT.with_name("ui_updater.py"), "desktop",
                     "--url", "https://example.invalid/latest.json", "--output", "config.json",
                     "--version", "1.0.0", "--build", "1", "--root", "root.secret",
                     "--manifest-key", "release.pub", success=False)
        self.assertFalse((self.work / "config.json").exists())

    def test_manifest_and_package_are_bound_to_shipped_keys(self):
        self.command(self.cli, "keygen", "update")
        self.command(sys.executable, "-B", SCRIPT.with_name("ui_updater.py"), "desktop",
                     "--url", "https://example.invalid/latest.json", "--output", "config.json",
                     "--version", "1.0.0", "--build", "1", "--root", "root.pub",
                     "--manifest-key", "update.pub")
        command = [sys.executable, "-B", SCRIPT.with_name("ui_release.py"), "--platform", "desktop",
                   "--config", "config.json", "--version", "1.0.1", "--base-url", "https://example.invalid",
                   "--directory", "dist", "--key", "release.secret", "--cert", "release.cert"]
        for build, key in (("1", "update.secret"), ("2", "release.secret")):
            self.command(*command, "--build", build, "--manifest-key", key, success=False)
            self.assertFalse((self.work / "dist").exists())
        self.command(*command, "--build", "2", "--manifest-key", "update.secret")
        dist = self.work / "dist"
        manifest = json.loads((dist / "latest.json").read_text())
        self.assertTrue((dist / "latest.json.sig").stat().st_size)
        self.assertEqual(manifest["package"]["build"], 2)
        package = dist / manifest["package"]["url"].split("/")[-1]
        self.command(self.cli, "verify", package, "--root", "root.pub")

    def test_signed_entries(self):
        for platform, entry in (("desktop", "Lab.tsx"), ("android", "Screens.tsx")):
            with self.subTest(platform=platform):
                (self.work / "ui.nshpkg").unlink(missing_ok=True)
                self.publish(platform)
                package = self.work / "ui.nshpkg"
                self.command(self.cli, "verify", package, "--root", "root.pub")
                # NSHP v1 stores the LE header size at offset 8, then JSON and blobs.
                data = package.read_bytes()
                self.assertEqual(data[:6], b"NSHP\x01\x00")
                base = 12 + int.from_bytes(data[8:12], "little")
                header = json.loads(data[12:base])
                self.assertEqual(header["app"], {
                    "id": ui_contract.app_id(platform, ROOT), "name": "Patina",
                    "build": 42, "version": "1.2.3",
                })
                denied = {
                    "network": {"hosts": [], "http": []},
                    "process": {"execute": [], "exit": False, "env": []},
                    "fs": {"read": [], "write": []}, "statusBar": False,
                    "clipboard": False, "picker": False, "openUrl": False,
                }
                if platform == "desktop":
                    denied.update(windows={}, application=True)
                self.assertEqual(header["capabilities"], denied)
                mapping = next(f for f in header["files"] if f["kind"] == "sourceMap")
                start = base + mapping["offset"]
                sources = json.loads(data[start:start + mapping["size"]])["sources"]
                self.assertEqual(sources[-1], entry)
                self.publish(platform, success=False)
                self.assertEqual(package.read_bytes(), data)
                package.write_bytes(data[:-1] + bytes([data[-1] ^ 1]))
                self.command(self.cli, "verify", package, "--root", "root.pub", success=False)

    def test_require_pinned_tools(self):
        self.env.pop("NSH_TSC")
        self.assertIn("NSH_TSC", self.publish("desktop", success=False))
        self.env.update(NSH_TSC=str(self.cli), NSH_CLI=sys.executable)
        self.assertIn("Expected pinned", self.publish("desktop", success=False))
        self.assertFalse((self.work / "ui.nshpkg").exists())

    def test_reject_bad_inputs(self):
        for options in ({"key": "root.secret"}, {"build": "0"}, {"version": "1.2"}):
            with self.subTest(options=options):
                self.publish("desktop", success=False, **options)
                self.assertFalse((self.work / "ui.nshpkg").exists())


if __name__ == "__main__":
    unittest.main()
