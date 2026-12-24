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
VERDICTS = {"qualified", "partial", "inherited", "unproven"}


def require(condition, message):
    if not condition:
        raise ValueError(message)


def unique(pairs):
    obj = dict(pairs)
    require(len(obj) == len(pairs), "duplicate JSON key")
    return obj


def reject_constant(token):
    raise ValueError(f"non-standard JSON constant {token}")


def parse_json(raw):
    return json.loads(raw, object_pairs_hook=unique, parse_constant=reject_constant)


def read(path):
    return parse_json(path.read_bytes())


def same_json(left, right):
    if type(left) is not type(right):
        return False
    if isinstance(left, dict):
        return left.keys() == right.keys() and all(same_json(left[k], right[k]) for k in left)
    if isinstance(left, list):
        return len(left) == len(right) and all(same_json(a, b) for a, b in zip(left, right))
    return left == right


def run(*command, cwd=ROOT, merge_stderr=True):
    stderr = subprocess.STDOUT if merge_stderr else subprocess.PIPE
    result = subprocess.run(command, cwd=cwd, stdout=subprocess.PIPE, stderr=stderr,
                            text=True, timeout=180)
    if result.returncode:
        if result.stdout:
            print(result.stdout, file=sys.stderr)
        if result.stderr:
            print(result.stderr, file=sys.stderr)
        result.check_returncode()
    return result.stdout


def clean(revision, root=ROOT):
    require(run("git", "rev-parse", "HEAD", cwd=root).strip() == revision, "expected full current HEAD")
    require(not run("git", "--no-optional-locks", "status", "--porcelain", "--untracked-files=all", cwd=root), "dirty checkout")


def local():
    for test in (Path(__file__).with_name("test_check.py"), Path(__file__).with_name("test_summary.py"),
                 DEV / "test_gallery.py", JOURNEYS / "test_qualify.py", JOURNEYS / "test_host.py"):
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


# Each receipt is a trusted validator's normalized result. Never infer one
# platform or workload from another, even when they share the same build.
WAVES = {
    "w87": ("paired", "down up left right paired_timing wheel_down wheel_up cursor page tune_guard"),
    "w88": ("input", "wheel_owner continuity"),
    "w89": ("paging", "edge_paging focus cancellation"),
    "w90": ("soak", "memory work clear_commands"),
    "w91": ("tablet", "physical_device switching cursor latency tune_guard"),
    "w92": ("tv", "physical_device first_key hold back cursor tune_guard"),
    "w93": ("pointer", "drag reveal targeting cancellation"),
    "w94": ("journeys", "matrix live03 playback movies search"),
    "w95": ("distribution", "catalog packages provenance updates"),
    "w96": ("transfer", "pairing consent pins"),
    "w97": ("gallery", "preview confirmation rollback uninstall"),
    "w98": ("pressroom", "opt_in escape host_actions"),
    "w99": ("sports", "reentry expiry invalidation"),
}


