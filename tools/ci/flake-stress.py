#!/usr/bin/env python3
"""Measure the flake rate: run the same build's test suites N times, optionally under CPU load.

Each suite is a command (a `cargo test ...` line, or a test binary). Every run's
full log is kept. Every failure becomes one row of results.jsonl, and
summary.md counts failures per test (k of N runs), per likely cause and per
binary. Flaky failures are data: the exit code is 0 unless the harness itself
broke (a command that did not run, a build that failed, a suite that ran no
test).

    tools/ci/flake-stress.py --runs 3 --load 1 --out flake-out \\
        --wrapper /path/to/cargo-slot \\
        --prepare 'cargo test --locked -p iptv-net --no-run' \\
        --suite 'net=cargo test --locked -p iptv-net -- --format=pretty'

`--wrapper` replaces a leading `cargo` (so `cargo-slot` can be used locally).
The script never sets IPTV_TEST_WAIT_SCALE: it records whether the environment
had it, because that crutch hides the flakes this measures.
"""
import argparse
import atexit
import collections
import json
import os
import re
import shlex
import signal
import subprocess
import sys
import time
from pathlib import Path

# The docs/test-stability.md category a failure message makes clear, else "unknown".
CAUSES = (
    ("3: manual clock vs async worker",
     re.compile(r"(?:clock=manual|app_time_moved)(?s:.*)(?:never happened|timed out)|(?:never happened|timed out)(?s:.*)(?:clock=manual|app_time_moved)")),
    ("1: action before its target mounted and settled",
     re.compile(r"no (?:pressable |long-pressable )?view matches")),
    ("8: port or scheduler race in a mock",
     re.compile(r"Address already in use|AddrInUse|os error 98|os error 10048")),
    ("10: OS resource teardown",
     re.compile(r"Directory not empty|Text file busy|os error 39|os error 26|used by another process|Access is denied")),
    ("9: recording fixture size or volume",
     re.compile(r"No space left on device|os error 28")),
)
STALL_GAP = re.compile(r"max scheduling gap (\d+) ms")
STALL_LIMIT_MS = 1000
WAIT_FAILURE = re.compile(r"never happened|timed out|did not (?:appear|settle)")
PANIC = re.compile(r"thread '(?P<thread>.*?)'(?: \(\d+\))? panicked at (?P<file>[^:\n]+):(?P<line>\d+)(?::\d+)?:?\s*$")
RUNNING = re.compile(r"^\s*(?:Running|Doc-tests)\s+(?P<what>.*)$")
TEST_FAILED = re.compile(r"^test (?P<name>.+?) \.\.\. FAILED\s*$")
SECTION = re.compile(r"^---- (?P<name>.+?) stdout ----\s*$")
RESULT = re.compile(r"^test result: (?P<status>\w+)\. (?P<passed>\d+) passed; (?P<failed>\d+) failed; "
                    r"(?P<ignored>\d+) ignored; \d+ measured; (?P<filtered>\d+) filtered out")
SUFFIX = re.compile(r"\[in flight: (?P<in_flight>.*?); previous step: (?P<previous>.*?)\]")
PREVIOUS = re.compile(r"^(?P<action>\S+) ended (?P<exit>\S+) \((?P<basis>.+)\)$")
CRASH = re.compile(r"process didn't exit successfully: `(?P<what>.*?)` \((?P<how>.*?)\)")


def binary_label(what):
    """`tests/app/main.rs (target/debug/deps/app-0f3a)` -> `app`; `unittests src/lib.rs (.../iptv_net-9c)` -> `iptv_net`."""
    inside = re.search(r"\(([^)]*)\)\s*$", what)
    if inside:
        stem = Path(inside.group(1)).name
        return re.sub(r"-[0-9a-f]{8,}$", "", stem)
    return what.strip().split()[-1] if what.strip() else "unknown"


def parse_suffix(message):
    """Lane I's `[in flight: ...; previous step: ...]`, from the last one in `message`, else all None."""
    found = list(SUFFIX.finditer(message))
    if not found:
        return {"in_flight": None, "previous_step": None, "previous_action": None,
                "previous_exit": None, "previous_basis": None}
    last = found[-1]
    previous = last.group("previous").strip()
    parts = PREVIOUS.match(previous)
    return {"in_flight": last.group("in_flight").strip(), "previous_step": previous,
            "previous_action": parts.group("action") if parts else None,
            "previous_exit": parts.group("exit") if parts else None,
            "previous_basis": parts.group("basis") if parts else None}


