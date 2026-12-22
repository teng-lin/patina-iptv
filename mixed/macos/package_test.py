"""Exercise the macOS package CLI with synthetic builder and runtime inputs."""

import contextlib
import hashlib
import io
import json
from pathlib import Path
import tempfile
import unittest
from unittest import mock

import sys
sys.path.insert(0, str(Path(__file__).resolve().parents[2]))
from mixed.macos import package


class PackageInputs(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        artifacts = self.root / "target/mixed-desktop"
        artifacts.mkdir(parents=True)
        self.binary = artifacts / "patina"
        self.bundle = artifacts / "bundle.js"
        self.manifest_path = artifacts / "artifact.json"
        self.bundle_bytes = b"synthetic Settings script"
        self.binary_bytes = b"synthetic executable: " + self.bundle_bytes
        self.binary.write_bytes(self.binary_bytes)
        self.bundle.write_bytes(self.bundle_bytes)
        self.manifest = {
            "profile": "release",
            "opt_level": "3",
            "debug_assertions": False,
            "features": ["mixed-ui"],
            "binary": self.binary.name,
            "bundle_sha256": hashlib.sha256(self.bundle_bytes).hexdigest(),
            "binary_sha256": hashlib.sha256(self.binary_bytes).hexdigest(),
        }

        self.runtime = self.root / "runtime"
        library = self.runtime / "lib" / package.LIBRARY
        library.parent.mkdir(parents=True)
        library.write_bytes(b"synthetic runtime library")
        pin = self.root / "pin.json"
        pin.write_text(json.dumps({
            "macos_minimum": "13.0",
            "library_sha256": hashlib.sha256(library.read_bytes()).hexdigest(),
        }))
        (self.runtime / "runtime.json").write_bytes(pin.read_bytes())
        app_source = self.root / "source"
        app_source.mkdir()
        (app_source / "nsh.json").write_text(json.dumps({
            "id": "test.synthetic.settings",
            "version": "1.0",
            "icon": {"macos": "fixture.png"},
        }))

        self.output = self.root / "target/mixed-macos" / f"{package.TITLE}.app"
        self.patch(package, ROOT=self.root, RUNTIME_PIN=pin, APP_SOURCE=app_source, NOTICES={})
        self.patch(package.platform, system=mock.Mock(return_value="Darwin"))
        self.macho = mock.Mock(return_value=("13.0", []))
        self.bundle_macos = mock.Mock()
        self.verify = mock.Mock()
        self.patch(package, macho=self.macho, run=self.bundle_macos,
                   make_icon=mock.Mock(), verify=self.verify)

    def patch(self, target, **values):
        patcher = mock.patch.multiple(target, **values)
        patcher.start()
        self.addCleanup(patcher.stop)

    def write_manifest(self, **changes):
        self.manifest_path.write_text(json.dumps(dict(self.manifest, **changes)))

    def invoke(self, *options):
        with mock.patch("sys.argv", ["package.py", "--runtime", str(self.runtime), *options]):
            with contextlib.redirect_stdout(io.StringIO()):
                package.main()

    def release(self, *options):
        self.invoke("--profile", "release", "--binary", str(self.binary),
                    "--bundle", str(self.bundle), *options)

    def assert_release_rejected(self, message, *options):
        with self.assertRaisesRegex(ValueError, message):
            self.release(*options)
        self.macho.assert_not_called()
        self.bundle_macos.assert_not_called()
        self.verify.assert_not_called()
        self.assertFalse(self.output.exists())
        self.assertEqual(list(self.output.parent.glob("*")), [])

    def test_default_stages_and_verifies_without_builder_evidence(self):
        self.invoke()
        exe = self.output / "Contents/MacOS/patina"
        self.assertEqual(exe.read_bytes(), self.binary_bytes)
        self.macho.assert_any_call(self.binary)
        self.assertEqual(self.verify.call_args.args[1], self.bundle)
        self.invoke("--verify-only")
        self.assertEqual(self.bundle_macos.call_count, 1)
        self.assertEqual(self.verify.call_args.args[:2], (self.output, self.bundle))

    def test_release_packages_verified_copies_after_builder_replaces_inputs(self):
        self.write_manifest()

        def inspect_macho(path):
            if path.name == "patina":
                self.assertNotEqual(path, self.binary)
                self.assertEqual(path.read_bytes(), self.binary_bytes)
                self.binary.write_bytes(b"new executable")
                self.bundle.write_bytes(b"new bundle")
            return "13.0", []

        def rewrite_executable(*args):
            staged = args[-1]
            exe = staged / "Contents/MacOS/patina"
            self.assertEqual(exe.read_bytes(), self.binary_bytes)
            exe.write_bytes(exe.read_bytes() + b": synthetic signing changes")

        def verify_staged(staged, bundle, *_):
            self.assertNotEqual(bundle, self.bundle)
            self.assertEqual(bundle.read_bytes(), self.bundle_bytes)
            package.expect_bundle(staged / "Contents/MacOS/patina", bundle)

        self.macho.side_effect = inspect_macho
        self.bundle_macos.side_effect = rewrite_executable
        self.verify.side_effect = verify_staged
        self.release()
        self.verify.assert_called_once()
        self.assertEqual(
            (self.output / "Contents/MacOS/patina").read_bytes(),
            self.binary_bytes + b": synthetic signing changes",
        )
        self.assertEqual(list(self.output.parent.iterdir()), [self.output])

    def test_release_rejects_debug_profile_even_when_both_hashes_match(self):
        self.write_manifest(profile="debug")
        self.assert_release_rejected("release artifact")

    def write_screens_manifest(self, **changes):
        fields = {"entry": "mixed/Lab.tsx", "features": ["mixed-ui", "mixed-screens"]}
        self.write_manifest(**(fields | changes))

    def test_screens_release_stages_only_with_explicit_opt_in(self):
        self.write_screens_manifest()
        self.assert_release_rejected("Settings-only")
        self.release("--screens")
        self.assertEqual((self.output / "Contents/MacOS/patina").read_bytes(), self.binary_bytes)
        self.verify.assert_called_once()

    def test_screens_release_rejects_wrong_tier_or_profile_with_matching_hashes(self):
        for changes, message in (
            ({"profile": "debug"}, "optimized release"),
            ({"features": ["mixed-ui"]}, "mixed-screens"),
            ({"entry": "mixed/App.tsx"}, "release artifact entry"),
            ({"entry": None}, "release artifact entry"),
        ):
            with self.subTest(changes=changes):
                self.write_screens_manifest(**changes)
                self.assert_release_rejected(message, "--screens")

    def test_screens_requires_release_profile(self):
        with contextlib.redirect_stderr(io.StringIO()) as stderr:
            with self.assertRaises(SystemExit) as error:
                self.invoke("--screens")
        self.assertEqual(error.exception.code, 2)
        self.assertIn("--screens requires --profile release", stderr.getvalue())
        self.bundle_macos.assert_not_called()
        self.assertFalse(self.output.exists())

    def test_release_rejects_wrong_settings_metadata(self):
        for changes in (
            {"debug_assertions": True},
            {"opt_level": "0"},
            {"binary": "other"},
            {"features": ["mixed-ui", "test-support"]},
            {"features": ["mixed-ui", "mixed-pilot"]},
            {"features": ["mixed-ui", {}]},
            {"features": []},
        ):
            with self.subTest(changes=changes):
                self.write_manifest(**changes)
                self.assert_release_rejected("release artifact")

    def test_release_rejects_missing_or_malformed_manifest(self):
        self.assert_release_rejected("artifact.json")
        self.manifest_path.write_text("{")
        self.assert_release_rejected("artifact.json")

    def test_release_rejects_executable_hash_mismatch(self):
        self.write_manifest()
        self.binary.write_bytes(self.binary_bytes + b": different executable")
        self.assert_release_rejected("binary SHA-256")

    def test_release_rejects_bundle_hash_mismatch(self):
        self.write_manifest()
        self.bundle.write_bytes(b"Settings script")  # Still embedded in the executable.
        self.assert_release_rejected("bundle SHA-256")

    def test_release_requires_embedded_bundle_even_when_both_hashes_match(self):
        self.binary.write_bytes(b"executable missing the Settings script")
        self.write_manifest(binary_sha256=hashlib.sha256(self.binary.read_bytes()).hexdigest())
        self.assert_release_rejected("Executable lacks the requested TSX bundle")

    def test_release_requires_both_explicit_inputs(self):
        for flag, path in (("--binary", self.binary), ("--bundle", self.bundle)):
            with self.subTest(flag=flag), contextlib.redirect_stderr(io.StringIO()) as stderr:
                with self.assertRaises(SystemExit) as error:
                    self.invoke("--profile", "release", flag, str(path))
                self.assertEqual(error.exception.code, 2)
                self.assertIn("requires explicit --binary and --bundle", stderr.getvalue())

    def test_release_cannot_claim_builder_evidence_for_an_existing_app(self):
        self.invoke()
        self.write_manifest()
        with contextlib.redirect_stderr(io.StringIO()) as stderr:
            with self.assertRaises(SystemExit) as error:
                self.invoke("--profile", "release", "--binary", str(self.binary),
                            "--bundle", str(self.bundle), "--verify-only")
        self.assertEqual(error.exception.code, 2)
        self.assertIn("cannot be used with --verify-only", stderr.getvalue())
        self.verify.assert_called_once()


if __name__ == "__main__":
    unittest.main()
