#!/usr/bin/env python3
"""Exercise the rollback CLI with a pinned synthetic snapshot."""
import hashlib
import json
import lzma
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import unittest


class ArchivedUI(unittest.TestCase):
    def test_repository_snapshot_restores_all_targets(self):
        cli = Path(__file__).with_name("verified_ui.py").resolve()
        with tempfile.TemporaryDirectory() as tmp:
            for platform in ("linux", "windows", "macos", "ios", "android"):
                target = Path(tmp) / platform / "bundle.js"
                subprocess.run([sys.executable, str(cli), "restore", platform, str(target)],
                               check=True, timeout=30)
                self.assertTrue(target.is_file())
                self.assertEqual(target.with_suffix(".nshc").is_file(), platform in ("ios", "android"))


class VerifiedUI(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        self.snapshot = self.root / "tools/ci/previous-tsx"
        self.snapshot.mkdir(parents=True)
        self.output = self.root / "stage/player.js"
        self.rev = self.root / "nsh.rev"
        self.rev.write_text("a" * 40 + "\n")
        files = {}
        for name in ("desktop.js", "ios.js", "ios.nshc", "android.js", "android.nshc"):
            payload = name.encode()
            (self.snapshot / (name + ".xz")).write_bytes(lzma.compress(payload, preset=0))
            files[name] = hashlib.sha256(payload).hexdigest()
        self.manifest = self.snapshot / "manifest.json"
        data = json.dumps({"nsh": "a" * 40, "revision": "b" * 40, "files": files}).encode()
        self.manifest.write_bytes(data)

        # Change only the trust anchor in the temporary CLI, before any mutations.
        source = Path(__file__).with_name("verified_ui.py").read_text(encoding="utf-8")
        pin = hashlib.sha256(data).hexdigest()
        source, count = re.subn(r'(?m)^MANIFEST_SHA256 = "[0-9a-f]{64}"$',
                                f'MANIFEST_SHA256 = "{pin}"', source)
        self.assertEqual(count, 1)
        self.cli = self.snapshot.parent / "verified_ui.py"
        self.cli.write_text(source, encoding="utf-8")

    def restore(self, platform, output, status):
        result = subprocess.run(
            [sys.executable, self.cli, "restore", platform, output],
            cwd=self.root, capture_output=True, text=True, timeout=30,
        )
        self.assertEqual(result.returncode, status, result.stderr)
        if status:
            self.assertIn("error:", result.stderr)

    def reject(self, platform="ios"):
        self.restore(platform, self.output, 2)
        self.assertEqual(list(self.output.parent.glob("*")), [])

    def test_restore_platform_files(self):
        for platform in ("linux", "macos", "windows", "ios", "android"):
            with self.subTest(platform=platform):
                output = self.root / platform / "player.js"
                mobile = platform in ("ios", "android")
                self.restore(platform, output if mobile else output.relative_to(self.root), 0)
                expected = {"player.js": b"desktop.js"}
                if mobile:
                    expected = {f"player.{ext}": f"{platform}.{ext}".encode()
                                for ext in ("js", "nshc")}
                self.assertEqual({p.name: p.read_bytes() for p in output.parent.iterdir()}, expected)

    def test_unapproved_manifest(self):
        # Still valid JSON with identical values, but different pinned bytes.
        self.manifest.write_bytes(self.manifest.read_bytes() + b"\n")
        self.reject()

    def test_nsh_update(self):
        self.rev.write_text("c" * 40 + "\n")
        self.reject()

    def test_truncated_or_trailing_xz(self):
        path = self.snapshot / "ios.nshc.xz"
        data = path.read_bytes()
        for case, damaged in (("missing footer", data[:-1]), ("extra stream", data + data)):
            with self.subTest(case=case):
                path.write_bytes(damaged)
                self.reject()

    def test_changed_payload_in_valid_xz(self):
        for name in ("ios.js.xz", "ios.nshc.xz"):
            with self.subTest(name=name):
                path = self.snapshot / name
                original = path.read_bytes()
                path.write_bytes(lzma.compress(b"changed", preset=0))
                try:
                    self.reject()
                finally:
                    path.write_bytes(original)

    def test_symlinks_to_valid_inputs(self):
        for path in (self.manifest, self.snapshot / "ios.nshc.xz", self.snapshot):
            with self.subTest(path=path.name):
                target = path.rename(self.root / path.name)
                try:
                    path.symlink_to(target, target_is_directory=target.is_dir())
                except OSError as error:
                    if getattr(error, "winerror", None) == 1314:
                        self.skipTest("Windows symlink privilege unavailable")
                    raise
                try:
                    self.reject()
                finally:
                    path.unlink()
                    target.rename(path)

    def test_mobile_conflict_preserves_existing_file_and_rolls_back_pair(self):
        # JavaScript is linked last, so its conflict must undo the bytecode link.
        for suffix in (".js", ".nshc"):
            with self.subTest(suffix=suffix):
                output = self.root / suffix / "player.js"
                output.parent.mkdir()
                existing = output.with_suffix(suffix)
                existing.write_bytes(b"keep")
                self.restore("android", output, 2)
                self.assertEqual(list(output.parent.iterdir()), [existing])
                self.assertEqual(existing.read_bytes(), b"keep")

    def test_invalid_platform(self):
        for platform in ("desktop", "Linux", "unknown"):
            with self.subTest(platform=platform):
                self.reject(platform)


if __name__ == "__main__":
    unittest.main()
