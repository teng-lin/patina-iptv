#!/usr/bin/env python3
"""Synthetic tests for flake-stress.py and flake-trend.py."""
import contextlib
import importlib.util
import io
import re
import json
import os
import sys
import tempfile
import textwrap
import time
import unittest
from pathlib import Path
from unittest import mock

HERE = Path(__file__).parent


def load(name, file):
    spec = importlib.util.spec_from_file_location(name, HERE / file)
    module = importlib.util.module_from_spec(spec)
    sys.modules[name] = module
    spec.loader.exec_module(module)
    return module


stress = load("flake_stress", "flake-stress.py")
trend = load("flake_trend", "flake-trend.py")

SUFFIX = "[in flight: test.hold@crates/iptv-app/tests/app/headless_contract.rs:1553 (1); previous step: press ended idle (under_quiet)]"

APP_LOG = f"""\
   Compiling iptv-app v0.1.0
     Running tests/app/main.rs (target/debug/deps/app-0123456789abcdef)

running 3 tests
test cast::ok_one ... ok
test guide::with_suffix ... FAILED
test guide::without_suffix ... FAILED

failures:

---- guide::with_suffix stdout ----
thread 'guide::with_suffix' (4242) panicked at crates/iptv-app/tests/app/guide.rs:88:9:
press_now: no pressable view matches `id:missing`; on screen: ["Tap once"] {SUFFIX}
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace

---- guide::without_suffix stdout ----
thread 'guide::without_suffix' (4243) panicked at crates/iptv-app/tests/app/guide.rs:120:5:
assertion `left == right` failed
  left: 1
 right: 2
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace


failures:
    guide::with_suffix
    guide::without_suffix

test result: FAILED. 1 passed; 2 failed; 0 ignored; 0 measured; 0 filtered out; finished in 4.20s

error: test failed, to rerun pass `-p iptv-app --test app`
"""

CHILD_LOG = f"""\
     Running tests/app/main.rs (target/debug/deps/app-0123456789abcdef)

running 2 tests
test scenario::in_a_child ... FAILED
test scenario::fine ... ok

failures:

---- scenario::in_a_child stdout ----

running 1 test
test scenario::in_a_child ... FAILED

failures:

---- scenario::in_a_child stdout ----
thread 'scenario::in_a_child' (777) panicked at crates/iptv-app/tests/app/scenario.rs:41:13:
wait_for(`text:Ready`) never happened in 5000 ms; the app clock is paused and the next app timer is due in 250 ms of app time: if the awaited result needs app time, use run_until or wait_for_import (docs/test-stability.md category 3); clock=manual, app_time_moved=0 ms, mounted_controls=[none] {SUFFIX}
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace


failures:
    scenario::in_a_child

test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 1311 filtered out; finished in 9.10s

runner stall monitor: max scheduling gap 1500 ms during scenario::in_a_child
thread 'scenario::in_a_child' (700) panicked at crates/iptv-app/tests/app/isolated.rs:217:5:
scenario::in_a_child failed in its own process (exit status: 101); max scheduling gap 1500 ms; its output is above
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace


failures:
    scenario::in_a_child

test result: FAILED. 1 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 12.00s
"""

LIB_LOG = """\
     Running unittests src/lib.rs (target/debug/deps/iptv_net-9c1d2e3f4a5b6c7d)

running 2 tests
test relay::binds_port ... FAILED
test relay::other ... ok

failures:

---- relay::binds_port stdout ----
thread 'relay::binds_port' (12) panicked at crates/iptv-net/src/relay.rs:300:14:
called `Result::unwrap()` on an `Err` value: Os { code: 98, kind: AddrInUse, message: "Address already in use" }
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace


failures:
    relay::binds_port

test result: FAILED. 1 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.50s

   Doc-tests iptv_net

running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
"""


