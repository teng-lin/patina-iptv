"""Negative-control and unit tests for mixed/linux/package_check.py."""
from __future__ import annotations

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
            with mock.patch.object(subprocess, "check_output", return_value=bad_ldd):
                with self.assertRaisesRegex(ValueError, "did not resolve to packaged runtime"):
                    package_check.verify_extracted_package(extract)

    def test_shipping_package_linux_remains_default_rust_root(self):
        script = (package_check.ROOT / "tools/ci/package-linux.sh").read_text(encoding="utf-8")
        self.assertNotIn("mixed-ui", script)
        self.assertNotIn("PATINA_COMPILED_UI", script)


if __name__ == "__main__":
    unittest.main()
