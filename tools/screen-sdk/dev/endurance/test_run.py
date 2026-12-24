#!/usr/bin/env python3
"""Limits and refusals of run.py. Needs no NSH: python3 -B test_run.py"""
import hashlib
from pathlib import Path
import subprocess
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import run

CYCLES = 40
PASS = "1 test: 1 passed, 0 failed\n"
FAIL = "1 test: 0 passed, 1 failed\n"
ROLLBACK = "Error: ENDURANCE rollback: synthetic failed draw\n"


def samples(cycles=CYCLES, rss=lambda n: 85000, alive=lambda n: 1, ops=lambda n: 35600 + 90 * (n % 2)):
    return [{"cycle": n, "rssKib": rss(n), "alive": alive(n), "guideMounts": 3 * n, "navigationOps": ops(n)}
            for n in range(1, cycles + 1)]


class Judge(unittest.TestCase):
    def broken(self, **shape):
        return run.judge(samples(**shape), CYCLES)[1]

    def test_steady_run_passes(self):
        self.assertEqual(self.broken(), [])

    def test_each_limit_on_both_sides(self):
        limit = run.LIMITS["rss-growth"]
        self.assertEqual(self.broken(rss=lambda n: 85000 + limit * n), [])
        self.assertEqual(self.broken(rss=lambda n: 85000 + (limit + 1) * n), ["rss-growth"])
        self.assertEqual(self.broken(alive=lambda n: run.LIMITS["retained-mounts"]), [])
        self.assertEqual(self.broken(alive=lambda n: run.LIMITS["retained-mounts"] + 1), ["retained-mounts"])
        self.assertEqual(self.broken(ops=lambda n: 1000 if n <= 20 else 1019), [])
        self.assertEqual(self.broken(ops=lambda n: 1000 if n <= 20 else 1021), ["navigation-work"])

    def test_reporting_precision_does_not_hide_limit_violations(self):
        self.assertEqual(self.broken(rss=lambda n: 85000 + 64.001 * n), ["rss-growth"])
        self.assertEqual(self.broken(ops=lambda n: 100000 if n <= 20 else 102001), ["navigation-work"])

    def test_cycle_indices_must_be_integers_in_objects(self):
        good = samples()
        for first in ([], {**good[0], "cycle": True}, {**good[0], "cycle": 1.0}):
            with self.subTest(first=first), self.assertRaises(run.Unusable):
                run.judge([first, *good[1:]], CYCLES)

    def test_a_long_run_has_the_tighter_memory_limit(self):
        def leak(per_cycle, cycles):
            return run.judge(samples(cycles, rss=lambda n: 85000 + per_cycle * n), cycles)[1]
        self.assertEqual(leak(20, 40), [])
        self.assertEqual(leak(20, 200), ["rss-growth"])
        self.assertEqual(leak(8, 200), [])

    def test_warm_up_and_a_spike_do_not_count_but_a_late_leak_does(self):
        self.assertEqual(self.broken(rss=lambda n: 60000 + 5000 * min(n, 5)), [])
        self.assertEqual(self.broken(rss=lambda n: 85000 + (50000 if n == 30 else 0)), [])
        self.assertEqual(self.broken(rss=lambda n: 85000 + 100 * max(0, n - 18)), ["rss-growth"])

    def test_missing_or_damaged_samples_are_unusable_not_a_pass(self):
        good = samples()
        damaged = [[], good[:-1], good[1:], good[:5] + good[6:], good + good[-1:]]
        for key, value in (("rssKib", 0), ("rssKib", float("nan")), ("alive", None), ("navigationOps", 0),
                           ("navigationOps", "9"), ("guideMounts", 1)):
            damaged.append([*good[:20], {**good[20], key: value}, *good[21:]])
        for case in damaged:
            with self.subTest(len(case)), self.assertRaises(run.Unusable):
                run.judge(case, CYCLES)
        with self.assertRaises(run.Unusable):
            run.judge(samples(10), 10)


