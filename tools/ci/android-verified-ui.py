#!/usr/bin/env python3
"""Stage or recheck the Android bytecode against the independently pinned UI."""
import argparse
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("stage", "verify"))
    parser.add_argument("bundle", type=Path)
    args = parser.parse_args()
    helper = Path(__file__).resolve().with_name("verified_ui.py")
    with tempfile.TemporaryDirectory() as directory:
        js = Path(directory).resolve() / "bundle.js"
        bytecode = js.with_suffix(".nshc")
        subprocess.run([sys.executable, str(helper), "restore", "android", str(js)], check=True)
        for path in (js, bytecode):
            if not path.is_file() or not path.stat().st_size:
                parser.error(f"missing or empty verified {path.name}")
        if args.action == "stage":
            shutil.copyfile(bytecode, args.bundle)
        elif args.bundle.read_bytes() != bytecode.read_bytes():
            parser.error("staged Android bytecode differs from the verified previous TSX bundle")


if __name__ == "__main__":
    main()
