#!/usr/bin/env python3
"""Focused feature-matrix regressions with trimmed Cargo tree fixtures."""
import importlib.util
import io
from pathlib import Path
import subprocess
import unittest

SPEC = importlib.util.spec_from_file_location("check_features", Path(__file__).with_name("check-features.py"))
matrix = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(matrix)

LINUX = "x86_64-unknown-linux-gnu"


def tree_fixture(tier):
    # Independent expectations from the desktop app's feature declarations.
    app = {
        "default": "",
        "mixed-screens": "mixed-screens,mixed-ui",
        "mixed-pilot": "mixed-pilot,mixed-screens,mixed-ui,test-support,work-ledger",
    }[tier]
    lines = [
        f"iptv-app v0.2.5 (/synthetic/iptv-app)|{app}",
        "nsh-core v0.9.0|svg" + (",declarations" if tier == "mixed-pilot" else ""),
        "nsh-platform-linux v0.9.0|svg,webp" + (",js" if tier != "default" else ""),
        "iptv-runtime v0.2.5|native",
        "iptv-import v0.2.5|",
    ]
    if tier != "default":
        lines.extend(["nsh-engine v0.9.0|js-core", "nsh-js v0.9.0|"])
    if tier == "mixed-pilot":
        lines.extend([
            'iptv-runtime feature "test-pin-cost"',
            "iptv-runtime v0.2.5|native,test-support,work-ledger (*)",
            "iptv-import v0.2.5|work-ledger",
            "iptv-cast v0.2.5|test-support",
            "iptv-net v0.2.5|test-support,work-ledger,vpn",
            "iptv-player-mpv v0.2.5|test-support",
            "iptv-store-sqlite v0.2.5|test-support",
        ])
    return "\n".join(lines)


def problems(tier, tree):
    return matrix.graph_problems(matrix.shipped.enabled(tree), LINUX, tier)


class FeatureMatrixTests(unittest.TestCase):
    def test_each_tier_has_expected_feature_isolation(self):
        for tier in ("default", "mixed-screens", "mixed-pilot"):
            with self.subTest(tier=tier):
                self.assertEqual(problems(tier, tree_fixture(tier)), [])

    def test_normal_dependency_can_leak_fixture_features_without_app_test_support(self):
        broken = tree_fixture("mixed-screens") + "\niptv-runtime v0.2.5|native,test-support,test-pin-cost\n"
        errors = problems("mixed-screens", broken)
        self.assertTrue(any("iptv-runtime/test-support" in error for error in errors), errors)
        self.assertTrue(any("iptv-runtime/test-pin-cost" in error for error in errors), errors)

    def test_pilot_is_positive_control_and_cannot_pull_dev_harness(self):
        broken = tree_fixture("mixed-pilot").replace('iptv-runtime feature "test-pin-cost"\n', "")
        broken += "\niptv-test-headless v0.2.5|boundary-audit\nnsh-testing v0.9.0|agent"
        broken += "\niptv-guide v0.2.5|test-support"
        errors = problems("mixed-pilot", broken)
        for expected in ("iptv-runtime/test-pin-cost", "iptv-test-headless", "nsh-testing", "iptv-guide/test-support"):
            self.assertTrue(any(expected in error for error in errors), errors)

    def test_wrong_tier_and_unexpected_declarations_are_rejected(self):
        settings_only = tree_fixture("mixed-screens").replace("mixed-screens,mixed-ui", "mixed-ui")
        self.assertTrue(any("mixed-screens" in error for error in problems("mixed-screens", settings_only)))
        broken = tree_fixture("mixed-screens").replace("nsh-core v0.9.0|svg", "nsh-core v0.9.0|svg,declarations")
        self.assertTrue(any("nsh-core/declarations" in error for error in problems("mixed-screens", broken)))
        self.assertTrue(any("nsh-platform-linux/js" in error for error in problems("default", settings_only)))
        self.assertTrue(any("unexpected iptv-app/mixed-ui" in error for error in problems("default", settings_only)))

    def test_empty_graph_and_missing_js_runtime_fail_closed(self):
        empty = problems("default", "")
        self.assertTrue(any("iptv-app" in error for error in empty), empty)
        broken = tree_fixture("mixed-screens").replace("nsh-js v0.9.0|", "")
        self.assertTrue(any("nsh-js" in error for error in problems("mixed-screens", broken)))

    def test_targeted_windows_screens_query_is_locked_and_online(self):
        calls = []

        def runner(argv, **kwargs):
            calls.append(argv)
            fixture = tree_fixture("mixed-screens").replace("nsh-platform-linux", "nsh-platform-windows")
            return subprocess.CompletedProcess(argv, 0, stdout=fixture, stderr="")

        target = "x86_64-pc-windows-msvc"
        self.assertEqual(matrix.check([target], tiers=["mixed-screens"], offline=False,
                                      runner=runner, out=io.StringIO()), 0)
        self.assertEqual(len(calls), 1)
        self.assertIn("--locked", calls[0])
        self.assertNotIn("--offline", calls[0])
        self.assertEqual(calls[0][calls[0].index("--features") + 1], "mixed-screens")
        self.assertEqual(calls[0][calls[0].index("--target") + 1], target)

    def test_offline_locked_normal_queries_and_cargo_failure(self):
        calls = []

        def runner(argv, **kwargs):
            calls.append(argv)
            tier = argv[argv.index("--features") + 1] if "--features" in argv else "default"
            if tier == "mixed-screens":
                return subprocess.CompletedProcess(argv, 101, stdout="", stderr="synthetic offline resolver failure")
            return subprocess.CompletedProcess(argv, 0, stdout=tree_fixture(tier), stderr="")

        out = io.StringIO()
        self.assertEqual(matrix.check(targets=[LINUX], runner=runner, out=out), 1)
        self.assertEqual(len(calls), 3)
        for argv in calls:
            self.assertEqual(argv[:2], ["cargo", "tree"])
            self.assertIn("--offline", argv)
            self.assertIn("--locked", argv)
            self.assertEqual(argv[argv.index("-e") + 1], "normal,features")
            self.assertEqual(argv[argv.index("-p") + 1], "iptv-app")
            self.assertEqual(argv[argv.index("--target") + 1], LINUX)
            self.assertNotIn("--workspace", argv)
        self.assertIn("synthetic offline resolver failure", out.getvalue())
        self.assertIn(f"ok: {LINUX} mixed-pilot", out.getvalue())


if __name__ == "__main__":
    unittest.main()
