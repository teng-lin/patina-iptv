#!/usr/bin/env python3
"""Check the memory judge on made-up windows. Runs no NSH."""
import unittest

import memory


def windows(work, rust=0, js=0, recorded=0):
    count, actions, _ = memory.WORK[work]
    # A sawtooth on top, as the style caches make. Its floor is what counts.
    return [{"window": n, "actions": n * actions, "recorded": recorded,
             "rustBytes": 5_000_000 + n * actions * rust + (n % 2) * 900,
             "jsBytes": 3_000_000 + n * actions * js} for n in range(1, count + 1)]


class Judge(unittest.TestCase):
    def test_flat_memory_passes(self):
        for work in memory.WORK:
            self.assertEqual(memory.judge(windows(work), work, "clear")[1], [])

    def test_growth_is_per_action(self):
        self.assertEqual(memory.judge(windows("walk", js=500), "walk", "clear")[0]["js-growth"], 500)

    def test_each_limit_breaks_alone(self):
        for work, limits in memory.LIMITS.items():
            for name, key in (("rust-growth", "rust"), ("js-growth", "js")):
                for factor, broken in ((0.8, []), (1.2, [name])):
                    samples = windows(work, **{key: int(limits[name] * factor)})
                    self.assertEqual(memory.judge(samples, work, "clear")[1], broken, (work, name, factor))

    def test_warm_up_is_ignored(self):
        samples = windows("walk")
        samples[0]["rustBytes"] = samples[1]["rustBytes"] = 1000
        self.assertEqual(memory.judge(samples, "walk", "clear")[1], [])

    def refused(self, samples, mode="clear"):
        with self.assertRaises(memory.Unusable):
            memory.judge(samples, "walk", mode)

    def test_refuses_missing_or_reordered_windows(self):
        self.refused([])
        self.refused(windows("walk")[:-1])
        self.refused(windows("walk")[::-1])

    def test_refuses_damaged_values(self):
        for key, value in (("rustBytes", 0), ("jsBytes", None), ("actions", 7), ("recorded", True)):
            samples = windows("walk")
            samples[3][key] = value
            self.refused(samples)

    def test_refuses_the_wrong_command_record(self):
        self.refused(windows("walk", recorded=5))
        self.refused(windows("walk"), "keep")


if __name__ == "__main__":
    unittest.main()
