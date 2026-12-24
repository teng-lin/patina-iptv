#!/usr/bin/env python3
"""Compare two replay runs, or check one run's tunes. Exit 1 on any difference.

  compare.py BASELINE RUN [--pixels 2] [--no-ids] [--no-geometry]
  compare.py --tunes RUN

Compared per step: the app's reading of each key (key, phase, context, action,
mode, panels), channels requested from the synthetic server, player opens, the
focused items and the drawn focus highlight, the visible channel rows and surfaces, and positions within
--pixels. --no-ids and --no-geometry are for a renderer whose test IDs or
metrics differ on purpose. The tune check runs in both forms.
"""
import argparse
import json
from pathlib import Path
import sys


def load(folder):
    runs = {p.stem: json.loads(p.read_text()) for p in sorted(Path(folder).glob("*.json"))}
    if not runs:
        raise SystemExit(f"no scenarios in {folder}")
    return runs


def tunes(name, run):
    """A step that must tune opens one stream; every other step opens none."""
    for s in run["steps"]:
        want = 1 if s.get("tunes") else 0
        if s["app_opens"] != want:
            yield f"{name} / {s['step']}: {s['app_opens']} player opens, expected {want} (requested {s['tuned']})"
        if not want and s["tuned"]:
            yield f"{name} / {s['step']}: unintended tune {s['tuned']}"
        if not s["settled"]:
            yield f"{name} / {s['step']}: the screen did not settle"
    if run["crash"]:
        yield f"{name}: crash buffer is not empty"


def near(a, b, pixels):
    return a == b or (a is not None and b is not None and all(abs(x - y) <= pixels for x, y in zip(a, b)))


def differences(name, a, b, args):
    if [s["step"] for s in a["steps"]] != [s["step"] for s in b["steps"]]:
        yield f"{name}: the runs have different steps"
        return
    for x, y in zip(a["steps"], b["steps"]):
        at = f"{name} / {x['step']}"
        for field in ("keys", "tuned", "app_opens", "surfaces", "guide_rows", "list_rows"):
            if x[field] != y[field]:
                yield f"{at}: {field}\n    - {x[field]}\n    + {y[field]}"
        focus = [[(f["label"], f["hint"]) if args.no_ids else (f["id"], f["label"], f["hint"]) for f in s["focus"]] for s in (x, y)]
        if focus[0] != focus[1]:
            yield f"{at}: focus\n    - {focus[0]}\n    + {focus[1]}"
        elif not args.no_geometry:
            if not all(near(f["b"], g["b"], args.pixels) for f, g in zip(x["focus"], y["focus"])):
                yield f"{at}: focus moved\n    - {[f['b'] for f in x['focus']]}\n    + {[f['b'] for f in y['focus']]}"
        if bool(x["highlight"]) != bool(y["highlight"]) or not args.no_geometry and not near(x["highlight"], y["highlight"], args.pixels):
            yield f"{at}: highlight\n    - {x['highlight']}\n    + {y['highlight']}"
        if not args.no_geometry and x["guide_rows"] == y["guide_rows"]:
            if not near([x["guide_top"] or 0], [y["guide_top"] or 0], args.pixels):
                yield f"{at}: first row at {x['guide_top']} px, now {y['guide_top']} px"
            if [p["label"] for p in x["programs"]] != [p["label"] for p in y["programs"]]:
                yield f"{at}: visible programs differ"
            elif not all(near(p["b"], q["b"], args.pixels) for p, q in zip(x["programs"], y["programs"])):
                yield f"{at}: program cells moved"


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("runs", nargs="+")
    p.add_argument("--tunes", action="store_true")
    p.add_argument("--pixels", type=int, default=2)
    p.add_argument("--no-ids", action="store_true")
    p.add_argument("--no-geometry", action="store_true")
    args = p.parse_args()
    last = load(args.runs[-1])
    found = [line for name, run in last.items() for line in tunes(name, run)]
    if not args.tunes:
        if len(args.runs) != 2:
            p.error("give a baseline and a run, or --tunes and one run")
        base = load(args.runs[0])
        found += [f"{name}: missing from the run" for name in base.keys() - last.keys()]
        for name in base.keys() & last.keys():
            found += differences(name, base[name], last[name], args)
    print("\n".join(found) or f"no differences in {len(last)} scenarios, {sum(len(r['steps']) for r in last.values())} steps")
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())
