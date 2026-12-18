#!/usr/bin/env python3
"""Per-test flake rates over the last K scheduled runs of the flake-stress workflow.

Pulls each run's `flake-stress-*` artifact with `gh run download`, reads its
results.jsonl and meta.json, and prints one row per test: its failures out of
the runs of its suite (k/N), oldest run first. A test that failed in the newest
run and in none before it is listed first, marked NEW.

    tools/ci/flake-trend.py --runs 14 --platform linux
    tools/ci/flake-trend.py --from-dir downloads/        # runs already downloaded: one directory per run id
"""
import argparse
import json
import re
import subprocess
import sys
import tempfile
from pathlib import Path

WORKFLOW = "flake-stress.yml"
# The artifact flake-stress.yml uploads: one per platform and attempt.
ARTIFACT = re.compile(r"flake-stress-(?P<platform>linux|macos)-\d+")


def load_run_directory(directory, run_id, platform=None):
    """One downloaded run: {id, date, sha, suites, binaries, rows, caveats}, or None when it has no results.jsonl.

    Each artifact (a platform and attempt) keeps its own identity: its rows carry `artifact`, so a failure in
    run 1 of two attempts counts twice. An artifact of another platform than `platform` is skipped.
    """
    rows, suites, binaries, caveats, sha, date = [], {}, {}, [], "", ""
    found, per_binary = False, True
    for path in sorted(Path(directory).rglob("results.jsonl")):
        artifact = path.parent.relative_to(directory).as_posix()
        named = [ARTIFACT.fullmatch(part) for part in path.parent.relative_to(directory).parts]
        named = [match for match in named if match]
        if platform and named and named[-1]["platform"] != platform:
            continue
        found = True
        rows += [{**json.loads(line), "artifact": artifact}
                 for line in path.read_text(encoding="utf-8").splitlines() if line.strip()]
        meta_path = path.with_name("meta.json")
        if not meta_path.is_file():
            caveats.append(f"{artifact}: no meta.json")
            continue
        meta = json.loads(meta_path.read_text(encoding="utf-8"))
        for suite, count in meta.get("runs_per_suite", {}).items():
            suites[suite] = suites.get(suite, 0) + count
        if "runs_per_binary" in meta:
            for key, count in meta["runs_per_binary"].items():
                binaries[key] = binaries.get(key, 0) + count
        else:
            per_binary = False  # an older artifact: its binaries' runs are unknown, use the suite's
        # What the stress summary says next to its counts: a run that is not clean evidence.
        if meta.get("partial"):
            caveats.append(f"{artifact}: partial ({meta['partial']})")
        if meta.get("errors"):
            caveats.append(f"{artifact}: {len(meta['errors'])} harness error(s)")
        if meta.get("not_started"):
            caveats.append(f"{artifact}: not started ({', '.join(meta['not_started'])})")
        sha = sha or meta.get("commit", "")
        date = date or meta.get("started", "")
    if not found:
        return None
    return {"id": str(run_id), "date": date[:10], "sha": sha[:9], "suites": suites,
            "binaries": binaries if per_binary else None,
            "rows": rows, "caveats": caveats}


def trend_rows(runs):
    """Per test: its (suite, test) cells k/N per run, oldest first; newly appearing tests first.

    A test is NEW when it fails in the newest run and in no earlier one.
    """
    keys = {}
    for run in runs:
        for row in run["rows"]:
            # The binary's identity: two crates' `it` binaries can hold tests with the same name.
            keys.setdefault((row["suite"], row.get("binary_id"), row["test"]), None)
    table = []
    for suite, identity, test in keys:
        cells, failed_in = [], []
        for run in runs:
            binaries = run.get("binaries")
            if identity is not None and binaries is not None:
                # The runs of the test's own binary: a suite that stopped early never ran a later binary.
                exposure = binaries.get(f"{suite}|{identity}", 0)
            else:
                exposure = run["suites"].get(suite)
            failed = len({(row.get("artifact"), row["run"]) for row in run["rows"]
                          if (row["suite"], row.get("binary_id"), row["test"]) == (suite, identity, test)})
            failed_in.append(failed)
            if exposure == 0 and not failed:
                cells.append("not run")
            else:
                cells.append(f"{failed}/{exposure}" if exposure else f"{failed}/?")
        table.append({"suite": suite, "test": test, "cells": cells, "total": sum(failed_in),
                      "new": bool(runs) and failed_in[-1] > 0 and not any(failed_in[:-1])})
    table.sort(key=lambda row: (not row["new"], -row["total"], row["test"]))
    return table


