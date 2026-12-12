"""Local checks for the standalone Android measurement commands."""

from io import StringIO
from pathlib import Path
import subprocess
import unittest
from unittest.mock import call, patch

import android


class AndroidTests(unittest.TestCase):
    @patch("android.subprocess.run")
    def test_armv7_ndk(self, run):
        android.build(Path("/sdk"), "armeabi-v7a", "--features", "probe", "--bin", "probe")
        command = run.call_args.args[0]
        self.assertIn("--locked", command)
        self.assertIn("armv7-linux-androideabi", command)
        env = run.call_args.kwargs["env"]
        self.assertTrue(env["CC_armv7_linux_androideabi"].endswith("armv7a-linux-androideabi26-clang"))
        self.assertEqual(env["CARGO_TARGET_ARMV7_LINUX_ANDROIDEABI_LINKER"],
                         env["CC_armv7_linux_androideabi"])

    @patch("android.package")
    @patch("android.build", return_value=Path("/release"))
    def test_sizes_exclude_test_peer(self, build, package):
        sdk = Path("/sdk")
        abis = ["arm64-v8a", "x86_64"]
        package.side_effect = [102, 100, 202, 150, 200, 348]
        with patch("builtins.print") as output:
            android.size(sdk, abis, Path("/tmp"))
        self.assertEqual(build.call_args_list, [
            call(sdk, abi, "--lib", *options)
            for options in [[], ["--features", "engine"]]
            for abi in abis
        ])
        self.assertEqual(list(package.call_args.args[-1]), abis)
        output.assert_called_with("combined", 202, 348, 146)

    @patch("android.subprocess.run")
    def test_incompatible_device_rejected_before_push(self, run):
        for abi, api in [("arm64-v8a", "25"), ("unsupported", "36")]:
            with self.subTest(abi=abi, api=api):
                run.side_effect = [subprocess.CompletedProcess([], 0, stdout=value)
                                   for value in (abi, api)]
                with self.assertRaisesRegex(ValueError, f"unsupported device: {abi} API {api}"):
                    android.run(Path("/sdk"), "device")
        self.assertTrue(all("getprop" in item.args[0] for item in run.call_args_list))

    @patch("android.build", return_value=Path("/release"))
    @patch("android.subprocess.run")
    def test_serial_timeout_and_cleanup(self, run, build):
        def dispatch(cmd, **options):
            self.assertEqual(cmd[1:3], ["-s", "emulator-5554"])
            if "timeout -s KILL" in cmd[-1]:
                self.assertEqual(options["timeout"], 200)
                raise subprocess.TimeoutExpired(cmd, 200)
            props = {"ro.product.cpu.abi": "arm64-v8a", "ro.build.version.sdk": "36"}
            return subprocess.CompletedProcess(cmd, 0, stdout=props.get(cmd[-1], ""))

        run.side_effect = dispatch
        with self.assertRaises(subprocess.TimeoutExpired), patch("builtins.print"):
            android.run(Path("/sdk"), "emulator-5554")
        build.assert_called_once_with(Path("/sdk"), "arm64-v8a", "--features", "probe", "--bin", "probe")
        directory = run.call_args_list[-4].args[0][-1]
        self.assertRegex(directory, r"^/data/local/tmp/patina-clash-[0-9a-f]{32}$")
        self.assertEqual(run.call_args.args[0][-3:], ["rm", "-rf", directory])

    @patch("android.build", return_value=Path("/release"))
    @patch("android.subprocess.run")
    def test_cleanup_failure_does_not_hide_probe_error(self, run, build):
        probe_error = subprocess.CalledProcessError(1, "probe")
        cleanup_error = subprocess.CalledProcessError(2, "rm")
        for failure in (probe_error, None):
            with self.subTest(probe_failed=bool(failure)):
                def dispatch(cmd, **options):
                    if "rm" in cmd:
                        raise cleanup_error
                    if "./probe" in cmd[-1] and failure:
                        raise failure
                    props = {"ro.product.cpu.abi": "arm64-v8a", "ro.build.version.sdk": "36"}
                    return subprocess.CompletedProcess(cmd, 0, stdout=props.get(cmd[-1], ""))

                run.side_effect = dispatch
                with (
                    patch("sys.stderr", new_callable=StringIO) as errors,
                    patch("sys.stdout", new_callable=StringIO),
                    self.assertRaises(subprocess.CalledProcessError) as caught,
                ):
                    android.run(Path("/sdk"), "emulator-5554")
                self.assertIs(caught.exception, failure or cleanup_error)
                if failure:
                    self.assertIn("cleanup failed", errors.getvalue())
                    self.assertIn(str(cleanup_error), errors.getvalue())
