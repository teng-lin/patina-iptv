"""Negative-control and unit tests for mixed/linux/package_check.py."""
from __future__ import annotations

import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tarfile
import tempfile
import unittest
from unittest import mock

import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import package_check  # noqa: E402


class PackageCheckNegativeControls(unittest.TestCase):
    def test_rejects_binary_without_embedded_bundle(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            fake_elf = root / "patina"
            fake_elf.write_bytes(b"\x7fELF" + b"\x00" * 1024)
            bundle = root / "bundle.js"
            bundle.write_text("/* expected mixed bundle */", encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "does not embed"):
                package_check.verify_embedded_binary(fake_elf, bundle)

    def test_rejects_non_elf_binary(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            not_elf = root / "patina"
            not_elf.write_text("#!/bin/sh\necho hi\n", encoding="utf-8")
            bundle = root / "bundle.js"
            bundle.write_text("echo hi", encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "Not an ELF"):
                package_check.verify_embedded_binary(not_elf, bundle)

    def test_rejects_build_machine_runpath(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bundle = root / "bundle.js"
            bundle.write_text("/* embedded */", encoding="utf-8")
            fake_elf = root / "patina"
            fake_elf.write_bytes(b"\x7fELF" + bundle.read_bytes())
            fake_dyn = (
                " 0x0000000000000001 (NEEDED) Shared library: [libmpv.so.2]\n"
                " 0x0000000000000001 (NEEDED) Shared library: [libgtk-4.so.1]\n"
                " 0x0000000000000001 (NEEDED) Shared library: [libdbus-1.so.3]\n"
                " 0x000000000000001d (RUNPATH) Library runpath: [/home/builder/target/mpv-runtime-linux/lib]\n"
            )
            with mock.patch.object(subprocess, "check_output", return_value=fake_dyn):
                with self.assertRaisesRegex(ValueError, "RUNPATH/RPATH"):
                    package_check.verify_embedded_binary(fake_elf, bundle)

    def test_rejects_extracted_package_missing_libmpv(self):
        with tempfile.TemporaryDirectory() as tmp:
            extract = Path(tmp) / "extract"
            (extract / "usr/bin").mkdir(parents=True)
            (extract / "opt/patina/lib").mkdir(parents=True)
            (extract / "usr/share/applications").mkdir(parents=True)
            (extract / "usr/bin/patina").write_text("#!/bin/sh\n", encoding="utf-8")
            (extract / "opt/patina/patina").write_bytes(b"\x7fELF")
            (extract / "opt/patina/LICENSE").write_text("AGPL", encoding="utf-8")
            (extract / "usr/share/applications" / f"{package_check.APP_ID}.desktop").write_text(
                package_check.DESKTOP_TEMPLATE, encoding="utf-8"
            )
            with self.assertRaisesRegex(ValueError, "missing required file"):
                package_check.verify_extracted_package(extract)

    def test_rejects_system_libmpv_resolution(self):
        with tempfile.TemporaryDirectory() as tmp:
            extract = Path(tmp) / "extract"
            (extract / "usr/bin").mkdir(parents=True)
            (extract / "opt/patina/lib").mkdir(parents=True)
            (extract / "usr/share/applications").mkdir(parents=True)
            (extract / "usr/bin/patina").write_text("#!/bin/sh\n", encoding="utf-8")
            (extract / "opt/patina/patina").write_bytes(b"\x7fELF")
            (extract / "opt/patina/lib/libmpv.so.2").write_bytes(b"\x7fELF")
            (extract / "opt/patina/LICENSE").write_text("AGPL", encoding="utf-8")
            (extract / "usr/share/applications" / f"{package_check.APP_ID}.desktop").write_text(
                package_check.DESKTOP_TEMPLATE, encoding="utf-8"
            )
            bad_ldd = "\tlibmpv.so.2 => /usr/lib/libmpv.so.2 (0x00007f000000)\n"
            with (
                mock.patch.object(package_check, "verify_pinned_mpv"),
                mock.patch.object(subprocess, "check_output", return_value=bad_ldd),
            ):
                with self.assertRaisesRegex(ValueError, "did not resolve to packaged runtime"):
                    package_check.verify_extracted_package(extract)

    def test_shipping_package_linux_remains_default_rust_root(self):
        script = (package_check.ROOT / "tools/ci/package-linux.sh").read_text(encoding="utf-8")
        self.assertNotIn("mixed-ui", script)
        self.assertNotIn("PATINA_COMPILED_UI", script)


class PinnedRuntimeTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.pin = self.root / "runtime-linux.json"
        self.payload = b"synthetic pinned runtime"
        self.pin.write_text(json.dumps({
            "library": "libmpv.so.2",
            "library_sha256": hashlib.sha256(self.payload).hexdigest(),
        }))
        pin_patch = mock.patch.object(package_check, "RUNTIME_PIN", self.pin)
        pin_patch.start()
        self.addCleanup(pin_patch.stop)
        self.binary = self.root / "patina"
        self.binary.write_bytes(b"synthetic executable")
        self.runtime = self.root / "runtime"
        self.runtime.mkdir()
        self.library = self.runtime / "libmpv.so.2"
        self.library.write_bytes(self.payload)
        self.archive = self.root / "package.tar.gz"
        self.stage = self.root / "stage"
        self.extract = self.root / "extract"

    def stage_package(self):
        with mock.patch.object(shutil, "which", return_value=None):
            package_check.stage_package(self.binary, self.runtime, self.stage, self.archive)

    def extract_package(self):
        self.stage_package()
        with tarfile.open(self.archive) as tar:
            tar.extractall(self.extract, filter="data")
        return self.extract / "opt/patina/lib/libmpv.so.2"

    def test_rejects_unpinned_input_before_staging(self):
        self.library.write_bytes(b"wrong runtime")
        with self.assertRaisesRegex(ValueError, "checksum mismatch"):
            self.stage_package()
        self.assertFalse(self.stage.exists())
        self.assertFalse(self.archive.exists())

    def test_rejects_changed_runtime_during_copy(self):
        copy = shutil.copy2

        def corrupt_copy(src, dst):
            result = copy(src, dst)
            if src == self.library:
                Path(result).write_bytes(b"changed during copy")
            return result

        with mock.patch.object(shutil, "copy2", side_effect=corrupt_copy):
            with self.assertRaisesRegex(ValueError, "checksum mismatch"):
                self.stage_package()
        self.assertFalse(self.archive.exists())

    def test_extracted_runtime_verified_against_pin_before_ldd(self):
        library = self.extract_package()
        good_ldd = f"libmpv.so.2 => {library} (0x1234)"
        with (
            mock.patch.object(shutil, "which", return_value=None),
            mock.patch.object(subprocess, "check_output", return_value=good_ldd) as ldd,
        ):
            package_check.verify_extracted_package(self.extract)
            ldd.assert_called_once()
            ldd.return_value = f"libmpv.so.2 => {library.resolve()}.old (0x1234)"
            with self.assertRaisesRegex(ValueError, "did not resolve"):
                package_check.verify_extracted_package(self.extract)
            library.write_bytes(b"changed after extraction")
            ldd.reset_mock()
            with self.assertRaisesRegex(ValueError, "checksum mismatch"):
                package_check.verify_extracted_package(self.extract)
            ldd.assert_not_called()

    def test_launch_accepts_pinned_runtime_and_passes_dwell_to_wrapper(self):
        self.extract_package()
        result = subprocess.CompletedProcess([], 0, stdout="", stderr="")
        with mock.patch.object(subprocess, "run", return_value=result) as run:
            self.assertEqual(package_check.launch_extracted_isolated(self.extract, run_ms=500), (0, ""))
        run.assert_called_once()
        self.assertEqual(run.call_args.args[0][-2:], ["500", str(package_check.STARTUP_TIMEOUT_MS)])

    def test_launch_rechecks_runtime_without_starting_wrapper(self):
        library = self.extract_package()
        library.write_bytes(b"changed before launch")
        with mock.patch.object(subprocess, "run") as run:
            with self.assertRaisesRegex(ValueError, "checksum mismatch"):
                package_check.launch_extracted_isolated(self.extract)
            run.assert_not_called()


class StartupWrapperTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.write_executable("gdbus", "#!/bin/sh\nexit 0\n")
        self.write_executable(
            "gnome-keyring-daemon",
            "#!/bin/sh\ncat >/dev/null\n",
        )

    def write_executable(self, name, content):
        path = self.root / name
        path.write_text(content)
        path.chmod(0o755)
        return path

    MARKERS = (
        "iptv startup: rust root +1 ms",
        "iptv startup: settings loaded +2 ms",
        "iptv startup: store opened +3 ms",
        "iptv mpv: rendering through GTK's GL context",
        "iptv startup: splash hidden +4 ms",
    )

    def run_wrapper(self, markers, *, survive):
        log = "\n".join(markers)
        launcher = self.write_executable(
            "launcher",
            "#!/usr/bin/env python3\nimport signal\n"
            + f"print({log!r}, flush=True)\n"
            + ("signal.alarm(8)\nsignal.pause()\n" if survive else ""),
        )
        return subprocess.run(
            ["bash", "-c", package_check.LAUNCH_SCRIPT, "fixture", str(launcher),
             str(self.root / "app.log"), "250", "5000" if markers == self.MARKERS else "1000"],
            env=dict(os.environ, PATH=f"{self.root}:{os.environ['PATH']}"),
            capture_output=True, text=True, timeout=10,
        )

    def test_rejects_early_successful_exit_even_after_all_markers(self):
        for markers in (self.MARKERS[:1], self.MARKERS):
            with self.subTest(markers=markers):
                result = self.run_wrapper(markers, survive=False)
                self.assertNotEqual(result.returncode, 0, result.stderr)
                self.assertIn("Patina exited before completing the launch check", result.stderr)

    def test_rejects_running_process_without_completed_startup(self):
        for missing in (self.MARKERS[2], self.MARKERS[-1]):
            with self.subTest(missing=missing):
                markers = tuple(marker for marker in self.MARKERS if marker != missing)
                result = self.run_wrapper(markers, survive=True)
                self.assertNotEqual(result.returncode, 0, result.stderr)
                self.assertIn("Patina did not complete startup", result.stderr)

    def test_complete_startup_survives_dwell(self):
        result = self.run_wrapper(self.MARKERS, survive=True)
        self.assertEqual(result.returncode, 0, result.stderr)


if __name__ == "__main__":
    unittest.main()
