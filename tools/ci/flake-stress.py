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

A job that is cut off (a CI `timeout-minutes`, Ctrl-C) still leaves its data:
results.jsonl grows one finished run at a time, meta.json and summary.md are
rewritten after every run, and SIGINT/SIGTERM write them a last time, marked
partial, after the running suite's whole tree is killed. `--budget` keeps two
hanging suites from using up the job before any summary exists.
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
    # Every wait failure prints `clock=manual, app_time_moved=...`: that is a
    # diagnostic, not a sign. A wait that timed out on a held app clock with an
    # app timer pending says so in its own note (iptv-test-headless
    # `format_frozen_clock_note`).
    ("3: manual clock vs async worker",
     re.compile(r"the app clock is paused and the next app timer is due")),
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
RUNNING = re.compile(r"^\s*(?P<kind>Running|Doc-tests)\s+(?P<what>.*)$")
LONG_RUNNING = re.compile(r"^test (?P<name>.+?) has been running for over \d+ seconds\s*$")
TEST_STARTED = re.compile(r"^test (?P<name>.+?) \.\.\. $")
TEST_DONE = re.compile(r"^test (?P<name>.+?) \.\.\. (?:ok|FAILED|ignored.*|bench:.*)\s*$")
TEST_FAILED = re.compile(r"^test (?P<name>.+?) \.\.\. FAILED\s*$")
SECTION = re.compile(r"^---- (?P<name>.+?) stdout ----\s*$")
RESULT = re.compile(r"^test result: (?P<status>\w+)\. (?P<passed>\d+) passed; (?P<failed>\d+) failed; "
                    r"(?P<ignored>\d+) ignored; \d+ measured; (?P<filtered>\d+) filtered out")
SUFFIX = re.compile(r"\[in flight: (?P<in_flight>.*?); previous step: (?P<previous>.*?)\]")
PREVIOUS = re.compile(r"^(?P<action>\S+) ended (?P<exit>\S+) \((?P<basis>.+)\)$")
CRASH = re.compile(r"process didn't exit successfully: `(?P<what>.*?)` \((?P<how>.*?)\)")
# What cargo reports the same way when the *build* fails: a compiler, a linker or a build script. That is a
# broken harness (no tests ran), not a test process that crashed.
BUILD_TOOL = re.compile(r"^(?:\S*/)?(?:rustc|cc|c\+\+|gcc|g\+\+|clang(?:\+\+)?|ld|lld|link|rust-lld|ar)(?:\.exe)?(?:\s|$)"
                        r"|/build/[^/\s]+/build-script-\S+")


def test_process_crash(text):
    """The crash cargo reports in `text` for a process that ran tests, else None (a failed build is not one)."""
    crash = CRASH.search(text)
    return crash if crash and not BUILD_TOOL.search(crash.group("what")) else None


def binary_id(what):
    """`tests/it/main.rs (target/debug/deps/it-9dbb5059)` -> `it-9dbb5059`: tells the `it` binaries of several crates apart."""
    inside = re.search(r"\(([^)]*)\)\s*$", what)
    return Path(inside.group(1)).name if inside else binary_label(what)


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


def direct_binary(command):
    """The test binary a suite runs directly (not through cargo), as (label, identity), else None."""
    argv = shlex.split(command)
    if not argv or argv[0] == "cargo":
        return None
    identity = Path(argv[0]).name
    return re.sub(r"-[0-9a-f]{8,}$", "", identity), identity


def split_blocks(lines, direct=None):
    """[label, identity, first line index, [lines]] per test binary the log shows running.

    A binary run directly (`direct`, from `direct_binary`) prints no `Running` header: its whole log is its block.
    """
    if direct and not any(RUNNING.match(line) for line in lines):
        return [[direct[0], direct[1], 0, list(lines)]]
    blocks = []
    for index, line in enumerate(lines):
        running = RUNNING.match(line)
        if running:
            what = running.group("what")
            if running.group("kind") == "Doc-tests":
                label = identity = f"doc-tests {what.strip()}"
            else:
                label, identity = binary_label(what), binary_id(what)
            blocks.append([label, identity, index, []])
        if blocks:
            blocks[-1][3].append(line)
    return blocks


