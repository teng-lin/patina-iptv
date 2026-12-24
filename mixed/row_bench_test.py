#!/usr/bin/env python3
"""The row benchmark must notice rows that differ, and its own missing inputs."""

import copy
import unittest

import row_bench

ARM = {"clicked": "Test Channel 004", "pictures": [["News box 1", "News box 2"], ["Sport box 1"]]}


class RowBench(unittest.TestCase):
    def test_equal_arms_have_no_difference(self):
        self.assertEqual(row_bench.differences(ARM, copy.deepcopy(ARM)), [])

    def test_moved_missing_and_doubled_boxes_and_another_click_are_differences(self):
        for change in (
            lambda arm: arm["pictures"][0].__setitem__(0, "News box 3"),
            lambda arm: arm["pictures"][1].clear(),
            lambda arm: arm["pictures"][0].append("News box 1"),
            lambda arm: arm["pictures"].pop(),
            lambda arm: arm.__setitem__("clicked", "Test Channel 005"),
        ):
            arm = copy.deepcopy(ARM)
            change(arm)
            self.assertTrue(row_bench.differences(ARM, arm))

    def test_a_picture_of_nothing_is_not_a_match(self):
        empty = {"clicked": "a", "pictures": [[]]}
        self.assertTrue(row_bench.differences(empty, copy.deepcopy(empty)))

    def test_quantiles_are_nearest_rank(self):
        self.assertEqual([row_bench.quantile(range(1, 101), q) for q in (50, 95)], [50, 95])
        self.assertEqual(row_bench.quantile([7], 95), 7)


if __name__ == "__main__":
    unittest.main()
