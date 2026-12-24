#!/usr/bin/env python3
"""Judge guide memory per key and per swap, with the view command record cleared.

    memory.py --driver BIN --packages DIR --out NEW_DIR [--controls | --fault NAME]

BIN is memory.rs, built as README.md says. Other needs and exit codes are those
of run.py: 0 held, 1 a limit broke, 2 the run could not be judged.
"""
import argparse
from concurrent.futures import ThreadPoolExecutor
import json
from pathlib import Path
import sys
import tempfile
import time

import run
from run import Unusable

# Windows, actions per window and warm-up windows. Each window spans the longest
# style cache period: about 190 keys, or 100 swaps. Swaps settle after about 500.
WORK = {"walk": (7, 240, 2), "swap": (7, 200, 3)}
LIMITS = {  # bytes per key, and per swap
    "walk": {"rust-growth": 64, "js-growth": 400},
    "swap": {"rust-growth": 6 << 10, "js-growth": 4 << 10},
}
# Fault: driver mode, work, and exactly the limits it must break.
FAULTS = {
    "keep-commands": ("keep", "walk", ["rust-growth"]),
    "leak-keys": ("clear", "walk", ["js-growth"]),
    "retain-mounts": ("clear", "swap", ["rust-growth", "js-growth"]),
}


def judge(samples, work, mode):
    """Growth per action between the floors of the two halves after warm-up."""
    windows, actions, warmup = WORK[work]
    if len(samples) != windows:
        raise Unusable(f"expected {windows} windows, got {len(samples)}")
    for number, sample in enumerate(samples, 1):
        if not isinstance(sample, dict) or any(
            type(sample.get(key)) is not int for key in ("window", "actions", "recorded", "rustBytes", "jsBytes")
        ):
            raise Unusable(f"window {number} is damaged")
        if sample["window"] != number or sample["actions"] != number * actions:
            raise Unusable(f"window {number} is out of order")
        if sample["rustBytes"] <= 0 or sample["jsBytes"] <= 0:
            raise Unusable(f"window {number} measured nothing")
        if (sample["recorded"] == 0) != (mode == "clear"):
            raise Unusable(f"window {number} has {sample['recorded']} commands in {mode} mode")
    late = samples[warmup:]
    half = len(late) // 2
    apart = (len(late) - half) * actions
    metrics = {
        name: round((min(s[key] for s in late[-half:]) - min(s[key] for s in late[:half])) / apart, 1)
        for name, key in (("rust-growth", "rustBytes"), ("js-growth", "jsBytes"))
    }
    return metrics, [name for name, value in metrics.items() if value > LIMITS[work][name]]


def measure(options, name, work, mode="clear", fault=None):
    out = options.out / name
    out.mkdir(parents=True)
    cli, tsc = run.offline.executable(), run.offline.compiler()
    started = time.monotonic()
    with tempfile.TemporaryDirectory(prefix="patina-memory-") as temp:
        home = Path(temp)
        project = home / "project"
        digests = run.stage(project, options.packages, 1, 1, out / "unused.jsonl", fault)
        env = run.private_env(home, cli, tsc)
        for step in (["check", "App.tsx", "--tsc", tsc], ["build", "App.tsx", "--out", "out"]):
            if run.isolated([cli, *step], project, env, out / "build.log", 120):
                raise Unusable(f"nsh {step[0]} failed, see {out / 'build.log'}")
        windows, actions, _ = WORK[work]
        log = out / "samples.jsonl"
        command = [str(options.driver), str(project / "out/bundle.js"), mode, work, str(windows), str(actions)]
        if run.isolated(command, project, env, log, options.timeout):
            raise Unusable(f"the driver failed, see {log}")
    metrics, broken = judge([json.loads(line) for line in log.read_text().splitlines()], work, mode)
    result = {"scenario": f"memory-{work}", "fault": name if name in FAULTS else None, "packages": digests,
              "limits": LIMITS[work], "metrics": metrics, "broken": broken,
              "seconds": round(time.monotonic() - started, 1)}
    (out / "result.json").write_text(json.dumps(result, indent=2) + "\n")
    return result


def together(options, names):
    """Every run is awaited and judged, two at a time at most."""
    def start(name):
        if name in WORK:
            return measure(options, name, name)
        mode, work, _ = FAULTS[name]
        return measure(options, name, work, mode, None if name == "keep-commands" else name)
    with ThreadPoolExecutor(options.jobs) as pool:
        results = list(pool.map(start, names))
    return all([run.report(result, FAULTS[name][2] if name in FAULTS else ())
                for name, result in zip(names, results)])


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False,
                                     formatter_class=argparse.RawDescriptionHelpFormatter)
    for name in ("--driver", "--packages", "--out"):
        parser.add_argument(name, type=lambda p: Path(p).resolve(), required=True)
    parser.add_argument("--timeout", type=int, default=300, help="seconds for one driver")
    parser.add_argument("--jobs", type=int, choices=(1, 2), default=2)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--fault", choices=sorted(FAULTS), help="break one thing. The run must then fail")
    mode.add_argument("--controls", action="store_true", help="run clean, then with every fault")
    options = parser.parse_args()
    try:
        if options.out.exists():
            raise Unusable(f"{options.out} exists already")
        if options.fault:
            # Exit 1 is the expected outcome, as with run.py --fault.
            together(options, [options.fault])
            result = json.loads((options.out / options.fault / "result.json").read_text())
            return 1 if result["broken"] else 0
        if not together(options, list(WORK)):
            return 1
        return 0 if not options.controls or together(options, list(FAULTS)) else 1
    except (OSError, ValueError, Unusable) as error:
        print(f"unusable: {error}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
