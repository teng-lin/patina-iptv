"""Offline guide regression gates. Invoke through run.sh with trusted local test binaries."""
import argparse
from collections import Counter
import hashlib
import json
import math
from pathlib import Path
import re
import subprocess
import sys

DEV = Path(__file__).resolve().parents[1]
ROOT = DEV.parents[2]
JOURNEYS = DEV.parent / "journeys"
DESIGNS = {"cinema", "uhf"}
ACTIONS = {"down", "up", "wheel_down", "wheel_up"}


def require(condition, message):
    if not condition:
        raise ValueError(message)


def unique(pairs):
    obj = dict(pairs)
    require(len(obj) == len(pairs), "duplicate JSON key")
    return obj


def read(path):
    return json.loads(path.read_bytes(), object_pairs_hook=unique)


def run(*command, cwd=ROOT):
    result = subprocess.run(command, cwd=cwd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                            text=True, timeout=180)
    if result.returncode:
        print(result.stdout, file=sys.stderr)
        result.check_returncode()
    return result.stdout


def clean(revision, root=ROOT):
    require(run("git", "rev-parse", "HEAD", cwd=root).strip() == revision, "expected full current HEAD")
    require(not run("git", "--no-optional-locks", "status", "--porcelain", "--untracked-files=all", cwd=root), "dirty checkout")


def local():
    for test in (Path(__file__).with_name("test_check.py"), DEV / "test_gallery.py", JOURNEYS / "test_qualify.py", JOURNEYS / "test_host.py"):
        output = run(sys.executable, "-B", test)
        require(re.search(r"Ran [1-9]\d* tests? in .*\s+OK$", output, re.M), f"incomplete tests in {test}")
    output = run("bash", DEV / "gallery-tests/check.sh")
    summaries = re.findall(r"(\d+) tests?: (\d+) passed, 0 failed", output)
    require(len(summaries) >= 2 and all(int(n) > 0 and n == passed for n, passed in summaries),
            "missing gallery interaction or layout tests")
    print(run(sys.executable, "-B", JOURNEYS / "qualify.py", "--check").strip())
    print("Gallery and journey fixture checks passed")


def pins():
    entries = read(DEV / "gallery.json")["plugins"]
    selected = [item for item in entries if item["id"] in {"lab.cinema", "lab.uhf"}]
    hashes = {item["id"][4:]: item["sha256"] for item in selected}
    require(len(selected) == 2 and hashes.keys() == DESIGNS, "missing or duplicate gallery design")
    return hashes


def performance(data, build):
    require(data["schema"] == "w71-v1" and data["app_head"] == build["revision"], "stale performance")
    for key in ("probe_sha256", "bundle_sha256"):
        require(data[key] == build[key] and re.fullmatch("[0-9a-f]{64}", data[key]), f"wrong {key}")
    require(data["plugins"] == pins(), "performance gallery pins")
    require(type(data["rounds"]) is int and data["rounds"] >= 3, "insufficient rounds")
    require(data["wheel_motion_ok"] is True, "wheel dispatch without row motion")
    require(data["cursor_ok"] is True and data["strict_page"] is True and data["guard_ms"] == 600
            and type(data["tune_delta"]) is int and data["tune_delta"] == 0, "navigation or tune guard")
    metrics = data["metrics"]
    require(metrics.keys() == DESIGNS | {"default"}, "performance routes")
    for route, actions in metrics.items():
        require(actions.keys() == ACTIONS, f"{route} actions")
        for action, row in actions.items():
            label = f"{route} {action}"
            require(type(row["n"]) is int and row["n"] == 24 * data["rounds"]
                    and row["n"] == metrics["default"][action]["n"], f"{label} sample count")
            for key in ("mounts", "creates", "prepares", "layouts", "retained_slots"):
                require(type(row[key]) is int and row[key] >= 0, f"{label} {key}")
            for percentile in ("p50", "p95"):
                key = percentile + "_ns"
                value = row[key]
                require(type(value) in (int, float) and math.isfinite(value) and value > 0, f"{label} {key}")
                ratio = value / metrics["default"][action][key]
                reported = row["relative_" + percentile]
                require(type(reported) in (int, float) and math.isclose(reported, ratio)
                        and ratio <= 1.2, f"{label} {key} ratio {ratio}")
            require(row["p50_ns"] <= row["p95_ns"], f"{label} inverted percentiles")