class Parsing(unittest.TestCase):
    def test_lane_i_suffix_present_and_absent(self):
        failures, results = stress.parse_log(APP_LOG)
        self.assertEqual([f["test"] for f in failures], ["guide::with_suffix", "guide::without_suffix"])
        with_suffix, without = failures
        self.assertEqual(with_suffix["binary"], "app")
        self.assertEqual(with_suffix["location"], "crates/iptv-app/tests/app/guide.rs:88")
        self.assertIn("no pressable view matches", with_suffix["message"])
        self.assertEqual(with_suffix["in_flight"], "test.hold@crates/iptv-app/tests/app/headless_contract.rs:1553 (1)")
        self.assertEqual(with_suffix["previous_step"], "press ended idle (under_quiet)")
        self.assertEqual((with_suffix["previous_action"], with_suffix["previous_exit"], with_suffix["previous_basis"]),
                         ("press", "idle", "under_quiet"))
        self.assertEqual(with_suffix["cause"], "1: action before its target mounted and settled")
        # No suffix: the panic message is the only evidence.
        self.assertEqual(without["location"], "crates/iptv-app/tests/app/guide.rs:120")
        self.assertIn("assertion `left == right` failed", without["message"])
        self.assertIn("right: 2", without["message"])
        self.assertIsNone(without["in_flight"])
        self.assertIsNone(without["previous_step"])
        self.assertEqual(without["cause"], "unknown")
        self.assertEqual([(r["passed"], r["failed"]) for r in results], [(1, 2)])

    def test_a_child_process_scenario_reports_the_childs_panic(self):
        failures, results = stress.parse_log(CHILD_LOG)
        self.assertEqual(len(failures), 1, failures)
        failure = failures[0]
        self.assertEqual(failure["test"], "scenario::in_a_child")
        self.assertTrue(failure["child"])
        # The child's panic, not the parent's `failed in its own process`.
        self.assertEqual(failure["location"], "crates/iptv-app/tests/app/scenario.rs:41")
        self.assertIn("never happened", failure["message"])
        self.assertEqual(failure["child_summary"],
                         "test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 1311 filtered out")
        self.assertEqual(failure["previous_exit"], "idle")
        self.assertEqual(failure["cause"], "3: manual clock vs async worker")
        # Only the outer binary's result counts as the run's result lines (the child's is inside the section).
        # (the child's own `0 passed; 1 failed` line is not a result of the binary)
        self.assertEqual([(r["passed"], r["failed"]) for r in results], [(1, 1)])

    def test_a_non_app_libtest_failure(self):
        failures, results = stress.parse_log(LIB_LOG)
        self.assertEqual(len(failures), 1)
        failure = failures[0]
        self.assertEqual(failure["binary"], "iptv_net")
        self.assertEqual(failure["test"], "relay::binds_port")
        self.assertEqual(failure["location"], "crates/iptv-net/src/relay.rs:300")
        self.assertFalse(failure["child"])
        self.assertIsNone(failure["in_flight"])
        self.assertEqual(failure["cause"], "8: port or scheduler race in a mock")
        self.assertEqual(sum(r["passed"] + r["failed"] for r in results), 2)

    def test_a_crash_and_a_clean_log(self):
        crash = "     Running tests/app/main.rs (target/debug/deps/app-0123456789abcdef)\n\nrunning 1 test\n" \
                "error: test failed\nerror: process didn't exit successfully: `/x/app-0123456789abcdef` (signal: 11, SIGSEGV)\n"
        failures, _ = stress.parse_log(crash)
        self.assertEqual([f["test"] for f in failures], ["(app process crashed)"])
        failures, results = stress.parse_log("     Running unittests src/lib.rs (target/debug/deps/x-0123456789abcdef)\n"
                                             "running 1 test\ntest a ... ok\n\n"
                                             "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0s\n")
        self.assertEqual((failures, [r["passed"] for r in results]), ([], [1]))

    def test_a_missing_view_wait_under_a_manual_clock_is_not_category_3(self):
        # Every wait failure prints `clock=manual, app_time_moved=...`.
        message = ("wait_for(`id:missing`) never happened in 5000 ms; on screen: [\"Tap once\"]; "
                   "clock=manual, app_time_moved=0 ms, mounted_controls=[none]")
        self.assertEqual(stress.guess_cause(message, message), "unknown")
        frozen = message.replace("; on screen", "; the app clock is paused and the next app timer is due now: if the awaited "
                                 "result needs app time, use run_until or wait_for_import (docs/test-stability.md category 3); on screen")
        self.assertEqual(stress.guess_cause(frozen, frozen), "3: manual clock vs async worker")

    def test_two_binaries_where_the_first_fails_and_the_second_never_ran(self):
        stopped = APP_LOG.replace("error: test failed, to rerun pass `-p iptv-app --test app`", "error: test failed")
        self.assertEqual(stress.binaries_run(stopped), ["app-0123456789abcdef"])
        both = stopped + LIB_LOG
        self.assertEqual(stress.binaries_run(both), ["app-0123456789abcdef", "iptv_net-9c1d2e3f4a5b6c7d",
                                                      "doc-tests iptv_net"])
        failures, results = stress.parse_log(both)
        self.assertEqual({f["binary_id"] for f in failures}, {"app-0123456789abcdef", "iptv_net-9c1d2e3f4a5b6c7d"})
        self.assertEqual(sum(r["passed"] + r["failed"] for r in results), 3 + 2)

    def test_unfinished_tests_of_a_hung_run(self):
        log = ("     Running tests/app/main.rs (target/debug/deps/app-0123456789abcdef)\n\nrunning 3 tests\n"
               "test a::done ... ok\ntest a::slow has been running for over 60 seconds\n"
               "test a::stuck has been running for over 60 seconds\ntest a::slow ... ok\n")
        self.assertEqual(stress.unfinished_tests(log), [("app", "app-0123456789abcdef", "a::stuck")])

    def test_a_long_wait_stalled_by_the_runner(self):
        section = "runner stall monitor: max scheduling gap 2400 ms during x"
        self.assertEqual(stress.guess_cause("wait_for(`text:Ready`) never happened", section),
                         "6: runner stall during a timed wait")
        self.assertEqual(stress.guess_cause("wait_for(`text:Ready`) never happened", "max scheduling gap 12 ms"), "unknown")


def row(run, test, cause="unknown", suite="app", binary="app", in_flight=None):
    return {"run": run, "suite": suite, "binary": binary, "test": test, "cause": cause, "in_flight": in_flight}


class Summary(unittest.TestCase):
    def test_arithmetic(self):
        rows = [row(1, "a", "3: manual clock vs async worker"), row(3, "a", "3: manual clock vs async worker"),
                row(2, "b"), row(1, "c", suite="net", binary="iptv_net"), row(2, "c", suite="net", binary="iptv_net"),
                row(2, "c", suite="net", binary="iptv_net"), row(1, "d", in_flight="none"),
                row(2, "d", in_flight="test.hold@x:1 (1)")]
        text = stress.summarize(rows, {"app": 3, "net": 2}, {"commit": "abc123", "load": 1, "load_processes": 16,
                                                              "env_wait_scale": None, "env_query_deadline": "off"})
        self.assertIn("commit: `abc123`", text)
        self.assertIn("| `a` | app | 2 of 3 | 67% | 3: manual clock vs async worker |", text)
        self.assertIn("| `b` | app | 1 of 3 | 33% | unknown |", text)
        # `c` failed twice in run 2, which still counts once: 2 of 2, every run.
        self.assertIn("| `c` | iptv_net | 2 of 2 | 100% (every run: not a flake) | unknown |", text)
        self.assertIn("| 3: manual clock vs async worker | 2 | 1 |", text)
        self.assertIn("| unknown | 6 | 3 |", text)
        self.assertIn("| app | app | 5 | 3 | 3 of 3 |", text)
        self.assertIn("| net | iptv_net | 3 | 1 | 2 of 2 |", text)
        self.assertIn("2 of 8 failure rows carry the in-flight suffix; 1 of them had work in flight.", text)
        self.assertIn("IPTV_TEST_WAIT_SCALE in the environment: `None`", text)

    def test_no_failure(self):
        text = stress.summarize([], {"app": 3}, {"commit": "x"})
        self.assertIn("No test failed.", text)


class Commands(unittest.TestCase):
    def test_wrapper_replaces_a_leading_cargo_only(self):
        self.assertEqual(stress.command_argv("cargo test -p x", "/opt/cargo-slot"), ["/opt/cargo-slot", "test", "-p", "x"])
        self.assertEqual(stress.command_argv("cargo test", "cargo-slot --run"), ["cargo-slot", "--run", "test"])
        self.assertEqual(stress.command_argv("target/debug/app-1 --format=pretty", "/opt/cargo-slot"),
                         ["target/debug/app-1", "--format=pretty"])

    def test_load_processes_are_killed(self):
        load = stress.Load(one_worker())
        self.assertEqual(load.start(), 1)
        process = load.processes[0]
        self.assertIsNone(process.poll())
        load.stop()
        self.assertIsNotNone(process.poll())
        self.assertEqual(load.processes, [])

    def test_load_is_killed_when_the_run_fails(self):
        # An error inside main (an unreadable command) still stops the load.
        with tempfile.TemporaryDirectory() as out:
            before = _busy_children()
            with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
                code = stress.main(["--runs", "1", "--load", str(one_worker()), "--out", out,
                                    "--suite", "x=/nonexistent/binary"])
            self.assertEqual(code, 2)
            self.assertEqual(_busy_children_become(before), before)


