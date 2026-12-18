#!/usr/bin/env python3
"""Tests for tools/ci/shipped-features.py, without running Cargo."""
import importlib.util
import io
from pathlib import Path
import re
import subprocess
import unittest

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("shipped_features", ROOT / "tools/ci/shipped-features.py")
shipped = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(shipped)

# Trimmed from real `cargo tree -e normal,features --prefix none -f '{p}|{f}'`
# output of the app with and without test-support.
CLEAN = """\
iptv-app v0.2.5 (/w/crates/iptv-app)|
iptv-import feature "default"
iptv-import v0.2.5 (/w/crates/iptv-import)|
iptv-net v0.2.5 (/w/crates/iptv-net)|vpn
iptv-net v0.2.5 (/w/crates/iptv-net)|vpn (*)
iptv-runtime feature "native"
iptv-runtime v0.2.5 (/w/crates/iptv-runtime)|default,native
tokio v1.48.0|rt,sync
"""
TEST_BUILD = """\
iptv-app v0.2.5 (/w/crates/iptv-app)|test-support,work-ledger
iptv-import feature "work-ledger"
iptv-import v0.2.5 (/w/crates/iptv-import)|work-ledger
iptv-net v0.2.5 (/w/crates/iptv-net)|test-support,vpn,work-ledger (*)
iptv-runtime v0.2.5 (/w/crates/iptv-runtime)|native,test-support,work-ledger
iptv-test-headless v0.2.5 (/w/crates/iptv-test-headless)|boundary-audit
"""


class Runner:
    """A fake `subprocess.run` answering each query from `answer(argv)`."""

    def __init__(self, answer):
        self.answer = answer
        self.calls = []

    def __call__(self, argv, **_):
        self.calls.append(argv)
        return subprocess.CompletedProcess(argv, 0, stdout=self.answer(argv), stderr="")


def is_control(argv):
    return "iptv-app/test-support" in argv


class ShippedFeatures(unittest.TestCase):
    def test_reads_both_package_and_feature_nodes(self):
        packages = shipped.enabled(TEST_BUILD)
        self.assertEqual(packages["iptv-import"], {"work-ledger"})
        self.assertEqual(packages["iptv-net"], {"test-support", "vpn", "work-ledger"})
        self.assertEqual(shipped.enabled(CLEAN)["tokio"], {"rt", "sync"})
        self.assertEqual(shipped.enabled(CLEAN)["iptv-app"], set())
        # A feature node alone is enough.
        self.assertEqual(shipped.enabled('iptv-import feature "work-ledger"\n'),
                         {"iptv-import": {"work-ledger"}})

    def test_a_clean_graph_has_no_problems(self):
        self.assertEqual(shipped.problems(shipped.enabled(CLEAN)), [])

    def test_the_ledger_test_support_and_the_harness_are_problems(self):
        self.assertEqual(shipped.problems(shipped.enabled(TEST_BUILD)), [
            "iptv-app/test-support", "iptv-app/work-ledger", "iptv-import/work-ledger",
            "iptv-net/test-support", "iptv-net/work-ledger", "iptv-runtime/test-support",
            "iptv-runtime/work-ledger", "package iptv-test-headless",
        ])
        # Any package's test-support, not only ours.
        self.assertEqual(shipped.problems({"some-crate": {"test-support"}}), ["some-crate/test-support"])

    def test_every_shipped_build_is_queried_and_passes_when_clean(self):
        runner = Runner(lambda argv: TEST_BUILD if is_control(argv) else CLEAN)
        out = io.StringIO()
        self.assertEqual(shipped.check(runner=runner, out=out), 0, out.getvalue())
        queried = [call for call in runner.calls if not is_control(call)]
        self.assertEqual(len(queried), len(shipped.builds()))
        for argv in runner.calls:
            self.assertEqual(argv[:8], ["cargo", "tree", "--locked", "-e", "normal,features",
                                        "--prefix", "none", "-f"])
            self.assertIn("--target", argv)

    def test_a_shipped_build_with_the_ledger_fails(self):
        def answer(argv):
            return TEST_BUILD if is_control(argv) or "aarch64-linux-android" in argv else CLEAN
        out = io.StringIO()
        self.assertEqual(shipped.check(runner=Runner(answer), out=out), 1)
        self.assertIn("error: iptv-app on aarch64-linux-android turns on test-only features: "
                      "iptv-app/test-support", out.getvalue())

    def test_a_blind_query_fails_before_reading_any_shipped_build(self):
        runner = Runner(lambda argv: CLEAN)
        out = io.StringIO()
        self.assertEqual(shipped.check(runner=runner, out=out), 1)
        self.assertIn("proves nothing", out.getvalue())
        self.assertEqual(len(runner.calls), 1)

    def test_the_build_list_matches_the_release_recipes(self):
        names = [name for name, _ in shipped.builds()]
        for package in ("iptv-app", "iptv-tunnel", "iptv-web", "hosts/tizen-nsh"):
            self.assertTrue(any(name.startswith(package + " ") for name in names), package)
        # The app ships with nsh.json's features, which are none today.
        self.assertEqual(shipped.app_features(), [])
        # sync-host.sh --release's default ABIs, as Rust targets.
        sync_host = (ROOT / "tools/sync-host.sh").read_text(encoding="utf-8")
        abis = re.search(r'= "--release" \]; then\n(?:.*\n)*?\s*abis=\$\{ABIS:-([^}]+)\}', sync_host)[1]
        triples = {"arm64-v8a": "aarch64-linux-android", "armeabi-v7a": "armv7-linux-androideabi",
                   "x86_64": "x86_64-linux-android", "x86": "i686-linux-android"}
        # The release's Android ABI matrix (unsigned-candidate.yml).
        workflow = (ROOT / ".github/workflows/unsigned-candidate.yml").read_text(encoding="utf-8")
        matrix = re.search(r"\n\s*abi: \[([^\]]+)\]", workflow)[1]
        for abi in {*abis.split(","), *(abi.strip() for abi in matrix.split(","))}:
            self.assertIn(triples[abi], shipped.APP_TARGETS, abi)
        # Each shipped manifest-path build exists.
        for _, arguments in shipped.builds():
            if "--manifest-path" in arguments:
                self.assertTrue((ROOT / arguments[arguments.index("--manifest-path") + 1]).is_file())


if __name__ == "__main__":
    unittest.main()
