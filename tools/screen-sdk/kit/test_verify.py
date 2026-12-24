"""Offline end-to-end controls for the pinned NSH CLI and TypeScript compiler."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

KIT = Path(__file__).resolve().parent


class Verify(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(prefix="author with spaces ")
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.project = self.root / "Guide project"
        self.out = self.root / "Guide view"
        subprocess.run([sys.executable, "-B", KIT / "scaffold.py", self.project],
                       check=True, capture_output=True, timeout=30)

    def verify(self, reason=None, **env):
        result = subprocess.run([sys.executable, "-B", KIT / "verify.py", self.project,
                                 "lab.example", self.out], capture_output=True,
                                text=True, env={**os.environ, **env}, timeout=180)
        self.assertNotIn("Traceback", result.stderr)
        if reason:
            self.assertNotEqual(result.returncode, 0)
            self.assertIn(reason, result.stderr)
            self.assertEqual(result.stdout, "")
            self.assertFalse(self.out.exists())
            self.assertFalse(self.out.with_suffix(".nsh.sources.json").exists())
        else:
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(result.stdout, (KIT / "starter.pin").read_text())
            manifest = json.loads((self.out / "manifest.json").read_text())
            self.assertEqual(manifest, dict(api=5, id="lab.example", sha256=result.stdout.strip()))
            self.assertTrue(self.out.with_suffix(".nsh.sources.json").is_file())
            self.assertFalse((self.project / ".nsh").exists())

    def test_package(self):
        self.verify()

    def test_pack_uses_verifying_interpreter_under_temporary_home(self):
        # A version-manager shim can refuse to run outside the author's HOME.
        shim = self.root / "python3"
        shim.write_text("#!/bin/sh\necho 'unexpected Python shim' >&2\nexit 73\n")
        shim.chmod(0o700)
        self.verify(PATH=str(self.root) + os.pathsep + os.environ["PATH"])

    def test_compiler_missing(self):
        self.verify("NSH_TSC", NSH_TSC="", NSH_CACHE=str(self.root))

    def test_sdk_edit(self):
        (self.project / "patina-sdk/index.ts").write_text("// changed")
        self.verify("Restore the project's patina-sdk")

    def test_type_hint(self):
        plugin = self.project / "Plugin.tsx"
        plugin.write_text(plugin.read_text().replace("<Text style=", "<Text numberOfLines={1} style=", 1))
        self.verify("Move numberOfLines")

    def test_local_import(self):
        (self.project / "theme.ts").write_text("export const theme = {};")
        plugin = self.project / "Plugin.tsx"
        plugin.write_text('import { theme } from "./theme";\n' + plugin.read_text())
        self.verify("Keep local components")

    def test_empty_suite(self):
        (self.project / "App.test.tsx").write_text("")
        self.verify("No tests ran")

    def test_failed_assertion(self):
        tests = self.project / "App.test.tsx"
        tests.write_text(tests.read_text().replace("Selected Garden", "Wrong result"))
        self.verify("test failed")