def _gone(*patterns, within=10.0):
    """Wait until no process matches any of `patterns` (bounded; polls the real condition, never a fixed sleep).

    Returns the patterns still matched when the bound ran out, so the caller's assertion names them.
    """
    deadline = time.monotonic() + within
    while time.monotonic() < deadline:
        left = [pattern for pattern in patterns if _pgrep(pattern)]
        if not left:
            return []
        time.sleep(0.05)
    return [pattern for pattern in patterns if _pgrep(pattern)]


def one_worker(cpus=None):
    """A `--load` that starts exactly one busy process on any CPU count.

    `1.0 / n` does not: `int((1.0 / 49) * 49)` is 0. Half a worker more keeps the product in [1, 2).
    """
    return 1.5 / (cpus or os.cpu_count() or 1)


def mark(seconds):
    """A `sleep` duration only this test process uses: `733` -> `733.<pid>`.

    `pgrep -f` matches every process on the machine, so a pattern for `sleep 733` also finds a stray
    `sleep 733` (an earlier run's leftover, another agent's test). A duration that carries this
    process's id names only the processes this process's tests started; `sleep` takes a fraction."""
    return f"{seconds}.{os.getpid()}"


def sleeping(seconds):
    """The `pgrep -f` pattern for exactly `sleep mark(seconds)`."""
    return f"^sleep {re.escape(mark(seconds))}$"


def _pgrep(pattern, parent=None):
    """Process ids whose command line contains `pattern` (optionally only children of `parent`)."""
    import subprocess
    command = ["pgrep", "-f", pattern] if parent is None else ["pgrep", "-P", str(parent), "-f", pattern]
    return subprocess.run(command, capture_output=True, text=True).stdout.split()


def _busy_children():
    """The busy loops that are children of this process."""
    return _pgrep("while True: pass", parent=os.getpid())


def _busy_children_become(expected, within=10.0):
    """Wait until the busy children are `expected` (bounded; polls instead of a fixed sleep).

    Returns the children seen last, so the caller's assertion names the survivors.
    """
    deadline = time.monotonic() + within
    seen = _busy_children()
    while seen != expected and time.monotonic() < deadline:
        time.sleep(0.05)
        seen = _busy_children()
    return seen


FAKE_SUITE = textwrap.dedent("""\
    import sys
    path = sys.argv[1]
    n = int(open(path).read() or 0) + 1
    open(path, "w").write(str(n))
    print("     Running tests/app/main.rs (target/debug/deps/app-0123456789abcdef)")
    print()
    print("running 2 tests")
    print("test fake::flaky ... " + ("FAILED" if n % 3 == 0 else "ok"))
    print("test fake::steady ... ok")
    if n % 3 == 0:
        print()
        print("failures:")
        print()
        print("---- fake::flaky stdout ----")
        print("thread 'fake::flaky' (1) panicked at fake.rs:5:5:")
        print("synthetic failure on run %d" % n)
        print()
        print("failures:")
        print("    fake::flaky")
    print()
    print("test result: %s. %d passed; %d failed; 0 ignored; 0 measured; 0 filtered out" % (
        "FAILED" if n % 3 == 0 else "ok", 1 if n % 3 == 0 else 2, 1 if n % 3 == 0 else 0))
    sys.exit(101 if n % 3 == 0 else 0)
""")


class EndToEnd(unittest.TestCase):
    def run_main(self, *extra, suite=None):
        directory = tempfile.mkdtemp()
        self.addCleanup(lambda: __import__("shutil").rmtree(directory, ignore_errors=True))
        script = Path(directory, "fake.py")
        script.write_text(FAKE_SUITE, encoding="utf-8")
        counter = Path(directory, "count")
        counter.write_text("0", encoding="utf-8")
        out = Path(directory, "out")
        env_before = os.environ.get("IPTV_TEST_WAIT_SCALE")
        buffer = io.StringIO()
        with contextlib.redirect_stdout(buffer), contextlib.redirect_stderr(io.StringIO()):
            code = stress.main(["--runs", "6", "--out", str(out), *extra,
                                "--suite", suite or f"fake={sys.executable} {script} {counter}"])
        self.assertEqual(os.environ.get("IPTV_TEST_WAIT_SCALE"), env_before)
        return code, out

    def test_a_flake_that_fails_two_runs_in_six(self):
        code, out = self.run_main()
        self.assertEqual(code, 0, "flaky failures are data, not a failed job")
        rows = [json.loads(line) for line in Path(out, "results.jsonl").read_text().splitlines()]
        self.assertEqual([(r["run"], r["test"]) for r in rows], [(3, "fake::flaky"), (6, "fake::flaky")])
        self.assertEqual(rows[0]["location"], "fake.rs:5")
        self.assertEqual(rows[0]["message"], "synthetic failure on run 3")
        self.assertTrue(Path(out, rows[0]["log"]).is_file())
        self.assertEqual(len(list(Path(out, "logs").glob("fake-run*.log"))), 6)
        summary = Path(out, "summary.md").read_text()
        self.assertIn("| `fake::flaky` | app | 2 of 6 | 33% | unknown |", summary)
        self.assertNotIn("fake::steady", summary)
        meta = json.loads(Path(out, "meta.json").read_text())
        self.assertEqual(meta["runs_per_suite"], {"fake": 6})
        self.assertEqual(meta["env_wait_scale"], os.environ.get("IPTV_TEST_WAIT_SCALE"))

    def test_fail_on_failure_is_opt_in(self):
        code, _ = self.run_main("--fail-on-failure")
        self.assertEqual(code, 1)

    def test_a_suite_that_runs_no_test_breaks_the_harness(self):
        code, out = self.run_main(suite=f"broken={sys.executable} -c 'print(1)'")
        self.assertEqual(code, 2)
        self.assertIn("no `test result:` line", Path(out, "summary.md").read_text())

    def test_a_failed_prepare_step_breaks_the_harness(self):
        code, out = self.run_main("--prepare", f"{sys.executable} -c 'raise SystemExit(3)'")
        self.assertEqual(code, 2)
        self.assertIn("prepare step 1 failed", Path(out, "summary.md").read_text())
        self.assertFalse(list(Path(out, "logs").glob("fake-run*.log")))