def binaries_run(text, direct=None):
    """The identities of the test binaries a log shows running, in order."""
    return list(dict.fromkeys(block[1] for block in split_blocks(text.split("\n"), direct)))


def unfinished_tests(text, direct=None):
    """[(binary label, identity, test)] the log shows started or slow but never finished, for a run that hung."""
    blocks = split_blocks(text.split("\n"), direct)
    found = []
    for label, identity, _, block in blocks:
        done = {match.group("name") for match in map(TEST_DONE.match, block) if match}
        for line in block:
            match = LONG_RUNNING.match(line) or TEST_STARTED.match(line)
            if match and match.group("name") not in done and (label, identity, match.group("name")) not in found:
                found.append((label, identity, match.group("name")))
    return found


def parse_log(text, direct=None):
    """(failures, results) of one run's log.

    failures: dicts with binary, test, location, message, child, child_summary,
    line (the log line of its failure section or its FAILED line), and the
    lane I fields. results: one dict per `test result:` line (passed, failed, ...),
    plus `ran` (tests the log shows running).
    """
    lines = text.split("\n")
    blocks = split_blocks(lines, direct)
    failures, results = [], []
    for binary, identity, start, block in blocks:
        names = []
        for line in block:
            failed = TEST_FAILED.match(line)
            if failed and failed.group("name") not in names:
                names.append(failed.group("name"))
        # A binary has one `test result:` of its own, its last line. The ones
        # before it are printed by a scenario's child process, inside a failure.
        own = [match for match in map(RESULT.match, block) if match]
        if own:
            results.append({"binary": binary, **{k: v if k == "status" else int(v)
                                                  for k, v in own[-1].groupdict().items()}})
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
                "binary": binary, "binary_id": identity, "test": name, "location": location, "message": message,
                "child": "failed in its own process" in joined,
                "child_summary": summary.group(0) if summary else None,
                "line": start + offset + 1,
                "cause": guess_cause(message or joined[-2000:], joined),
                **parse_suffix(message or joined),
            })
        for name in names:
            if name not in firsts:
                at = next(i for i, line in enumerate(block) if TEST_FAILED.match(line) and TEST_FAILED.match(line).group("name") == name)
                failures.append({"binary": binary, "binary_id": identity, "test": name, "location": "", "message": "",
                                 "child": False, "child_summary": None, "line": start + at + 1,
                                 "cause": "unknown", **parse_suffix("")})
        for line in block:
            crash = test_process_crash(line)
            if crash:
                failures.append({"binary": binary, "binary_id": identity, "test": f"({binary} process crashed)", "location": "",
                                 "message": crash.group(0), "child": False, "child_summary": None,
                                 "line": start + block.index(line) + 1, "cause": "unknown", **parse_suffix("")})
    return failures, results


