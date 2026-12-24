#!/usr/bin/env python3
"""Check the Linux guide replay shim in disposable processes."""
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import unittest

NAME = "sports_watch::probe"
CHILD = {"IPTV_RS_TEST_CHILD": NAME, "IPTV_TEST_SCENARIO": NAME}
PROBE = """
import os, time
print(time.time_ns(), time.time_ns(), time.monotonic_ns(), flush=True)
if "IPTV_RS_TEST_CHILD" in os.environ:
    assert "LD_PRELOAD" not in os.environ
    os.execv("/usr/bin/date", ["date", "+%s%N"])
"""


@unittest.skipUnless(sys.platform == "linux", "Linux replay only")
class GuideClock(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        tmp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(tmp.cleanup)
        cls.shim = str(Path(tmp.name) / "clock.so")
        subprocess.run([
            "cc", "-std=c11", "-O2", "-Wall", "-Wextra", "-Werror", "-shared", "-fPIC",
            str(Path(__file__).with_name("guide_clock.c")), "-o", cls.shim,
        ], check=True, timeout=60)

    def probe(self, **env):
        return subprocess.run(
            [sys.executable, "-I", "-B", "-c", PROBE],
            env={"LD_PRELOAD": self.shim, **env}, capture_output=True, text=True, timeout=10,
        )

    def test_parent_uses_real_time(self):
        before = time.time_ns()
        result = self.probe(IPTV_TEST_GUIDE_MINUTE="59")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stderr, "")
        first, second, _ = map(int, result.stdout.split())
        self.assertTrue(before <= first <= second <= time.time_ns())

    def test_only_child_realtime_is_frozen(self):
        for minute, stamp in [("00", 1798088415), ("01", 1798088475), ("59", 1798091955)]:
            with self.subTest(minute=minute):
                wall = time.time_ns()
                start = time.monotonic_ns()
                result = self.probe(**CHILD, IPTV_TEST_GUIDE_MINUTE=minute)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(result.stderr, f"REPLAY {stamp} {NAME}\n")
                first, second, mono, descendant = map(int, result.stdout.split())
                self.assertEqual(first, stamp * 10**9)
                self.assertEqual(first, second)
                self.assertTrue(start <= mono <= time.monotonic_ns())
                self.assertTrue(wall <= descendant <= time.time_ns())

    def test_invalid_child_fails_closed(self):
        for minute in [None, "", "-1", "1", "60", "99", "1x", "001"]:
            env = {} if minute is None else {"IPTV_TEST_GUIDE_MINUTE": minute}
            self.assertEqual(self.probe(**CHILD, **env).returncode, 125, minute)
        for name in ["other::probe", NAME + "\n", NAME * 20]:
            env = dict.fromkeys(CHILD, name)
            self.assertEqual(self.probe(**env, IPTV_TEST_GUIDE_MINUTE="01").returncode, 125)
        self.assertEqual(self.probe(IPTV_RS_TEST_CHILD=NAME, IPTV_TEST_GUIDE_MINUTE="01").returncode, 125)


if __name__ == "__main__":
    unittest.main()
