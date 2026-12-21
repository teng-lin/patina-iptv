"""Negative-control and unit tests for mixed/linux/package_check.py."""
from __future__ import annotations

import contextlib
import hashlib
import io
import json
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


class ReleasePackageCheck(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.binary = self.root / "patina"
        self.bundle = self.root / "bundle.js"
        self.bundle.write_bytes(b"/* settings bundle */")
        self.binary.write_bytes(b"\x7fELF" + self.bundle.read_bytes())
        self.manifest = {
            "profile": "release",
            "opt_level": "3",
            "debug_assertions": False,
            "features": ["mixed-ui"],
            "binary": self.binary.name,
            "binary_sha256": hashlib.sha256(self.binary.read_bytes()).hexdigest(),
            "bundle_sha256": hashlib.sha256(self.bundle.read_bytes()).hexdigest(),
        }

    def write_manifest(self):
        (self.root / "artifact.json").write_text(json.dumps(self.manifest))

    def snapshot(self):
        self.write_manifest()
        return package_check.snapshot_release_binary(
            self.binary, self.bundle, self.root / "snapshot"
        )

    def test_release_snapshot_matches_verified_input(self):
        snapshot = self.snapshot()
        self.binary.write_bytes(b"replaced after verification")
        self.assertEqual(snapshot.read_bytes(), b"\x7fELF" + self.bundle.read_bytes())

    def test_rejects_debug_or_unoptimized_metadata(self):
        for key, value in (
            ("profile", "debug"),
            ("debug_assertions", True),
            ("opt_level", "0"),
            ("features", ["mixed-ui", "test-support"]),
            ("features", []),
            ("binary", "different-binary"),
        ):
            with self.subTest(key=key):
                original = self.manifest[key]
                self.manifest[key] = value
                with self.assertRaises(ValueError):
                    self.snapshot()
                self.manifest[key] = original

    def test_rejects_stale_or_replaced_binary_and_bundle(self):
        self.binary.write_bytes(b"\x7fELF" + self.bundle.read_bytes() + b"debug")
        with self.assertRaisesRegex(ValueError, "binary SHA-256"):
            self.snapshot()
        self.binary.write_bytes(b"\x7fELF" + self.bundle.read_bytes())
        self.bundle.write_bytes(b"another bundle")
        with self.assertRaisesRegex(ValueError, "bundle SHA-256"):
            self.snapshot()

    def test_rejects_missing_evidence(self):
        with self.assertRaisesRegex(ValueError, "artifact.json"):
            package_check.snapshot_release_binary(
                self.binary, self.bundle, self.root / "snapshot"
            )

    def test_release_cli_packages_verified_artifact_twice(self):
        self.write_manifest()
        actual = self.root / "actual work"
        actual.mkdir()
        work = self.root / "work"
        work.symlink_to(actual, target_is_directory=True)
        mpv = self.root / "mpv"
        mpv.mkdir()
        (mpv / "libmpv.so.2").write_bytes(b"synthetic runtime")
        argv = [
            "package_check.py", "--profile", "release", "--binary", str(self.binary),
            "--mpv-lib", str(mpv), "--work-dir", str(work), "--skip-launch",
        ]

        def fake_bundle(_cli, stage):
            return Path(shutil.copy2(self.bundle, stage / "bundle.js"))

        def fake_readelf_or_ldd(cmd, **kwargs):
            if cmd[0] == "readelf":
                return "".join(
                    f" (NEEDED) Shared library: [{lib}]\n"
                    for lib in ("libmpv.so.2", "libgtk-4.so.1", "libdbus-1.so.3")
                )
            self.assertEqual(cmd[0], "ldd")
            lib = Path(kwargs["env"]["LD_LIBRARY_PATH"]) / "libmpv.so.2"
            self.assertEqual(lib.read_bytes(), b"synthetic runtime")
            return f"libmpv.so.2 => {lib} (0x1234)"

        with (
            mock.patch("sys.argv", argv),
            mock.patch.object(package_check, "build_tsx_bundle", side_effect=fake_bundle),
            mock.patch.object(shutil, "which", return_value=None),
            mock.patch.object(subprocess, "check_output", side_effect=fake_readelf_or_ldd),
            contextlib.redirect_stdout(io.StringIO()) as output,
        ):
            self.assertEqual(package_check.main(), 0)
            self.assertEqual(package_check.main(), 0)
            self.assertEqual(output.getvalue().count("VERIFIED_PROFILE=release"), 2)
            archives = sorted(work.glob("release-*/Patina-mixed-release-linux-x86_64.tar.gz"))
            self.assertEqual(len(archives), 2)
            for archive in archives:
                with tarfile.open(archive) as tar:
                    with tar.extractfile("opt/patina/patina") as binary:
                        self.assertEqual(binary.read(), self.binary.read_bytes())

            # A later debug replacement cannot reuse either successful package.
            self.binary.write_bytes(self.binary.read_bytes() + b"debug replacement")
            with self.assertRaisesRegex(ValueError, "binary SHA-256"):
                package_check.main()
            self.assertEqual(sorted(work.glob("release-*/*.tar.gz")), archives)

    def test_default_cli_preserves_binary_environment_and_archive_name(self):
        argv = ["package_check.py", "--work-dir", str(self.root / "debug"), "--skip-launch"]
        with (
            mock.patch("sys.argv", argv),
            mock.patch.dict("os.environ", {"PATINA_LINUX_MIXED_BINARY": str(self.binary)}),
            mock.patch.object(package_check, "build_tsx_bundle", return_value=self.bundle),
            mock.patch.object(package_check, "verify_embedded_binary", return_value=[]) as verify,
            mock.patch.object(package_check, "stage_package") as stage,
        ):
            # Stop at staging to inspect the legacy arguments without creating a package.
            stage.side_effect = ValueError("stage checkpoint")
            with self.assertRaisesRegex(ValueError, "stage checkpoint"):
                package_check.main()
        verify.assert_called_once_with(self.binary, self.bundle)
        self.assertEqual(stage.call_args.args[0], self.binary)
        self.assertEqual(stage.call_args.args[3].name, "Patina-mixed-linux-x86_64.tar.gz")

    def test_release_requires_explicit_binary_even_with_environment_default(self):
        with mock.patch.dict("os.environ", {"PATINA_LINUX_MIXED_BINARY": str(self.binary)}):
            with (
                mock.patch("sys.argv", ["package_check.py", "--profile", "release"]),
                contextlib.redirect_stderr(io.StringIO()) as stderr,
            ):
                with self.assertRaises(SystemExit) as error:
                    package_check.main()
        self.assertEqual(error.exception.code, 2)
        self.assertIn("requires explicit --binary", stderr.getvalue())



if __name__ == "__main__":
    unittest.main()
