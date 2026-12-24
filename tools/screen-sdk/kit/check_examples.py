#!/usr/bin/env python3
"""Verify the pinned starter and synthetic guides using the offline kit."""
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

KIT = Path(__file__).resolve().parent
EXAMPLES = KIT.parent / "examples"


def main():
    subprocess.run([sys.executable, "-B", KIT / "verify.py"], check=True, timeout=180)
    for name in ("dial", "news", "composed", "home", "default"):
        check_example(name)


def check_example(example):
    source = EXAMPLES / example
    with tempfile.TemporaryDirectory() as tmp:
        project = Path(tmp) / example
        subprocess.run([sys.executable, "-B", KIT / "scaffold.py", project], check=True, timeout=30)
        for name in ("App.tsx", "App.test.tsx", "Plugin.tsx"):
            shutil.copyfile(source / name, project / name)
        result = subprocess.run(
            [sys.executable, "-B", KIT / "verify.py", project, f"lab.{example}", Path(tmp) / "view"],
            check=True, stdout=subprocess.PIPE, text=True, timeout=180,
        )
        if result.stdout.strip() != (source / f"{example}.pin").read_text().strip():
            raise SystemExit(f"{example} package differs from its pinned digest")
        print(f"{example} verified")


if __name__ == "__main__":
    main()
