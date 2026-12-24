#!/usr/bin/env python3
"""Run the plugin page tests in test-fixtures/plugin-pages headless, without the app.

`nsh test` has no "patina/desktop" module and cannot hold back a save, so this
copies the mixed sources to a temporary folder and points both at the fixture's
desktop.ts. Needs only the pinned nsh CLI (NSH_CLI, or
../nsh-patina/target/release/nsh).
"""
from __future__ import annotations

import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
MIXED = ROOT / "mixed"
FIXTURE = Path("test-fixtures/plugin-pages")
LOOKUP = 'nativeModule<typeof import("./native")>("patina/desktop")'
STAND_IN = "(globalThis as any).patinaDesktop"
CASES = 90
KIT = ROOT / "tools/screen-sdk/kit/patina-sdk"


class PluginPageTests(unittest.TestCase):
    def replace(self, path: Path, old: str, new: str) -> None:
        text = path.read_text(encoding="utf-8")
        self.assertEqual(text.count(old), 1, f"{old!r} in {path.name}")
        path.write_text(text.replace(old, new), encoding="utf-8")

    def test_plugin_pages(self) -> None:
        cli = Path(os.environ.get("NSH_CLI", ROOT.parent / "nsh-patina/target/release/nsh")).absolute()
        self.assertTrue(cli.is_file(), f"pinned nsh CLI not found at {cli}")
        with tempfile.TemporaryDirectory() as tmp:
            app = Path(tmp, "mixed")
            shutil.copytree(MIXED / FIXTURE, app / FIXTURE, ignore=shutil.ignore_patterns(".nsh"))
            shutil.copytree(MIXED / "guides", app / "guides")
            for source in MIXED.glob("*.ts*"):
                shutil.copy2(source, app)
            # ComposedApp.tsx uses the SDK as a plugin author does.
            self.assertEqual((KIT / "DestinationSDK.ts").read_bytes(), (MIXED / "DestinationSDK.ts").read_bytes())
            shutil.copytree(KIT, app / FIXTURE / "patina-sdk")
            catalog = app / "CatalogServices.ts"
            text = catalog.read_text(encoding="utf-8")
            self.assertIn(LOOKUP, text)
            catalog.write_text(text.replace(LOOKUP, STAND_IN), encoding="utf-8")
            for name in ("Destinations.tsx", "Rail.tsx", "FullViews.tsx"):
                self.replace(app / name, LOOKUP, STAND_IN)
            self.replace(app / "Destinations.tsx", "  Storage,\n", "")
            self.replace(app / "NewsSetting.ts", "signal, Storage", "signal")
            for name in ("Destinations.tsx", "NewsSetting.ts"):
                with (app / name).open("a", encoding="utf-8") as page:
                    # Sports fixtures bundle these pages but install no stand-in.
                    page.write(f"const {{ Storage }} = {STAND_IN} ?? {{}};\n")
            result = subprocess.run(
                [str(cli), "test", str(FIXTURE)],
                cwd=app,
                env={**os.environ, "NSH_HOME": str(Path(tmp, "home"))},
                capture_output=True,
                encoding="utf-8",
                timeout=60,
            )
        output = result.stdout + result.stderr
        self.assertEqual(result.returncode, 0, output)
        self.assertIn(f"{CASES} passed, 0 failed", output)


if __name__ == "__main__":
    unittest.main()
