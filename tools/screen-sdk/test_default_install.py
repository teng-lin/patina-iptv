"""Offline Linux CLI tests. No plugin code runs."""
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

CLI = Path(__file__).with_name("default_install.py")


class DefaultInstall(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.base = Path(temp.name)
        self.package = self.base / "package"
        self.package.mkdir()
        self.root = self.base / "private"
        self.active = self.root / "active"
        self.fixture(7, "presentation")

    def fixture(self, api, surface):
        plugin = f"export const api = {api}; export const {surface} = {{}};".encode()
        self.sha = hashlib.sha256(plugin).hexdigest()
        (self.package / "Plugin.js").write_bytes(plugin)
        (self.package / "manifest.json").write_text(json.dumps(
            {"api": api, "id": "test.default", "sha256": self.sha}))

    def command(self, action, *, ok=False, trust=True, digest=None):
        args = [sys.executable, "-B", CLI, action, "--root", self.root]
        if action == "install":
            args.extend(["--package", self.package])
        if trust:
            args.append("--trust-local")
        if digest != "":
            args.extend(["--expect-sha256", digest or self.sha])
        result = subprocess.run(args, capture_output=True, text=True)
        self.assertEqual(result.returncode, 0 if ok else 125, result.stderr)
        if ok:
            self.assertIn(self.sha, result.stdout)
            self.assertIn("test.default", result.stdout)

    def test_lifecycle(self):
        self.command("install", ok=True)
        self.assertEqual(self.root.stat().st_mode & 0o777, 0o700)
        self.assertEqual(set(p.name for p in self.active.iterdir()), {"Plugin.js", "manifest.json"})
        for path in self.active.iterdir():
            self.assertEqual(path.stat().st_mode & 0o777, 0o600)
        self.assertEqual((self.active / "Plugin.js").read_bytes(), (self.package / "Plugin.js").read_bytes())
        self.command("install")
        self.command("inspect", ok=True)
        self.command("remove", ok=True)
        self.assertEqual(list(self.root.iterdir()), [])
        self.command("remove")

    def test_approval_and_api(self):
        self.command("install", trust=False)
        self.command("install", digest="")
        self.command("install", digest="0" * 64)
        self.fixture(5, "views")
        self.command("install")
        self.assertFalse(self.root.exists())

    def test_refuse_modified_or_unowned(self):
        self.command("install", ok=True)
        self.command("remove", trust=False)
        self.command("remove", digest="0" * 64)
        plugin = self.active / "Plugin.js"
        plugin.write_bytes(b"changed")
        self.command("inspect")
        self.command("remove")
        self.assertEqual(plugin.read_bytes(), b"changed")
        plugin.write_bytes((self.package / "Plugin.js").read_bytes())
        extra = self.active / "keep"
        extra.touch()
        self.command("remove")
        extra.unlink()
        (self.root / ".default-receipt").unlink()
        self.command("remove")
        self.assertTrue(plugin.exists())

    def test_paths(self):
        link = self.base / "alias"
        link.symlink_to(self.base)
        self.root = link / "private"
        self.command("install")
        self.root = self.base / "private"
        self.package = link / "package"
        self.command("install")
        self.package = self.base / "package"
        self.root.mkdir()
        self.root.chmod(0o755)
        self.command("install")
        self.root.chmod(0o700)
        self.active.mkdir()
        self.command("install")
        self.assertEqual(list(self.active.iterdir()), [])
        self.active.rmdir()
        self.active.symlink_to(self.package)
        self.command("install")
        self.command("remove")
        self.assertTrue((self.package / "Plugin.js").exists())

    def test_receipt_collision_rolls_back_only_new_files(self):
        self.root.mkdir(mode=0o700)
        receipt = self.root / ".default-receipt"
        receipt.write_bytes(b"keep")
        self.command("install")
        self.assertEqual(receipt.read_bytes(), b"keep")
        self.assertFalse(self.active.exists())

    def test_replaced_file_and_link_are_not_owned(self):
        self.command("install", ok=True)
        plugin = self.active / "Plugin.js"
        original = plugin.rename(self.base / "original")
        plugin.symlink_to(original)
        self.command("remove")
        self.assertTrue(plugin.is_symlink())
        plugin.unlink()
        plugin.write_bytes(original.read_bytes())
        plugin.chmod(0o600)
        self.command("remove")
        self.assertEqual(plugin.read_bytes(), original.read_bytes())
        self.assertTrue((self.active / "manifest.json").exists())