def render(runs):
    if not runs:
        return "No flake-stress runs with results.\n"
    lines = [f"Flake rates over {len(runs)} run(s), oldest first (failed runs / runs of the suite):", ""]
    header = ["Test", "Suite", *[f"{run['date'] or run['id']} {run['sha']}{' *' if run.get('caveats') else ''}".strip()
                                 for run in runs], "Total"]
    lines.append("| " + " | ".join(header) + " |")
    lines.append("| " + " | ".join("---" for _ in header) + " |")
    table = trend_rows(runs)
    for row in table:
        label = f"NEW `{row['test']}`" if row["new"] else f"`{row['test']}`"
        lines.append("| " + " | ".join([label, row["suite"], *row["cells"], str(row["total"])]) + " |")
    caveats = [(run, caveat) for run in runs for caveat in run.get("caveats", [])]
    if not table:
        lines.append("No test failed in any of these runs." if not caveats
                     else "No test failed in these runs, but the runs marked * are not complete evidence.")
    if caveats:
        lines += ["", "\\* Not complete evidence (see each run's summary.md):"]
        lines += [f"- run {run['id']}: {caveat}" for run, caveat in caveats]
    return "\n".join(lines) + "\n"


def gh(*args):
    return subprocess.run(["gh", *args], capture_output=True, text=True, check=True).stdout


# How far back to look for K scheduled runs of one platform (the two platforms share the workflow).
HISTORY = 200


def download(runs, platform, repo, destination):
    """The last `runs` completed scheduled runs that left a `platform` artifact, into `destination`.

    Manual runs are left out (their N and load differ), and the limit counts only runs of this platform:
    the Sunday macOS run is a run of the same workflow.
    """
    repo_args = ["-R", repo] if repo else []
    listing = json.loads(gh("run", "list", "--workflow", WORKFLOW, "--event", "schedule", "--limit", str(HISTORY),
                            "--json", "databaseId,createdAt,headSha,conclusion,status", *repo_args))
    found = 0
    for item in listing:
        if found == runs:
            break
        if item.get("status") != "completed":
            continue
        target = Path(destination) / str(item["databaseId"])
        try:
            gh("run", "download", str(item["databaseId"]), "--pattern", f"flake-stress-{platform}-*", "-D", str(target), *repo_args)
        except subprocess.CalledProcessError as error:
            print(f"run {item['databaseId']}: no {platform} artifact ({error.stderr.strip()[:120]})", file=sys.stderr)
            continue
        found += 1
    return destination


def load_all(base, platform=None):
    runs = []
    for directory in sorted(Path(base).iterdir(), key=lambda p: p.name):
        if directory.is_dir() and (run := load_run_directory(directory, directory.name, platform)):
            runs.append(run)
    runs.sort(key=lambda run: (run["date"], run["id"]))
    return runs


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--runs", type=int, default=14, help="K: the last K workflow runs")
    parser.add_argument("--platform", choices=("linux", "macos"), default="linux")
    parser.add_argument("--repo", default="", help="owner/name (default: the current repository)")
    parser.add_argument("--from-dir", type=Path, help="use runs already downloaded, one directory per run")
    args = parser.parse_args(argv)
    if args.from_dir:
        sys.stdout.write(render(load_all(args.from_dir, args.platform)))
        return 0
    # The downloads hold whole suite logs: they go away with the report, also when it fails.
    with tempfile.TemporaryDirectory(prefix="flake-trend-") as destination:
        download(args.runs, args.platform, args.repo, destination)
        sys.stdout.write(render(load_all(destination, args.platform)))
    return 0


if __name__ == "__main__":
    sys.exit(main())
