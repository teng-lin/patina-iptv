#!/usr/bin/env python3
"""Compare two trusted desktop Screens bundles against the same Settings tests.

Supply prebuilt bundle.js files and a mixed-pilot app test executable. Run in
an offline namespace. Only the stripped negative controls are built by NSH.
Both sides must pass. This checks behavior, not visual or byte equality.
"""
import argparse
import importlib.util
import os
from pathlib import Path
import subprocess
import sys
import tempfile

SPEC = importlib.util.spec_from_file_location(
    "mixed_settings_smoke", Path(__file__).with_name("mixed-settings-smoke.py")
)
smoke = importlib.util.module_from_spec(SPEC)
assert SPEC.loader is not None
SPEC.loader.exec_module(smoke)


def isolated_env(root):
    # Do not inherit profile paths, test switches or provider configuration.
    env = {key: os.environ[key] for key in ("PATH", "LD_LIBRARY_PATH", "NSH_TSC")
           if key in os.environ}
    for key in ("HOME", "TMPDIR", "XDG_CONFIG_HOME", "XDG_CACHE_HOME",
                "XDG_DATA_HOME", "XDG_STATE_HOME", "XDG_RUNTIME_DIR"):
        directory = root / key
        directory.mkdir(mode=0o700)
        env[key] = str(directory)
    return env


def main(argv=None, *, runner=subprocess.run):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline", required=True, type=Path)
    parser.add_argument("--candidate", required=True, type=Path)
    harness = parser.add_mutually_exclusive_group(required=True)
    harness.add_argument("--app-bin", type=Path)
    harness.add_argument("--harness-manifest", type=Path)
    parser.add_argument("--nsh", type=Path, default=smoke.DEFAULT_NSH)
    args = parser.parse_args(argv)

    try:
        app = smoke._resolve_app_bin(args.app_bin, args.harness_manifest).resolve()
        nsh = args.nsh.resolve()
        if not nsh.is_file():
            raise ValueError(f"missing NSH CLI: {nsh}")
        bundles = {"baseline": args.baseline.resolve(), "candidate": args.candidate.resolve()}
        for label, bundle in bundles.items():
            if not bundle.is_file() or not bundle.stat().st_size:
                raise ValueError(f"{label} bundle missing or empty: {bundle}")
        if bundles["baseline"].samefile(bundles["candidate"]):
            raise ValueError("baseline and candidate must be separate files")
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        print(f"compare_ui: {error}", file=sys.stderr)
        return 1

    results = {}
    for label, bundle in bundles.items():
        print(f"==> {label} Settings smoke: {bundle}", flush=True)
        try:
            with tempfile.TemporaryDirectory(prefix=f"settings-{label}-") as tmp:
                root = Path(tmp).resolve()
                status = smoke.run_smoke(
                    app_bin=app, nsh=nsh, reuse_bundle=bundle, bundle_dir=root / "controls",
                    base_env=isolated_env(root), runner=runner,
                )
        except (OSError, ValueError, RuntimeError) as error:
            print(f"{label} smoke error: {error}", file=sys.stderr)
            status = 1
        results[label] = "PASS" if status == 0 else "FAIL"

    print(" ".join(f"{label}={result}" for label, result in results.items()))
    return int("FAIL" in results.values())


if __name__ == "__main__":
    sys.exit(main())
