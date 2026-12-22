"""Exercise the macOS package CLI with synthetic builder and runtime inputs."""

import contextlib
import hashlib
import io
import json
from pathlib import Path
import plistlib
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
        self.bundle_bytes = b'const p = "tsx-root-mixed-ui-v1"; /* synthetic Settings script */'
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
        self.verify_package = package.verify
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

    def valid_screens_bundle(self):
        parts = [b'const p = "tsx-root-mixed-screens-v1"; MixedRoot({']
        bindings = []
        markers = []
        for prop, marker in package.REQUIRED_SCREENS_RENDERERS:
            bindings.append(f"{prop}: fn".encode("utf-8"))
            markers.append(f'"{marker}"'.encode("utf-8"))
        parts.append(b", ".join(bindings) + b"}); [" + b", ".join(markers) + b"];")
        return b" ".join(parts)

    def test_release_tiers_use_distinct_identities_and_default_outputs(self):
        self.write_screens_manifest()
        self.assert_release_rejected("Settings-only")
        self.write_manifest()
        self.release()
        screens_bundle = self.valid_screens_bundle()
        screens_binary = b"synthetic executable: " + screens_bundle
        self.bundle.write_bytes(screens_bundle)
        self.binary.write_bytes(screens_binary)
        self.write_screens_manifest(
            bundle_sha256=hashlib.sha256(screens_bundle).hexdigest(),
            binary_sha256=hashlib.sha256(screens_binary).hexdigest(),
        )
        self.release("--screens")
        self.assertEqual((self.output / "Contents/MacOS/patina").read_bytes(), self.binary_bytes)
        screens = self.output.with_name("Patina Screens Pilot.app")
        self.assertEqual((screens / "Contents/MacOS/patina").read_bytes(), screens_binary)
        self.assertEqual(self.verify.call_count, 2)
        for app, suffix, title, check in (
            (self.output, "settings-pilot", "Patina Settings Pilot", self.verify.call_args_list[0]),
            (screens, "screens-pilot", "Patina Screens Pilot", self.verify.call_args_list[1]),
        ):
            with self.subTest(app=app):
                info = plistlib.loads((app / "Contents/Info.plist").read_bytes())
                self.assertEqual(info["CFBundleIdentifier"], f"test.synthetic.settings.{suffix}")
                self.assertEqual(info["CFBundleName"], title)
                self.assertEqual(info["CFBundleDisplayName"], title)
                self.assertEqual(check.args[3]["CFBundleIdentifier"], info["CFBundleIdentifier"])

    def test_verify_requires_matching_bundle_and_signature_identity_without_entitlements(self):
        identifier = "test.synthetic.settings.screens-pilot"
        other_identifier = "test.synthetic.settings.settings-pilot"
        contents = self.output / "Contents"
        resources = contents / "Resources"
        notices = resources / "notices/mpv-runtime"
        exe = contents / "MacOS" / package.EXE
        library = contents / "Frameworks" / package.LIBRARY
        for directory in (notices, exe.parent, library.parent):
            directory.mkdir(parents=True)
        exe.write_bytes(self.binary_bytes)
        exe.chmod(0o755)
        library.write_bytes(b"synthetic library")
        (resources / package.ICON).write_bytes(b"icns")
        for name in ("NOTICE.txt", "SOURCE.txt", "components.json", "sources.lock.json",
                     "licenses", "build-config"):
            (self.runtime / name).write_bytes(b"synthetic notice")
            (notices / name).write_bytes(b"synthetic notice")
        self.macho.side_effect = lambda path: (
            "13.0", ["@loader_path" if path == library else "@executable_path/../Frameworks"],
        )

        def command(*args, stdout_only=False):
            if args[:3] == ("codesign", "--display", "--verbose=4"):
                return f"Signature=adhoc\nIdentifier={signed_id}\n"
            if args[:3] == ("codesign", "--display", "--entitlements"):
                self.assertTrue(stdout_only)
                return entitlements
            return ""

        self.bundle_macos.side_effect = command
        expected = {"CFBundleIdentifier": identifier}
        for plist_id, signed_id, entitlements, error in (
            (identifier, identifier, "", None),
            (other_identifier, identifier, "", "identity"),
            (identifier, other_identifier, "", "ad hoc signature"),
            (identifier, identifier, plistlib.dumps({
                "application-identifier": other_identifier,
            }).decode(), "entitlements"),
        ):
            with self.subTest(plist_id=plist_id, signed_id=signed_id, entitlements=entitlements):
                (contents / "Info.plist").write_bytes(plistlib.dumps({
                    "CFBundleIdentifier": plist_id, "LSMinimumSystemVersion": "13.0",
                }))
                if error:
                    with self.assertRaisesRegex(ValueError, error):
                        self.verify_package(self.output, self.bundle, self.runtime, expected, (13, 0))
                else:
                    self.verify_package(self.output, self.bundle, self.runtime, expected, (13, 0))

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

    def test_screens_release_rejects_omitted_nullish_profile_drift_or_stale_slots(self):
        base = self.valid_screens_bundle()
        for prop, marker in package.REQUIRED_SCREENS_RENDERERS:
            for mutated in (
                base.replace(f"{prop}: fn".encode("utf-8"), b"unused: fn"),
                base.replace(f"{prop}: fn".encode("utf-8"), f"{prop}: undefined".encode("utf-8")),
                base.replace(f"{prop}: fn".encode("utf-8"), f"{prop}: (void 0)".encode("utf-8")),
                base.replace(marker.encode("utf-8"), b""),
            ):
                with self.subTest(prop=prop, mutated=mutated[:60]):
                    binary = b"synthetic executable: " + mutated
                    self.bundle.write_bytes(mutated)
                    self.binary.write_bytes(binary)
                    self.write_screens_manifest(
                        bundle_sha256=hashlib.sha256(mutated).hexdigest(),
                        binary_sha256=hashlib.sha256(binary).hexdigest(),
                    )
                    self.assert_release_rejected(prop, "--screens")
        for drifted in (
            base.replace(b"tsx-root-mixed-screens-v1", b"unmarked"),
            base + b' "tsx-root-mixed-ui-v1";',
        ):
            with self.subTest(drifted=drifted[:60]):
                binary = b"synthetic executable: " + drifted
                self.bundle.write_bytes(drifted)
                self.binary.write_bytes(binary)
                self.write_screens_manifest(
                    bundle_sha256=hashlib.sha256(drifted).hexdigest(),
                    binary_sha256=hashlib.sha256(binary).hexdigest(),
                )
                self.assert_release_rejected("profile", "--screens")
        for stale in package.STALE_LIBRARY_SLOT_PROPS:
            with self.subTest(stale=stale):
                mutated = base + f" get {stale}(){{}}".encode("utf-8")
                binary = b"synthetic executable: " + mutated
                self.bundle.write_bytes(mutated)
                self.binary.write_bytes(binary)
                self.write_screens_manifest(
                    bundle_sha256=hashlib.sha256(mutated).hexdigest(),
                    binary_sha256=hashlib.sha256(binary).hexdigest(),
                )
                self.assert_release_rejected("stale Library slot prop", "--screens")

    def test_settings_release_rejects_leaked_library_or_screens_renderer_before_archiving(self):
        for suffix, expected in (
            (b' renderBackup; "tsx-backup";', "must not contain Library renderer"),
            (b' renderPlayerStatus: fn; "tsx-player-status";', "must not contain screens renderer"),
        ):
            with self.subTest(suffix=suffix):
                leaked = self.bundle_bytes + suffix
                binary = b"synthetic executable: " + leaked
                self.bundle.write_bytes(leaked)
                self.binary.write_bytes(binary)
                self.write_manifest(
                    bundle_sha256=hashlib.sha256(leaked).hexdigest(),
                    binary_sha256=hashlib.sha256(binary).hexdigest(),
                )
                self.assert_release_rejected(expected)


if __name__ == "__main__":
    unittest.main()