TWO_BINARIES = textwrap.dedent("""\
    import sys
    path = sys.argv[1]
    n = int(open(path).read() or 0) + 1
    open(path, "w").write(str(n))
    def binary(name, tests, failing):
        print("     Running tests/%s/main.rs (target/debug/deps/%s-0123456789abcdef)" % (name, name))
        print()
        print("running %d tests" % len(tests))
        for test in tests:
            print("test %s::%s ... %s" % (name, test, "FAILED" if test in failing else "ok"))
        if failing:
            print()
            print("failures:")
            for test in failing:
                print()
                print("---- %s::%s stdout ----" % (name, test))
                print("thread '%s::%s' (1) panicked at %s.rs:1:1:" % (name, test, name))
                print("boom")
            print()
            print("failures:")
            for test in failing:
                print("    %s::%s" % (name, test))
        print()
        print("test result: %s. %d passed; %d failed; 0 ignored; 0 measured; 0 filtered out" % (
            "FAILED" if failing else "ok", len(tests) - len(failing), len(failing)))
        print()
    # Run 1: the first binary fails and cargo stops (no --no-fail-fast), so the second never runs.
    # Run 2: both run and the second fails. Run 3: both run and pass.
    binary("first", ["one"], ["one"] if n == 1 else [])
    if n == 1:
        sys.exit(101)
    binary("second", ["two"], ["two"] if n == 2 else [])
    sys.exit(101 if n == 2 else 0)
""")


class EarlyStopAndHang(unittest.TestCase):
    def setUp(self):
        self.directory = Path(tempfile.mkdtemp())
        self.addCleanup(lambda: __import__("shutil").rmtree(self.directory, ignore_errors=True))

    def run_script(self, *args):
        buffer = io.StringIO()
        with contextlib.redirect_stdout(buffer), contextlib.redirect_stderr(io.StringIO()):
            code = stress.main([*args, "--out", str(self.directory / "out")])
        return code

    def rows(self):
        return [json.loads(line) for line in (self.directory / "out" / "results.jsonl").read_text().splitlines()]

    def test_tests_of_a_binary_that_never_ran_are_not_counted_as_passed(self):
        script = self.directory / "two.py"
        script.write_text(TWO_BINARIES, encoding="utf-8")
        counter = self.directory / "count"
        counter.write_text("0", encoding="utf-8")
        code = self.run_script("--runs", "3", "--suite", f"two={sys.executable} {script} {counter}")
        self.assertEqual(code, 0)
        self.assertEqual([(r["run"], r["test"]) for r in self.rows()], [(1, "first::one"), (2, "second::two")])
        summary = (self.directory / "out" / "summary.md").read_text()
        # `first` ran in all 3 runs; `second` in 2 of 3 (run 1 stopped before it): 1 of 2, not 1 of 3.
        self.assertIn("| `first::one` | first | 1 of 3 |", summary)
        self.assertIn("| `second::two` | second | 1 of 2 |", summary)
        self.assertIn("`second-0123456789abcdef` (two): ran in 2 of 3 runs", summary)
        meta = json.loads((self.directory / "out" / "meta.json").read_text())
        self.assertEqual(meta["runs_per_binary"], {"two|first-0123456789abcdef": 3, "two|second-0123456789abcdef": 2})

    def test_a_hang_is_a_row_with_the_stuck_test_and_the_tree_is_killed(self):
        script = self.directory / "hang.sh"
        script.write_text(textwrap.dedent(f"""\
            #!/bin/sh
            printf '%s\\n' '     Running tests/app/main.rs (target/debug/deps/app-0123456789abcdef)'
            printf '%s\\n' 'running 2 tests'
            printf '%s\\n' 'test a::fine ... ok'
            printf '%s\\n' 'test a::stuck has been running for over 60 seconds'
            sleep {mark(731)} &
            sleep 600
        """), encoding="utf-8")
        code = self.run_script("--runs", "1", "--timeout", "3", "--suite", f"hang=sh {script}")
        self.assertEqual(code, 0, "a hang is data, not a harness error")
        rows = self.rows()
        self.assertEqual([(r["test"], r["cause"], r["binary"]) for r in rows], [("a::stuck", "hang", "app")])
        self.assertIn("no result within the 3.0 s timeout", rows[0]["message"])
        self.assertEqual(_gone(sleeping(731)), [], "the grandchild survived the timeout")
        self.assertIn("| `a::stuck` | app | 1 of 1 |", (self.directory / "out" / "summary.md").read_text())

    BUILD_FAILURE = ("   Compiling x v0.1.0\n"
                     "error: could not compile `x` (lib) due to 1 previous error\n\n"
                     "Caused by:\n"
                     "  process didn't exit successfully: `rustc --crate-name x --edition=2024 src/lib.rs` (exit status: 1)\n")

    def test_a_suite_whose_build_fails_breaks_the_harness_whatever_runs_it(self):
        # `sh -c` is not a test binary: its log has no `Running` header, so the whole log is read as one
        # block, and cargo's "process didn't exit successfully" for rustc was taken for a crashed test.
        log = self.directory / "build.log"
        log.write_text(self.BUILD_FAILURE, encoding="utf-8")
        for shell in ("sh", "bash"):
            with self.subTest(shell=shell):
                code = self.run_script("--runs", "1", "--suite", f"built={shell} -c 'cat {log}; exit 101'")
                self.assertEqual(code, 2, "a failed build is a broken harness (exit 2), not a flake")
                summary = (self.directory / "out" / "summary.md").read_text()
                self.assertIn("no `test result:` line", summary)
                self.assertEqual(self.rows(), [], "no failure row for a build that never ran a test")
                self.assertNotIn("process crashed", summary)

    def test_only_a_test_process_crash_is_a_crash(self):
        text = self.BUILD_FAILURE
        for direct in (None, ("sh", "sh")):
            failures, results = stress.parse_log(text, direct)
            self.assertEqual((failures, results), ([], []), direct)
        script = "  process didn't exit successfully: `/t/target/debug/build/x-0a1b2c3d4e5f6a7b/build-script-build` (exit status: 101)\n"
        self.assertEqual(stress.parse_log(script, ("sh", "sh"))[0], [])
        crash = "error: process didn't exit successfully: `/t/target/debug/deps/app-0123456789abcdef --format=pretty` (signal: 11, SIGSEGV)\n"
        self.assertEqual([f["test"] for f in stress.parse_log(crash, ("app-0123456789abcdef", "app-0123456789abcdef"))[0]],
                         ["(app-0123456789abcdef process crashed)"])

    def test_a_stray_process_with_the_same_command_is_not_this_tests(self):
        import subprocess
        strays = [subprocess.Popen(["sleep", str(seconds)]) for seconds in (733, 734)]
        for stray in strays:
            self.addCleanup(stray.wait)  # cleanups run last first: kill, then wait
            self.addCleanup(stray.kill)
        self.assertEqual(len(_pgrep("^sleep 733$")) >= 1, True, "the stray is visible to an unscoped pattern")
        self.assertEqual(_pgrep(sleeping(733)), [])
        self.assertEqual(_pgrep(sleeping(734)), [])

    def test_a_hang_before_any_test_names_the_suite(self):
        code = self.run_script("--runs", "1", "--timeout", "1", "--suite", f"idle=sleep {mark(732)}")
        self.assertEqual(code, 0)
        self.assertEqual([(r["test"], r["cause"]) for r in self.rows()], [("(idle suite)", "hang")])
        self.assertEqual(_gone(sleeping(732)), [])

    def test_sigkill_of_the_script_leaves_no_suite_process(self):
        import signal
        import subprocess
        script = HERE / "flake-stress.py"
        busy = one_worker()
        process = subprocess.Popen([sys.executable, str(script), "--runs", "1", "--load", str(busy), "--out", str(self.directory / "out"),
                                    "--suite", f"tree=sh -c 'sleep {mark(733)} & sleep {mark(734)} & wait'"],
                                   # macOS has no PR_SET_PDEATHSIG: the watchdog alone must kill the load there.
                                   env={**os.environ, "FLAKE_STRESS_NO_PDEATHSIG": "1"})
        self.addCleanup(lambda: process.poll() is None and process.kill())
        deadline = time.monotonic() + 15
        while time.monotonic() < deadline and not (_pgrep(sleeping(733)) and _pgrep(sleeping(734))):
            time.sleep(0.1)
        self.assertTrue(_pgrep(sleeping(733)) and _pgrep(sleeping(734)), "the suite never started")
        marker = f"flake-stress-load-{process.pid}"
        self.assertEqual(len(_pgrep(marker)), 1, "the busy loop did not start")
        os.kill(process.pid, signal.SIGKILL)
        process.wait()
        deadline = time.monotonic() + 10
        while time.monotonic() < deadline and (_pgrep(sleeping(733)) or _pgrep(sleeping(734)) or _pgrep(marker)):
            time.sleep(0.1)
        self.assertEqual(_pgrep(sleeping(733)), [])
        self.assertEqual(_pgrep(sleeping(734)), [])
        self.assertEqual(_pgrep(marker), [], "a busy loop survived SIGKILL of the script")