def summarize(rows, runs_per_suite, meta):
    """The text of summary.md. `rows` are results.jsonl rows; `runs_per_suite` maps suite -> N."""
    out = ["# Flake stress", ""]
    if meta.get("partial"):
        out += [f"**PARTIAL: {meta['partial']}.** Only the runs below finished; "
                "every count is k of the runs that finished, not of the N asked for.", ""]
    out.append(f"- commit: `{meta.get('commit', 'unknown')}`{' (dirty tree)' if meta.get('dirty') else ''}")
    out.append(f"- runs: {', '.join(f'{suite} x{n}' for suite, n in sorted(runs_per_suite.items())) or 'none'}")
    out.append(f"- load: {meta.get('load', 0)} busy loop(s) per core ({meta.get('load_processes', 0)} processes)")
    out.append(f"- IPTV_TEST_WAIT_SCALE in the environment: `{meta.get('env_wait_scale')}` (the script never sets it)")
    out.append(f"- IPTV_TEST_QUERY_DEADLINE in the environment: `{meta.get('env_query_deadline')}`")
    if meta.get("interrupted_run"):
        out.append(f"- cut off while running: {meta['interrupted_run']} (its log is kept; the run is not counted)")
    if meta.get("not_started"):
        out.append(f"- not started, less of the {meta.get('budget')} s budget was left than one suite timeout "
                   f"({meta.get('timeout')} s): {', '.join(meta['not_started'])}")
    if meta.get("errors"):
        out.append(f"- harness errors: {len(meta['errors'])}")
        out.extend(f"  - {error}" for error in meta["errors"])
    per_binary_runs = meta.get("runs_per_binary", {})

    def runs_of(row):
        """Runs in which this row's test could have run: its binary ran (a run that stopped earlier never ran it)."""
        return per_binary_runs.get(f"{row['suite']}|{row.get('binary_id')}", runs_per_suite.get(row["suite"], 0))

    def identity(row):
        return row.get("binary_id") or row["binary"]

    # Several crates have an `it` binary: rows are grouped by the binary's identity, and a
    # label two identities share is shown with the identity.
    identities = collections.defaultdict(set)
    for row in rows:
        identities[(row["suite"], row["binary"])].add(identity(row))

    def shown(row):
        shared = len(identities[(row["suite"], row["binary"])]) > 1
        return f"{row['binary']} ({identity(row)})" if shared else row["binary"]

    def test_key(row):
        return row["suite"], identity(row), row["test"]

    failing = {test_key(row) for row in rows}
    out.append(f"- failing tests: {len(failing)}; failure rows: {len(rows)}")
    out.append("")
    per_test = collections.defaultdict(set)
    denominators, labels = {}, {}
    for row in rows:
        per_test[test_key(row)].add(row["run"])
        denominators[test_key(row)] = runs_of(row)
        labels[test_key(row)] = shown(row)
    out.append("## Failures per test")
    out.append("")
    if per_test:
        out += ["| Test | Binary | Failed | Rate | Causes |", "| --- | --- | --- | --- | --- |"]
        order = sorted(per_test.items(), key=lambda item: (-len(item[1]), item[0][2]))
        for key, failed_runs in order:
            test, binary, n = key[2], labels[key], denominators[key]
            causes = sorted({row["cause"] for row in rows if test_key(row) == key})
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
            out.append(f"| {cause} | {len(group)} | {len({test_key(r) for r in group})} |")
    else:
        out.append("None.")
    out += ["", "## Failures per binary", ""]
    per_binary = collections.defaultdict(list)
    for row in rows:
        per_binary[(row["suite"], identity(row))].append(row)
    if per_binary:
        out += ["| Suite | Binary | Failure rows | Distinct tests | Runs with a failure |", "| --- | --- | --- | --- | --- |"]
        for (suite, _), group in sorted(per_binary.items(), key=lambda item: (-len(item[1]), item[0])):
            out.append(f"| {suite} | {shown(group[0])} | {len(group)} | {len({r['test'] for r in group})} | "
                       f"{len({r['run'] for r in group})} of {runs_of(group[0])} |")
    else:
        out.append("None.")
    skipped = [(key, count) for key, count in sorted(per_binary_runs.items())
               if count < runs_per_suite.get(key.split("|")[0], 0)]
    if skipped:
        out += ["", "## Binaries that did not run in every run", "",
                "A run that stopped early (cargo without `--no-fail-fast`, a hang) never ran these; "
                "their tests count as not run, not as passed, and their rates use the runs that did run them.", ""]
        out += [f"- `{key.split('|', 1)[1]}` ({key.split('|')[0]}): ran in {count} of {runs_per_suite[key.split('|')[0]]} runs"
                for key, count in skipped]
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
    """Busy processes the script started; always killed, also on Ctrl-C, on error and on SIGKILL of the script.

    They carry `flake-stress-load-<script pid>` in their command line, and have
    no stdin, stdout or stderr: one that outlived the script must not hold the
    pipe of whatever ran it open.
    """

    def __init__(self, per_core):
        self.processes = []
        self.per_core = per_core

    def start(self):
        count = int(self.per_core * (os.cpu_count() or 1))
        for _ in range(count):
            process = subprocess.Popen([sys.executable, "-c", "while True: pass", f"flake-stress-load-{os.getpid()}"],
                                       stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                                       preexec_fn=die_with_parent if sys.platform.startswith("linux") and not os.environ.get("FLAKE_STRESS_NO_PDEATHSIG") else None)
            try:
                self.processes.append(process)
                # PR_SET_PDEATHSIG exists only on Linux: the watchdog covers every platform.
                WATCHDOG_INSTANCE.send(f"PID {process.pid}")
            except BaseException:
                # A signal between Popen and registration: nothing else would kill this one.
                process.kill()
                raise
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
            WATCHDOG_INSTANCE.send(f"GONE {process.pid}")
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