def first_panic(lines):
    """The first panic in a failure section: (file:line, message), or ("", "").

    A scenario that failed in its own process prints the child's output into the
    parent's section, so the first panic is the original one.
    """
    for index, line in enumerate(lines):
        found = PANIC.search(line)
        if not found:
            continue
        message = []
        for text in lines[index + 1:]:
            if text.startswith("note: run with") or text.startswith("stack backtrace:"):
                break
            if SECTION.match(text) or RESULT.match(text):
                break
            message.append(text)
        while message and not message[-1].strip():
            message.pop()
        return f"{found.group('file')}:{found.group('line')}", "\n".join(message)[:2000]
    return "", ""


def guess_cause(message, section):
    for label, pattern in CAUSES:
        if pattern.search(message):
            return label
    gap = max((int(g) for g in STALL_GAP.findall(section)), default=0)
    if gap >= STALL_LIMIT_MS and WAIT_FAILURE.search(message):
        return "6: runner stall during a timed wait"
    return "unknown"


def parse_log(text):
    """(failures, results) of one run's log.

    failures: dicts with binary, test, location, message, child, child_summary,
    line (the log line of its failure section or its FAILED line), and the
    lane I fields. results: one dict per `test result:` line (passed, failed, ...),
    plus `ran` (tests the log shows running).
    """
    lines = text.split("\n")
    blocks = []  # (binary, first line index, [lines])
    for index, line in enumerate(lines):
        running = RUNNING.match(line)
        if running:
            blocks.append([binary_label(running.group("what")), index, []])
        if blocks:
            blocks[-1][2].append(line)
    failures, results = [], []
    for binary, start, block in blocks:
        names = []
        for line in block:
            failed = TEST_FAILED.match(line)
            if failed and failed.group("name") not in names:
                names.append(failed.group("name"))
            result = RESULT.match(line)
            if result:
                results.append({"binary": binary, **{k: v if k == "status" else int(v)
                                                      for k, v in result.groupdict().items()}})
        # The first header of each failed test is the outer one: a child
        # process's output printed inside it repeats the same header.
        firsts = {}
        for offset, line in enumerate(block):
            header = SECTION.match(line)
            if header and header.group("name") in names and header.group("name") not in firsts:
                firsts[header.group("name")] = offset
        order = sorted(firsts.items(), key=lambda item: item[1])
        for position, (name, offset) in enumerate(order):
            if position + 1 < len(order):
                end = order[position + 1][1]
            else:
                end = len(block)
                tail = [i for i in range(offset, len(block)) if block[i].strip() == "failures:"]
                if tail:
                    end = tail[-1]
            section = block[offset + 1:end]
            location, message = first_panic(section)
            joined = "\n".join(section)
            summary = re.search(r"test result: FAILED\. 0 passed; 1 failed; \d+ ignored; \d+ measured; \d+ filtered out", joined)
            failures.append({
                "binary": binary, "test": name, "location": location, "message": message,
                "child": "failed in its own process" in joined,
                "child_summary": summary.group(0) if summary else None,
                "line": start + offset + 1,
                "cause": guess_cause(message or joined[-2000:], joined),
                **parse_suffix(message or joined),
            })
        for name in names:
            if name not in firsts:
                at = next(i for i, line in enumerate(block) if TEST_FAILED.match(line) and TEST_FAILED.match(line).group("name") == name)
                failures.append({"binary": binary, "test": name, "location": "", "message": "",
                                 "child": False, "child_summary": None, "line": start + at + 1,
                                 "cause": "unknown", **parse_suffix("")})
        for line in block:
            crash = CRASH.search(line)
            if crash:
                failures.append({"binary": binary, "test": f"({binary} process crashed)", "location": "",
                                 "message": crash.group(0), "child": False, "child_summary": None,
                                 "line": start + block.index(line) + 1, "cause": "unknown", **parse_suffix("")})
    return failures, results


