#!/usr/bin/env python3
"""Compile the opt-in signed UI update host with a disposable configuration.

`--features ui-ota` alone compiles nothing new: the host adapter also needs an
embedded UI and a validated updater configuration. Follow mixed/ui-updates.md
with throwaway keys and an unreachable feed, then require Cargo's own evidence
that the adapter was selected. Type-checks only. It links and publishes nothing.
"""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(Path(__file__).resolve().parent))
from ui_contract import app_id  # noqa: E402

CARGO = ("cargo", "clippy", "--locked", "-p", "iptv-app", "--bin", "iptv-app", "--features", "ui-ota",
         "--message-format=json-render-diagnostics", "--", "-D", "warnings")
REQUIRED = {"patina_ui_ota", "patina_embedded_ui"}


def check_evidence(output):
    """Require the update cfgs and a finished iptv-app executable check."""
    cfgs, checked = set(), False
    for line in output.splitlines():
        record = json.loads(line)
        package = record.get("package_id", "")
        if "iptv-app" not in package:
            continue
        if record["reason"] == "build-script-executed":
            cfgs.update(record["cfgs"])
        elif record["reason"] == "compiler-artifact" and "bin" in record["target"]["kind"]:
            checked = checked or "ui-ota" in record["features"]
    if missing := REQUIRED - cfgs:
        raise ValueError(f"the UI update host was not selected: missing cfg {sorted(missing)}")
    if not checked:
        raise ValueError("Cargo did not check the iptv-app executable with ui-ota")


def main():
    cli = Path(os.environ["NSH_CLI"]).resolve(strict=True)
    # Drop the mode variables of other hosts. This build owns its selection.
    env = {key: value for key, value in os.environ.items() if not key.startswith("PATINA_")}
    with tempfile.TemporaryDirectory() as temp:
        work = Path(temp).resolve()

        def run(*argv):
            subprocess.run(argv, cwd=ROOT, env=env, check=True, timeout=120)

        for key in ("root", "manifest"):
            run(cli, "keygen", work / key)
        config = work / "host.json"
        run(sys.executable, "-B", "tools/ci/ui_updater.py", "desktop", "--output", config,
            "--root", work / "root.pub", "--manifest-key", work / "manifest.pub", "--version", "1.0.0",
            "--build", "1", "--url", f"https://example.invalid/{app_id('desktop')}/latest.json")
        run(cli, "build", "mixed/Lab.tsx", "-o", work / "embedded")
        env.update(PATINA_COMPILED_UI=str(work / "embedded/bundle.js"), PATINA_UI_OTA_CONFIG=str(config))
        result = subprocess.run(CARGO, cwd=ROOT, env=env, stdout=subprocess.PIPE, text=True, timeout=840)
        result.check_returncode()
        check_evidence(result.stdout)
    print("Signed UI update host compiles")


if __name__ == "__main__":
    try:
        main()
    except (KeyError, OSError, ValueError, subprocess.SubprocessError) as error:
        sys.exit(f"check-ui-ota: {error}")
