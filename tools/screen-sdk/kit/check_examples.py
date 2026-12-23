#!/usr/bin/env python3
"""Verify the pinned starter and synthetic Dial guide using the offline kit."""
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

KIT = Path(__file__).resolve().parent
DIAL = KIT.parent / "examples/dial"


def main():
    subprocess.run([sys.executable, "-B", KIT / "verify.py"], check=True, timeout=180)
    with tempfile.TemporaryDirectory() as tmp:
        project = Path(tmp) / "dial"
        subprocess.run([sys.executable, "-B", KIT / "scaffold.py", project], check=True, timeout=30)
        for name in ("App.tsx", "App.test.tsx", "Plugin.tsx"):
            shutil.copyfile(DIAL / name, project / name)
        result = subprocess.run(
            [sys.executable, "-B", KIT / "verify.py", project, "lab.dial", Path(tmp) / "view"],
            check=True, stdout=subprocess.PIPE, text=True, timeout=180,
        )
        if result.stdout.strip() != (DIAL / "dial.pin").read_text().strip():
            raise SystemExit("Dial package differs from its pinned digest")
        print("Dial verified")


if __name__ == "__main__":
    main()