def summarize(rows, runs_per_suite, meta):
    """The text of summary.md. `rows` are results.jsonl rows; `runs_per_suite` maps suite -> N."""
    out = ["# Flake stress", ""]
    out.append(f"- commit: `{meta.get('commit', 'unknown')}`{' (dirty tree)' if meta.get('dirty') else ''}")
    out.append(f"- runs: {', '.join(f'{suite} x{n}' for suite, n in sorted(runs_per_suite.items())) or 'none'}")
    out.append(f"- load: {meta.get('load', 0)} busy loop(s) per core ({meta.get('load_processes', 0)} processes)")
    out.append(f"- IPTV_TEST_WAIT_SCALE in the environment: `{meta.get('env_wait_scale')}` (the script never sets it)")
    out.append(f"- IPTV_TEST_QUERY_DEADLINE in the environment: `{meta.get('env_query_deadline')}`")
    if meta.get("errors"):
        out.append(f"- harness errors: {len(meta['errors'])}")
        out.extend(f"  - {error}" for error in meta["errors"])
    failing = {(row["suite"], row["binary"], row["test"]) for row in rows}
    out.append(f"- failing tests: {len(failing)}; failure rows: {len(rows)}")
    out.append("")
    per_test = collections.defaultdict(set)
    for row in rows:
        per_test[(row["suite"], row["binary"], row["test"])].add(row["run"])
    out.append("## Failures per test")
    out.append("")
    if per_test:
        out += ["| Test | Binary | Failed | Rate | Causes |", "| --- | --- | --- | --- | --- |"]
        order = sorted(per_test.items(), key=lambda item: (-len(item[1]), item[0][2]))
        for (suite, binary, test), failed_runs in order:
            n = runs_per_suite.get(suite, 0)
            causes = sorted({row["cause"] for row in rows if (row["suite"], row["binary"], row["test"]) == (suite, binary, test)})
            note = " (every run: not a flake)" if n and len(failed_runs) == n else ""
            out.append(f"| `{test}` | {binary} | {len(failed_runs)} of {n} | {len(failed_runs) / n:.0%}{note} | {'; '.join(causes)} |"
                       if n else f"| `{test}` | {binary} | {len(failed_runs)} of ? | ? | {'; '.join(causes)} |")
    else:
        out.append("No test failed.")
    out += ["", "## Failures per cause", ""]
    per_cause = collections.defaultdict(list)
    for row in rows:
        per_cause[row["cause"]].append(row)
    if per_cause:
        out += ["| Cause | Failure rows | Distinct tests |", "| --- | --- | --- |"]
        for cause, group in sorted(per_cause.items(), key=lambda item: (-len(item[1]), item[0])):
            out.append(f"| {cause} | {len(group)} | {len({(r['suite'], r['binary'], r['test']) for r in group})} |")
    else:
        out.append("None.")
    out += ["", "## Failures per binary", ""]
    per_binary = collections.defaultdict(list)
    for row in rows:
        per_binary[(row["suite"], row["binary"])].append(row)
    if per_binary:
        out += ["| Suite | Binary | Failure rows | Distinct tests | Runs with a failure |", "| --- | --- | --- | --- | --- |"]
        for (suite, binary), group in sorted(per_binary.items(), key=lambda item: (-len(item[1]), item[0])):
            out.append(f"| {suite} | {binary} | {len(group)} | {len({r['test'] for r in group})} | "
                       f"{len({r['run'] for r in group})} of {runs_per_suite.get(suite, '?')} |")
    else:
        out.append("None.")
    held = [row for row in rows if row.get("in_flight") not in (None, "none", "ledger off")]
    suffixed = [row for row in rows if row.get("in_flight") is not None]
    out += ["", "## Failure context (lane I)", ""]
    out.append(f"{len(suffixed)} of {len(rows)} failure rows carry the in-flight suffix; {len(held)} of them had work in flight.")
    out.append("")
    return "\n".join(out)


def command_argv(command, wrapper):
    argv = shlex.split(command)
    if wrapper and argv and argv[0] == "cargo":
        argv = shlex.split(wrapper) + argv[1:]
    return argv


class Load:
    """Busy processes the script started; always killed, also on Ctrl-C and on error."""

    def __init__(self, per_core):
        self.processes = []
        self.per_core = per_core

    def start(self):
        count = int(self.per_core * (os.cpu_count() or 1))
        for _ in range(count):
            self.processes.append(subprocess.Popen([sys.executable, "-c", "while True: pass"],
                                                   preexec_fn=die_with_parent if sys.platform.startswith("linux") else None))
        atexit.register(self.stop)
        return count

    def stop(self):
        for process in self.processes:
            if process.poll() is None:
                process.kill()
        for process in self.processes:
            try:
                process.wait(timeout=10)
            except subprocess.TimeoutExpired:
                pass
        self.processes = []


def die_with_parent():
    """On Linux, make a busy process die with the script even when the script is killed."""
    try:
        import ctypes
        ctypes.CDLL("libc.so.6").prctl(1, signal.SIGKILL)  # PR_SET_PDEATHSIG
    except OSError:
        pass


def child_environment():
    """The environment unchanged, except that macOS gets back the mpv runtime a protected shell stripped."""
    env = dict(os.environ)
    if sys.platform == "darwin" and (directory := env.get("IPTV_RS_MPV_LIB_DIR")):
        env["DYLD_LIBRARY_PATH"] = directory
    return env


def run_command(argv, log_path, timeout):
    """Run `argv` with its output in `log_path`. Returns (exit code or None on timeout/start failure, note)."""
    with open(log_path, "wb") as log:
        try:
            process = subprocess.Popen(argv, stdout=log, stderr=subprocess.STDOUT, start_new_session=True,
                                       env=child_environment())
        except OSError as error:
            return None, f"cannot start {argv[0]}: {error}"
        try:
            return process.wait(timeout=timeout), ""
        except subprocess.TimeoutExpired:
            os.killpg(process.pid, signal.SIGKILL)
            process.wait()
            return None, f"timed out after {timeout} s"
        except BaseException:
            os.killpg(process.pid, signal.SIGKILL)
            process.wait()
            raise