def receipt(directory, wave, identity):
    kind, checks = WAVES[wave]
    path = directory / f"{wave}.json"
    if not path.exists():
        return {"kind": kind, "status": "missing"}
    require(path.is_file(), "invalid receipt file")
    raw = path.read_bytes()
    data = parse_json(raw)
    expected = dict(identity, schema="w100-v1", wave=wave, kind=kind)
    require(isinstance(data, dict), "invalid receipt")
    for key, value in expected.items():
        require(same_json(data.get(key), value), f"wrong {key}")
    extra = {"w87": {"wheel"}, "w90": {"cycles"}}.get(wave, set())
    require(data.keys() == expected.keys() | {"checks", "log_sha256"} | extra, "wrong receipt fields")
    log = directory / f"{wave}.log"
    require(log.is_file() and log.stat().st_size > 0, "missing or empty log")
    with log.open("rb") as stream:
        digest = hashlib.file_digest(stream, "sha256").hexdigest()
    require(digest == data["log_sha256"], "log digest mismatch")
    require(isinstance(data["checks"], dict), "invalid checks")
    failed = [key for key in checks.split() if data["checks"].get(key) is not True]
    require(not failed, "missing or failed checks: " + ", ".join(failed))
    require(data["checks"].keys() == set(checks.split()), "unexpected checks")
    row = dict(kind=kind, status="pass", log_sha256=digest, receipt_sha256=hashlib.sha256(raw).hexdigest())
    if wave == "w90":
        require(type(data["cycles"]) is int and data["cycles"] >= 1000, "short soak")
        row["cycles"] = data["cycles"]
    if wave == "w87":
        wheel = data["wheel"]
        require(isinstance(wheel, dict) and wheel.keys() == DESIGNS | {"default"}
                and all(mode in ("pixels", "cursor") for mode in wheel.values()), "unknown wheel motion")
        row["wheel"] = wheel
        if len(set(wheel.values())) > 1:
            row.update(status="blocked", wheel_comparison="incomparable")
        else:
            row["wheel_comparison"] = "same motion type"
    return row


def summary(directory, revision, fixture_revision):
    require(re.fullmatch("[0-9a-f]{40}", revision), "expected full app commit")
    require(re.fullmatch("[0-9a-f]{40}", fixture_revision), "expected full fixture commit")
    identity = dict(app_revision=revision, fixture_revision=fixture_revision, plugins=pins())
    rows = {}
    for wave, (kind, _) in WAVES.items():
        try:
            rows[wave] = receipt(directory, wave, identity)
        except (OSError, ValueError, RecursionError) as error:
            reason = str(error) if type(error) is ValueError else "unreadable evidence"
            rows[wave] = dict(kind=kind, status="blocked", reason=reason)
    uses = Counter(row["log_sha256"] for row in rows.values() if "log_sha256" in row)
    for row in rows.values():
        if uses[row.get("log_sha256")] > 1:
            row.update(status="blocked", reason="log reused across waves")
    return dict(identity, schema="w100-summary-v1", waves=rows,
                complete=all(row["status"] == "pass" for row in rows.values()))


def performance(data, build):
    require(data["schema"] == "w71-v1" and data["app_head"] == build["revision"], "stale performance")
    for key in ("probe_sha256", "bundle_sha256"):
        require(isinstance(data[key], str) and data[key] == build[key]
                and re.fullmatch("[0-9a-f]{64}", data[key]), f"wrong {key}")
    require(data["plugins"] == pins(), "performance gallery pins")
    require(type(data["rounds"]) is int and data["rounds"] >= 3, "insufficient rounds")
    require(data["wheel_motion_ok"] is True, "wheel dispatch without row motion")
    require(data["cursor_ok"] is True and data["strict_page"] is True
            and type(data["guard_ms"]) is int and data["guard_ms"] == 600
            and type(data["tune_delta"]) is int and data["tune_delta"] == 0, "navigation or tune guard")
    metrics = data["metrics"]
    require(metrics.keys() == DESIGNS | {"default"}, "performance routes")
    for route in ("default", "cinema", "uhf"):
        actions = metrics[route]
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
                require(type(reported) in (int, float) and math.isfinite(reported)
                        and math.isclose(reported, ratio) and ratio <= 1.2 and reported <= 1.2,
                        f"{label} {key} ratio {ratio}")
            require(row["p50_ns"] <= row["p95_ns"], f"{label} inverted percentiles")


