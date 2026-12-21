#!/usr/bin/env python3
"""Simulated hdiutil failures never skip or weaken disk-image verification."""
import contextlib
import errno
import base64
import hashlib
import importlib.util
import io
from pathlib import Path
import re
import shutil
import subprocess
import plistlib
import sys
import tarfile
import tempfile
import time
import unittest
from unittest.mock import patch

SCRIPT = Path(__file__).with_name("verify-macos-dmg.py")
SPEC = importlib.util.spec_from_file_location("verify_macos_dmg", SCRIPT)
VERIFY = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(VERIFY)
SPARKLE_SPEC = importlib.util.spec_from_file_location("macos_sparkle", Path(__file__).with_name("macos-sparkle.py"))
SPARKLE = importlib.util.module_from_spec(SPARKLE_SPEC)
SPARKLE_SPEC.loader.exec_module(SPARKLE)


@unittest.skipUnless(sys.platform == "darwin", "requires native DiskImages")
class NativeRelease(unittest.TestCase):
    def test_release_allows_the_same_backing_file_to_be_attached_again(self):
        with tempfile.TemporaryDirectory() as directory:
            image = Path(directory).resolve() / "Generated test.dmg"
            # Use the packager's partition map without formatting or mounting a volume.
            try:
                result = VERIFY.hdiutil("create", "-quiet", "-size", "64m", "-layout", "GPTSPUD",
                                        "-partitionType", "Apple_APFS", "-type", "UDIF", image,
                                        deadline=time.monotonic() + VERIFY.WAIT)
                self.assertEqual(result.returncode, 0)
            finally:
                VERIFY.release_image(image, time.monotonic() + VERIFY.WAIT)
            for _ in range(2):
                try:
                    deadline = time.monotonic() + VERIFY.WAIT
                    result = VERIFY.hdiutil("attach", "-nomount", "-noverify", "-noautoopen", image,
                                            deadline=deadline)
                    self.assertEqual(result.returncode, 0)
                    self.assertTrue(VERIFY.attached_devices(image, deadline))
                finally:
                    VERIFY.release_image(image, time.monotonic() + VERIFY.WAIT)
                self.assertFalse(VERIFY.attached_devices(image, time.monotonic() + VERIFY.WAIT))


