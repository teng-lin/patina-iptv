"""Negative-control and unit tests for mixed/linux/package_check.py."""
from __future__ import annotations

import contextlib
import io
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
from mixed.desktop_artifact import (  # noqa: E402
    REQUIRED_SCREENS_RENDERERS,
    SCREENS_PROFILE,
    SETTINGS_PROFILE,
)
from mixed.macos import package as macos_package
from mixed.windows import preflight as windows_preflight


SETTINGS_BUNDLE = f'const profile = "{SETTINGS_PROFILE}";'.encode()


def valid_screens_bundle() -> bytes:
    bindings = ",".join(
        f'{prop}: () => "{marker}"' for prop, marker in REQUIRED_SCREENS_RENDERERS
    )
    return f'const profile = "{SCREENS_PROFILE}"; MixedRoot({{{bindings}}});'.encode()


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


class ReleasePackageCheck(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.binary = self.root / "patina"
        self.bundle = self.root / "bundle.js"
        self.bundle.write_bytes(SETTINGS_BUNDLE)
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

    def snapshot(self, **kwargs):
        self.write_manifest()
        return package_check.snapshot_release_binary(
            self.binary, self.bundle, self.root / "snapshot", **kwargs,
        )

    def select_screens(self):
        self.bundle.write_bytes(valid_screens_bundle())
        self.binary.write_bytes(b"\x7fELF" + self.bundle.read_bytes())
        self.manifest.update(
            entry="mixed/Lab.tsx",
            features=["mixed-ui", "mixed-screens"],
            binary_sha256=hashlib.sha256(self.binary.read_bytes()).hexdigest(),
            bundle_sha256=hashlib.sha256(self.bundle.read_bytes()).hexdigest(),
        )

    def test_settings_release_rejects_screens_and_wrong_entry(self):
        self.select_screens()
        with self.assertRaisesRegex(ValueError, "Settings-only"):
            self.snapshot()
        self.manifest["features"] = ["mixed-ui"]
        with self.assertRaisesRegex(ValueError, "entry"):
            self.snapshot()

    def test_existing_settings_manifest_accepts_explicit_settings_entry(self):
        self.manifest["entry"] = "mixed/App.tsx"
        self.assertEqual(self.snapshot().read_bytes(), self.binary.read_bytes())

    def test_screens_require_explicit_entry_and_production_features(self):
        self.select_screens()
        self.assertEqual(self.snapshot(screens=True).read_bytes(), self.binary.read_bytes())
        for key, value in (
            ("entry", "mixed/App.tsx"),
            ("entry", None),
            ("features", ["mixed-ui"]),
            ("features", ["mixed-screens"]),
            ("features", ["mixed-ui", "mixed-screens", "test-support"]),
            ("features", ["mixed-ui", "mixed-screens", "mixed-pilot"]),
            ("profile", "debug"),
            ("debug_assertions", True),
            ("opt_level", "0"),
            ("binary", "wrong"),
        ):
            with self.subTest(key=key, value=value):
                original = self.manifest[key]
                self.manifest[key] = value
                with self.assertRaises(ValueError):
                    self.snapshot(screens=True)
                self.manifest[key] = original
        self.manifest.pop("entry")
        with self.assertRaisesRegex(ValueError, "entry"):
            self.snapshot(screens=True)

    def test_screens_reject_stale_binary_and_bundle(self):
        self.select_screens()
        self.binary.write_bytes(self.binary.read_bytes() + b"replacement")
        with self.assertRaisesRegex(ValueError, "binary SHA-256"):
            self.snapshot(screens=True)
        self.binary.write_bytes(b"\x7fELF" + self.bundle.read_bytes())
        self.bundle.write_bytes(SETTINGS_BUNDLE)
        with self.assertRaisesRegex(ValueError, "bundle SHA-256"):
            self.snapshot(screens=True)

    def test_screens_reject_malformed_renderer_bundle_even_with_matching_digests(self):
        valid = valid_screens_bundle()
        cases = (
            ("missing_profile", b"/* Lab screen bundle */", "tsx-root-mixed-screens-v1"),
            ("missing_renderer", valid.replace(b"renderBackup", b"missing"), "renderBackup"),
            ("nullish_renderer", valid + b"\nconst bad = { renderWizard: undefined };", "renderWizard"),
            ("stale_slot", valid + b"\nconst bad = { get guideInspect() {} };", "stale Library slot prop"),
        )
        fake_dyn = "".join(
            f" (NEEDED) Shared library: [{lib}]\n"
            for lib in ("libmpv.so.2", "libgtk-4.so.1", "libdbus-1.so.3")
        )
        for label, payload, pattern in cases:
            with self.subTest(case=label):
                self.select_screens()
                self.bundle.write_bytes(payload)
                self.binary.write_bytes(b"\x7fELF" + payload)
                self.manifest.update(
                    binary_sha256=hashlib.sha256(self.binary.read_bytes()).hexdigest(),
                    bundle_sha256=hashlib.sha256(payload).hexdigest(),
                )
                with self.assertRaisesRegex(ValueError, pattern):
                    self.snapshot(screens=True)
                with mock.patch.object(subprocess, "check_output", return_value=fake_dyn):
                    with self.assertRaisesRegex(ValueError, pattern):
                        package_check.verify_embedded_binary(self.binary, self.bundle, screens=True)

    def test_settings_reject_malformed_or_leaked_renderer_bundle_even_with_matching_digests(self):
        cases = (
            ("missing_profile", b"/* settings bundle */", "tsx-root-mixed-ui-v1"),
            ("wrong_profile", valid_screens_bundle(), "tsx-root-mixed-ui-v1"),
            ("leaked_renderer", SETTINGS_BUNDLE + b'\nconst leak = "tsx-player-status";', "renderPlayerStatus"),
        )
        fake_dyn = "".join(
            f" (NEEDED) Shared library: [{lib}]\n"
            for lib in ("libmpv.so.2", "libgtk-4.so.1", "libdbus-1.so.3")
        )
        for label, payload, pattern in cases:
            with self.subTest(case=label):
                self.bundle.write_bytes(payload)
                self.binary.write_bytes(b"\x7fELF" + payload)
                self.manifest.update(
                    binary_sha256=hashlib.sha256(self.binary.read_bytes()).hexdigest(),
                    bundle_sha256=hashlib.sha256(payload).hexdigest(),
                )
                with self.assertRaisesRegex(ValueError, pattern):
                    self.snapshot(screens=False)
                with mock.patch.object(subprocess, "check_output", return_value=fake_dyn):
                    with self.assertRaisesRegex(ValueError, pattern):
                        package_check.verify_embedded_binary(self.binary, self.bundle, screens=False)

    def test_build_tsx_bundle_rejects_malformed_compiled_output(self):
        for entry, payload, pattern in (
            (package_check.SETTINGS_ENTRY, b"/* unmarked settings */", "tsx-root-mixed-ui-v1"),
            (package_check.SCREENS_ENTRY, f'const p = "{SCREENS_PROFILE}";'.encode(), "renderBackup"),
        ):
            with self.subTest(entry=entry):
                stage = self.root / f"stage-{entry.replace('/', '_')}"
                stage.mkdir()

                def fake_run(cmd, **kwargs):
                    if cmd[1] == "build":
                        (Path(cmd[-1]) / "bundle.js").write_bytes(payload)

                with mock.patch.object(subprocess, "run", side_effect=fake_run):
                    with self.assertRaisesRegex(ValueError, pattern):
                        package_check.build_tsx_bundle(self.root / "nsh", stage, entry)

    def test_other_desktop_release_consumers_reject_screen_artifacts(self):
        self.select_screens()
        self.write_manifest()
        with self.assertRaisesRegex(ValueError, "Settings-only"):
            macos_package.verify_release_inputs(self.binary, self.binary, self.bundle)
        self.manifest["binary"] = "patina.exe"
        self.write_manifest()
        errors = []
        windows_preflight._check_release_artifact(
            self.root / "artifact.json", self.binary.read_bytes(), self.bundle.read_bytes(), errors,
        )
        self.assertEqual(len(errors), 1, errors)
        self.assertIn("Settings-only", errors[0])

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
        self.exercise_release_cli(screens=False)

    def test_screens_cli_packages_verified_lab_artifact_twice(self):
        self.select_screens()
        self.exercise_release_cli(screens=True)

    def exercise_release_cli(self, *, screens):
        self.write_manifest()
        pin = self.root / "pin.json"
        pin.write_text(json.dumps({"library_sha256": hashlib.sha256(b"synthetic runtime").hexdigest()}))
        pin_patch = mock.patch.object(package_check, "RUNTIME_PIN", pin)
        pin_patch.start()
        self.addCleanup(pin_patch.stop)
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

        expected_entry = "mixed/Lab.tsx" if screens else "mixed/App.tsx"
        if screens:
            argv.append("--screens")
        nsh_cli = self.root / "synthetic-nsh"
        argv.extend(["--nsh-cli", str(nsh_cli)])
        archive_name = (
            "Patina-mixed-screens-release-linux-x86_64.tar.gz"
            if screens else "Patina-mixed-release-linux-x86_64.tar.gz"
        )

        def fake_nsh(cmd, **kwargs):
            self.assertEqual(cmd[0], str(nsh_cli))
            self.assertEqual(cmd[2], expected_entry)
            self.assertTrue(kwargs["check"])
            if cmd[1] == "build":
                shutil.copy2(self.bundle, Path(cmd[-1]) / "bundle.js")
            else:
                self.assertEqual(cmd[1], "check")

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
            mock.patch.object(subprocess, "run", side_effect=fake_nsh) as nsh,
            mock.patch.object(shutil, "which", return_value=None),
            mock.patch.object(subprocess, "check_output", side_effect=fake_readelf_or_ldd),
            contextlib.redirect_stdout(io.StringIO()) as output,
        ):
            self.assertEqual(package_check.main(), 0)
            self.assertEqual(package_check.main(), 0)
            self.assertEqual(output.getvalue().count("VERIFIED_PROFILE=release"), 2)
            self.assertEqual(output.getvalue().count(f"VERIFIED_ENTRY={expected_entry}"), 2)
            self.assertEqual(
                [call.args[0][1:3] for call in nsh.call_args_list],
                [["check", expected_entry], ["build", expected_entry]] * 2,
            )
            archives = sorted(work.glob(f"release-*/{archive_name}"))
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

            # Matching manifest digests alone cannot replace the embedded bundle check.
            self.binary.write_bytes(b"\x7fELF/* different entry */")
            self.manifest["binary_sha256"] = hashlib.sha256(self.binary.read_bytes()).hexdigest()
            self.write_manifest()
            with self.assertRaisesRegex(ValueError, "does not embed"):
                package_check.main()
            self.assertEqual(sorted(work.glob("release-*/*.tar.gz")), archives)

    def test_default_cli_preserves_binary_environment_and_archive_name(self):
        argv = ["package_check.py", "--work-dir", str(self.root / "debug"), "--skip-launch"]
        with (
            mock.patch("sys.argv", argv),
            mock.patch.dict("os.environ", {"PATINA_LINUX_MIXED_BINARY": str(self.binary)}),
            mock.patch.object(package_check, "build_tsx_bundle", return_value=self.bundle) as build,
            mock.patch.object(package_check, "verify_embedded_binary", return_value=[]) as verify,
            mock.patch.object(package_check, "stage_package") as stage,
        ):
            # Stop at staging to inspect the legacy arguments without creating a package.
            stage.side_effect = ValueError("stage checkpoint")
            with self.assertRaisesRegex(ValueError, "stage checkpoint"):
                package_check.main()
        self.assertEqual(build.call_args.args[2], "mixed/App.tsx")
        verify.assert_called_once_with(self.binary, self.bundle, screens=False)
        self.assertEqual(stage.call_args.args[0], self.binary)
        self.assertEqual(stage.call_args.args[3].name, "Patina-mixed-linux-x86_64.tar.gz")

    def test_screens_require_explicit_release_profile_and_binary(self):
        for args, message in (
            (["--screens", "--binary", str(self.binary)], "requires --profile release"),
            (["--screens", "--profile", "release"], "requires explicit --binary"),
        ):
            with (
                self.subTest(args=args),
                mock.patch("sys.argv", ["package_check.py", *args]),
                mock.patch.dict("os.environ", {"PATINA_LINUX_MIXED_BINARY": str(self.binary)}),
                contextlib.redirect_stderr(io.StringIO()) as stderr,
            ):
                with self.assertRaises(SystemExit) as error:
                    package_check.main()
                self.assertEqual(error.exception.code, 2)
                self.assertIn(message, stderr.getvalue())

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
