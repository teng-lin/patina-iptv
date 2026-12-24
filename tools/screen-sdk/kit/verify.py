#!/usr/bin/env python3
"""Verify the bundled starter, or check, test and package PROJECT ID NEW_OUTPUT."""
import argparse
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET

from native_css import stage
from offline import compiler, executable

KIT = Path(__file__).resolve().parent


def run(label, args, cwd, env):
    print(f"[{label}]", file=sys.stderr)
    result = subprocess.run(args, cwd=cwd, env=env, text=True, capture_output=True, timeout=120)
    print(result.stderr, file=sys.stderr, end="")
    if label != "pack" or result.returncode:
        print(result.stdout, file=sys.stderr, end="")
    if result.returncode:
        diagnostic = result.stderr + result.stdout
        if "Cannot find module './" in diagnostic or "Cannot find module '../" in diagnostic:
            print("Keep local components inside Plugin.tsx. Only that file and patina-sdk ship.", file=sys.stderr)
        if "numberOfLines" in diagnostic and "TextProps" in diagnostic:
            print("NSH Text uses <Text style={{ numberOfLines: 1 }}>…</Text>. "
                  "Move numberOfLines into the existing style object.", file=sys.stderr)
        if "patina-sdk" in diagnostic and ("Cannot find module" in diagnostic or label == "SDK pin"):
            print("Restore the project's patina-sdk directory from this kit.", file=sys.stderr)
        raise SystemExit(f"{label} failed. See diagnostics above.")
    return result.stdout.strip()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("args", nargs="*", metavar="ARG")
    args = parser.parse_args().args
    if len(args) not in (0, 3):
        parser.error("supply PROJECT ID NEW_OUTPUT together, or omit all three")
    cli = executable()
    tsc = compiler()
    with tempfile.TemporaryDirectory(prefix="guide-") as temp:
        work = Path(temp)
        if args:
            source, name, output = Path(args[0]).resolve(), args[1], Path(args[2]).absolute()
        else:
            source, name, output = KIT/"starter", "lab.starter", work/"preview"
        for dest in (output, output.with_name(output.name + ".nsh.sources.json")):
            if dest.exists() or dest.is_symlink():
                parser.error(f"{dest} already exists. Choose a new output path.")
        if not output.parent.is_dir():
            parser.error(f"Create parent directory {output.parent} first.")
        env = dict(os.environ, NSH_CLI=cli, NSH_TSC=tsc, PATINA_KIT_PYTHON=sys.executable,
                   HOME=temp, NSH_HOME=str(work/".nsh-home"), TMPDIR=temp, XDG_CACHE_HOME=str(work/".cache"),
                   PYTHONDONTWRITEBYTECODE="1")
        project = work/"project"
        project.mkdir()
        stage(source/"Plugin.tsx", project/"Plugin.tsx")
        for file in ("App.tsx", "App.test.tsx"):
            shutil.copyfile(source/file, project/file)
        for file in ("nsh.json", "tsconfig.json"):
            shutil.copyfile(KIT/"starter"/file, project/file)
        sdk = (source if args else KIT)/"patina-sdk"
        if sdk.is_symlink():
            parser.error("Use a local patina-sdk directory without symlinks.")
        shutil.copytree(sdk, project/"patina-sdk", symlinks=True)
        run("SDK pin", [sys.executable, KIT/"module_digest.py", "digest", "patina-sdk",
                        "--expect="+(KIT/"sdk.pin").read_text().strip()], project, env)
        run("check", [cli, "check", "App.tsx"], project, env)
        report = work / "tests.xml"
        run("test", [cli, "test", "App.test.tsx", "--junit", report], project, env)
        if not report.is_file() or not ET.parse(report).findall(".//testcase"):
            parser.error("No tests ran. Add at least one test to App.test.tsx before packaging.")
        digest = run("pack", ["bash", KIT/"pack.sh", "Plugin.tsx", "patina-sdk", name, output], project, env)
        if not args:
            if digest != (KIT/"starter.pin").read_text().strip():
                parser.error("Starter digest changed. Check the pinned NSH version and starter files.")
            print("Starter verified. Temporary package removed on exit.", file=sys.stderr)
        print(digest)


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, ET.ParseError, subprocess.TimeoutExpired) as error:
        raise SystemExit(f"Verification failed. Check the project and tool paths. {error}")
