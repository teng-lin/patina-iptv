#!/usr/bin/env python3
"""Run the guide gallery, slots and playback leases for many cycles, offline.

Each cycle walks the guide, swaps Cinema and UHF, tries three bad guides, tunes
once, interrupts synthetic playback and recovers. One engine runs every cycle.
The mixed sources and the pinned packages are real. Native state, the module
loader and the player are synthetic. No app, profile, device or network.

    run.py --packages DIR --out NEW_DIR [--cycles 200]
    run.py --packages DIR --out NEW_DIR --controls

DIR holds cinema/Plugin.js and uhf/Plugin.js. Both must match gallery.json.
Needs NSH_CLI and NSH_TSC (see README.md). Exit 0 means every check and limit
held, 1 that one did not, 2 that the run could not be judged.
"""
import argparse
from concurrent.futures import ThreadPoolExecutor
from contextlib import suppress
import hashlib
import json
import math
import os
from pathlib import Path
import re
import shutil
import signal
import statistics
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]
MIXED = ROOT / "mixed"
sys.path.insert(0, str(HERE.parents[1] / "kit"))
import offline  # noqa: E402

GUIDES = {"cinema": "Cinema", "uhf": "Uhf"}
GALLERY_ENTRIES = 'e.id === "cinema" || e.id === "uhf"'
BAD_GUIDES = ("broken", "refused", "offline")
LOOKUP = 'nativeModule<typeof import("./native")>("patina/desktop")'
STAND_IN = "(globalThis as any).patinaDesktop"
CODE = re.compile(r"ENDURANCE ([a-z-]+): (.*)")
SUMMARY = re.compile(r"^[ \t]*(?:(?:✓|error) )?(\d+) tests?: (\d+) passed, (\d+) failed\b", re.M)

# Memory is judged after this share of the cycles, once caches have filled.
WARMUP = 0.4
LIMITS = {
    # Resident memory of the test process, robust slope after the warm-up.
    # Clean 40-cycle runs measured up to 17, so short runs get a wide margin.
    "rss-growth": 64.0,        # KiB per cycle
    # Guide mounts still reachable. Collection runs when the engine is idle, so
    # a few recent ones are normal. A leak grows with the cycles instead.
    "retained-mounts": 12,
    # View operations of the same walk, last cycles against the first ones.
    "navigation-work": 1.02,   # ratio
}
MIN_CYCLES = 40
# Long runs average that noise out, which leaves room for a tighter limit.
SOAK_CYCLES = 200
SOAK_LIMITS = {**LIMITS, "rss-growth": 8.0}

# Each fault must fail with exactly these codes. The first group breaks a staged copy
# of the product source, the second the synthetic host or the memory it holds.
SOURCE_FAULTS = {
    "no-rollback": ("GuideGallery.tsx", "        apply(rollback, original);\n", "", ["rollback"]),
    "stale-guide": ("ScreenSlot.tsx", 'current: () => live && registrations.get("guide") === registration }',
                    "current: () => true }", ["stale-command"]),
    "stale-resume": ("playback.ts", "if (live && untracked(() => readGrant() === grant && grant.current()\n"
                     "            && grant[name] === true && current())) run();", "run();", ["stale-command"]),
    "dead-retry": ("PlayerStatus.tsx", "if (frame.actionDisabled) return;", "return;", ["recovery"]),
}
# Rejected by the reload scenario, which spends one engine's reload budget.
RELOAD_FAULTS = {
    "no-reload-rollback": ("PluginReload.ts", "          try {\n            host.install(active);\n",
                           "          try {\n", ["rollback"]),
}
HOST_FAULTS = {
    "lose-key": ["navigation"],
    "remount-player": ["player-identity"],
    "stay-stalled": ["recovery"],
    "double-open": ["recovery-opens"],
    # A held mount keeps its frames and views, so it costs memory too.
    "retain-mounts": ["rss-growth", "retained-mounts"],
    "grow-memory": ["rss-growth"],
    "pile-up": ["navigation-work"],
}
BROKEN_SOURCES = {**SOURCE_FAULTS, **RELOAD_FAULTS}
FAULTS = {**{name: fault[3] for name, fault in BROKEN_SOURCES.items()}, **HOST_FAULTS}


class Unusable(Exception):
    """The run says nothing about the code under test."""


def slope(points):
    """Median of all pairwise slopes, so a few spikes cannot decide it."""
    slopes = [(b[1] - a[1]) / (b[0] - a[0]) for i, a in enumerate(points) for b in points[i + 1:]]
    return statistics.median(slopes)


def limits_for(cycles):
    return SOAK_LIMITS if cycles >= SOAK_CYCLES else LIMITS


