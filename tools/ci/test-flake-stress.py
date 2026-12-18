#!/usr/bin/env python3
"""Synthetic tests for flake-stress.py and flake-trend.py."""
import contextlib
import importlib.util
import io
import json
import os
import sys
import tempfile
import textwrap
import time
import unittest
from pathlib import Path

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
wait_for(`text:Ready`) never happened; clock=manual app_time_moved=0 ms {SUFFIX}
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
        self.assertEqual(results[-1]["passed"], 1)
        self.assertEqual(results[-1]["failed"], 1)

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
        load = stress.Load(1.0 / (os.cpu_count() or 1))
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
                code = stress.main(["--runs", "1", "--load", str(1.0 / (os.cpu_count() or 1)), "--out", out,
                                    "--suite", "x=/nonexistent/binary"])
            self.assertEqual(code, 2)
            time.sleep(0.2)
            self.assertEqual(_busy_children(), before)


def _busy_children():
    """The busy loops that are children of this process."""
    import subprocess
    done = subprocess.run(["pgrep", "-P", str(os.getpid()), "-f", "while True: pass"], capture_output=True, text=True)
    return done.stdout.split()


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


if __name__ == "__main__":
    unittest.main()