class CutOff(unittest.TestCase):
    """A job that hits its timeout, or is cancelled, still leaves results, a summary and no children."""

    def setUp(self):
        self.directory = Path(tempfile.mkdtemp())
        self.addCleanup(lambda: __import__("shutil").rmtree(self.directory, ignore_errors=True))
        self.out = self.directory / "out"

    def start(self, tag):
        """The script on two suites: `done` finishes (one failure, so one row) and `stuck` never does."""
        import subprocess
        script = self.directory / "fake.py"
        script.write_text(FAKE_SUITE, encoding="utf-8")
        counter = self.directory / "count"
        counter.write_text("2", encoding="utf-8")  # the next run is the 3rd: `fake::flaky` fails
        process = subprocess.Popen([sys.executable, str(HERE / "flake-stress.py"), "--runs", "1", "--out", str(self.out),
                                    "--load", str(one_worker()),
                                    "--suite", f"done={sys.executable} {script} {counter}",
                                    "--suite", f"stuck=sh -c 'sleep {mark(tag)} & sleep {mark(tag + 1)} & wait'"],
                                   stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        self.addCleanup(lambda: process.poll() is None and process.kill())
        self.addCleanup(lambda: [stream.close() for stream in (process.stdout, process.stderr)])
        deadline = time.monotonic() + 20
        while time.monotonic() < deadline and not (_pgrep(sleeping(tag)) and _pgrep(sleeping(tag + 1))):
            time.sleep(0.1)
        self.assertTrue(_pgrep(sleeping(tag)), "the stuck suite never started")
        return process

    def test_sigterm_or_sigint_mid_run_leaves_a_partial_summary_and_no_children(self):
        import signal
        for tag, number in ((741, signal.SIGTERM), (743, signal.SIGINT)):
            with self.subTest(signal=number.name):
                process = self.start(tag)
                os.kill(process.pid, number)
                try:
                    stdout, _ = process.communicate(timeout=30)
                except Exception:
                    process.kill()
                    raise
                self.assertEqual(process.returncode, 128 + number, "exit code 128 + the signal")
                summary = (self.out / "summary.md").read_text()
                self.assertIn(f"**PARTIAL: stopped by {number.name} before every run finished.**", summary)
                self.assertIn("cut off while running: stuck run 1", summary)
                # The finished `done` run is in all three files; the cut-off one is named, not counted.
                self.assertIn("| `fake::flaky` | app | 1 of 1 |", summary)
                rows = [json.loads(line) for line in (self.out / "results.jsonl").read_text().splitlines()]
                self.assertEqual([(r["suite"], r["test"]) for r in rows], [("done", "fake::flaky")])
                meta = json.loads((self.out / "meta.json").read_text())
                self.assertEqual(meta["runs_per_suite"], {"done": 1})
                self.assertEqual(meta["interrupted_run"], "stuck run 1")
                self.assertIn(f"stopped by {number.name}", meta["partial"])
                self.assertIn("PARTIAL", stdout)
                self.assertEqual(_gone(sleeping(tag), sleeping(tag + 1)), [], "the suite's tree survived")
                self.assertEqual(_gone(f"flake-stress-load-{process.pid}"), [], "a busy loop survived")

    def test_sigkill_after_a_run_still_leaves_that_runs_summary(self):
        import signal
        process = self.start(745)
        os.kill(process.pid, signal.SIGKILL)
        process.wait()
        summary = (self.out / "summary.md").read_text()
        self.assertIn("**PARTIAL: the script has not finished", summary)
        self.assertIn("| `fake::flaky` | app | 1 of 1 |", summary)
        self.assertEqual(len((self.out / "results.jsonl").read_text().splitlines()), 1)
        subprocess_cleanup = (_pgrep(sleeping(745)) + _pgrep(sleeping(746)))
        deadline = time.monotonic() + 10
        while subprocess_cleanup and time.monotonic() < deadline:
            time.sleep(0.1)
            subprocess_cleanup = (_pgrep(sleeping(745)) + _pgrep(sleeping(746)))
        self.assertEqual(subprocess_cleanup, [])

    def run_script(self, *args):
        with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
            return stress.main([*args, "--out", str(self.out)])

    def test_hanging_suites_cannot_use_up_the_budget(self):
        # Two suites that hang, 3 runs each, 3 s timeout, 6 s budget: only the first starts, the
        # second finds less than one timeout left; nothing after it starts.
        code = self.run_script("--runs", "3", "--timeout", "3", "--budget", "6",
                               "--suite", f"first=sleep {mark(747)}", "--suite", f"second=sleep {mark(748)}")
        self.assertEqual(code, 0, "a hang is data, and a budget stop is not a harness error")
        meta = json.loads((self.out / "meta.json").read_text())
        self.assertEqual(meta["runs_per_suite"], {"first": 1})
        self.assertEqual(meta["not_started"], ["second run 1", "first run 2", "second run 2", "first run 3", "second run 3"])
        self.assertIsNone(meta["partial"], "the script finished: the budget stop is listed, not a cut-off")
        summary = (self.out / "summary.md").read_text()
        self.assertIn("not started, less of the 6.0 s budget was left than one suite timeout (3.0 s): second run 1, first run 2", summary)
        self.assertIn("| `(first suite)` | unknown | 1 of 1 |", summary)
        self.assertFalse((self.out / "logs" / "second-run1.log").exists())
        self.assertEqual(_gone(sleeping(747)), [])

    def test_the_prepare_steps_get_what_is_left_of_the_budget(self):
        # --timeout 5 is larger than the 2 s budget only as a distinguishing value (not a
        # widened wait — the suite never runs): any reported prepare timeout <= 2.0 s can
        # therefore only come from the remaining budget, never from --timeout.
        code = self.run_script("--runs", "1", "--timeout", "5", "--budget", "2",
                               "--prepare", f"sleep {mark(749)}", "--suite", "never=sleep 1")
        self.assertEqual(code, 2)
        found = re.search(r"prepare step 1 failed \(no result within the (\d+\.\d) s timeout\)",
                          (self.out / "summary.md").read_text())
        self.assertIsNotNone(found, "the prepare step's timeout is not reported")
        self.assertLessEqual(float(found.group(1)), 2.0)
        self.assertFalse((self.out / "logs" / "never-run1.log").exists())

    def test_a_budget_needs_a_timeout(self):
        with contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit) as stop:
            stress.main(["--budget", "10", "--out", str(self.out), "--suite", "x=true"])
        self.assertEqual(stop.exception.code, 2)