def journeys(data, build):
    require(data["revision"] == build["revision"], "stale journeys")
    inputs = data["inputs"]
    require(isinstance(inputs["testApp"], str) and re.fullmatch("[0-9a-f]{64}", inputs["testApp"])
            and isinstance(inputs["bundle"], str) and re.fullmatch("[0-9a-f]{64}", inputs["bundle"])
            and inputs["testApp"] == build["app"]["sha256"] and inputs["bundle"] == build["bundle_sha256"],
            "journey executable or bundle mismatch")
    require({name: item["sha256"] for name, item in inputs["designs"].items()} == pins(), "journey pins")
    results = data["results"]
    require(results.keys() == DESIGNS | {"stock"}, "journey designs")
    for name, ranks in results.items():
        tally = Counter(rank["verdict"] for rank in ranks.values())
        print(name, dict(tally))
        require(len(ranks) == 20 and set(tally) <= VERDICTS, f"{name} incomplete or failed journeys")
        require(any(check["status"] == "pass" and any(
            item["layer"] == "app" and item["design"] == name and item["status"] == "pass"
            and (name == "stock" or (isinstance(item["drew"], list) and "guide" in item["drew"]))
            for item in check["evidence"])
            for check in ranks["LIVE03"]["checks"]), f"{name} missing LIVE03 app smoke")


def architecture(build, root=ROOT):
    for target, suites in (("runtime", ("shell_boundary",)), ("app", ("architecture", "catalog_lint"))):
        binary = Path(build[target]["path"])
        require(binary.is_absolute(), "use absolute harness paths")
        with binary.open("rb") as stream:
            require(hashlib.file_digest(stream, "sha256").hexdigest() == build[target]["sha256"],
                    f"stale {target} harness")
        output = run(binary, "--format=pretty", "--color=never", *(s + "::" for s in suites), cwd=root)
        with binary.open("rb") as stream:
            require(hashlib.file_digest(stream, "sha256").hexdigest() == build[target]["sha256"],
                    f"{target} harness changed during run")
        require(re.search(r"^test result: ok\. [1-9]\d* passed; 0 failed; 0 ignored;", output, re.M), f"{target} summary")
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
    journey_bytes = args.journeys.read_bytes()
    matrix = parse_json(journey_bytes)
    run(sys.executable, "-B", JOURNEYS / "qualify.py", "--validate-results", args.journeys,
        "--revision", args.revision)
    require(args.journeys.read_bytes() == journey_bytes, "journey results changed during validation")
    journeys(matrix, build)
    result_path = args.performance / "result.json"
    result_bytes = result_path.read_bytes()
    result = parse_json(result_bytes)
    raw = run(sys.executable, "-B", args.validator, "validate", args.performance,
              "--head", args.revision, "--qualify", cwd=args.validator.parent, merge_stderr=False)
    require(result_path.read_bytes() == result_bytes, "performance summary changed during validation")
    recomputed = parse_json(raw)
    require(same_json(recomputed, result), "performance summary differs from raw logs")
    performance(result, build)
    clean(args.revision)
    print("Regression gates passed at", args.revision, "Wheel equivalence unverified.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--local-only", action="store_true")
    parser.add_argument("--architecture-only", action="store_true")
    parser.add_argument("--revision")
    parser.add_argument("--summary", type=Path, metavar="DIR")
    parser.add_argument("--fixture-revision")
    for flag in ("journeys", "performance", "validator", "harnesses"):
        parser.add_argument("--" + flag, type=lambda path: Path(path).absolute())
    args = parser.parse_args()
    if args.local_only and any(value for key, value in vars(args).items() if key != "local_only"):
        parser.error("--local-only cannot consume qualification evidence")
    if args.summary or args.fixture_revision is not None:
        if (not args.summary or not args.revision or not args.fixture_revision or args.architecture_only
                or args.harnesses or args.journeys or args.performance or args.validator):
            parser.error("--summary requires only DIR, --revision and --fixture-revision")
    elif args.architecture_only:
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
        elif args.summary:
            clean(args.revision)
            report = summary(args.summary, args.revision, args.fixture_revision)
            clean(args.revision)
            print(json.dumps(report, sort_keys=True, indent=2))
            if not report["complete"]:
                sys.exit(1)
        else:
            qualify(args)
    except (OSError, ValueError, KeyError, TypeError, AttributeError, ArithmeticError, subprocess.SubprocessError) as error:
        sys.exit(f"Qualification refused: {error}")


if __name__ == "__main__":
    main()