def judge(samples, cycles):
    """Metrics and the limits they break. Refuses incomplete or damaged samples."""
    limits = limits_for(cycles)
    if cycles < MIN_CYCLES:
        raise Unusable(f"at least {MIN_CYCLES} cycles are needed to judge growth")
    if len(samples) != cycles or any(
        not isinstance(sample, dict) or type(sample.get("cycle")) is not int or sample["cycle"] != cycle
        for cycle, sample in enumerate(samples, 1)
    ):
        raise Unusable(f"expected samples 1 to {cycles}, got {len(samples)}")
    for sample in samples:
        for key in ("rssKib", "alive", "guideMounts", "navigationOps"):
            value = sample.get(key)
            if type(value) not in (int, float) or not math.isfinite(value) or value < 0:
                raise Unusable(f"cycle {sample['cycle']} has no usable {key}")
        if not sample["rssKib"] or not sample["navigationOps"]:
            raise Unusable(f"cycle {sample['cycle']} measured nothing")
    if any(b["guideMounts"] <= a["guideMounts"] for a, b in zip(samples, samples[1:])):
        raise Unusable("a cycle mounted no guide")
    late = samples[int(cycles * WARMUP):]
    # Cinema and UHF alternate, so compare whole pairs of cycles.
    window = max(4, cycles // 10 // 2 * 2)
    first, last = (statistics.fmean(s["navigationOps"] for s in part)
                   for part in (samples[:window], samples[-window:]))
    metrics = {
        "rss-growth": slope([(s["cycle"], s["rssKib"]) for s in late]),
        "retained-mounts": max(s["alive"] for s in late),
        "navigation-work": last / first,
    }
    broken = [name for name, value in metrics.items() if value > limits[name]]
    metrics["rss-growth"] = round(metrics["rss-growth"], 2)
    metrics["navigation-work"] = round(metrics["navigation-work"], 4)
    return metrics, broken


def replace_once(path, old, new):
    text = path.read_text(encoding="utf-8")
    if text.count(old) != 1:
        raise Unusable(f"expected one {old.strip()!r} in {path.name}, found {text.count(old)}")
    path.write_text(text.replace(old, new), encoding="utf-8")


def pins():
    catalog = json.loads((HERE.parent / "gallery.json").read_text(encoding="utf-8"))
    return {item["id"].removeprefix("lab."): item["sha256"] for item in catalog["plugins"]}


def stage(project, packages, cycles, steps, output, fault):
    project.mkdir()
    for source in MIXED.glob("*.ts*"):
        if source.name != "tsconfig.json":
            shutil.copyfile(source, project / source.name)
    for source in (HERE / "fixture").glob("*.ts*"):
        # The fixture entry replaces nothing it depends on.
        if (project / source.name).exists():
            raise Unusable(f"mixed now has its own {source.name}")
        shutil.copyfile(source, project / source.name)
    (project / "tsconfig.json").write_text('{"extends":"./.nsh/tsconfig.json","include":["App.tsx","Reload.tsx","*.test.tsx","native.d.ts"]}\n')
    # The scenario reads its own memory from /proc and writes only its samples.
    (project / "nsh.json").write_text(json.dumps({
        "name": "Endurance", "id": "local.patina.endurance",
        "capabilities": {"fs": {"read": ["/proc"], "write": [str(output.parent)]}}}))
    for name in ("FullViews.tsx", "PlayerStatus.tsx"):
        replace_once(project / name, LOOKUP, STAND_IN)
    # Admit synthetic fault entries through the real gallery's change path.
    entries = GALLERY_ENTRIES + "".join(f" || e.id === {json.dumps(id)}" for id in BAD_GUIDES)
    replace_once(project / "GuideGallery.tsx", GALLERY_ENTRIES, entries)
    digests = {}
    approved = pins()
    for guide, module in GUIDES.items():
        code = (packages / guide / "Plugin.js").read_bytes()
        digests[guide] = hashlib.sha256(code).hexdigest()
        if digests[guide] != approved[guide]:
            raise Unusable(f"{guide} is not the build pinned in gallery.json")
        (project / f"{module}.js").write_bytes(code)
        (project / f"{module}.d.ts").write_text("export const api: number;\n")
    if fault in BROKEN_SOURCES:
        name, old, new, _ = BROKEN_SOURCES[fault]
        replace_once(project / name, old, new)
    (project / "config.ts").write_text(
        f"export const cycles: number = {cycles};\nexport const steps: number = {steps};\n"
        f"export const pageKib: number = {os.sysconf('SC_PAGE_SIZE') // 1024};\n"
        f"export const output: string = {json.dumps(str(output))};\n"
        f"export const fault: string = {json.dumps(fault if fault in HOST_FAULTS else '')};\n")
    return digests


def private_env(home, cli, tsc):
    env = {key: os.environ[key] for key in ("LANG", "NSH_RUNTIME") if key in os.environ}
    env.update(PATH="/usr/bin:/bin", HOME=str(home), NSH_HOME=str(home / "nsh"), TMPDIR=str(home),
               NSH_CLI=cli, NSH_TSC=tsc)
    for key in ("CACHE_HOME", "CONFIG_HOME", "DATA_HOME", "STATE_HOME", "RUNTIME_DIR"):
        directory = home / key.lower()
        directory.mkdir(mode=0o700)
        env["XDG_" + key] = str(directory)
    return env


def isolated(command, cwd, env, log, timeout):
    """Run in a namespace without any network. Clean up the group on every exit."""
    with log.open("ab") as out:
        child = subprocess.Popen(["unshare", "-Urn", *command], cwd=cwd, env=env,
                                 stdin=subprocess.DEVNULL, stdout=out, stderr=out, start_new_session=True)
        try:
            return child.wait(timeout)
        except subprocess.TimeoutExpired:
            raise Unusable(f"no result within {timeout} s, see {log}") from None
        finally:
            # Helpers can still be in the process group after its leader exits.
            with suppress(ProcessLookupError):
                os.killpg(child.pid, signal.SIGKILL)
            child.wait()


def run(options, out, cycles, fault=None, scenario="endurance"):
    """One scenario on one engine. Returns the result it also writes to `out`."""
    out.mkdir(parents=True)
    check_log, log, output = out / "check.log", out / "nsh.log", out / "samples.jsonl"
    cli, tsc = offline.executable(), offline.compiler()
    started = time.monotonic()
    with tempfile.TemporaryDirectory(prefix="patina-endurance-") as temp:
        home = Path(temp)
        project = home / "project"
        digests = stage(project, options.packages, cycles, options.steps, output, fault)
        env = private_env(home, cli, tsc)
        if isolated([cli, "check", "App.tsx", "--tsc", tsc], project, env, check_log, 120):
            raise Unusable(f"the staged sources do not type check, see {check_log}")
        status = isolated([cli, "test", f"{scenario}.test.tsx"], project, env, log, options.timeout)
    text = log.read_text(encoding="utf-8", errors="replace")
    samples = [json.loads(line) for line in output.read_text().splitlines()] if output.exists() else []
    result = {"scenario": scenario, "fault": fault, "cycles": cycles, "steps": options.steps, "packages": digests,
              "completed": len(samples), "seconds": round(time.monotonic() - started, 1), "limits": limits_for(cycles)}
    summary = SUMMARY.findall(text)
    checks = CODE.findall(text)
    if status:
        if status < 0 or summary != [("1", "0", "1")] or len(checks) != 1:
            raise Unusable(f"nsh test did not report one failed scenario and its endurance check, see {log}")
        code, detail = checks[0]
        result.update(broken=[code], detail=detail[:600])
    elif summary != [("1", "1", "0")] or checks:
        raise Unusable(f"nsh test did not report one clean scenario, see {log}")
    elif scenario == "reload":
        result["broken"] = []
    else:
        result["metrics"], result["broken"] = judge(samples, cycles)
    (out / "result.json").write_text(json.dumps(result, indent=2) + "\n")
    return result


def report(result, expected=()):
    ok = result["broken"] == list(expected)
    print(f"{'ok  ' if ok else 'BAD '} {result['scenario']} {result['fault'] or 'clean'}: "
          f"broken {result['broken']}, expected {list(expected)}, metrics {result.get('metrics')}, "
          f"{result['seconds']} s", flush=True)
    return ok


def together(options, runs):
    """Independent engines, a few at a time. Every run is awaited and judged."""
    with ThreadPoolExecutor(options.jobs) as pool:
        waiting = [pool.submit(run, options, options.out / (fault or f"{scenario}-clean"),
                               options.cycles, fault, scenario) for scenario, fault in runs]
        results = [task.result() for task in waiting]
    return all([report(result, FAULTS[fault] if fault else ())
                for result, (_, fault) in zip(results, runs)])


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False,
                                     formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--packages", type=lambda p: Path(p).resolve(), required=True)
    parser.add_argument("--out", type=lambda p: Path(p).resolve(), required=True, help="a new directory")
    parser.add_argument("--cycles", type=int, default=40)
    parser.add_argument("--steps", type=int, default=12, help="rows walked down, and back up, per cycle")
    parser.add_argument("--timeout", type=int, default=1800, help="seconds for one engine")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--fault", choices=sorted(FAULTS), help="break one thing. The run must then fail")
    mode.add_argument("--controls", action="store_true", help="run clean and with every fault")
    parser.add_argument("--jobs", type=int, default=3, help="engines at once, one core each")
    options = parser.parse_args()
    try:
        if options.cycles < MIN_CYCLES or not 1 <= options.steps <= 100 or not 1 <= options.jobs <= 8:
            raise Unusable(f"use at least {MIN_CYCLES} cycles, 1 to 100 steps and 1 to 8 jobs")
        if options.out.exists():
            raise Unusable(f"{options.out} exists already")
        options.out.mkdir(parents=True)
        runs = [("endurance", None), ("reload", None)]
        if options.fault:
            result = run(options, options.out / options.fault, options.cycles, options.fault,
                         "reload" if options.fault in RELOAD_FAULTS else "endurance")
            print(json.dumps(result, indent=2))
            return 1 if result["broken"] else 0
        if not together(options, runs):
            return 1
        if options.controls:
            controls = [("reload" if fault in RELOAD_FAULTS else "endurance", fault) for fault in FAULTS]
            return 0 if together(options, controls) else 1
        return 0
    except (OSError, ValueError, Unusable) as error:
        print(f"unusable: {error}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