class Trend(unittest.TestCase):
    def runs(self):
        old = {"id": "10", "date": "2026-12-16", "sha": "aaa", "suites": {"app": 3},
               "rows": [{"suite": "app", "test": "steady", "run": 1}, {"suite": "app", "test": "old", "run": 2}]}
        mid = {"id": "11", "date": "2026-12-17", "sha": "bbb", "suites": {"app": 3},
               "rows": [{"suite": "app", "test": "steady", "run": 1}, {"suite": "app", "test": "steady", "run": 3}]}
        new = {"id": "12", "date": "2026-12-18", "sha": "ccc", "suites": {"app": 3},
               "rows": [{"suite": "app", "test": "fresh", "run": 2}, {"suite": "app", "test": "steady", "run": 2}]}
        return [old, mid, new]

    def test_new_tests_are_listed_first_and_rates_are_k_of_n(self):
        table = trend.trend_rows(self.runs())
        self.assertEqual([r["test"] for r in table], ["fresh", "steady", "old"])
        self.assertTrue(table[0]["new"])
        self.assertFalse(table[1]["new"])
        self.assertEqual(table[1]["cells"], ["1/3", "2/3", "1/3"])
        self.assertEqual(table[2]["cells"], ["1/3", "0/3", "0/3"])
        self.assertEqual(table[0]["cells"], ["0/3", "0/3", "1/3"])

    def test_render_and_loading(self):
        text = trend.render(self.runs())
        self.assertIn("NEW `fresh`", text.splitlines()[4])
        with tempfile.TemporaryDirectory() as directory:
            run = Path(directory, "12", "flake-stress-linux")
            run.mkdir(parents=True)
            run.joinpath("results.jsonl").write_text(json.dumps({"suite": "app", "test": "t", "run": 1}) + "\n")
            run.joinpath("meta.json").write_text(json.dumps({"runs_per_suite": {"app": 3}, "commit": "ddd",
                                                             "started": "2026-12-18T03:00:00Z"}))
            loaded = trend.load_run_directory(Path(directory, "12"), "12")
            self.assertEqual((loaded["suites"], loaded["sha"], len(loaded["rows"])), ({"app": 3}, "ddd", 1))

    def test_a_directory_without_results_is_skipped(self):
        with tempfile.TemporaryDirectory() as directory:
            self.assertIsNone(trend.load_run_directory(Path(directory), "1"))