def journeys(data, build):
    require(data["revision"] == build["revision"], "stale journeys")
    inputs = data["inputs"]
    require(inputs["testApp"] == build["app"]["sha256"] and inputs["bundle"] == build["bundle_sha256"],
            "journey executable or bundle mismatch")
    require({name: item["sha256"] for name, item in inputs["designs"].items()} == pins(), "journey pins")
    results = data["results"]
    require(results.keys() == DESIGNS | {"stock"}, "journey designs")
    for name, ranks in results.items():
        tally = Counter(rank["verdict"] for rank in ranks.values())
        print(name, dict(tally))
        require(len(ranks) == 20 and not tally["failed"], f"{name} incomplete or failed journeys")
        require(any(check["status"] == "pass" and any(
            item["layer"] == "app" and item["design"] == name and item["status"] == "pass"
            and (name == "stock" or "guide" in item["drew"]) for item in check["evidence"])
            for check in ranks["LIVE03"]["checks"]), f"{name} missing LIVE03 app smoke")


def architecture(build, root=ROOT):
    for target, suites in (("runtime", ("shell_boundary",)), ("app", ("architecture", "catalog_lint"))):
        binary = Path(build[target]["path"])
        require(binary.is_absolute(), "use absolute harness paths")
        with binary.open("rb") as stream:
            require(hashlib.file_digest(stream, "sha256").hexdigest() == build[target]["sha256"],
                    f"stale {target} harness")
        output = run(binary, "--format=pretty", "--color=never", *(s + "::" for s in suites), cwd=root)
        require(re.search(r"^test result: ok\. [1-9]\d* passed; 0 failed;", output, re.M), f"{target} summary")
        for suite in suites:
            require(re.search(rf"^test {suite}::\S+ \.\.\. ok$", output, re.M), f"missing {suite}")
            print(suite, "passed")


def qualify(args):
    # A pre-integration architecture replay may use this script from a separate worktree.
    root = Path.cwd() if args.architecture_only else ROOT
    if args.architecture_only:
        require(Path(run("git", "rev-parse", "--show-toplevel", cwd=root).strip()) == root, "run from checkout root")
    clean(args.revision, root)
    build = read(args.harnesses)
    require(build["revision"] == args.revision and Path(build["root"]) == root, "wrong harness checkout")
    architecture(build, root)
    if args.architecture_only:
        clean(args.revision, root)
        print("Architecture checks only. No revision qualified.")
        return
    local()
    matrix = read(args.journeys)
    run(sys.executable, "-B", JOURNEYS / "qualify.py", "--validate-results", args.journeys,
        "--revision", args.revision)
    require(matrix == read(args.journeys), "journey results changed during validation")
    journeys(matrix, build)
    raw = run(sys.executable, "-B", args.validator, "validate", args.performance,
              "--head", args.revision, "--qualify", cwd=args.validator.parent)
    result = read(args.performance / "result.json")
    require(json.loads(raw, object_pairs_hook=unique) == result, "performance summary differs from raw logs")
    performance(result, build)
    clean(args.revision)
    print("Regression gates passed at", args.revision)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--local-only", action="store_true")
    parser.add_argument("--architecture-only", action="store_true")
    parser.add_argument("--revision")
    for flag in ("journeys", "performance", "validator", "harnesses"):
        parser.add_argument("--" + flag, type=lambda path: Path(path).absolute())
    args = parser.parse_args()
    if args.local_only and any(value for key, value in vars(args).items() if key != "local_only"):
        parser.error("--local-only cannot consume qualification evidence")
    if args.architecture_only:
        if not args.revision or not args.harnesses or args.journeys or args.performance or args.validator:
            parser.error("--architecture-only takes only revision and harnesses")
    elif not args.local_only and not all((args.revision, args.journeys, args.performance, args.validator, args.harnesses)):
        parser.error("full run needs revision, journeys, performance, validator and harnesses")
    try:
        require({line.split(":")[0].strip() for line in Path("/proc/net/dev").read_text().splitlines()[2:]}
                == {"lo"}, "run through run.sh offline")
        if args.local_only:
            local()
            print("Fixtures only. No revision qualified.")
        else:
            qualify(args)
    except (OSError, ValueError, KeyError, TypeError, AttributeError, ArithmeticError, subprocess.SubprocessError) as error:
        sys.exit(f"Qualification refused: {error}")


if __name__ == "__main__":
    main()
