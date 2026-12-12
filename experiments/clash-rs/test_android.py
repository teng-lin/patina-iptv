"""Local checks for the standalone Android measurement commands."""

import fcntl
from io import StringIO
from pathlib import Path
import subprocess
import tempfile
import unittest
import zipfile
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

    @patch("android.subprocess.check_output")
    @patch("android.subprocess.run")
    def test_library_must_export_probe(self, run, symbols):
        symbols.return_value = "patina_clash_probe_stub\n"
        with self.assertRaisesRegex(ValueError, "missing patina_clash_probe"):
            android.build(Path("/sdk"), "arm64-v8a", "--lib")
        self.assertEqual(symbols.call_args.args[0][1:-1], ["-D", "--defined-only", "-j"])
        symbols.return_value = "patina_clash_probe\n"
        android.build(Path("/sdk"), "arm64-v8a", "--lib", "--features", "engine")

    @patch("android.subprocess.run")
    def test_apk_stores_libraries_and_checks_alignment(self, run):
        with tempfile.TemporaryDirectory() as directory:
            work = Path(directory)
            lib = work / android.LIBRARY
            lib.write_bytes(b"synthetic")
            apk = work / "aligned.apk"
            raw = work / "raw.apk"
            # Simulate the SDK tools while exercising the real ZIP writer.
            apk.write_bytes(b"aligned")
            self.assertEqual(android.package(Path("/sdk"), work, {"arm64-v8a": lib}), 7)
            with zipfile.ZipFile(raw) as archive:
                entry = archive.getinfo("lib/arm64-v8a/libpatina_clash.so")
                self.assertEqual(entry.compress_type, zipfile.ZIP_STORED)
                self.assertEqual(archive.read(entry), lib.read_bytes())
            tools = Path("/sdk/build-tools/36.0.0")
            self.assertEqual(run.call_args_list[0].args[0][:2], [tools / "aapt2", "link"])
            self.assertEqual(run.call_args_list[1:], [
                call([tools / "zipalign", "-f", "-P", "16", "4", raw, apk], check=True),
                call([tools / "zipalign", "-c", "-P", "16", "4", apk], check=True),
            ])

    @patch("android.package")
    @patch("android.build", return_value=Path("/release"))
    def test_single_abi_requires_size_increase(self, build, package):
        for size in [99, 100, 101]:
            with self.subTest(size=size), patch("builtins.print") as output:
                package.side_effect = [100, size]
                if size <= 100:
                    with self.assertRaisesRegex(ValueError, "did not increase"):
                        android.size(Path("/sdk"), ["x86_64"], Path("/tmp"))
                else:
                    android.size(Path("/sdk"), ["x86_64"], Path("/tmp"))
                    output.assert_called_with("x86_64", 100, 101, 1)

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

    def test_size_and_device_commands_share_exclusive_output_lock(self):
        with (
            tempfile.TemporaryDirectory() as directory,
            patch("android.OUT", Path(directory)),
            patch.dict("os.environ", ANDROID_HOME="/sdk"),
            patch("builtins.print"),
        ):
            lock = android.OUT / ".measurement.lock"
            exclusive = fcntl.LOCK_EX | fcntl.LOCK_NB

            def assert_locked(*args):
                with lock.open("a") as other, self.assertRaises(BlockingIOError):
                    fcntl.flock(other, exclusive)
                return Path("/release")

            sizes = iter([10, 10, 20, 30, 30, 60])

            def package(*args):
                assert_locked()
                return next(sizes)

            with (
                patch("sys.argv", ["android.py", "size", "arm64-v8a", "x86_64"]),
                patch("android.build", side_effect=assert_locked),
                patch("android.package", side_effect=package) as pack,
            ):
                android.main()
            self.assertEqual(pack.call_count, 6)
            with (
                patch("sys.argv", ["android.py", "run", "--serial", "device"]),
                patch("android.run", side_effect=assert_locked) as run,
            ):
                android.main()
            run.assert_called_once()
            with lock.open("a") as other:
                fcntl.flock(other, exclusive)

    def test_invalid_commands_stop_before_build(self):
        for args, home in [
            (["size"], ""), (["run"], "/sdk"), (["size", "x86"], "/sdk"),
            (["size", "x86_64", "x86_64"], "/sdk"),
        ]:
            with (
                self.subTest(args=args),
                patch("sys.argv", ["android.py", *args]),
                patch.dict("os.environ", ANDROID_HOME=home),
                patch("sys.stderr", new_callable=StringIO),
                patch("android.size") as size,
                patch("android.run") as run,
                self.assertRaises(SystemExit) as caught,
            ):
                android.main()
            self.assertEqual(caught.exception.code, 2)
            size.assert_not_called()
            run.assert_not_called()

    @patch("android.build")
    @patch("android.subprocess.run")
    def test_incompatible_device_rejected_before_push(self, run, build):
        for abi, api in [("arm64-v8a", "25"), ("unsupported", "36")]:
            with self.subTest(abi=abi, api=api):
                run.side_effect = [subprocess.CompletedProcess([], 0, stdout=value)
                                   for value in (abi, api)]
                with self.assertRaisesRegex(ValueError, f"unsupported device: {abi} API {api}"):
                    android.run(Path("/sdk"), "device")
        build.assert_not_called()
        self.assertTrue(all("getprop" in item.args[0] for item in run.call_args_list))

    @patch("android.build", return_value=Path("/release"))
    @patch("android.subprocess.run")
    def test_serial_timeout_and_cleanup(self, run, build):
        def dispatch(cmd, **options):
            self.assertEqual(cmd[1:3], ["-s", "emulator-5554"])
            if "timeout -s KILL" in cmd[-1]:
                self.assertEqual(cmd[3:5], ["shell", "-tt"])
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
        for failure in (probe_error, KeyboardInterrupt(), None):
            with self.subTest(failure=failure):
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
                    self.assertRaises(type(failure or cleanup_error)) as caught,
                ):
                    android.run(Path("/sdk"), "emulator-5554")
                self.assertIs(caught.exception, failure or cleanup_error)
                if failure:
                    self.assertIn("cleanup failed", errors.getvalue())
                    self.assertIn(str(cleanup_error), errors.getvalue())

    @patch("android.build", return_value=Path("/release"))
    @patch("android.subprocess.run")
    def test_mkdir_interruption_cleans_up_but_explicit_failure_preserves_directory(self, run, build):
        for failure, cleanup in [
            (KeyboardInterrupt(), True),
            (subprocess.TimeoutExpired("mkdir", 30), True),
            (subprocess.CalledProcessError(-2, "mkdir"), True),
            (subprocess.CalledProcessError(1, "mkdir"), False),
        ]:
            with self.subTest(failure=failure), patch("builtins.print"):
                run.reset_mock()
                run.side_effect = [
                    subprocess.CompletedProcess([], 0, stdout="arm64-v8a"),
                    subprocess.CompletedProcess([], 0, stdout="36"),
                    failure,
                    subprocess.CompletedProcess([], 0, stdout=""),
                ]
                with self.assertRaises(type(failure)) as caught:
                    android.run(Path("/sdk"), "emulator-5554")
                self.assertIs(caught.exception, failure)
                mkdir = run.call_args_list[2].args[0]
                self.assertIn("mkdir", mkdir)
                if cleanup:
                    self.assertEqual(run.call_args.args[0][-3:], ["rm", "-rf", mkdir[-1]])
                else:
                    self.assertEqual(run.call_count, 3)
