#!/usr/bin/env python3
"""Check and run synthetic tests/*/App.test.tsx against the adjacent offline SDK.

Each fixture supplies App.tsx, App.test.tsx and optional sibling TS/TSX helpers.
Use the starter's patina-sdk import or ./patina-sdk/<module> for internal tests.
Run with python3 -B tools/screen-sdk/test_components.py.
"""
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET

import default_ui
from kit import module_digest, offline

SDK = Path(__file__).resolve().parent
KIT = SDK / "kit"


def run_fixture(source, cli, tsc):
    with tempfile.TemporaryDirectory(prefix="patina-component-") as temp:
        home = Path(temp)
        project = home / "project"
        project.mkdir()
        # Never reuse a fixture's local SDK copy, compiler settings or generated state.
        for path in source.iterdir():
            if path.suffix in (".ts", ".tsx"):
                if path.is_symlink() or not path.is_file():
                    raise ValueError(f"Expected a regular source file at {path}")
                shutil.copyfile(path, project / path.name)
        for name in ("nsh.json", "tsconfig.json"):
            shutil.copyfile(KIT / "starter" / name, project / name)
        module = project / "patina-sdk"
        shutil.copytree(KIT / "patina-sdk", module, symlinks=True)
        if module_digest.read_module(module)["digest"] != (KIT / "sdk.pin").read_text().strip():
            raise ValueError("Staged patina-sdk differs from kit/sdk.pin")

        env = {key: os.environ[key] for key in ("PATH", "LANG", "NSH_RUNTIME") if key in os.environ}
        env.update(HOME=temp, NSH_HOME=str(home / ".nsh-home"), TMPDIR=temp,
                   NSH_TSC=tsc, NSH_CLI=cli)
        for key in ("CACHE_HOME", "CONFIG_HOME", "DATA_HOME", "STATE_HOME", "RUNTIME_DIR"):
            directory = home / key.lower()
            directory.mkdir(mode=0o700)
            env["XDG_" + key] = str(directory)
        report = home / "tests.xml"
        for args in (["check", "App.tsx", "--tsc", tsc], ["test", "App.test.tsx", "--junit", report]):
            subprocess.run([cli, *args], cwd=project, env=env, check=True, timeout=120)
        cases = ET.parse(report).findall(".//testcase")
        if not cases or any(case.find(tag) is not None for case in cases for tag in ("failure", "error", "skipped")):
            raise ValueError("Expected at least one test and no failed or skipped cases")
        return len(cases)


def main():
    default_ui.check()
    tests = SDK / "tests"
    sources = sorted(path.parent for path in tests.glob("*/App.test.tsx"))
    if not sources:
        raise SystemExit(f"No component fixtures found under {tests}")
    # Resolve the installed tools before moving each process into its own HOME.
    cli, tsc = offline.executable(), offline.compiler()
    failures = []
    total = 0
    for source in sources:
        print(f"[{source.name}]", flush=True)
        try:
            if source.is_symlink() or not (source / "App.tsx").is_file():
                raise ValueError("Expected a local fixture directory with App.tsx")
            total += run_fixture(source, cli, tsc)
        except (OSError, ValueError, module_digest.Invalid, ET.ParseError, subprocess.SubprocessError) as error:
            print(f"{source.name}: {error}", file=sys.stderr)
            failures.append(source.name)
    if failures:
        raise SystemExit("Component fixtures failed: " + ", ".join(failures))
    print(f"{len(sources)} component fixtures passed ({total} tests)")


if __name__ == "__main__":
    main()