class Review1238(unittest.TestCase):
    """Findings of the #1238 review, each pinned by a test that fails without its fix."""

    def setUp(self):
        self.directory = Path(tempfile.mkdtemp())
        self.addCleanup(lambda: __import__("shutil").rmtree(self.directory, ignore_errors=True))
        self.out = self.directory / "out"

    def run_script(self, *args):
        with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
            return stress.main([*args, "--out", str(self.out)])

    def meta(self):
        return json.loads((self.out / "meta.json").read_text())

    def rows(self):
        return [json.loads(line) for line in (self.out / "results.jsonl").read_text().splitlines()]

    def script(self, name, body):
        path = self.directory / name
        path.write_text(f"#!{sys.executable}\n" + textwrap.dedent(body), encoding="utf-8")
        path.chmod(0o755)
        return path

    def test_a_test_binary_run_directly_is_parsed_without_a_cargo_header(self):
        binary = self.script("app-0123456789abcdef", """\
            print("running 2 tests")
            print("test a::one ... ok")
            print("test a::two ... FAILED")
            print("failures:")
            print("---- a::two stdout ----")
            print("thread 'a::two' (1) panicked at a.rs:1:1:")
            print("boom")
            print("failures:")
            print("    a::two")
            print("test result: FAILED. 1 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s")
            raise SystemExit(101)
        """)
        self.assertEqual(self.run_script("--runs", "1", "--suite", f"direct={binary} --format=pretty"), 0)
        self.assertEqual([(r["binary"], r["binary_id"], r["test"]) for r in self.rows()],
                         [("app", "app-0123456789abcdef", "a::two")])
        self.assertEqual(self.meta()["runs_per_binary"], {"direct|app-0123456789abcdef": 1})
        self.assertEqual(self.meta()["errors"], [])

    def test_binaries_that_share_a_label_keep_their_own_counts(self):
        # Two crates' `it` binaries: each ran once and failed once, in different runs.
        rows = [{"run": 1, "suite": "core", "binary": "it", "binary_id": "it-aaaaaaaa", "test": "x", "cause": "unknown"},
                {"run": 2, "suite": "core", "binary": "it", "binary_id": "it-bbbbbbbb", "test": "y", "cause": "unknown"}]
        text = stress.summarize(rows, {"core": 2}, {"runs_per_binary": {"core|it-aaaaaaaa": 1, "core|it-bbbbbbbb": 1}})
        self.assertNotIn("2 of 1", text)
        self.assertIn("| core | it (it-aaaaaaaa) | 1 | 1 | 1 of 1 |", text)
        self.assertIn("| core | it (it-bbbbbbbb) | 1 | 1 | 1 of 1 |", text)
        self.assertIn("| `x` | it (it-aaaaaaaa) | 1 of 1 |", text)

    def test_a_signal_while_a_process_registers_still_kills_it(self):
        def refuse(line):
            raise stress.Stopped(15)
        # A name only this run uses: a group an earlier run leaked must not fail this one.
        sleep = f"sleep 754.{os.getpid()}"
        with mock.patch.object(stress.WATCHDOG_INSTANCE, "send", refuse):
            with self.assertRaises(stress.Stopped):
                stress.run_command(["sh", "-c", f"{sleep} & wait"], self.directory / "log", None)
            self.assertEqual(_gone(f"^{re.escape(sleep)}$"), [], "the suite's group outlived a signal during its registration")
            load = stress.Load(one_worker())
            with self.assertRaises(stress.Stopped):
                load.start()
            self.assertEqual(_gone(f"flake-stress-load-{os.getpid()}"), [], "a busy loop outlived its registration")

    def test_no_prepare_step_starts_after_the_budget_is_used_up(self):
        marker = self.directory / "second-started"
        code = self.run_script("--runs", "1", "--timeout", "1", "--budget", "1", "--prepare", "sleep 755",
                               "--prepare", f"touch {marker}", "--suite", "never=true")
        self.assertEqual(code, 2)
        self.assertFalse(marker.exists(), "a prepare step started after the budget was used up")
        self.assertTrue(any("prepare step 2 not started" in error for error in self.meta()["errors"]), self.meta()["errors"])

    def test_a_signal_while_a_run_is_published_keeps_its_count_and_rows_together(self):
        import signal
        script = self.directory / "fake.py"
        script.write_text(FAKE_SUITE, encoding="utf-8")
        original_binaries, original_dumps = stress.binaries_run, stress.json.dumps
        sent = []

        def signal_once(*args, **kwargs):
            if not sent:
                sent.append(True)
                os.kill(os.getpid(), signal.SIGTERM)

        def while_parsing(*args, **kwargs):
            signal_once()
            return original_binaries(*args, **kwargs)

        def while_writing(value, *args, **kwargs):
            if isinstance(value, dict) and "run" in value:
                signal_once()
            return original_dumps(value, *args, **kwargs)

        for where, patch in (("while parsing", mock.patch.object(stress, "binaries_run", while_parsing)),
                             ("while writing its rows", mock.patch.object(stress.json, "dumps", while_writing))):
            with self.subTest(where):
                sent.clear()
                counter = self.directory / "count"
                counter.write_text("2", encoding="utf-8")  # this run is the 3rd: `fake::flaky` fails, one row
                with patch:
                    code = self.run_script("--runs", "1", "--suite", f"done={sys.executable} {script} {counter}")
                self.assertEqual(code, 128 + signal.SIGTERM)
                counted = self.meta()["runs_per_suite"].get("done", 0)
                self.assertEqual(counted, len({r["run"] for r in self.rows()}), "a run counted without its rows")
                if not counted:
                    self.assertEqual(self.meta()["interrupted_run"], "done run 1", "the left-out run is not named")

    def test_a_test_process_crash_is_data_not_a_harness_error(self):
        crash = self.script("crash.py", """\
            print("     Running tests/app/main.rs (target/debug/deps/app-0123456789abcdef)")
            print("running 1 test")
            print("error: test failed, to rerun pass `-p iptv-app --test app`")
            print("error: process didn't exit successfully: `/x/app-0123456789abcdef` (signal: 11, SIGSEGV: invalid memory reference)")
            raise SystemExit(101)
        """)
        self.assertEqual(self.run_script("--runs", "1", "--suite", f"crash={sys.executable} {crash}"), 0)
        self.assertEqual([r["test"] for r in self.rows()], ["(app process crashed)"])
        self.assertEqual(self.meta()["errors"], [])
        # A command that never reached a test binary is still a broken harness.
        broken = self.script("broken.py", "print('error: could not compile `iptv-app`')\nraise SystemExit(101)\n")
        self.assertEqual(self.run_script("--runs", "1", "--suite", f"broken={sys.executable} {broken}"), 2)

    def test_one_worker_fixtures_start_one_process_on_any_cpu_count(self):
        started = []

        class Process:
            pid = 0

        def popen(*args, **kwargs):
            started.append(args)
            return Process()

        for cpus in range(1, 513):
            started.clear()
            load = stress.Load(one_worker(cpus))
            with mock.patch.object(stress.os, "cpu_count", return_value=cpus), \
                    mock.patch.object(stress.subprocess, "Popen", popen), \
                    mock.patch.object(stress.WATCHDOG_INSTANCE, "send", lambda line: None), \
                    mock.patch.object(stress.atexit, "register", lambda function: None):
                self.assertEqual(load.start(), 1, f"{cpus} CPUs")
            self.assertEqual(len(started), 1)

    def test_the_stress_steps_keep_the_guide_read_deadline_and_no_wait_scale(self):
        workflow = (HERE.parents[1] / ".github/workflows/flake-stress.yml").read_text()
        steps = re.findall(r"- name: Stress the suites\n((?:        .*\n)+)", workflow)
        self.assertEqual(len(steps), 3, "linux, targeted, and macos stress steps")
        for step in steps:
            # The app suite's isolated.rs turns the deadline off when the variable is unset.
            deadline = re.search(r"^\s+IPTV_TEST_QUERY_DEADLINE: '?([^'\n]*)'?$", step, re.MULTILINE)
            self.assertTrue(deadline and deadline.group(1) not in ("", "off"), step)
            self.assertNotRegex(step, r"^\s+IPTV_TEST_WAIT_SCALE:", step)

    def test_nightly_targeted_repeats_and_weekly_cross_platform_schedule_are_bounded(self):
        workflow = (HERE.parents[1] / ".github/workflows/flake-stress.yml").read_text()
        self.assertEqual(
            re.findall(r"^\s+- cron: '([^']+)'", workflow, re.MULTILINE),
            ["17 3 * * *", "43 4 * * 0"],
            "nightly Linux (+ targeted) and weekly Sunday macOS schedules without duplicates",
        )
        self.assertRegex(workflow, r"options:\s*\[linux,\s*macos,\s*both,\s*targeted\]")
        self.assertRegex(workflow, r"(?m)^\s+runs:\n")
        self.assertRegex(workflow, r"(?m)^\s+load:\n")

        jobs_section = workflow.split("\njobs:\n", 1)[1]
        jobs = dict(re.findall(r"^  ([a-z]+):\n((?:    .*\n|\n)+)", jobs_section, re.MULTILINE))
        self.assertEqual(set(jobs), {"linux", "targeted", "macos"})
        # Dispatching `targeted` must not trigger the full-suite linux or macos jobs.
        self.assertNotIn("inputs.platform != 'macos'", jobs["linux"])
        self.assertIn("inputs.platform == 'linux' || inputs.platform == 'both'", jobs["linux"])
        self.assertNotIn("inputs.platform != 'linux'", jobs["macos"])
        self.assertIn("inputs.platform == 'macos' || inputs.platform == 'both'", jobs["macos"])

        targeted = jobs["targeted"]
        self.assertIn("runs-on: ubuntu-24.04", targeted)
        self.assertIn("timeout-minutes: 60", targeted)
        self.assertIn("github.event.schedule == '17 3 * * *'", targeted)
        self.assertIn("inputs.platform == 'targeted'", targeted)
        self.assertIn("RUNS: ${{ inputs.runs || '50' }}", targeted)
        self.assertIn("LOAD: ${{ inputs.load || '1' }}", targeted)
        self.assertIn("--timeout 180 --budget 1800", targeted)
        self.assertIn("name: flake-stress-targeted-linux-${{ github.run_attempt }}", targeted)
        # Artifact name must stay distinct from flake-trend.py's full-suite pattern.
        self.assertIsNone(trend.ARTIFACT.fullmatch("flake-stress-targeted-linux-1"))
        # Every targeted suite must pass explicit test filters (never amplify the full suite 50x).
        suites = re.findall(r'--suite "([^"]+)"', targeted)
        self.assertGreaterEqual(len(suites), 2)
        for suite in suites:
            self.assertRegex(suite, r"-- --format=pretty(?:\s+--test-threads \d+)?\s+[a-z0-9_:]+", suite)