WATCHDOG = """
import os, signal, sys
groups, pids = set(), set()
for line in sys.stdin:
    command, _, argument = line.strip().partition(" ")
    if command == "GROUP":
        groups.add(int(argument))
    elif command == "DONE":
        groups.discard(int(argument))
    elif command == "PID":
        pids.add(int(argument))
    elif command == "GONE":
        pids.discard(int(argument))
for group in groups:
    try:
        os.killpg(group, signal.SIGKILL)
    except OSError:
        pass
for pid in pids:
    try:
        os.kill(pid, signal.SIGKILL)
    except OSError:
        pass
"""


class Watchdog:
    """Kills a suite's process group and the load processes when the script dies, SIGKILL included.

    The script holds the write end of a pipe; when it dies the kernel closes
    it, the watchdog reads EOF and kills every group it was told about. A
    suite runs in its own session (so a timeout can kill its tree), which
    nothing else would clean up after the script's death.
    """

    def __init__(self):
        self.process = None

    def send(self, line):
        if self.process is None:
            self.process = subprocess.Popen([sys.executable, "-c", WATCHDOG], stdin=subprocess.PIPE,
                                            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                                            start_new_session=True)
            atexit.register(self.close)
        try:
            self.process.stdin.write((line + "\n").encode())
            self.process.stdin.flush()
        except OSError:
            pass

    def close(self):
        if self.process is not None:
            try:
                self.process.stdin.close()
            except OSError:
                pass
            try:
                self.process.wait(timeout=10)
            except subprocess.TimeoutExpired:
                self.process.kill()
            self.process = None


WATCHDOG_INSTANCE = Watchdog()


def kill_group(group):
    try:
        os.killpg(group, signal.SIGKILL)
    except OSError:
        pass


