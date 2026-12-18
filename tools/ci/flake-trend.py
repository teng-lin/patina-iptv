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
import subprocess
import sys
import tempfile
from pathlib import Path

WORKFLOW = "flake-stress.yml"


def load_run_directory(directory, run_id):
    """One downloaded run: {id, date, sha, suites, rows}, or None when it has no results.jsonl."""
    results = sorted(Path(directory).rglob("results.jsonl"))
    if not results:
        return None
    rows, suites, sha, date = [], {}, "", ""
    for path in results:
        rows += [json.loads(line) for line in path.read_text(encoding="utf-8").splitlines() if line.strip()]
        meta_path = path.with_name("meta.json")
        if meta_path.is_file():
            meta = json.loads(meta_path.read_text(encoding="utf-8"))
            for suite, count in meta.get("runs_per_suite", {}).items():
                suites[suite] = suites.get(suite, 0) + count
            sha = sha or meta.get("commit", "")
            date = date or meta.get("started", "")
    return {"id": str(run_id), "date": date[:10], "sha": sha[:9], "suites": suites, "rows": rows}


def trend_rows(runs):
    """Per test: its (suite, test) cells k/N per run, oldest first; newly appearing tests first.

    A test is NEW when it fails in the newest run and in no earlier one.
    """
    keys = {}
    for run in runs:
        for row in run["rows"]:
            keys.setdefault((row["suite"], row["test"]), None)
    table = []
    for suite, test in keys:
        cells, failed_in = [], []
        for run in runs:
            runs_of_suite = run["suites"].get(suite)
            failed = len({row["run"] for row in run["rows"] if (row["suite"], row["test"]) == (suite, test)})
            failed_in.append(failed)
            cells.append(f"{failed}/{runs_of_suite}" if runs_of_suite else f"{failed}/?")
        table.append({"suite": suite, "test": test, "cells": cells, "total": sum(failed_in),
                      "new": bool(runs) and failed_in[-1] > 0 and not any(failed_in[:-1])})
    table.sort(key=lambda row: (not row["new"], -row["total"], row["test"]))
    return table


def render(runs):
    if not runs:
        return "No flake-stress runs with results.\n"
    lines = [f"Flake rates over {len(runs)} run(s), oldest first (failed runs / runs of the suite):", ""]
    header = ["Test", "Suite", *[f"{run['date'] or run['id']} {run['sha']}".strip() for run in runs], "Total"]
    lines.append("| " + " | ".join(header) + " |")
    lines.append("| " + " | ".join("---" for _ in header) + " |")
    table = trend_rows(runs)
    for row in table:
        label = f"NEW `{row['test']}`" if row["new"] else f"`{row['test']}`"
        lines.append("| " + " | ".join([label, row["suite"], *row["cells"], str(row["total"])]) + " |")
    if not table:
        lines.append("No test failed in any of these runs.")
    return "\n".join(lines) + "\n"


def gh(*args):
    return subprocess.run(["gh", *args], capture_output=True, text=True, check=True).stdout


def download(runs, platform, repo):
    destination = Path(tempfile.mkdtemp(prefix="flake-trend-"))
    repo_args = ["-R", repo] if repo else []
    listing = json.loads(gh("run", "list", "--workflow", WORKFLOW, "--limit", str(runs), "--json",
                            "databaseId,createdAt,headSha,conclusion,status", *repo_args))
    for item in listing:
        if item.get("status") != "completed":
            continue
        target = destination / str(item["databaseId"])
        try:
            gh("run", "download", str(item["databaseId"]), "--pattern", f"flake-stress-{platform}*", "-D", str(target), *repo_args)
        except subprocess.CalledProcessError as error:
            print(f"run {item['databaseId']}: no artifact ({error.stderr.strip()[:120]})", file=sys.stderr)
    return destination


def load_all(base):
    runs = []
    for directory in sorted(Path(base).iterdir(), key=lambda p: p.name):
        if directory.is_dir() and (run := load_run_directory(directory, directory.name)):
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
    base = args.from_dir or download(args.runs, args.platform, args.repo)
    sys.stdout.write(render(load_all(base)))
    return 0


if __name__ == "__main__":
    sys.exit(main())
