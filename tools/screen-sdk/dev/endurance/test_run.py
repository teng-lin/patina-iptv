#!/usr/bin/env python3
"""Limits and refusals of run.py. Needs no NSH: python3 -B test_run.py"""
from pathlib import Path
import sys
import tempfile
import unittest

import run

CYCLES = 40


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

    def test_a_hung_child_is_stopped(self):
        with self.assertRaisesRegex(run.Unusable, "no result"):
            run.isolated(["sleep", "60"], self.temp, None, self.temp / "log", 0.2)

    def test_no_network_inside(self):
        code = "import socket;print([n for _, n in socket.if_nameindex()])"
        status = run.isolated([sys.executable, "-c", code], self.temp, None, self.temp / "log", 30)
        self.assertEqual((status, (self.temp / "log").read_text().strip()), (0, "['lo']"))


if __name__ == "__main__":
    unittest.main()
