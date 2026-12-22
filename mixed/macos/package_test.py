"""Exercise the macOS package CLI with synthetic builder and runtime inputs."""

import contextlib
import hashlib
import io
import json
import os
from pathlib import Path
import platform
import plistlib
import stat
import subprocess
import tempfile
import unittest
from unittest import mock
import zipfile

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
            "name": "Patina",
            "id": "test.synthetic.settings",
            "version": "1.0",
            "icon": {"macos": "fixture.png"},
            "macos": {
                "infoPlist": {
                    "NSLocalNetworkUsageDescription": "Synthetic local network usage.",
                    "NSBonjourServices": ["_googlecast._tcp", "_patina-sync._udp"],
                    "NSAppTransportSecurity": {"NSAllowsLocalNetworking": True},
                }
            },
        }))

        self.output = self.root / "target/mixed-macos" / f"{package.TITLE}.app"
        self.patch(package, ROOT=self.root, RUNTIME_PIN=pin, APP_SOURCE=app_source, NOTICES={})
        self.patch(package.platform, system=mock.Mock(return_value="Darwin"))
        self.macho = mock.Mock(return_value=("13.0", []))
        self.bundle_macos = mock.Mock()
        self.verify = mock.Mock()
        self.verify_package = package.verify
        self.run_command = package.run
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

        def verify_staged(staged, bundle, *_, **__):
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

    def write_valid_screens_inputs(self):
        bundle = self.valid_screens_bundle()
        binary = b"synthetic executable: " + bundle
        self.bundle.write_bytes(bundle)
        self.binary.write_bytes(binary)
        self.write_screens_manifest(
            bundle_sha256=hashlib.sha256(bundle).hexdigest(),
            binary_sha256=hashlib.sha256(binary).hexdigest(),
        )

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

    def test_real_app_metadata_is_propagated_and_rollback_constraints_enforced(self):
        real_config = json.loads(
            (Path(__file__).resolve().parents[2] / "crates/iptv-app/nsh.json").read_text(encoding="utf-8")
        )
        (self.root / "source/nsh.json").write_text(json.dumps(real_config), encoding="utf-8")
        self.write_valid_screens_inputs()
        self.release("--screens")

        screens = self.output.with_name("Patina Screens Pilot.app")
        info = plistlib.loads((screens / "Contents/Info.plist").read_bytes())
        self.assertEqual(info["CFBundleIdentifier"], f"{real_config['id']}.screens-pilot")
        self.assertNotEqual(info["CFBundleIdentifier"], real_config["id"])
        self.assertEqual(info["CFBundleShortVersionString"], real_config["version"])
        self.assertEqual(
            info["NSLocalNetworkUsageDescription"],
            real_config["macos"]["infoPlist"]["NSLocalNetworkUsageDescription"],
        )
        self.assertEqual(
            info["NSBonjourServices"],
            real_config["macos"]["infoPlist"]["NSBonjourServices"],
        )
        self.assertEqual(
            info["NSAppTransportSecurity"],
            real_config["macos"]["infoPlist"]["NSAppTransportSecurity"],
        )
        for forbidden in package.FORBIDDEN_PLIST_KEYS:
            self.assertNotIn(forbidden, info)

    def test_verify_rejects_shipping_collision_and_sparkle_public_key(self):
        contents = self.output / "Contents"
        contents.mkdir(parents=True)
        (contents / "Info.plist").write_bytes(plistlib.dumps({
            "CFBundleIdentifier": "test.synthetic.settings",
            "LSMinimumSystemVersion": "13.0",
        }))
        with self.assertRaisesRegex(ValueError, "identity"):
            self.verify_package(
                self.output,
                self.bundle,
                self.runtime,
                {"CFBundleIdentifier": "test.synthetic.settings"},
                (13, 0),
                shipping_id="test.synthetic.settings",
            )
        (contents / "Info.plist").write_bytes(plistlib.dumps({
            "CFBundleIdentifier": "test.synthetic.settings.screens-pilot",
            "SUPublicEDKey": "synthetic-key",
            "LSMinimumSystemVersion": "13.0",
        }))
        with self.assertRaisesRegex(ValueError, "identity"):
            self.verify_package(
                self.output,
                self.bundle,
                self.runtime,
                {"CFBundleIdentifier": "test.synthetic.settings.screens-pilot"},
                (13, 0),
            )
        shipping_named = self.output.with_name("Patina.app")
        shipping_named.mkdir()
        with self.assertRaisesRegex(ValueError, "collide"):
            self.verify_package(
                shipping_named,
                self.bundle,
                self.runtime,
                {"CFBundleIdentifier": "test.synthetic.settings.screens-pilot"},
                (13, 0),
                shipping_app_name="Patina.app",
            )

    def test_archive_requires_release_and_verifies_isolated_extract_and_rollback(self):
        archive = self.root / "target/mixed-macos/Patina-mixed-screens-release-macos-arm64.zip"
        with contextlib.redirect_stderr(io.StringIO()) as stderr:
            with self.assertRaises(SystemExit) as error:
                self.invoke("--archive", str(archive))
        self.assertEqual(error.exception.code, 2)
        self.assertIn("--archive requires --profile release", stderr.getvalue())

        self.write_valid_screens_inputs()
        corrupt_archive = False

        def fake_run(*args, **_):
            if args[:6] == ("ditto", "-c", "-k", "--norsrc", "--noextattr", "--keepParent"):
                src_app, dst_zip = Path(args[6]), Path(args[7])
                with zipfile.ZipFile(dst_zip, "w") as zf:
                    for file in sorted(src_app.rglob("*")):
                        if file.is_file():
                            relative = file.relative_to(src_app)
                            name = f"{src_app.name}/{relative}"
                            if corrupt_archive and relative == Path("Contents/MacOS") / package.EXE:
                                zf.writestr(name, file.read_bytes() + b" altered executable")
                            else:
                                zf.write(file, arcname=name)
            elif args[:3] == ("ditto", "-x", "-k"):
                src_zip, dst_dir = Path(args[3]), Path(args[4])
                with zipfile.ZipFile(src_zip, "r") as zf:
                    zf.extractall(dst_dir)
            return ""

        self.bundle_macos.side_effect = fake_run
        stdout = io.StringIO()
        with mock.patch(
            "sys.argv",
            [
                "package.py",
                "--runtime", str(self.runtime),
                "--profile", "release",
                "--screens",
                "--binary", str(self.binary),
                "--bundle", str(self.bundle),
                "--archive", str(archive),
            ],
        ):
            with contextlib.redirect_stdout(stdout):
                package.main()

        output_text = stdout.getvalue()
        self.assertTrue(archive.is_file())
        self.assertEqual(self.verify.call_count, 2)
        self.assertIn("VERIFIED_PROFILE=release", output_text)
        self.assertIn("VERIFIED_ENTRY=mixed/Lab.tsx", output_text)
        self.assertIn("VERIFIED_BUNDLE_ID=test.synthetic.settings.screens-pilot", output_text)
        self.assertIn(f"ARCHIVE_PATH={archive}", output_text)
        self.assertIn("INSTALL_EXTRACT_VERIFIED=true", output_text)
        self.assertIn("ROLLBACK_ISOLATION_VERIFIED=true", output_text)

        # A different executable can still contain the same embedded script.
        # The extracted bytes must match the already signed staged executable.
        corrupt_archive = True
        tampered = archive.with_name("tampered.zip")
        tampered_out = archive.with_name("Tampered.app")
        staged_app = archive.parent / f"{package.SCREENS_TITLE}.app"
        with self.assertRaisesRegex(ValueError, "executable differs from staged"):
            package.archive_and_verify_install(
                staged_app, tampered_out, tampered, self.bundle, self.runtime, {}, (13, 0),
                shipping_id="test.synthetic.settings", shipping_app_name="Patina.app",
            )
        self.assertFalse(tampered.exists())
        self.assertFalse(tampered_out.exists())

    def test_archive_inside_output_is_rejected_before_staging(self):
        with contextlib.redirect_stderr(io.StringIO()) as stderr:
            with self.assertRaises(SystemExit):
                self.release("--output", str(self.output), "--archive", str(self.output / "release.zip"))
        self.assertIn("must not overlap", stderr.getvalue())
        self.bundle_macos.assert_not_called()
        self.assertFalse(self.output.exists())

    def test_output_inside_archive_is_rejected_before_staging(self):
        archive = self.root / "target/mixed-macos/release.zip"
        with contextlib.redirect_stderr(io.StringIO()) as stderr:
            with self.assertRaises(SystemExit) as error:
                self.release("--output", str(archive / "Patina Screens Pilot.app"), "--archive", str(archive))
        self.assertEqual(error.exception.code, 2)
        self.assertIn("must not overlap", stderr.getvalue())
        self.bundle_macos.assert_not_called()
        self.assertFalse(archive.exists())

    def test_case_insensitive_shipping_app_name_collision_rejected(self):
        colliding = self.root / "target/mixed-macos/patina.app"
        with contextlib.redirect_stderr(io.StringIO()) as stderr:
            with self.assertRaises(SystemExit) as error:
                self.release("--output", str(colliding))
        self.assertEqual(error.exception.code, 2)
        self.assertIn("Patina.app", stderr.getvalue())
        self.bundle_macos.assert_not_called()

    def test_failed_archive_publish_cleans_up_output(self):
        self.write_valid_screens_inputs()
        archive = self.root / "target/mixed-macos/release.zip"

        def fake_run(*args, **_):
            if args[:6] == ("ditto", "-c", "-k", "--norsrc", "--noextattr", "--keepParent"):
                src_app, dst_zip = Path(args[6]), Path(args[7])
                with zipfile.ZipFile(dst_zip, "w") as zf:
                    for file in sorted(src_app.rglob("*")):
                        if file.is_file():
                            zf.write(file, arcname=f"{src_app.name}/{file.relative_to(src_app)}")
            elif args[:3] == ("ditto", "-x", "-k"):
                src_zip, dst_dir = Path(args[3]), Path(args[4])
                with zipfile.ZipFile(src_zip, "r") as zf:
                    zf.extractall(dst_dir)
            return ""

        self.bundle_macos.side_effect = fake_run
        real_rename = Path.rename

        def fail_archive_rename(path_self, target):
            if target == archive:
                raise OSError("simulated archive rename failure")
            return real_rename(path_self, target)

        with mock.patch.object(Path, "rename", fail_archive_rename):
            with self.assertRaisesRegex(OSError, "simulated archive rename failure"):
                self.release("--screens", "--output", str(self.output), "--archive", str(archive))
        self.assertFalse(self.output.exists())
        self.assertFalse(archive.exists())

    def test_verify_archive_members_allows_in_app_symlinks_and_rejects_bad_entries(self):
        good_zip = self.root / "good-in-app-symlink.zip"
        with zipfile.ZipFile(good_zip, "w") as zf:
            zf.writestr("Patina Screens Pilot.app/Contents/Frameworks/libmpv.2.dylib", "dylib")
            link = zipfile.ZipInfo("Patina Screens Pilot.app/Contents/Frameworks/libmpv.dylib")
            link.external_attr = (stat.S_IFLNK | 0o777) << 16
            zf.writestr(link, "libmpv.2.dylib")
        package.verify_archive_members(good_zip, "Patina Screens Pilot.app")

        for bad_name in (
            "../escape.txt",
            "/abs/path.txt",
            "Patina.app/Contents/Info.plist",
            "__MACOSX/Patina Screens Pilot.app/._Info.plist",
        ):
            with self.subTest(bad_name=bad_name):
                bad_zip = self.root / f"bad-{abs(hash(bad_name))}.zip"
                with zipfile.ZipFile(bad_zip, "w") as zf:
                    zf.writestr(bad_name, "bad")
                with self.assertRaisesRegex(ValueError, "Unexpected archive entry"):
                    package.verify_archive_members(bad_zip, "Patina Screens Pilot.app")

        appledouble_zip = self.root / "bad-appledouble.zip"
        with zipfile.ZipFile(appledouble_zip, "w") as zf:
            zf.writestr("Patina Screens Pilot.app/Contents/._Info.plist", "ad")
        with self.assertRaisesRegex(ValueError, "AppleDouble"):
            package.verify_archive_members(appledouble_zip, "Patina Screens Pilot.app")

        symlink_zip = self.root / "bad-symlink.zip"
        with zipfile.ZipFile(symlink_zip, "w") as zf:
            info = zipfile.ZipInfo("Patina Screens Pilot.app/Contents/escape")
            info.external_attr = (stat.S_IFLNK | 0o777) << 16
            zf.writestr(info, "../../../Patina.app/Contents/Info.plist")
        with self.assertRaisesRegex(ValueError, "Archive symlink escapes"):
            package.verify_archive_members(symlink_zip, "Patina Screens Pilot.app")

        corrupt_zip = self.root / "corrupt.zip"
        corrupt_zip.write_bytes(b"not a zip")
        with self.assertRaisesRegex(ValueError, "Invalid archive"):
            package.verify_archive_members(corrupt_zip, "Patina Screens Pilot.app")

    def test_app_info_plist_rejects_non_serializable_values_and_silent_run_includes_exit_code(self):
        with self.assertRaisesRegex(ValueError, "Invalid macos.infoPlist"):
            package.app_info_plist({"macos": {"infoPlist": {"NullKey": None}}})

        fake_proc = subprocess.CompletedProcess(["ditto"], 1, stdout="", stderr="")
        with mock.patch.object(subprocess, "run", return_value=fake_proc):
            with self.assertRaisesRegex(ValueError, "exit 1"):
                self.run_command("ditto")

    @unittest.skipUnless(platform.system() == "Darwin", "requires macOS ditto and xattr")
    def test_real_macos_ditto_strips_xattrs_and_preserves_in_app_symlinks(self):
        app = self.root / "Patina Screens Pilot.app"
        (app / "Contents/Frameworks").mkdir(parents=True)
        info = app / "Contents/Info.plist"
        info.write_text("plist", encoding="utf-8")
        lib = app / "Contents/Frameworks/libmpv.2.dylib"
        lib.write_text("dylib", encoding="utf-8")
        os.symlink("libmpv.2.dylib", app / "Contents/Frameworks/libmpv.dylib")
        subprocess.run(
            ["xattr", "-w", "com.apple.FinderInfo", "00000000000000000000000000000000", str(info)],
            check=True,
        )
        subprocess.run(["xattr", "-w", "com.example.meta", "hello", str(lib)], check=True)

        archive = self.root / "real-ditto.zip"
        self.run_command("ditto", "-c", "-k", "--norsrc", "--noextattr", "--keepParent", app, archive)
        package.verify_archive_members(archive, app.name)

        extract_root = self.root / "extracted"
        extract_root.mkdir()
        self.run_command("ditto", "-x", "-k", archive, extract_root)
        extracted_link = extract_root / app.name / "Contents/Frameworks/libmpv.dylib"
        self.assertTrue(extracted_link.is_symlink())
        self.assertEqual(os.readlink(extracted_link), "libmpv.2.dylib")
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