class Verification(unittest.TestCase):
    """hdiutil runs once, under a shared lock, after any exclusive holder closes the image."""

    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.image = str(Path(directory.name).resolve() / "Patina test image.dmg")
        Path(self.image).write_bytes(b"generated image")
        self.calls = []
        self.timeouts = []
        self.opened = []
        self.devices = []
        self.detaching = False
        self.attach_devices = []
        self.mount_point = None

    def exclusive_is_refused(self):
        with open(self.image, "rb") as other:
            try:
                VERIFY.fcntl.flock(other, VERIFY.fcntl.LOCK_EX | VERIFY.fcntl.LOCK_NB)
            except BlockingIOError:
                return True
            return False

    def open_image(self, path, *args, **kwargs):
        handle = open(path, *args, **kwargs)
        self.opened.append(handle)
        return handle

    def assert_no_probe_open(self):
        self.assertTrue(all(handle.closed for handle in self.opened))

    def fake_run(self, statuses):
        statuses = dict(statuses)

        def run(argv, **kwargs):
            self.assertEqual(kwargs["env"]["LC_ALL"], "C")
            argv = [str(argument) for argument in argv]
            self.calls.append(argv)
            timeout = kwargs["timeout"]
            self.assertGreater(timeout, 0)
            self.timeouts.append(timeout)

            def status():
                value = statuses.get(argv[1], 0)
                if value == "timeout":
                    raise subprocess.TimeoutExpired(argv, timeout)
                return value
            if argv[0] == "lsof":
                self.assert_no_probe_open()
                if statuses.get("lsof_empty"):
                    return subprocess.CompletedProcess(argv, 1, "", "")
                if "+f" in argv:
                    return subprocess.CompletedProcess(argv, 0, f"COMMAND PID NAME\ngenerated-reader 43 {argv[-1]}/file\n", "")
                if any(argument.startswith("/dev/") for argument in argv):
                    return subprocess.CompletedProcess(argv, 0, "COMMAND PID FD TYPE NAME\n"
                                                       "generated-device-reader 44 3r BLK /dev/disk5s1\n", "")
                return subprocess.CompletedProcess(argv, 0, "COMMAND PID NAME\ngenerated-holder 42 image\n", "")
            if argv[:3] == ["sudo", "-n", "lsof"]:
                self.assert_no_probe_open()
                code = statuses.get("sudo", 0)
                if code:
                    return subprocess.CompletedProcess(argv, code, "", "sudo: a password is required\n")
                if "+f" in argv:
                    return subprocess.CompletedProcess(argv, 0, f"COMMAND PID NAME\nroot-volume-holder 53 {argv[-1]}/file\n", "")
                if any(argument.startswith("/dev/") for argument in argv):
                    return subprocess.CompletedProcess(argv, 0, "COMMAND PID FD TYPE NAME\n"
                                                       "root-device-holder 54 3r BLK /dev/disk5s1\n", "")
                return subprocess.CompletedProcess(argv, 0, "COMMAND PID NAME\nroot-file-holder 52 image\n", "")
            if argv[1:] == ["info", "-plist"]:
                self.assert_no_probe_open()
                images = [{"image-path": "/generated/unrelated.dmg", "system-entities": [{"dev-entry": "/dev/disk1"}]}]
                if self.devices:
                    entities = [{"dev-entry": device} for device in self.devices]
                    if self.mount_point:
                        entities[-1]["mount-point"] = self.mount_point
                    images.append({"image-path": self.image, "system-entities": entities})
                return subprocess.CompletedProcess(argv, status(), plistlib.dumps({"images": images}), b"")
            if argv[1] == "detach":
                self.assert_no_probe_open()
                self.assertEqual(argv, ["hdiutil", "detach", self.devices[0]])
                self.detaching = True
                return subprocess.CompletedProcess(argv, status(), "", statuses.get("detach_error", ""))
            self.assertEqual(self.devices, [])
            # No process can take the image exclusively while hdiutil reads it.
            self.assertTrue(self.exclusive_is_refused())
            if argv[1] == "attach":
                self.devices.extend(self.attach_devices)
            code = status()
            return subprocess.CompletedProcess(argv, code, f"{argv[1]} output\n", "failed\n" if code else "")
        return run

    def run_main(self, argv, statuses=(), sleep=None):
        stdout, stderr = io.StringIO(), io.StringIO()
        with patch.object(VERIFY.subprocess, "run", side_effect=self.fake_run(statuses)), \
                patch.object(VERIFY.time, "sleep", side_effect=sleep or (lambda seconds: None)), \
                patch.object(VERIFY, "open", side_effect=self.open_image, create=True), \
                contextlib.redirect_stdout(stdout), contextlib.redirect_stderr(stderr):
            code = VERIFY.main(argv)
        return code, stdout.getvalue(), stderr.getvalue()

    def hdiutil_calls(self):
        return [argv for argv in self.calls if argv[0] == "hdiutil" and argv[1] != "info"]

    def test_an_unlocked_image_is_verified_once(self):
        code, output, error = self.run_main([self.image])
        self.assertEqual(code, 0)
        self.assertEqual(self.hdiutil_calls(), [["hdiutil", "verify", self.image]])
        self.assertIn("verify output\n", output)
        self.assertEqual(error, "")
        self.assertFalse(self.exclusive_is_refused())

    def test_verification_waits_for_an_exclusive_holder_and_names_it(self):
        holder = open(self.image, "rb")
        self.addCleanup(holder.close)
        VERIFY.fcntl.flock(holder, VERIFY.fcntl.LOCK_EX)
        waits = []

        def release(seconds):
            waits.append(seconds)
            self.assert_no_probe_open()
            # hdiutil verify has not run while the holder had the image.
            self.assertEqual(self.hdiutil_calls(), [])
            holder.close()

        code, _, error = self.run_main([self.image], sleep=release)
        self.assertEqual(code, 0)
        self.assertEqual(waits, [VERIFY.POLL])
        self.assertIn("locked exclusively by another process", error)
        self.assertIn("generated-holder 42", error)
        self.assertIn(["lsof", "-nP", self.image], self.calls)
        self.assertIn("was released after", error)
        self.assertEqual(self.hdiutil_calls(), [["hdiutil", "verify", self.image]])

    def test_a_holder_that_never_closes_fails_with_its_name_without_running_hdiutil(self):
        holder = open(self.image, "rb")
        self.addCleanup(holder.close)
        VERIFY.fcntl.flock(holder, VERIFY.fcntl.LOCK_EX)
        with patch.object(VERIFY.time, "monotonic", return_value=0) as clock, \
                self.assertRaisesRegex(SystemExit, "stayed locked exclusively for 60s(.|\n)*generated-holder 42"):
            def advance(seconds):
                clock.return_value += seconds

            self.run_main([self.image], sleep=advance)
        self.assertEqual(self.hdiutil_calls(), [])

    def test_verify_detaches_the_created_image_before_acquiring_the_lock(self):
        self.devices = ["/dev/disk5", "/dev/disk5s1", "/dev/disk6", "/dev/disk6s1"]
        holder = open(self.image, "r+b")
        self.addCleanup(holder.close)
        VERIFY.fcntl.flock(holder, VERIFY.fcntl.LOCK_EX)

        def finish_detaching(_):
            self.assert_no_probe_open()
            self.assertTrue(self.detaching)
            self.assertEqual(self.hdiutil_calls(), [["hdiutil", "detach", "/dev/disk5"]])
            self.devices.clear()
            holder.close()

        code, _, _ = self.run_main([self.image], sleep=finish_detaching)
        self.assertEqual(code, 0)
        self.assertEqual(self.hdiutil_calls(), [
            ["hdiutil", "detach", "/dev/disk5"], ["hdiutil", "verify", self.image],
        ])

    def test_cleanup_waits_for_the_read_only_helper_to_release_its_lock(self):
        self.devices = ["/dev/disk5", "/dev/disk5s1"]
        holder = open(self.image, "rb")
        self.addCleanup(holder.close)
        VERIFY.fcntl.flock(holder, VERIFY.fcntl.LOCK_SH)
        waits = []
        observed = []

        def observe(prefix, *, reused=False):
            # hdiutil is simulated, but each exclusive probe uses the actual backing file.
            locked = self.exclusive_is_refused()
            if reused:
                self.assertFalse(self.devices)
                self.assertFalse(locked)
            phase = 2 if reused else int(self.detaching)
            observed.append(f"{prefix}\t{int(not self.detaching)}\t{int(bool(self.devices))}\t{int(locked)}\t{phase}")

        def finish_detaching(seconds):
            self.assert_no_probe_open()
            self.assertTrue(self.detaching)
            waits.append(seconds)
            if self.devices:
                observe("D")
                self.devices.clear()
                observe("DG")
            else:
                holder.close()
                observe("DGU")

        observe("-")
        code, _, _ = self.run_main([self.image, "--detach"], sleep=finish_detaching)
        self.assertEqual(code, 0)
        self.assert_no_probe_open()
        # Reuse requires both deregistration and an exclusive lock after handoff.
        observe("DGUR", reused=True)
        table = SCRIPT.parents[2] / "contracts/stability/image-traces.tsv"
        self.assertEqual(observed, table.read_text(encoding="utf-8").splitlines())
        self.assertEqual(waits, [VERIFY.POLL, VERIFY.POLL])
        self.assertEqual(self.hdiutil_calls(), [["hdiutil", "detach", "/dev/disk5"]])

    def test_detach_that_never_finishes_fails_before_verification(self):
        self.devices = ["/dev/disk5", "/dev/disk5s1"]
        with patch.object(VERIFY.time, "monotonic", return_value=0) as clock, \
                self.assertRaisesRegex(SystemExit, "stayed attached for 60s"):
            def advance(seconds):
                clock.return_value += seconds

            self.run_main([self.image], sleep=advance)
        self.assertEqual(self.hdiutil_calls(), [["hdiutil", "detach", "/dev/disk5"]])

    def test_device_that_disappears_during_detach_can_still_be_listed(self):
        def finish_detaching(_):
            self.assertTrue(self.detaching)
            self.devices.clear()

        for statuses in (
            {"detach": errno.ENOENT},
            {"detach": 1, "detach_error": "hdiutil: detach failed - No such file or directory\n"},
        ):
            with self.subTest(statuses=statuses):
                self.devices = ["/dev/disk5", "/dev/disk5s1"]
                self.detaching = False
                self.calls.clear()
                code, _, _ = self.run_main([self.image], statuses, sleep=finish_detaching)
                self.assertEqual(code, 0)
                self.assertEqual(self.hdiutil_calls(), [
                    ["hdiutil", "detach", "/dev/disk5"], ["hdiutil", "verify", self.image],
                ])

    def test_failed_detach_fails_before_verification(self):
        self.devices = ["/dev/disk5", "/dev/disk5s1"]
        with self.assertRaisesRegex(SystemExit, "/dev/disk5"):
            self.run_main([self.image], {"detach": 3})
        self.assertEqual(self.hdiutil_calls(), [["hdiutil", "detach", "/dev/disk5"]])

    def test_a_failed_detach_names_the_process_holding_its_volume(self):
        self.devices = ["/dev/disk5", "/dev/disk5s1"]
        self.mount_point = "/generated/mount"
        with self.assertRaises(SystemExit) as failure:
            self.run_main([self.image, "--detach"], {"detach": 16})
        self.assertIn("generated-reader 43 /generated/mount/file", str(failure.exception))
        self.assertIn(["lsof", "-nP", "+f", "--", "/generated/mount"], self.calls)
        # The diagnostics do not detach again.
        self.assertEqual(self.hdiutil_calls(), [["hdiutil", "detach", "/dev/disk5"]])

    def test_a_failed_detach_names_the_process_holding_its_device_with_nothing_mounted(self):
        # Dec 18's state: the image attached, no volume mounted, the detach busy (#1244).
        self.devices = ["/dev/disk5", "/dev/disk5s1", "/dev/disk6", "/dev/disk6s1"]
        with self.assertRaises(SystemExit) as failure:
            self.run_main([self.image, "--detach"], {"detach": 16})
        message = str(failure.exception)
        self.assertIn("(no volume of the image is mounted)", message)
        self.assertIn("generated-device-reader 44 3r BLK /dev/disk5s1", message)
        self.assertIn(["lsof", "-nP", "--",
                       "/dev/disk5", "/dev/rdisk5", "/dev/disk5s1", "/dev/rdisk5s1",
                       "/dev/disk6", "/dev/rdisk6", "/dev/disk6s1", "/dev/rdisk6s1"], self.calls)
        self.assertEqual(self.hdiutil_calls(), [["hdiutil", "detach", "/dev/disk5"]])

    def test_holders_names_the_file_volume_and_device_holders_and_changes_nothing(self):
        self.devices = ["/dev/disk5", "/dev/disk5s1"]
        self.mount_point = "/generated/mount"
        code, output, _ = self.run_main([self.image, "--holders"])
        self.assertEqual(code, 0)
        for holder in ("generated-holder 42", "generated-reader 43 /generated/mount/file",
                       "generated-device-reader 44"):
            self.assertIn(holder, output)
        self.assertEqual(self.hdiutil_calls(), [])
        self.assertEqual(self.devices, ["/dev/disk5", "/dev/disk5s1"])

    def test_holders_of_an_image_that_is_gone_says_so(self):
        Path(self.image).unlink()
        code, output, _ = self.run_main([self.image, "--holders"])
        self.assertEqual(code, 0)
        self.assertIn("(the image file is absent)", output)
        self.assertIn("(no device of the image is attached)", output)
        self.assertNotIn("lsof", [argv[0] for argv in self.calls])

    def test_holders_falls_back_to_non_interactive_sudo_when_lsof_sees_nothing(self):
        self.devices = ["/dev/disk5", "/dev/disk5s1"]
        self.mount_point = "/generated/mount"
        code, output, _ = self.run_main([self.image, "--holders"], {"lsof_empty": True})
        self.assertEqual(code, 0)
        for holder in ("root-file-holder 52", "root-volume-holder 53 /generated/mount/file", "root-device-holder 54"):
            self.assertIn(holder, output)
        self.assertIn(["sudo", "-n", "lsof", "-nP", self.image], self.calls)
        self.assertIn(["sudo", "-n", "lsof", "-nP", "+f", "--", "/generated/mount"], self.calls)
        self.assertIn(["sudo", "-n", "lsof", "-nP", "--",
                       "/dev/disk5", "/dev/rdisk5", "/dev/disk5s1", "/dev/rdisk5s1"], self.calls)

        self.calls.clear()
        code, output, _ = self.run_main([self.image, "--holders"], {"lsof_empty": True, "sudo": 1})
        self.assertEqual(code, 0)
        self.assertIn("(lsof names no process with the image open)", output)
        self.assertIn("(lsof names no process with a file open there)", output)
        self.assertIn("(lsof names no process with a device open)", output)
        self.assertNotIn("password is required", output)

    def test_a_failed_verification_is_not_retried_or_attached(self):
        code, _, error = self.run_main([self.image, "--attach", "/generated/mount"], {"verify": 7})
        self.assertEqual(code, 7)
        self.assertEqual(self.hdiutil_calls(), [["hdiutil", "verify", self.image]])
        self.assertIn("could not verify the image", error)
        self.assertIn("generated-holder 42", error)

    def test_attach_follows_verification_under_the_same_lock(self):
        code, output, _ = self.run_main([self.image, "--attach", "/generated/mount"], {"attach": 3})
        self.assertEqual(code, 3)
        self.assertEqual(self.hdiutil_calls(), [
            ["hdiutil", "verify", self.image],
            ["hdiutil", "attach", self.image, "-readonly", "-nobrowse", "-mountpoint", "/generated/mount"],
        ])
        self.assertIn("attach output\n", output)

    def test_a_failed_mount_can_still_leave_a_device_to_detach(self):
        self.attach_devices = ["/dev/disk5", "/dev/disk5s1"]

        def finish_detaching(_):
            self.assertTrue(self.detaching)
            self.assert_no_probe_open()
            self.devices.clear()

        code, _, _ = self.run_main([self.image, "--attach", "/generated/mount"], {"attach": 3},
                                   sleep=finish_detaching)
        self.assertEqual(code, 3)
        self.assertEqual(self.hdiutil_calls()[-1], ["hdiutil", "detach", "/dev/disk5"])

    def test_release_timeout_names_the_command_and_uses_remaining_budget(self):
        for operation, expected in (("info", [60]), ("detach", [60, 45])):
            with self.subTest(operation=operation):
                self.devices = ["/dev/disk5", "/dev/disk5s1"]
                self.calls.clear()
                self.timeouts.clear()
                ticks = iter([0, 0, 15])
                with patch.object(VERIFY.time, "monotonic", side_effect=lambda: next(ticks)), \
                        self.assertRaisesRegex(SystemExit, f"hdiutil {operation} .*timed out"):
                    self.run_main([self.image, "--detach"], {operation: "timeout"})
                self.assertEqual(self.timeouts, expected)
                self.assert_no_probe_open()

    def test_expired_release_budget_does_not_launch_hdiutil(self):
        with patch.object(VERIFY.time, "monotonic", return_value=5), \
                patch.object(VERIFY.subprocess, "run") as run, \
                self.assertRaisesRegex(SystemExit, "hdiutil info .*deadline expired before launch"):
            VERIFY.release_image(Path(self.image), 5)
        run.assert_not_called()

    def test_attach_timeout_releases_a_partially_attached_device(self):
        self.attach_devices = ["/dev/disk5", "/dev/disk5s1"]

        def deregister(_):
            self.assertTrue(self.detaching)
            self.assert_no_probe_open()
            self.devices.clear()

        with self.assertRaisesRegex(SystemExit, "hdiutil attach .*timed out"):
            self.run_main([self.image, "--attach", "/generated/mount"], {"attach": "timeout"},
                          sleep=deregister)
        self.assertEqual(self.hdiutil_calls()[-1], ["hdiutil", "detach", "/dev/disk5"])
        self.assertEqual(self.devices, [])
        self.assertFalse(self.exclusive_is_refused())

    def test_attach_timeout_reports_a_cleanup_timeout_too(self):
        self.attach_devices = ["/dev/disk5", "/dev/disk5s1"]
        with self.assertRaises(SystemExit) as failure:
            self.run_main([self.image, "--attach", "/generated/mount"],
                          {"attach": "timeout", "detach": "timeout"})
        primary, cleanup = str(failure.exception).splitlines()
        self.assertRegex(primary, "hdiutil attach .*timed out")
        self.assertRegex(cleanup, "Cleanup failed .*hdiutil detach .*timed out")
        self.assert_no_probe_open()

    def test_both_scripts_use_the_same_mount_lifecycle(self):
        for name in ("package-macos.sh", "smoke-macos-dmg.sh"):
            script = Path(__file__).with_name(name).read_text()
            attach = 'python3 tools/ci/verify-macos-dmg.py --attach "$mount" "$dmg"'
            cleanup = "trap 'python3 tools/ci/verify-macos-dmg.py --detach"
            self.assertLess(script.index(attach), script.index(cleanup))
            self.assertNotIn("hdiutil attach", script)
            self.assertNotIn("hdiutil detach", script)

    def test_package_script_supports_custom_dmg_path_and_logs_hdiutil_create_diagnostics(self):
        script = (Path(__file__).parents[2] / "tools/ci/package-macos.sh").read_text()
        self.assertIn('dmg="${IPTV_DMG_PATH:-$PWD/dist/Patina-$VERSION-macos-arm64.dmg}"', script)
        self.assertIn('mkdir -p "$(dirname "$dmg")"', script)
        self.assertIn('hdiutil info >&2 || true', script)
        self.assertIn('CREATE_DMG_STAGE=$stage bash tools/ci/create-macos-dmg.sh', script)
        # A failed create is diagnosed on the staging image too, which is only inspected.
        self.assertIn('python3 tools/ci/verify-macos-dmg.py --holders "$stage/staging.dmg" >&2 || true', script)
        self.assertIn('python3 tools/ci/verify-macos-dmg.py --holders "$dmg" >&2 || true', script)
        self.assertNotIn('--detach "$stage', script)


