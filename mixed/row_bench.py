#!/usr/bin/env python3
"""Compare native virtualized rows with rows painted by a TSX slot.

  mixed/row_bench.py --binary APP_TEST --rows guide|list [--rounds N] [--out DIR]

APP_TEST is the `app` test binary built with `--release --features mixed-pilot`.
Each round runs every arm once, in alternating order, in a process of its own.
The arms use the same synthetic channels, input and script. A latency runs from
the input to the last change mounted (headless: no paint, no compositor).
"""

import argparse
import json
import os
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TEST = "row_bench::one_arm_of_the_row_benchmark_moves_focus_and_tunes_only_on_a_click"
GUIDE = "guide={<NativeGuideGrid />}"
LISTS = "channels={<NativeChannelList />}"


def bundle(cli, out, rows, slot):
    """Lab.tsx with the benchmark's host, or with the list slot."""
    source = (ROOT / "mixed/Lab.tsx").read_text()
    if rows == "guide":
        old, new = GUIDE, "guide={<GuideRowBench renderRow={guideRow} />}"
    else:
        old, new = LISTS, LISTS + (" renderChannelRow={listRow}" if slot else "")
    if source.count(old) != 1:
        raise SystemExit(f"Lab.tsx no longer holds {old}")
    names = "GuideRowBench, guideRow, listRow"
    source = f'import {{ {names} }} from "./test-fixtures/RowBench";\n' + source.replace(old, new)
    entry = ROOT / "mixed" / f".row-bench-{os.getpid()}.tsx"
    entry.write_text(source)
    try:
        subprocess.run([cli, "build", str(entry), "-o", str(out)], cwd=ROOT, check=True, stdout=subprocess.DEVNULL)
    finally:
        entry.unlink()
    return out / "bundle.js"


def quantile(samples, q):
    """Nearest rank."""
    ordered = sorted(samples)
    return ordered[max(0, -(-len(ordered) * q // 100) - 1)]


def differences(native, slot):
    """What a person would see or do differently between two arms."""
    found = []
    if native["clicked"] != slot["clicked"]:
        found.append(f"row clicked: {native['clicked']} / {slot['clicked']}")
    if len(native["pictures"]) != len(slot["pictures"]):
        found.append("number of pictures")
    for at, (a, b) in enumerate(zip(native["pictures"], slot["pictures"])):
        if not a:
            found.append(f"picture {at} is empty")
        missing, extra = set(a) - set(b), set(b) - set(a)
        if missing or extra or len(a) != len(b):
            found.append(f"picture {at}: {len(missing)} missing, {len(extra)} extra, e.g. "
                         f"{sorted(missing)[:1]} / {sorted(extra)[:1]}")
    return found


def run(binary, js, rows, arm, out, now):
    env = {**os.environ, "PATINA_MIXED_BUNDLE": str(js), "PATINA_LAB_SLOTS": "1", "PATINA_ROW_BENCH": str(out),
           "PATINA_ROW_BENCH_ROWS": rows, "PATINA_GUIDE_ROW_ARM": arm, "PATINA_ROW_BENCH_NOW": str(now)}
    out.unlink(missing_ok=True)
    done = subprocess.run([str(binary), "--exact", TEST], env=env, cwd=ROOT, capture_output=True, text=True)
    if done.returncode or not out.exists():
        return None, done.stdout + done.stderr
    return json.loads(out.read_text()), ""


def summary(reports):
    first = reports[0]
    row = {"build": first["build"], "views": first["views"]}
    for name in ("down", "right", "wheel"):
        samples = [s for r in reports for s in r[f"{name}_us"]]
        if samples:
            mounted = [s[0] for s in samples]
            row[name] = {"n": len(samples), "p50_us": quantile(mounted, 50), "p95_us": quantile(mounted, 95),
                         "p95_by_round_us": [quantile([s[0] for s in r[f"{name}_us"]], 95) for r in reports]}
    for name in ("prepared_per_press", "laid_out_per_press"):
        row[name] = round(sum(r[name] for r in reports) / len(reports), 2)
    kinds = sorted({k for r in reports for k in r["mounts_per_press"]})
    row["mounts_per_press"] = {k: round(sum(r["mounts_per_press"].get(k, 0) for r in reports) / len(reports), 2)
                               for k in kinds}
    return row


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("--rows", required=True, choices=("guide", "list"))
    parser.add_argument("--rounds", type=int, default=5)
    parser.add_argument("--out", type=Path, default=ROOT / "target/mixed/row-bench")
    parser.add_argument("--cli", default=os.environ.get("NSH_CLI", str(ROOT / "../nsh-patina/target/release/nsh")))
    args = parser.parse_args()
    out = args.out.resolve() / args.rows
    out.mkdir(parents=True, exist_ok=True)
    arms = {arm: bundle(args.cli, out / arm, args.rows, arm == "slot") for arm in ("native", "slot")}
    reports = {arm: [] for arm in arms}
    now = int(time.time())
    for turn in range(args.rounds):
        for arm in (list(arms) if turn % 2 == 0 else list(arms)[::-1]):
            report, log = run(args.binary, arms[arm], args.rows, arm, out / f"{arm}-{turn}.json", now)
            if report is None:
                raise SystemExit(f"{arm} round {turn} failed\n{log[-6000:]}")
            reports[arm].append(report)
    differ = differences(reports["native"][0], reports["slot"][0])
    result = {"rows": args.rows, "load": os.getloadavg(), "arms": {a: summary(r) for a, r in reports.items()},
              "differences": differ}
    (out / "summary.json").write_text(json.dumps(result, indent=1))
    print(json.dumps(result, indent=1))
    return 1 if differ else 0


if __name__ == "__main__":
    sys.exit(main())