class TrendReview1238(unittest.TestCase):
    def artifact(self, root, name, rows, **meta):
        directory = Path(root, name)
        directory.mkdir(parents=True)
        directory.joinpath("results.jsonl").write_text("".join(json.dumps(row) + "\n" for row in rows))
        directory.joinpath("meta.json").write_text(json.dumps({"commit": "abc", "started": "2026-12-18T03:00:00Z", **meta}))

    def test_a_binary_rate_uses_that_binarys_runs_and_a_binary_that_did_not_run_has_no_sample(self):
        row = {"suite": "core", "binary": "it", "binary_id": "it-b", "test": "x", "run": 2}
        early = {"id": "1", "date": "2026-12-17", "sha": "a", "suites": {"core": 3}, "rows": [],
                 "binaries": {"core|it-a": 3}}
        late = {"id": "2", "date": "2026-12-18", "sha": "b", "suites": {"core": 3}, "rows": [row],
                "binaries": {"core|it-a": 3, "core|it-b": 2}}
        self.assertEqual(trend.trend_rows([early, late])[0]["cells"], ["not run", "1/2"])

    def test_attempts_and_platforms_keep_their_identity(self):
        with tempfile.TemporaryDirectory() as directory:
            failure = {"suite": "app", "binary": "app", "binary_id": "app-1", "test": "t", "run": 1}
            counts = {"runs_per_suite": {"app": 3}, "runs_per_binary": {"app|app-1": 3}}
            self.artifact(directory, "7/flake-stress-linux-1", [failure], **counts)
            self.artifact(directory, "7/flake-stress-linux-2", [failure], **counts)
            self.artifact(directory, "7/flake-stress-macos-1", [failure], **counts)
            runs = trend.load_all(directory, "linux")
            self.assertEqual(trend.trend_rows(runs)[0]["cells"], ["2/6"])

    def test_a_run_that_is_not_clean_evidence_is_marked(self):
        with tempfile.TemporaryDirectory() as directory:
            self.artifact(directory, "8/flake-stress-linux-1", [], runs_per_suite={"app": 1}, runs_per_binary={},
                          partial="stopped by SIGTERM before every run finished", errors=["app run 1: no test ran"])
            text = trend.render(trend.load_all(directory, "linux"))
        self.assertNotIn("No test failed in any of these runs.", text)
        self.assertIn("not complete evidence", text)
        self.assertIn("partial (stopped by SIGTERM", text)
        self.assertIn("1 harness error(s)", text)

    def test_the_last_k_scheduled_runs_of_the_platform_are_downloaded_and_then_removed(self):
        calls, made = [], []

        def gh(*args):
            calls.append(args)
            if args[:2] == ("run", "list"):
                return json.dumps([{"databaseId": n, "status": "completed"} for n in (5, 4, 3, 2, 1)])
            run, target = args[2], Path(args[args.index("-D") + 1])
            if run in ("5", "3"):  # macOS-only runs: no linux artifact
                raise trend.subprocess.CalledProcessError(1, "gh", stderr="no artifact matches")
            made.append(target)
            target.joinpath("flake-stress-linux-1").mkdir(parents=True)
            target.joinpath("flake-stress-linux-1", "results.jsonl").write_text("")
            target.joinpath("flake-stress-linux-1", "meta.json").write_text(json.dumps({"runs_per_suite": {"app": 3}}))
            return ""

        with mock.patch.object(trend, "gh", gh), contextlib.redirect_stdout(io.StringIO()), \
                contextlib.redirect_stderr(io.StringIO()):
            self.assertEqual(trend.main(["--runs", "2", "--platform", "linux"]), 0)
        listing = calls[0]
        self.assertIn("--event", listing)
        self.assertEqual(listing[listing.index("--event") + 1], "schedule")
        self.assertEqual([call[2] for call in calls[1:]], ["5", "4", "3", "2"], "stops at K runs of the platform")
        self.assertTrue(made and not any(path.exists() for path in made), "the downloads were left behind")


if __name__ == "__main__":
    unittest.main()