class CreateImage(unittest.TestCase):
    """The DMG is built on an HFS+ -nobrowse private mount, flushed, released once, then converted (#1244)."""

    def setUp(self):
        self.root = Path(tempfile.mkdtemp(prefix="create-dmg-test-"))
        self.addCleanup(shutil.rmtree, self.root, ignore_errors=True)
        ci = self.root / "repo/tools/ci"
        ci.mkdir(parents=True)
        shutil.copy(Path(__file__).with_name("create-macos-dmg.sh"), ci)
        self.log = self.root / "calls"
        # Each fake logs its argv; FAIL_<NAME>=<n> fails its n-th call.
        fake = f"#!{sys.executable}\n" + """import json, os, pathlib, sys
name = os.environ["FAKE_NAME"] if os.environ.get("FAKE_NAME") else pathlib.Path(sys.argv[0]).name
with open(os.environ["CALLS"], "a") as log:
    log.write(json.dumps([name] + sys.argv[1:]) + "\\n")
calls = [json.loads(line)[0] for line in open(os.environ["CALLS"])].count(name)
if os.environ.get("FAIL_" + name.upper().replace("-", "_").replace(".", "_")) == str(calls):
    sys.exit(1)
if name == "hdiutil" and sys.argv[1] == "convert":
    pathlib.Path(sys.argv[sys.argv.index("-o") + 1]).write_bytes(b"generated")
if name == "hdiutil" and "-nomount" in sys.argv:
    print(os.environ.get("ATTACHED", "/dev/disk9          \\tGUID_partition_scheme          \\t\\n"
                                     "/dev/disk9s1        \\tApple_HFS                      \\t"))
"""
        bin_dir = self.root / "bin"
        bin_dir.mkdir()
        for name in ("hdiutil", "ditto", "newfs_hfs", "sync"):
            (bin_dir / name).write_text(fake)
            (bin_dir / name).chmod(0o755)
        (ci / "verify-macos-dmg.py").write_text(fake)
        self.source = self.root / "source/Patina.app"
        self.source.mkdir(parents=True)
        (self.source / "generated").write_text("generated")
        self.image = self.root / "dist/Patina.dmg"
        self.image.parent.mkdir()
        self.temp = self.root / "tmp"
        self.temp.mkdir()
        self.env = dict(PATH=f"{bin_dir}:{Path(sys.executable).parent}:/usr/bin:/bin", CALLS=str(self.log), TMPDIR=str(self.temp))

    def create(self, env=(), **failures):
        env = dict(self.env, **dict(env), **{f"FAIL_{name}": str(call) for name, call in failures.items()})
        return subprocess.run(["bash", self.root / "repo/tools/ci/create-macos-dmg.sh",
                               self.source.parent, self.image, "Patina"],
                              env=env, capture_output=True, text=True, check=False)

    def calls(self):
        import json
        return [json.loads(line) for line in self.log.read_text().splitlines()]

    def names(self):
        named = {"hdiutil": lambda call: f"hdiutil {call[1]}" + (" -nomount" if "-nomount" in call else ""),
                 "verify-macos-dmg.py": lambda call: f"verify {call[1]}"}
        return [named.get(call[0], lambda call: call[0])(call) for call in self.calls()]

    SUCCESS = ["hdiutil create", "verify --detach", "hdiutil attach -nomount", "newfs_hfs", "verify --detach",
               "hdiutil attach", "ditto", "sync", "verify --detach", "hdiutil convert"]

    def test_create_attaches_nothing_and_the_format_and_copy_are_steps_of_their_own(self):
        result = self.create()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.names(), self.SUCCESS)
        create, _, format_attach, newfs, _, attach, ditto, sync_call, release, convert = self.calls()
        # -srcfolder and -fs both make create attach, format and eject internally (#1244).
        self.assertNotIn("-srcfolder", create)
        self.assertNotIn("-fs", create)
        self.assertEqual(create[create.index("-partitionType") + 1], "Apple_HFS")
        staging = create[-1]
        self.assertEqual(format_attach[1:], ["attach", "-nomount", "-noverify", "-noautoopen", staging])
        self.assertEqual(newfs, ["newfs_hfs", "-v", "Patina", "/dev/disk9s1"])
        self.assertEqual(release, ["verify-macos-dmg.py", "--detach", staging])
        self.assertIn("-nobrowse", attach)
        self.assertIn("-noautoopen", attach)
        mount = attach[attach.index("-mountpoint") + 1]
        self.assertTrue(mount.startswith(str(self.temp)), mount)
        self.assertEqual(ditto, ["ditto", "--norsrc", str(self.source.parent), mount])
        self.assertEqual(sync_call, ["sync"])
        self.assertEqual(convert[1:], ["convert", "-quiet", staging, "-format", "UDZO", "-o", str(self.image)])
        self.assertTrue(self.image.exists())
        self.assertEqual(list(self.temp.iterdir()), [], "the stage was not removed")

    def test_a_failed_release_names_the_holders_stops_before_conversion_and_is_not_run_again(self):
        for release in (1, 2, 3):
            with self.subTest(release=release):
                self.log.unlink(missing_ok=True)
                result = self.create(VERIFY_MACOS_DMG_PY=release)
                self.assertNotEqual(result.returncode, 0)
                releases = [i for i, name in enumerate(self.SUCCESS) if name == "verify --detach"]
                # Up to the failed release, then the holders are named; nothing is released again.
                self.assertEqual(self.names(), self.SUCCESS[:releases[release - 1] + 1] + ["verify --holders"])
                self.assertFalse(self.image.exists())
                # The volume may still be mounted inside the stage: it is left alone.
                self.assertIn("its image is still attached", result.stderr)
                stages = list(self.temp.iterdir())
                self.assertEqual(len(stages), 1)
                shutil.rmtree(stages[0])

    def test_each_failed_step_names_the_holders_before_its_one_release(self):
        cases = {
            "HDIUTIL": (1, ["hdiutil create"]),
            "NEWFS_HFS": (1, ["hdiutil create", "verify --detach", "hdiutil attach -nomount", "newfs_hfs"]),
            "DITTO": (1, self.SUCCESS[:self.SUCCESS.index("ditto") + 1]),
        }
        for name, (call, steps) in cases.items():
            with self.subTest(failing=name):
                self.log.unlink(missing_ok=True)
                result = self.create(**{name: call})
                self.assertNotEqual(result.returncode, 0)
                self.assertEqual(self.names(), steps + ["verify --holders", "verify --detach"])
                staging = self.calls()[0][-1]
                self.assertEqual(self.calls()[-2], ["verify-macos-dmg.py", "--holders", staging])
                self.assertFalse(self.image.exists())
                self.assertEqual(list(self.temp.iterdir()), [])

    def test_an_attach_without_one_hfs_partition_formats_nothing(self):
        for attached in ("/dev/disk9\tGUID_partition_scheme\t", "/dev/disk9s1\tApple_HFS\t\n/dev/disk9s2\tApple_HFS\t"):
            with self.subTest(attached=attached):
                self.log.unlink(missing_ok=True)
                result = self.create(env={"ATTACHED": attached})
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("no single HFS+ partition attached", result.stderr)
                self.assertNotIn("newfs_hfs", self.names())
                self.assertEqual(self.names()[-2:], ["verify --holders", "verify --detach"])

    def test_a_caller_given_stage_is_used_and_left_for_inspection_when_attached(self):
        stage = self.root / "given-stage"
        stage.mkdir()
        result = self.create(env={"CREATE_DMG_STAGE": str(stage)}, VERIFY_MACOS_DMG_PY=3)
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(self.calls()[0][-1], str(stage / "staging.dmg"))
        self.assertTrue(stage.exists())
        self.assertEqual(list(self.temp.iterdir()), [])

    def test_the_package_script_builds_through_the_helper(self):
        script = Path(__file__).with_name("package-macos.sh").read_text()
        self.assertIn('bash tools/ci/create-macos-dmg.sh target/dmg "$dmg" Patina || status=$?', script)
        self.assertNotIn("-fs ", script)
        self.assertNotIn("-srcfolder", script)

    @unittest.skipUnless(sys.platform == "darwin", "requires macOS hdiutil and codesign")
    def test_native_create_and_verify_signed_bundle_preserves_clean_signature(self):
        """Real macOS round-trip: create DMG, mount read-only, verify strict codesign and --holders, detach."""
        repo = Path(__file__).parents[2]
        with tempfile.TemporaryDirectory(prefix="native-dmg-roundtrip-") as tmp:
            tmp_path = Path(tmp)
            src = tmp_path / "src"
            app = src / "Synthetic.app"
            macos_dir = app / "Contents/MacOS"
            macos_dir.mkdir(parents=True)
            (app / "Contents/Info.plist").write_text(
                '<?xml version="1.0" encoding="UTF-8"?>\n'
                '<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" '
                '"http://www.apple.com/DTDs/PropertyList-1.0.dtd">\n'
                '<plist version="1.0"><dict>'
                '<key>CFBundleExecutable</key><string>synthetic</string>'
                '<key>CFBundleIdentifier</key><string>test.synthetic.dmg</string>'
                '<key>CFBundleName</key><string>Synthetic</string>'
                '<key>CFBundlePackageType</key><string>APPL</string>'
                '<key>CFBundleVersion</key><string>1</string>'
                '</dict></plist>\n',
                encoding="utf-8",
            )
            exe = macos_dir / "synthetic"
            shutil.copy("/usr/bin/true", exe)
            exe.chmod(0o755)
            (src / "Applications").symlink_to("/Applications")
            subprocess.run(["codesign", "--force", "--deep", "--sign", "-", str(app)], check=True, timeout=30)
            subprocess.run(["codesign", "--verify", "--deep", "--strict", str(app)], check=True, timeout=30)

            dmg = tmp_path / "Synthetic.dmg"
            created = subprocess.run(
                ["bash", str(repo / "tools/ci/create-macos-dmg.sh"), str(src), str(dmg), "Synthetic"],
                cwd=repo, capture_output=True, text=True, timeout=120,
            )
            self.assertEqual(created.returncode, 0, created.stdout + created.stderr)
            self.assertTrue(dmg.is_file(), "final DMG was not created")

            mount = tmp_path / "mount"
            mount.mkdir()
            try:
                attached = subprocess.run(
                    [sys.executable, str(repo / "tools/ci/verify-macos-dmg.py"), "--attach", str(mount), str(dmg)],
                    cwd=repo, capture_output=True, text=True, timeout=60,
                )
                self.assertEqual(attached.returncode, 0, attached.stdout + attached.stderr)
                mounted_app = mount / "Synthetic.app"
                self.assertTrue(mounted_app.is_dir())
                self.assertTrue((mount / "Applications").is_symlink())
                # Strict verification catches FinderInfo / resource-fork detritus (e.g. from makehybrid -hfs).
                verified = subprocess.run(
                    ["codesign", "--verify", "--deep", "--strict", str(mounted_app)],
                    capture_output=True, text=True, timeout=30,
                )
                self.assertEqual(verified.returncode, 0, verified.stdout + verified.stderr)
                diag = subprocess.run(
                    [sys.executable, str(repo / "tools/ci/verify-macos-dmg.py"), "--holders", str(dmg)],
                    cwd=repo, capture_output=True, text=True, timeout=30,
                )
                self.assertEqual(diag.returncode, 0, diag.stderr)
                self.assertIn("Open by:", diag.stdout)
                self.assertIn("Open on its devices:", diag.stdout)
            finally:
                detached = subprocess.run(
                    [sys.executable, str(repo / "tools/ci/verify-macos-dmg.py"), "--detach", str(dmg)],
                    cwd=repo, capture_output=True, text=True, timeout=60,
                )
                self.assertEqual(detached.returncode, 0, detached.stdout + detached.stderr)