def git(*args):
    try:
        return subprocess.run(["git", *args], capture_output=True, text=True, check=True).stdout.strip()
    except (OSError, subprocess.CalledProcessError):
        return ""


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--runs", type=int, default=3, help="N: times to run every suite")
    parser.add_argument("--load", type=float, default=0, help="busy loops per core (0: none)")
    parser.add_argument("--out", type=Path, default=Path("flake-stress"), help="directory for logs, results.jsonl, summary.md")
    parser.add_argument("--wrapper", default="", help="command that replaces a leading `cargo` (e.g. cargo-slot)")
    parser.add_argument("--prepare", action="append", default=[], metavar="COMMAND",
                        help="build step run once before the runs (e.g. `cargo test ... --no-run`)")
    parser.add_argument("--suite", action="append", default=[], metavar="NAME=COMMAND",
                        help="a suite: a cargo test command or a test binary; repeatable")
    parser.add_argument("--timeout", type=int, default=None, help="seconds per run of a suite")
    parser.add_argument("--fail-on-failure", action="store_true", help="exit 1 when any test failed (off: failures are data)")
    args = parser.parse_args(argv)
    suites = []
    for item in args.suite:
        name, separator, command = item.partition("=")
        if not separator or not name or not command:
            parser.error(f"--suite wants NAME=COMMAND, not {item!r}")
        suites.append((name, command))
    if not suites or args.runs < 1:
        parser.error("give at least one --suite and --runs >= 1")
    args.out.mkdir(parents=True, exist_ok=True)
    (args.out / "logs").mkdir(exist_ok=True)
    meta = {"commit": git("rev-parse", "HEAD") or "unknown", "dirty": bool(git("status", "--porcelain")),
            "runs": args.runs, "load": args.load, "load_processes": 0,
            "suites": {name: command for name, command in suites},
            "env_wait_scale": os.environ.get("IPTV_TEST_WAIT_SCALE"),
            "env_query_deadline": os.environ.get("IPTV_TEST_QUERY_DEADLINE"),
            "started": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()), "errors": []}
    rows, runs_per_suite = [], {}
    load = Load(args.load) if args.load > 0 else None
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(143))
    try:
        for index, command in enumerate(args.prepare, 1):
            code, note = run_command(command_argv(command, args.wrapper), args.out / "logs" / f"prepare{index}.log", None)
            if code != 0:
                meta["errors"].append(f"prepare step {index} failed ({note or f'exit {code}'}): {command}")
        if not meta["errors"]:
            if load:
                meta["load_processes"] = load.start()
            for run in range(1, args.runs + 1):
                for name, command in suites:
                    log = args.out / "logs" / f"{name}-run{run}.log"
                    started = time.monotonic()
                    code, note = run_command(command_argv(command, args.wrapper), log, args.timeout)
                    text = log.read_text(encoding="utf-8", errors="replace")
                    failures, results = parse_log(text)
                    runs_per_suite[name] = runs_per_suite.get(name, 0) + 1
                    ran = sum(result["passed"] + result["failed"] for result in results)
                    if code is None:
                        meta["errors"].append(f"{name} run {run}: {note}")
                    elif not results:
                        meta["errors"].append(f"{name} run {run}: no `test result:` line (exit {code}); the build or the command broke")
                    elif ran == 0:
                        meta["errors"].append(f"{name} run {run}: no test ran")
                    elif code != 0 and not failures:
                        meta["errors"].append(f"{name} run {run}: exit {code} but no failing test found in the log")
                    for failure in failures:
                        rows.append({"run": run, "suite": name, **failure, "log": str(log.relative_to(args.out)),
                                     "wait_scale_in_env": meta["env_wait_scale"]})
                    print(f"{name} run {run}/{args.runs}: exit {code}, {ran} tests, {len(failures)} failed, "
                          f"{time.monotonic() - started:.0f} s", flush=True)
    finally:
        if load:
            load.stop()
    meta["finished"] = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
    meta["runs_per_suite"] = runs_per_suite
    (args.out / "meta.json").write_text(json.dumps(meta, indent=2) + "\n", encoding="utf-8")
    (args.out / "results.jsonl").write_text("".join(json.dumps(row) + "\n" for row in rows), encoding="utf-8")
    summary = summarize(rows, runs_per_suite, meta)
    (args.out / "summary.md").write_text(summary + "\n", encoding="utf-8")
    print(summary)
    if meta["errors"]:
        print("flake-stress: the harness itself broke (see summary)", file=sys.stderr)
        return 2
    return 1 if rows and args.fail_on_failure else 0


if __name__ == "__main__":
    sys.exit(main())