def run_command(argv, log_path, timeout):
    """Run `argv` in its own process group with its output in `log_path`.

    Returns (exit code, note, timed out). The exit code is None when the
    command could not start or ran past `timeout`; its whole tree is killed
    then, and when the script is killed or fails.
    """
    with open(log_path, "wb") as log:
        try:
            process = subprocess.Popen(argv, stdout=log, stderr=subprocess.STDOUT, start_new_session=True,
                                       env=child_environment())
        except OSError as error:
            return None, f"cannot start {argv[0]}: {error}", False
        try:
            # Inside the cleanup below: a signal during registration still kills the group.
            WATCHDOG_INSTANCE.send(f"GROUP {process.pid}")
            return process.wait(timeout=timeout), "", False
        except subprocess.TimeoutExpired:
            kill_group(process.pid)
            process.wait()
            return None, f"no result within the {timeout:.1f} s timeout", True
        except BaseException:
            kill_group(process.pid)
            process.wait()
            raise
        finally:
            # The suite's own group is dead or done (a leader's exit leaves stragglers
            # in it, killed here too); the pid may be reused from now on.
            kill_group(process.pid)
            WATCHDOG_INSTANCE.send(f"DONE {process.pid}")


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
    parser.add_argument("--timeout", type=float, default=None,
                        help="seconds per run of a suite, from the moment its command starts: with --wrapper cargo-slot "
                             "that includes the wait for a build slot (the script cannot see when the test binary starts)")
    parser.add_argument("--budget", type=float, default=None,
                        help="seconds the whole script may take, from its start (needs --timeout). A run is not started when "
                             "less than --timeout is left, and the prepare steps get what is left as their timeout, so "
                             "hanging suites cannot use up the job before summary.md exists. Set it below the job's limit")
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
    if args.budget is not None and (args.timeout is None or args.budget <= 0):
        parser.error("--budget needs a positive number and --timeout")
    args.out.mkdir(parents=True, exist_ok=True)
    (args.out / "logs").mkdir(exist_ok=True)
    meta = {"commit": git("rev-parse", "HEAD") or "unknown", "dirty": bool(git("status", "--porcelain")),
            "runs": args.runs, "load": args.load, "load_processes": 0,
            "suites": {name: command for name, command in suites},
            "env_wait_scale": os.environ.get("IPTV_TEST_WAIT_SCALE"),
            "env_query_deadline": os.environ.get("IPTV_TEST_QUERY_DEADLINE"),
            "started": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()), "errors": []}
    rows, runs_per_suite, binary_runs = [], {}, {}
    meta.update({"timeout": args.timeout, "budget": args.budget, "not_started": [], "partial": None})
    began = time.monotonic()
    deadline = began + args.budget if args.budget else None
    load = Load(args.load) if args.load > 0 else None
    current = None  # (suite, run) while a suite is running
    results = open(args.out / "results.jsonl", "w", encoding="utf-8")

    def write(path, text):
        """Replace `path` whole: a reader (or a kill) never sees half a file."""
        temporary = path.with_name(path.name + ".tmp")
        temporary.write_text(text, encoding="utf-8")
        os.replace(temporary, path)

    def checkpoint(partial=None):
        """meta.json and summary.md as they stand. Called after every run, so even SIGKILL leaves a recent one."""
        meta["finished"] = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
        meta["runs_per_suite"] = dict(runs_per_suite)
        meta["runs_per_binary"] = dict(binary_runs)
        meta["partial"] = partial
        meta["interrupted_run"] = f"{current[0]} run {current[1]}" if partial and current else None
        write(args.out / "meta.json", json.dumps(meta, indent=2) + "\n")
        text = summarize(rows, runs_per_suite, meta)
        write(args.out / "summary.md", text + "\n")
        return text

    held = {"on": False, "signum": None}  # a run's results being published: a signal waits for them

    def stopped(signum, _frame):
        # The runner sends SIGINT, then SIGTERM seconds later: the first one is enough.
        for other in (signal.SIGINT, signal.SIGTERM):
            signal.signal(other, signal.SIG_IGN)
        if held["on"]:
            held["signum"] = signum
            return
        raise Stopped(signum)

    previous_handlers = {number: signal.signal(number, stopped) for number in (signal.SIGINT, signal.SIGTERM)}
    interrupted = None
    try:
        for index, command in enumerate(args.prepare, 1):
            left = None if deadline is None else deadline - time.monotonic()
            if left is not None and left <= 0:
                meta["errors"].append(f"prepare step {index} not started: the {args.budget} s budget was used up: {command}")
                continue
            code, note, _ = run_command(command_argv(command, args.wrapper), args.out / "logs" / f"prepare{index}.log", left)
            if code != 0:
                meta["errors"].append(f"prepare step {index} failed ({note or f'exit {code}'}): {command}")
        if not meta["errors"]:
            if load:
                meta["load_processes"] = load.start()
            for run in range(1, args.runs + 1):
                for name, command in suites:
                    if deadline is not None and deadline - time.monotonic() < args.timeout:
                        meta["not_started"].append(f"{name} run {run}")
                        continue
                    log = args.out / "logs" / f"{name}-run{run}.log"
                    started = time.monotonic()
                    current = (name, run)
                    code, note, hung = run_command(command_argv(command, args.wrapper), log, args.timeout)
                    text = log.read_text(encoding="utf-8", errors="replace")
                    direct = direct_binary(command)
                    failures, results_of_run = parse_log(text, direct)
                    identities = binaries_run(text, direct)
                    ran = sum(result["passed"] + result["failed"] for result in results_of_run)
                    crashed = any(test_process_crash(failure["message"]) for failure in failures)
                    errors = []
                    if hung:
                        # A hang is a flake: data, with the tests that were running named.
                        stuck = unfinished_tests(text, direct) or [("unknown", f"{name} (no test started)", f"({name} suite)")]
                        for label, identity, test in stuck:
                            failures.append({"binary": label, "binary_id": identity, "test": test, "location": "",
                                             "message": note, "child": False, "child_summary": None, "line": 0,
                                             "cause": "hang", **parse_suffix("")})
                    elif code is None:
                        errors.append(f"{name} run {run}: {note}")
                    elif crashed and not results_of_run:
                        pass  # A test process crashed before its result line: a failure row, not a broken harness.
                    elif not results_of_run:
                        errors.append(f"{name} run {run}: no `test result:` line (exit {code}); the build or the command broke")
                    elif ran == 0:
                        errors.append(f"{name} run {run}: no test ran")
                    elif code != 0 and not failures:
                        errors.append(f"{name} run {run}: exit {code} but no failing test found in the log")
                    new_rows = [{"run": run, "suite": name, **failure, "log": str(log.relative_to(args.out)),
                                 "wait_scale_in_env": meta["env_wait_scale"]} for failure in failures]
                    # The run's count, rows and errors go out together: a signal that arrives now waits
                    # for them (one before this point leaves the run out of all three, and names it cut off).
                    held["on"] = True
                    runs_per_suite[name] = runs_per_suite.get(name, 0) + 1
                    for identity in identities:
                        key = f"{name}|{identity}"
                        binary_runs[key] = binary_runs.get(key, 0) + 1
                    meta["errors"].extend(errors)
                    rows.extend(new_rows)
                    for row in new_rows:
                        results.write(json.dumps(row) + "\n")
                    results.flush()
                    current = None
                    held["on"] = False
                    if held["signum"] is not None:
                        raise Stopped(held["signum"])
                    checkpoint(partial="the script has not finished (a job that was cut off leaves this file)")
                    print(f"{name} run {run}/{args.runs}: exit {code}, {ran} tests, {len(failures)} failed, "
                          f"{time.monotonic() - started:.0f} s", flush=True)
    except Stopped as stop:
        interrupted = stop.signum
    finally:
        # run_command killed the running suite's tree on the way here. Write the
        # summary before anything slow, a second signal can follow the first.
        for number in (signal.SIGINT, signal.SIGTERM):
            signal.signal(number, signal.SIG_IGN)
        reason = None
        if interrupted:
            reason = f"stopped by {signal.Signals(interrupted).name} before every run finished"
        elif sys.exc_info()[0] is not None:
            reason = f"the script failed with {sys.exc_info()[0].__name__} before every run finished"
        summary = checkpoint(partial=reason)
        results.close()
        if load:
            load.stop()
        for number, handler in previous_handlers.items():
            signal.signal(number, handler)
    print(summary)
    if interrupted:
        return 128 + interrupted
    if meta["errors"]:
        print("flake-stress: the harness itself broke (see summary)", file=sys.stderr)
        return 2
    return 1 if rows and args.fail_on_failure else 0


class Stopped(BaseException):
    """SIGINT or SIGTERM arrived: stop the suite, write the partial summary, exit 128 + signal."""

    def __init__(self, signum):
        super().__init__(signum)
        self.signum = signum


if __name__ == "__main__":
    sys.exit(main())