class SparkleConfiguration(unittest.TestCase):
    KEY = base64.b64encode(bytes(32)).decode()

    def key_file(self, directory, text=""):
        path = Path(directory) / "sparkle-public-key.txt"
        path.write_text("# comment\n\n" + text)
        return path

    def test_no_committed_key_leaves_sparkle_out(self):
        with tempfile.TemporaryDirectory() as directory:
            self.assertIsNone(SPARKLE.configuration({}, self.key_file(directory)))
            app = Path(directory) / "Patina.app"
            self.assertFalse(SPARKLE.configure(app, {}, self.key_file(directory)))
            self.assertFalse(app.exists())

    def test_committed_key_uses_the_release_feed(self):
        with tempfile.TemporaryDirectory() as directory:
            key_file = self.key_file(directory, self.KEY + "\n")
            self.assertEqual(SPARKLE.configuration({}, key_file), (None, SPARKLE.FEED, self.KEY))
            self.assertEqual(SPARKLE.FEED, "https://github.com/teng-lin/patina-iptv/releases/latest/download/appcast.xml")
            archive = SPARKLE.configuration({"PATINA_SPARKLE_ARCHIVE": "/generated/a.tar.xz"}, key_file)[0]
            self.assertEqual(archive, Path("/generated/a.tar.xz"))
            with self.assertRaisesRegex(ValueError, "one public key"):
                SPARKLE.configuration({}, self.key_file(directory, self.KEY + "\n" + self.KEY + "\n"))

    def test_the_real_key_file_parses(self):
        # Empty until the owner commits a key; a key there must be well formed.
        key = SPARKLE.committed_key()
        if key is not None:
            SPARKLE.public_key(key)

    def test_local_overrides_come_together(self):
        with tempfile.TemporaryDirectory() as directory:
            key_file = self.key_file(directory)
            feed = "https://updates.example.test/appcast.xml"
            both = {"PATINA_SPARKLE_FEED": feed, "PATINA_SPARKLE_PUBLIC_KEY": self.KEY}
            self.assertEqual(SPARKLE.configuration(both, key_file), (None, feed, self.KEY))
            for name in SPARKLE.OVERRIDES:
                partial = dict(both)
                del partial[name]
                with self.subTest(missing=name), self.assertRaises(ValueError):
                    SPARKLE.configuration(partial, key_file)

    def test_transport_and_public_key_validation(self):
        with tempfile.TemporaryDirectory() as directory:
            key_file = self.key_file(directory)
            for value in ("http://updates.example.test/a", "https://user@updates.example.test/a",
                          "https://@updates.example.test/a", "https://updates.example.test/a#",
                          "https://updates.example.test/a#fragment", "https:///a"):
                environment = {"PATINA_SPARKLE_FEED": value, "PATINA_SPARKLE_PUBLIC_KEY": self.KEY}
                with self.subTest(feed=value), self.assertRaises(ValueError):
                    SPARKLE.configuration(environment, key_file)
            for value in ("not base64", base64.b64encode(bytes(31)).decode()):
                with self.subTest(key=value), self.assertRaises(ValueError):
                    SPARKLE.configuration({}, self.key_file(directory, value))

    def test_pinned_bundle_carries_the_version_and_requires_signed_feeds(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            app = root / "Patina.app"
            (app / "Contents").mkdir(parents=True)
            path = app / "Contents/Info.plist"
            path.write_bytes(plistlib.dumps({"CFBundleVersion": "1", "CFBundleShortVersionString": "0.2.0"}))
            archive = root / "Sparkle.tar.xz"
            fields = {"Sparkle.framework/Versions/B/Resources/Info.plist": plistlib.dumps({
                "CFBundleIdentifier": "org.sparkle-project.Sparkle", "CFBundleShortVersionString": SPARKLE.VERSION}),
                "LICENSE": b"Synthetic upstream license"}
            with tarfile.open(archive, "w:xz") as stream:
                for name, payload in fields.items():
                    member = tarfile.TarInfo(name)
                    member.size = len(payload)
                    stream.addfile(member, io.BytesIO(payload))
                link = tarfile.TarInfo("Sparkle.framework/Resources")
                link.type = tarfile.SYMTYPE
                link.linkname = "Versions/B/Resources"
                stream.addfile(link)
            key_file = self.key_file(directory, self.KEY)
            environment = {"PATINA_SPARKLE_ARCHIVE": str(archive)}
            with self.assertRaisesRegex(ValueError, "checksum"):
                SPARKLE.configure(app, environment, key_file)
            self.assertNotIn("PatinaSparkleEnabled", plistlib.loads(path.read_bytes()))
            with patch.object(SPARKLE, "SHA256", hashlib.sha256(archive.read_bytes()).hexdigest()), \
                    patch.object(SPARKLE.subprocess, "run") as verify:
                self.assertTrue(SPARKLE.configure(app, environment, key_file))
            verify.assert_called_once()
            self.assertEqual(verify.call_args.args[0][:4], ["codesign", "--verify", "--deep", "--strict"])
            info = plistlib.loads(path.read_bytes())
            # Sparkle compares sparkle:version with CFBundleVersion (4-part ordered build version).
            self.assertEqual(info["CFBundleVersion"], "0.2.0.99")
            self.assertEqual(info["CFBundleShortVersionString"], "0.2.0")
            self.assertTrue(info["PatinaSparkleEnabled"])
            self.assertEqual((info["SUFeedURL"], info["SUPublicEDKey"]), (SPARKLE.FEED, self.KEY))
            for key in ("SURequireSignedFeed", "SUVerifyUpdateBeforeExtraction"):
                self.assertIs(info[key], True)
            for key in ("SUEnableAutomaticChecks", "SUAllowsAutomaticUpdates", "SUAutomaticallyUpdate", "SUEnableJavaScript"):
                self.assertFalse(info[key])
            self.assertEqual((app / "Contents/Resources/notices/sparkle/LICENSE").read_bytes(), b"Synthetic upstream license")

    @unittest.skipUnless(sys.platform == "darwin", "requires native AppKit/Security")
    def test_the_seal_check_accepts_an_intact_ad_hoc_app_and_refuses_a_tampered_one(self):
        # The bridge's own PatinaSignedProcess(), running inside a synthetic
        # ad hoc app: exit 0 accepts, 3 refuses (fixtures/macos-sparkle-seal.m).
        source = Path(__file__).with_name("fixtures") / "macos-sparkle-seal.m"
        with tempfile.TemporaryDirectory() as directory:
            built = Path(directory) / "Seal.app"
            (built / "Contents/MacOS").mkdir(parents=True)
            (built / "Contents/Resources").mkdir()
            subprocess.run(["clang", "-fobjc-arc", "-Werror", str(source), "-framework", "AppKit",
                            "-framework", "Security", "-o", str(built / "Contents/MacOS/Seal")], check=True)
            # A nested helper, signed on its own first, as Sparkle's are.
            helper = built / "Contents/MacOS/Helper"
            shutil.copyfile("/usr/bin/true", helper)
            helper.chmod(0o755)
            (built / "Contents/Info.plist").write_bytes(plistlib.dumps({
                "CFBundleExecutable": "Seal", "CFBundleIdentifier": "org.example.synthetic-seal",
                "SUFeedURL": "https://updates.example.test/appcast.xml"}))
            (built / "Contents/Resources/notice.txt").write_text("synthetic notice\n")
            subprocess.run(["codesign", "--force", "--sign", "-", str(helper)], check=True, capture_output=True)
            subprocess.run(["codesign", "--force", "--sign", "-", str(built)], check=True, capture_output=True)

            def verdict(change=None):
                app = Path(directory) / "case" / "Seal.app"
                if app.parent.exists():
                    shutil.rmtree(app.parent)
                app.parent.mkdir()
                shutil.copytree(built, app, symlinks=True)
                if change:
                    change(app)
                return subprocess.run([str(app / "Contents/MacOS/Seal")], timeout=60).returncode

            def edit(name, old, new):
                def change(app):
                    path = app / "Contents" / name
                    path.write_bytes(path.read_bytes().replace(old, new))
                return change

            self.assertEqual(verdict(), 0)
            cases = {
                "Info.plist feed": edit("Info.plist", b"updates.example.test", b"attacker.example.test"),
                "resource edited": edit("Resources/notice.txt", b"synthetic", b"replaced"),
                "resource added": lambda app: (app / "Contents/Resources/added.txt").write_text("x"),
                "resource removed": lambda app: (app / "Contents/Resources/notice.txt").unlink(),
                "nested helper replaced": lambda app: shutil.copyfile("/usr/bin/false", app / "Contents/MacOS/Helper"),
            }
            for name, change in cases.items():
                with self.subTest(name):
                    self.assertEqual(verdict(change), 3)

    @unittest.skipUnless(sys.platform == "darwin", "requires native AppKit/Security")
    def test_native_version_and_recording_restart_fences(self):
        source = Path(__file__).with_name("fixtures") / "macos-sparkle.m"
        with tempfile.TemporaryDirectory() as directory:
            executable = Path(directory) / "sparkle-contract"
            subprocess.run(["clang", "-fobjc-arc", "-Werror", str(source), "-framework", "AppKit",
                            "-framework", "Security", "-o", str(executable)], check=True)
            subprocess.run([str(executable)], check=True)
            marker = Path(directory) / "normal-quit.txt"
            subprocess.run([str(executable), "--quit-child", str(marker)], check=True, timeout=15)
            self.assertIn("Cocoa cancelled", marker.read_text())

    def test_multi_stage_macos_packaging_uses_distinct_dmg_paths(self):
        import posixpath

        workflow = (Path(__file__).resolve().parents[2] / ".github/workflows/package-check.yml").read_text(
            encoding="utf-8"
        )
        steps = re.split(r"(?m)^      - ", workflow)[1:]
        invocations = []
        for step in steps:
            step_env = None
            env_match = re.search(r"(?m)^        env:\n((?:          .+\n)+)", step)
            if env_match:
                m = re.search(r"(?m)^          IPTV_DMG_PATH:\s*(.+)$", env_match.group(1))
                if m:
                    step_env = m.group(1).strip().strip("'\"")
            run_match = re.search(r"(?m)^        run:\s*(?:\|\n((?:          .*\n)+)|(.+))$", step)
            if not run_match:
                continue
            script = run_match.group(1) or run_match.group(2)
            logical_lines = re.sub(r"\\\n\s*", " ", script).splitlines()
            for line in logical_lines:
                stripped = line.split("#", 1)[0].strip()
                if "bash tools/ci/package-macos.sh" not in stripped:
                    continue
                inline = re.search(r'IPTV_DMG_PATH=(?:"([^"]+)"|\'([^\']+)\'|(\S+)).*bash tools/ci/package-macos\.sh', stripped)
                dmg_path = next((g for g in inline.groups() if g is not None), None) if inline else step_env
                invocations.append((stripped, dmg_path))
        self.assertGreaterEqual(len(invocations), 2)
        seen_paths = set()
        for index, (cmd, dmg_path) in enumerate(invocations[:-1]):
            self.assertIsNotNone(
                dmg_path,
                f"package-macos.sh invocation #{index + 1} ({cmd}) must set IPTV_DMG_PATH outside dist/",
            )
            normalized = posixpath.normpath(dmg_path.replace("$PWD/", "").replace("${PWD}/", ""))
            self.assertNotIn(
                normalized,
                seen_paths,
                f"package-macos.sh invocation #{index + 1} reuses DMG path {dmg_path!r}",
            )
            seen_paths.add(normalized)
            self.assertFalse(
                normalized == "dist"
                or normalized.startswith("dist/")
                or "/dist/" in normalized
                or normalized.endswith("/dist"),
                f"package-macos.sh invocation #{index + 1} resolves inside dist/: {dmg_path!r}",
            )
        final_cmd, final_dmg_path = invocations[-1]
        final_effective = (
            posixpath.normpath(final_dmg_path.replace("$PWD/", "").replace("${PWD}/", ""))
            if final_dmg_path is not None
            else "dist/Patina-$VERSION-macos-arm64.dmg"
        )
        self.assertNotIn(
            final_effective,
            seen_paths,
            f"final package-macos.sh invocation ({final_cmd}) collides with an earlier DMG path: {final_effective!r}",
        )
        self.assertTrue(
            final_effective.startswith("dist/") or "/dist/" in final_effective,
            f"final package-macos.sh invocation ({final_cmd}) must write to dist/ for smoke testing, got {final_effective!r}",
        )

    @unittest.skipUnless(shutil.which("bash"), "package-macos.sh requires Bash")
    def test_local_package_macos_fails_fast_when_prerequisites_missing(self):
        with tempfile.TemporaryDirectory() as directory:
            tmp = Path(directory)
            bin_dir = tmp / "bin"
            bin_dir.mkdir()
            for util in ("bash", "dirname", "pwd"):
                if found := shutil.which(util):
                    (bin_dir / util).symlink_to(found)
            (bin_dir / "python3").symlink_to(sys.executable)

            cargo_stub = bin_dir / "cargo"
            cargo_stub.write_text("#!/bin/sh\necho 'cargo 1.0.0 (synthetic)'\n", encoding="utf-8")
            cargo_stub.chmod(0o755)
            cargo_home = tmp / "cargo-home"
            cargo_home.mkdir()

            script = Path(__file__).parents[2] / "tools/package-macos.sh"
            base_env = {"PATH": str(bin_dir), "HOME": str(tmp), "CARGO_HOME": str(cargo_home)}

            # Missing nsh-cli should fail before fetching the runtime or compiling,
            # and bare NSH overrides should look on PATH rather than cwd.
            local_only = tmp / "local-only-nsh"
            local_only.write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")
            local_only.chmod(0o755)
            for missing_nsh in (str(tmp / "missing-nsh"), "missing-nsh", "local-only-nsh"):
                with self.subTest(missing_nsh=missing_nsh):
                    no_nsh = subprocess.run(
                        ["bash", str(script)],
                        cwd=tmp,
                        env={**base_env, "NSH": missing_nsh},
                        capture_output=True, text=True,
                    )
                    self.assertNotEqual(no_nsh.returncode, 0)
                    self.assertIn("nsh-cli not found", no_nsh.stderr)

            # With nsh present (by path or via PATH), missing packaging tools fail together up front.
            fake_nsh = bin_dir / "nsh"
            fake_nsh.write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")
            fake_nsh.chmod(0o755)
            for valid_nsh in (str(fake_nsh), "nsh"):
                with self.subTest(valid_nsh=valid_nsh):
                    missing = subprocess.run(
                        ["bash", str(script)],
                        env={**base_env, "NSH": valid_nsh},
                        capture_output=True, text=True,
                    )
                    self.assertNotEqual(missing.returncode, 0)
                    self.assertIn("missing macOS packaging prerequisite(s): pkgconf cargo-about cargo-deny", missing.stderr)

    @unittest.skipUnless(shutil.which("bash"), "package-macos.sh requires Bash")
    def test_local_package_macos_runs_nsh_found_on_a_relative_path(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve()
            (root / "tools/ci").mkdir(parents=True)
            (root / "tools/ci/locked-build-env.sh").touch()
            script = root / "tools/package-macos.sh"
            shutil.copy(Path(__file__).parents[2] / "tools/package-macos.sh", script)
            (root / "crates/iptv-app").mkdir(parents=True)
            (root / "target/mpv-runtime-macos/lib").mkdir(parents=True)
            (root / "local bin").mkdir()
            commands = {
                "nsh": 'test "$PWD" = "$EXPECTED_APP_DIR" && exit 42\nexit 1',
                "python3": "exit 0",
                "pkg-config": 'printf "%s\\n" "$EXPECTED_MPV_LIB_DIR"',
                "cargo-about": "exit 0",
                "cargo-deny": "exit 0",
            }
            for name, body in commands.items():
                executable = root / "local bin" / name
                executable.write_text(f"#!/bin/sh\n{body}\n", encoding="utf-8")
                executable.chmod(0o755)

            result = subprocess.run(
                ["bash", str(script)], cwd=root, capture_output=True, text=True,
                env={"PATH": "local bin:/usr/bin:/bin", "NSH": "nsh",
                     "PATINA_MPV_RUNTIME_ARCHIVE": "synthetic.tar.gz",
                     "EXPECTED_APP_DIR": str(root / "crates/iptv-app"),
                     "EXPECTED_MPV_LIB_DIR": str(root / "target/mpv-runtime-macos/lib")},
            )
            self.assertEqual(result.returncode, 42, result.stderr)


if __name__ == "__main__":
    unittest.main()
