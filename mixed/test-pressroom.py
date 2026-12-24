#!/usr/bin/env python3
"""Run mixed/Pressroom.tsx headless tests and typecheck without the app or network.

Needs only the pinned nsh CLI (NSH_CLI, or ../nsh-patina/target/release/nsh)
and optional NSH_TSC for explicit typechecking.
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
FIXTURE = Path("test-fixtures/pressroom")
CASES = 14


class PressroomTests(unittest.TestCase):
    def test_pressroom(self) -> None:
        cli = Path(os.environ.get("NSH_CLI", ROOT.parent / "nsh-patina/target/release/nsh")).absolute()
        self.assertTrue(cli.is_file(), f"pinned nsh CLI not found at {cli}")
        with tempfile.TemporaryDirectory() as tmp:
            app = Path(tmp, "mixed")
            shutil.copytree(MIXED / FIXTURE, app / FIXTURE, ignore=shutil.ignore_patterns(".nsh"))
            for name in ("Pressroom.tsx", "ViewSDK.ts", "ScreenSDK.ts", "SurfaceSDK.ts", "ServiceSDK.ts"):
                src = MIXED / name
                if src.is_file():
                    shutil.copy2(src, app / name)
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
