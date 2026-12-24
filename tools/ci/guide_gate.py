"""Qualify changes against historical Guide failures using the real app harness."""
import argparse
from collections import Counter
import csv
from fnmatch import fnmatchcase
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

from guide_impact import select

ROOT = Path(__file__).resolve().parents[2]
REGISTRY = "contracts/stability/guide-regressions.tsv"
MINUTES = (0, 1, 28, 29, 30, 31, 58, 59)
SELF = (REGISTRY, "tools/ci/hooks/pre-push", "tools/ci/guide_", "tools/ci/test-guide-",
        ".github/workflows/ci.yml")


def cases(paths, registry=ROOT / REGISTRY):
    with registry.open(encoding="utf-8") as source:
        reader = csv.DictReader(source, delimiter="\t")
        if reader.fieldnames != ["id", "pattern", "test", "source"]:
            raise ValueError("invalid Guide registry header")
        rows = list(reader)
    ids = set()
    tests = set()
    chosen = select(paths)
    for row in rows:
        if (None in row or not all(row.values()) or row["id"] in ids
                or not re.fullmatch(r"\w+(?:::\w+)+", row["test"])):
            raise ValueError(f"invalid Guide regression: {row}")
        ids.add(row["id"])
        tests.add(row["test"])
        if any(fnmatchcase(path, row["pattern"]) for path in paths):
            chosen.add(row["test"])
    # Check dependencies independently, before adding historical matches can mask omissions.
    for grid in ("grid.rs", "grid/pan.rs"):
        required = select(["crates/iptv-app/src/guide/" + grid])
        if not required or not required <= tests:
            raise ValueError(f"incomplete Guide registry for {grid}: {required - tests}")
    if any(path.startswith(SELF) for path in paths):
        chosen.update(tests)
    return chosen


def verify(result, names, minute):
    # --nocapture includes the isolated children's output as well as the parent.
    passed = Counter(re.findall(r"^test (\S+) \.\.\. ok$", result.stdout, re.M))
    summaries = Counter(map(int, re.findall(
        r"^test result: ok\. (\d+) passed; 0 failed; 0 ignored;", result.stdout, re.M)))
    receipts = Counter(re.findall(r"^REPLAY (.*)$", result.stderr, re.M))
    expected = Counter(names)
    counts = Counter([len(names)])
    clocks = Counter()
    if minute is not None:
        expected += Counter(names)
        counts[1] += len(names)
        clocks.update(f"{1798088415 + 60 * minute} {name}" for name in names)
    if (not names or result.returncode or passed != expected or summaries != counts
            or receipts != clocks):
        raise ValueError(f"Guide replay {minute} failed (exit {result.returncode}) "
                         f"passed={passed}, summaries={summaries}, clocks={receipts}, expected={names}")


def executable(manifest):
    if manifest:
        path = Path(json.loads(manifest.read_text())["app"])
    else:
        build = subprocess.run(
            ["cargo", "test", "--locked", "--offline", "-p", "iptv-app", "--features",
             "mixed-pilot", "--test", "app", "--no-run", "--message-format=json-render-diagnostics"],
            cwd=ROOT, stdout=subprocess.PIPE, text=True, check=True, timeout=1800)
        artifacts = (json.loads(line) for line in build.stdout.splitlines())
        path, = (Path(a["executable"]) for a in artifacts if a.get("executable")
                 and a["target"]["name"] == "app" and "test" in a["target"]["kind"])
    if not path.is_absolute() or not path.is_file() or not os.access(path, os.X_OK):
        raise ValueError(f"invalid app harness {path}")
    return path


def run(binary, names, home, minute=None):
    env = {k: v for k, v in os.environ.items() if k in (
        "PATH", "LD_LIBRARY_PATH", "DYLD_LIBRARY_PATH", "IPTV_RS_MPV_LIB_DIR", "SYSTEMROOT")}
    env.update(HOME=str(home), XDG_CACHE_HOME=str(home / "cache"),
               XDG_DATA_HOME=str(home / "data"), XDG_CONFIG_HOME=str(home / "config"))
    args = [str(binary), "--exact", "--test-threads=5", "--color=never", *sorted(names)]
    if minute is not None:
        args.append("--nocapture")
        env.update(LD_PRELOAD=str(home / "clock.so"), IPTV_TEST_GUIDE_MINUTE=f"{minute:02d}")
    result = subprocess.run(args, cwd=ROOT / "crates/iptv-app", env=env,
                            capture_output=True, text=True, timeout=120)
    try:
        verify(result, names, minute)
    except ValueError:
        print(result.stdout, result.stderr, file=sys.stderr)
        raise
    print(f"Guide {minute if minute is not None else 'ordinary'} passed {len(names)}", flush=True)


def qualify(binary, names):
    sports = {n for n in names if n.startswith("sports_watch::")}
    with tempfile.TemporaryDirectory() as tmp:
        home = Path(tmp)
        if names - sports:
            run(binary, names - sports, home)
        if not sports:
            return
        if sys.platform != "linux":
            print("Clock matrix requires Linux CI. Running ordinary Sports checks locally.")
            run(binary, sports, home)
            return
        subprocess.run(["cc", "-std=c11", "-O2", "-Wall", "-Wextra", "-Werror", "-shared",
                        "-fPIC", "-o", str(home / "clock.so"), "tools/ci/guide_clock.c"],
                       cwd=ROOT, check=True, timeout=60)
        for minute in MINUTES:
            run(binary, sports, home, minute)


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT, timeout=30).decode().strip("\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", required=True)
    parser.add_argument("--head", default="HEAD")
    parser.add_argument("--harness-manifest", type=Path)
    args = parser.parse_args()
    head = git("rev-parse", "--verify", args.head + "^{commit}")
    if head != git("rev-parse", "HEAD"):
        raise ValueError("check out the requested head first")
    base = git("rev-parse", "--verify", args.base + "^{commit}")
    paths = git("diff", "--no-renames", "--name-only", "-z", base, head).split("\0")
    names = cases(paths)
    print("Guide regression selection", *sorted(names), sep="\n", flush=True)
    if names:
        qualify(executable(args.harness_manifest), names)


if __name__ == "__main__":
    main()
