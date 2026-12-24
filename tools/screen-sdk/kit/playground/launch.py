#!/usr/bin/env python3
"""Offline preview for a trusted, single-file API 5 guide."""

import argparse
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
KIT = HERE.parent

sys.path.insert(0, str(KIT))
from native_css import stage
from offline import compiler, executable
from verify import run


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("entry", type=Path)
    parser.add_argument("--interactive", action="store_true")
    args = parser.parse_args()

    entry = args.entry.expanduser()
    if entry.is_symlink() or not entry.is_file():
        parser.error("Supply a regular, trusted TSX entry.")
    if entry.suffix != ".tsx":
        parser.error("Expected a .tsx entry.")

    if (KIT / "patina-sdk").is_symlink():
        parser.error("Use a local patina-sdk directory without symlinks.")
    cli = executable()
    tsc = compiler()

    with tempfile.TemporaryDirectory(prefix="playground-") as tmp:
        root = Path(tmp)
        project = root / "preview"
        project.mkdir()

        for name in ("App.tsx", "App.test.tsx", "model.ts"):
            shutil.copyfile(HERE / name, project / name)

        for name in ("nsh.json", "tsconfig.json"):
            shutil.copyfile(KIT / "starter" / name, project / name)

        stage(entry, project / "Plugin.tsx")
        shutil.copytree(
            KIT / "patina-sdk",
            project / "patina-sdk",
            symlinks=True,
        )

        env = dict(
            os.environ,
            HOME=tmp,
            NSH_HOME=str(root / ".nsh-home"),
            XDG_CACHE_HOME=str(root / ".cache"),
            TMPDIR=tmp,
            NSH_TSC=tsc,
            NSH_CLI=cli,
            PYTHONDONTWRITEBYTECODE="1",
        )

        pin = (KIT / "sdk.pin").read_text().strip()
        run("SDK pin", [sys.executable, "-B", KIT / "module_digest.py", "digest",
                        "patina-sdk", "--expect=" + pin], project, env)
        run("check", [cli, "check", "App.tsx", "--tsc", tsc], project, env)
        run("test", [cli, "test", "App.test.tsx"], project, env)

        if args.interactive:
            subprocess.run(
                [cli, "dev", "App.tsx"],
                cwd=project,
                env=env,
                check=True,
            )


if __name__ == "__main__":
    try:
        main()
    except subprocess.CalledProcessError as error:
        raise SystemExit(error.returncode)
    except (OSError, ValueError, subprocess.TimeoutExpired) as error:
        raise SystemExit(f"Preview failed. {error}")
