"""Check the real locked iOS graph without compiling or launching the app."""

from pathlib import Path
import subprocess
import sys
import unittest


PREFLIGHT = Path(__file__).with_name("preflight.py")
MIXED = "mixed-ui,nsh-platform-ios/js"


class FeaturePreflight(unittest.TestCase):
    def check_graph(self, target, features=""):
        return subprocess.run(
            [sys.executable, str(PREFLIGHT), "--target", target, "--features", features],
            text=True,
            capture_output=True,
            timeout=90,
            check=False,
        )

    def assert_rejected(self, features, *reasons):
        result = self.check_graph("aarch64-apple-ios-sim", features)
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertEqual(
            result.stderr.strip(), "aarch64-apple-ios-sim: " + ", ".join(reasons)
        )

    def test_default_and_desktop_mixed_feature_lack_ios_js(self):
        missing_ios = ("missing nsh-platform-ios/js", "missing nsh-engine/js-core")
        self.assert_rejected("", "missing iptv-app/mixed-ui", *missing_ios)
        self.assert_rejected("mixed-ui", *missing_ios)

    def test_js_alone_lacks_patina_bridge(self):
        self.assert_rejected("nsh-platform-ios/js", "missing iptv-app/mixed-ui")

    def test_synthetic_key_broker_is_rejected(self):
        self.assert_rejected(
            f"{MIXED},test-support", "iptv-app/test-support replaces the Keychain broker"
        )

    def test_explicit_opt_in_resolves_on_device_and_simulator(self):
        for target in ("aarch64-apple-ios", "aarch64-apple-ios-sim"):
            with self.subTest(target=target):
                result = self.check_graph(target, MIXED)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertIn(f"{target}: feature preflight passed", result.stdout)
                self.assertIn("nsh-platform-ios/js and nsh-engine/js-core", result.stdout)


if __name__ == "__main__":
    unittest.main()