class Staging(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.temp = Path(temp.name)

    def test_only_the_pinned_guides_are_staged(self):
        for guide in run.GUIDES:
            (self.temp / guide).mkdir()
            (self.temp / guide / "Plugin.js").write_text("export const api = 5;\n")
        with self.assertRaisesRegex(run.Unusable, "not the build pinned"):
            run.stage(self.temp / "project", self.temp, CYCLES, 12, self.temp / "samples.jsonl", None)

    def test_staging_keeps_gallery_allowlist_and_changes_only_the_intended_restore(self):
        code = b"export const api = 5;\n"
        approved = {guide: hashlib.sha256(code).hexdigest() for guide in run.GUIDES}
        for guide in run.GUIDES:
            (self.temp / guide).mkdir()
            (self.temp / guide / "Plugin.js").write_bytes(code)
        with patch.object(run, "pins", return_value=approved):
            for fault in (None, "no-rollback", "no-reload-rollback"):
                run.stage(self.temp / (fault or "clean"), self.temp, CYCLES, 12, self.temp / "samples.jsonl", fault)
        clean = self.temp / "clean"
        gallery = (clean / "GuideGallery.tsx").read_text()
        self.assertEqual(gallery, (run.MIXED / "GuideGallery.tsx").read_text())
        self.assertIn('e.id === "cinema" || e.id === "uhf"', gallery)
        for fault in ("broken", "refused", "offline"):
            self.assertNotIn(f'e.id === "{fault}"', gallery)
        for fault, source, text, removed in (
            ("no-rollback", "GuideGallery.tsx", gallery, "        apply(rollback, original);\n"),
            ("no-reload-rollback", "PluginReload.ts", (clean / "PluginReload.ts").read_text(),
             "          try {\n            host.install(active);\n"),
        ):
            with self.subTest(fault):
                staged = (self.temp / fault / source).read_text()
                replacement = "          try {\n" if fault == "no-reload-rollback" else ""
                self.assertEqual(staged, text.replace(removed, replacement, 1))

    def test_every_source_fault_still_finds_its_line(self):
        for fault, (name, old, new, _) in run.BROKEN_SOURCES.items():
            with self.subTest(fault):
                self.assertEqual((run.MIXED / name).read_text(encoding="utf-8").count(old), 1)
                self.assertNotEqual(old, new)

    def test_a_moved_line_is_unusable(self):
        path = self.temp / "a.ts"
        for text in ("", "x x"):
            path.write_text(text)
            with self.assertRaises(run.Unusable):
                run.replace_once(path, "x", "y")

    @unittest.skipUnless(sys.platform == "linux", "needs Linux unshare")
    def test_a_hung_child_is_stopped(self):
        with self.assertRaisesRegex(run.Unusable, "no result"):
            run.isolated(["sleep", "60"], self.temp, None, self.temp / "log", 0.2)

    @unittest.skipUnless(sys.platform == "linux", "needs Linux unshare")
    def test_no_network_inside(self):
        code = "import socket;print([n for _, n in socket.if_nameindex()])"
        status = run.isolated([sys.executable, "-c", code], self.temp, None, self.temp / "log", 30)
        self.assertEqual((status, (self.temp / "log").read_text().strip()), (0, "['lo']"))


class ScenarioEvidence(unittest.TestCase):
    def invoke(self, check_output, test_output, status, fault=None):
        def command(argv, cwd, env, log, timeout):
            if argv[1] == "check":
                with log.open("a") as stream:
                    stream.write(check_output)
                return 0
            with log.open("a") as stream:
                stream.write(test_output)
            return status

        with (
            tempfile.TemporaryDirectory() as temp,
            patch.object(run.offline, "executable", return_value="/unused/nsh"),
            patch.object(run.offline, "compiler", return_value="/unused/tsc"),
            patch.object(run, "stage", return_value={}),
            patch.object(run, "isolated", side_effect=command),
        ):
            root = Path(temp)
            options = SimpleNamespace(packages=root, steps=12, timeout=30)
            return run.run(options, root / "out", CYCLES, fault, "reload")

    def test_clean_and_expected_fault(self):
        self.assertEqual(self.invoke("", PASS, 0)["broken"], [])
        self.assertEqual(self.invoke("", ROLLBACK + FAIL, 1, "no-reload-rollback")["broken"], ["rollback"])

    def test_typecheck_output_cannot_supply_a_test_result(self):
        for check_output, status in ((PASS, 0), (ROLLBACK, 1)):
            with self.subTest(status=status), self.assertRaises(run.Unusable):
                self.invoke(check_output, "runner stopped\n", status)

    def test_incomplete_or_conflicting_test_output_is_unusable(self):
        for output, status in (
            ("compiler diagnostic: 1 passed a parameter\n", 0),
            (ROLLBACK, 1),
            (PASS + PASS, 0),
            (ROLLBACK + PASS, 0),
            (ROLLBACK + ROLLBACK + FAIL, 1),
            (ROLLBACK + FAIL, -9),
        ):
            with self.subTest(output=output, status=status), self.assertRaises(run.Unusable):
                self.invoke("", output, status, "no-reload-rollback")


class ProcessCleanup(unittest.TestCase):
    def test_group_is_cleaned_even_after_leader_exits(self):
        with (
            tempfile.TemporaryDirectory() as temp,
            patch.object(run.subprocess, "Popen") as launch,
            patch.object(run.os, "killpg") as kill,
        ):
            root = Path(temp)
            child = launch.return_value
            child.pid = 12345
            child.poll.return_value = 0
            child.wait.return_value = 0
            self.assertEqual(run.isolated(["synthetic"], root, {}, root / "log", 30), 0)
            self.assertTrue(launch.call_args.kwargs["start_new_session"])
            kill.assert_called_once_with(child.pid, run.signal.SIGKILL)

    def test_timeout_still_kills_the_group_and_reaps_the_leader(self):
        with (
            tempfile.TemporaryDirectory() as temp,
            patch.object(run.subprocess, "Popen") as launch,
            patch.object(run.os, "killpg") as kill,
        ):
            root = Path(temp)
            child = launch.return_value
            child.pid = 12345
            child.poll.return_value = None
            child.wait.side_effect = [subprocess.TimeoutExpired("synthetic", 30), -9]
            with self.assertRaisesRegex(run.Unusable, "no result"):
                run.isolated(["synthetic"], root, {}, root / "log", 30)
            kill.assert_called_once_with(child.pid, run.signal.SIGKILL)
            self.assertEqual(child.wait.call_count, 2)


class Controls(unittest.TestCase):
    def invoke(self, outcomes):
        with tempfile.TemporaryDirectory() as temp, patch.object(run, "together", side_effect=outcomes) as batch:
            root = Path(temp)
            with patch.object(sys, "argv", ["run.py", "--packages", temp, "--out", str(root / "out"), "--controls"]):
                status = run.main()
            return status, [call.args[1] for call in batch.call_args_list]

    def test_red_clean_batch_does_not_launch_fault_engines(self):
        status, batches = self.invoke([False])
        self.assertEqual(status, 1)
        self.assertEqual(batches, [[("endurance", None), ("reload", None)]])

    def test_green_clean_batch_runs_every_fault_once(self):
        status, batches = self.invoke([True, True])
        self.assertEqual(status, 0)
        self.assertEqual(batches[0], [("endurance", None), ("reload", None)])
        self.assertCountEqual(batches[1], [
            ("reload" if fault in run.RELOAD_FAULTS else "endurance", fault) for fault in run.FAULTS
        ])


if __name__ == "__main__":
    unittest.main()
