#!/usr/bin/env python3
"""Exercise Linux release selection without Cargo, NSH builds or package installs."""
import importlib.util
import json
import os
import shutil
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("linux_release_host", ROOT / "tools/ci/linux-release-host.py")
HOST = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(HOST)


def screens_bundle():
    from mixed.desktop_artifact import REQUIRED_SCREENS_RENDERERS, SCREENS_PROFILE
    bindings = ",".join(f'{name}: () => "{marker}"' for name, marker in REQUIRED_SCREENS_RENDERERS)
    return f'const profile="{SCREENS_PROFILE}", renderers={{{bindings}}};'.encode()


class ReleaseHost(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        self.native = self.root / "Patina"
        (self.native / "nsh").mkdir(parents=True)
        manifest = json.loads((ROOT / "crates/iptv-app/nsh.json").read_text())
        self.version = manifest["version"]
        (self.native / "nsh/app.json").write_text(json.dumps({
            key: manifest[key] for key in ("name", "id", "appearance", "schemes", "version", "window")
        }))
        self.exe = self.native / "Patina"
        self.exe.write_bytes(b"\x7fELF native synthetic")
        self.exe.chmod(0o755)
        self.evidence = self.root / "release-host"

    def test_selection_is_explicit_and_rejects_ambient_embedding(self):
        for mode in ("previous-tsx", "mixed-screens"):
            self.assertEqual(HOST.validate_mode(mode, {}), mode)
            self.assertEqual(HOST.validate_mode(mode, {"VERSION": self.version}), mode)
            with self.assertRaises(ValueError):
                HOST.validate_mode(mode, {"VERSION": "wrong"})
        for mode in ("", "rust", "mixed-ui", "mixed-pilot", "true", "typo"):
            with self.subTest(mode=mode), self.assertRaises(ValueError):
                HOST.validate_mode(mode, {})
        for key in ("PATINA_COMPILED_UI", "PATINA_LINUX_RELEASE_HOST", "PATINA_MACOS_RELEASE_HOST",
                    "PATINA_ANDROID_MIXED_UI"):
            with self.subTest(key=key), self.assertRaises(ValueError):
                HOST.validate_mode("previous-tsx", {key: "1"})
            with self.assertRaises(ValueError):
                HOST.validate_mode("mixed-screens", {key: "1"})

    def test_scaffold_requires_unembedded_runner_and_no_sidecar(self):
        self.fake_candidate()
        for marker in (HOST.SCREENS_MARKER, HOST.SETTINGS_MARKER, HOST.RELEASE_MARKER):
            self.exe.write_bytes(b"\x7fELF " + marker)
            with self.subTest(marker=marker), self.assertRaisesRegex(ValueError, "scaffold"):
                HOST.install_candidate(self.native, self.exe.name, self.evidence)
        self.exe.write_bytes(b"\x7fELF native synthetic")
        (self.native / "nsh/bundle.nshc").write_bytes(b"unexpected bytecode")
        with self.assertRaisesRegex(ValueError, "bytecode"):
            HOST.install_candidate(self.native, self.exe.name, self.evidence)

    def test_candidate_build_is_release_bin_and_only_screens_feature(self):
        stage = self.root / "build"
        stage.mkdir()
        commands, env = HOST.build_commands("/mock/nsh", "/mock/cargo", stage, self.root / "cargo", {})
        self.assertEqual(commands[0], ["/mock/nsh", "check", "mixed/Lab.tsx"])
        self.assertEqual(commands[1], ["/mock/nsh", "build", "mixed/Lab.tsx", "-o", str(stage)])
        self.assertEqual(commands[2], ["/mock/cargo", "build", "--locked", "-p", "iptv-app", "--bin", "iptv-app", "--features", "mixed-screens", "--release", "--message-format=json-render-diagnostics"])
        self.assertEqual(env["PATINA_COMPILED_UI"], str(stage / "bundle.js"))
        self.assertEqual(env["PATINA_LINUX_RELEASE_HOST"], "1")
        self.assertEqual(env["CARGO_TARGET_DIR"], str(self.root / "cargo"))

    def test_matching_image_with_missing_renderer_is_rejected(self):
        from mixed.desktop_artifact import REQUIRED_SCREENS_RENDERERS
        for prop, _ in REQUIRED_SCREENS_RENDERERS:
            with self.subTest(omitted_renderer=prop):
                bundle = screens_bundle().replace(prop.encode(), b"missing")
                self.exe.write_bytes(b"\x7fELF " + HOST.RELEASE_MARKER + b" " + bundle)
                with self.assertRaisesRegex(ValueError, prop):
                    HOST.verify_image(self.exe, bundle)

    def fake_candidate(self):
        bundle = screens_bundle()
        payload = b"\x7fELF " + HOST.RELEASE_MARKER + b" " + bundle
        self.evidence.mkdir()
        (self.evidence / "bundle.js").write_bytes(bundle)
        candidate = self.evidence / self.exe.name
        candidate.write_bytes(payload)
        candidate.chmod(0o755)
        (self.evidence / "artifact.json").write_text(json.dumps({
            "profile": "release", "debug_assertions": False, "opt_level": "3",
            "entry": "mixed/Lab.tsx", "features": ["mixed-screens"],
            "binary": self.exe.name, "binary_sha256": HOST.sha256_file(candidate),
            "bundle_sha256": HOST.sha256_file(self.evidence / "bundle.js"),
        }))
        return candidate

    def test_candidate_install_and_package_verification_reject_tampering(self):
        candidate = self.fake_candidate()
        HOST.install_candidate(self.native, self.exe.name, self.evidence)
        HOST.verify(self.native, "mixed-screens", self.evidence)
        with self.assertRaises(ValueError):
            HOST.verify(self.native, "previous-tsx", self.evidence)
        self.exe.write_bytes(b"\x7fELF " + HOST.RELEASE_MARKER + b" " + HOST.SCREENS_MARKER)
        with self.assertRaises(ValueError):
            HOST.verify(self.native, "mixed-screens", self.evidence)
        self.exe.write_bytes(candidate.read_bytes())
        (self.evidence / "bundle.js").write_bytes(b"forged bundle")
        with self.assertRaises(ValueError):
            HOST.verify(self.native, "mixed-screens", self.evidence)

    def test_candidate_install_rejects_unverified_or_fixture_build(self):
        candidate = self.fake_candidate()
        manifest_path = self.evidence / "artifact.json"
        manifest = json.loads(manifest_path.read_text())
        for bad in ({"features": ["mixed-screens", "test-support"]},
                    {"entry": "mixed/App.tsx"}, {"profile": "debug"},
                    {"binary_sha256": "wrong"}):
            manifest_path.write_text(json.dumps(dict(manifest, **bad)))
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                HOST.install_candidate(self.native, self.exe.name, self.evidence)
        manifest_path.write_text(json.dumps(manifest))
        candidate.write_bytes(b"\x7fELF " + HOST.SCREENS_MARKER)
        with self.assertRaises(ValueError):
            HOST.install_candidate(self.native, self.exe.name, self.evidence)
        self.assertEqual(self.exe.read_bytes(), b"\x7fELF native synthetic")

    def test_candidate_requires_packaged_host_marker_even_with_valid_build_hash(self):
        candidate = self.fake_candidate()
        bundle = (self.evidence / "bundle.js").read_bytes()
        manifest_path = self.evidence / "artifact.json"
        manifest = json.loads(manifest_path.read_text())
        for payload in (b"\x7fELF " + bundle,
                        b"\x7fELF " + HOST.RELEASE_MARKER + bundle + HOST.SETTINGS_MARKER):
            candidate.write_bytes(payload)
            manifest["binary_sha256"] = HOST.sha256_file(candidate)
            manifest_path.write_text(json.dumps(manifest))
            with self.assertRaises(ValueError):
                HOST.install_candidate(self.native, self.exe.name, self.evidence)
        self.assertEqual(self.exe.read_bytes(), b"\x7fELF native synthetic")

    def test_extracted_package_must_match_post_rpath_reference(self):
        self.fake_candidate()
        HOST.install_candidate(self.native, self.exe.name, self.evidence)
        extracted = self.root / "extracted"
        shutil.copytree(self.native, extracted)
        HOST.verify(extracted, "mixed-screens", self.evidence, self.native)
        binary = extracted / self.exe.name
        binary.write_bytes(binary.read_bytes() + b"other executable bytes")
        # The bundle alone is still present, but the actual packaged bytes differ.
        HOST.verify(extracted, "mixed-screens", self.evidence)
        with self.assertRaises(ValueError):
            HOST.verify(extracted, "mixed-screens", self.evidence, self.native)

    def test_unexpected_package_option_is_rejected_before_replacing_native(self):
        self.fake_candidate()
        path = self.native / "nsh/app.json"
        original = json.loads(path.read_text())
        for option, value in (("dataDir", "synthetic-other-profile"), ("links", [{"host": "example.com", "paths": ["/*"]}])):
            info = dict(original, **{option: value})
            path.write_text(json.dumps(info))
            with self.subTest(option=option), self.assertRaises(ValueError):
                HOST.install_candidate(self.native, self.exe.name, self.evidence)
        self.assertEqual(self.exe.read_bytes(), b"\x7fELF native synthetic")

    def test_window_default_size_mismatch_or_missing_is_rejected(self):
        self.fake_candidate()
        path = self.native / "nsh/app.json"
        original = json.loads(path.read_text())
        for bad_window in (None, {}, {"defaultSize": {"width": 960, "height": 540}}):
            info = dict(original)
            if bad_window is None:
                info.pop("window", None)
            else:
                info["window"] = bad_window
            path.write_text(json.dumps(info))
            with self.subTest(bad_window=bad_window), self.assertRaisesRegex(ValueError, "window"):
                HOST.install_candidate(self.native, self.exe.name, self.evidence)
        self.assertEqual(self.exe.read_bytes(), b"\x7fELF native synthetic")

    def test_workflows_default_to_screens_with_manual_tsx_rollback(self):
        workflows = ROOT / ".github/workflows"
        candidate = (workflows / "unsigned-candidate.yml").read_text()
        self.assertEqual(candidate.count("previous_tsx:\n        type: boolean\n        default: false"), 2)
        selection = "${{ inputs.previous_tsx && 'previous-tsx' || 'mixed-screens' }}"
        for platform in ("LINUX", "WINDOWS", "MACOS", "IOS", "ANDROID"):
            self.assertIn(f"PATINA_{platform}_RENDERER: {selection}", candidate)
        release = (workflows / "release.yml").read_text()
        self.assertIn("previous_tsx: ${{ github.event_name == 'workflow_dispatch' && inputs.previous_tsx }}", release)
        self.assertIn("if: inputs.previous_tsx && (inputs.promote_tag != '' || inputs.validation_run != '')", release)
        for platform in ("WINDOWS", "MACOS", "IOS", "ANDROID"):
            self.assertIn(f"PATINA_{platform}_RENDERER: {selection}", release)
        check = (workflows / "package-check.yml").read_text()
        reusable, manual = check.split("  workflow_dispatch:", 1)
        self.assertNotIn("linux_screens", reusable)
        self.assertIn("linux_screens:", manual)
        self.assertIn("type: boolean\n        default: true", manual.split("linux_screens:", 1)[1])
        self.assertIn(
            "PATINA_LINUX_RENDERER: ${{ github.event_name == 'workflow_dispatch' && "
            "toJSON(inputs.linux_screens) == 'false' && 'previous-tsx' || 'mixed-screens' }}",
            check,
        )
        notice = (ROOT / "tools/ci/notices.sh").read_text()
        self.assertIn("--features iptv-app/mixed-screens", notice)
        audit = (ROOT / "tools/ci/audit-runners.sh").read_text()
        self.assertIn("--features mixed-screens --target x86_64-unknown-linux-gnu", audit)
        build = (ROOT / "crates/iptv-app/build.rs").read_text()
        self.assertIn('cargo:rustc-check-cfg=cfg(patina_linux_release_host)', build)
        self.assertIn('CARGO_FEATURE_MIXED_SCREENS', build)
        self.assertIn('CARGO_FEATURE_TEST_SUPPORT', build)
        main = (ROOT / "crates/iptv-app/src/main.rs").read_text()
        self.assertIn('patina-linux-release-host-v1', main)
        self.assertIn('platform::Limits::standalone()', main)
        self.assertIn('login_item: true', main)
        self.assertIn('.with_app_id(Some(&options.app_id))', main)
        self.assertIn('.with_url_schemes(options.schemes.iter().map(String::as_str))', main)
        self.assertIn('.with_main_window(Some(&window_json))', main)
        self.assertIn('"defaultSize"', main)

    def test_notices_pass_exact_feature_and_audit_arguments(self):
        # Run the real shell entry against synthetic commands. On macOS,
        # /bin/bash is 3.2, whose nounset rejects empty array expansion.
        ci = self.root / "tools/ci"
        ci.mkdir(parents=True)
        shutil.copyfile(ROOT / "tools/ci/notices.sh", ci / "notices.sh")
        (ci / "component-inventory.py").write_text("import sys\nsys.stdin.read()\nprint('{}')\n")
        (ci / "crypto-native-notices.py").write_text("pass\n")
        (ci / "audit-runners.sh").write_text('printf "%s\\n" "$@" > audit-args.txt\n')
        for name in ("LICENSE", "crates/iptv-app/fonts/OFL.txt", "crates/iptv-cast/NOTICE-pyatv.md",
                     "vendor/nsh-tv/LICENSE", "vendor/nsh-tv/README.md", "vendor/meow-dns/LICENSE"):
            path = self.root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text("synthetic\n")
        runner = "crates/iptv-app/.nsh/rust-describe"
        (self.root / runner).mkdir(parents=True)
        (self.root / runner / "Cargo.toml").touch()
        bin_dir = self.root / "bin"
        bin_dir.mkdir()
        cargo = bin_dir / "cargo"
        cargo.write_text(
            "#!/usr/bin/env python3\nimport json, sys\n"
            "with open('cargo-args.jsonl', 'a') as log:\n"
            "    log.write(json.dumps(sys.argv[1:]) + '\\n')\n"
            "print('{}')\n"
        )
        cargo.chmod(0o755)
        env = dict(os.environ, PATH=f"{bin_dir}{os.pathsep}{os.environ['PATH']}")
        android = "mixed/android/screens/.nsh/rust-describe"
        (self.root / android).mkdir(parents=True)
        (self.root / android / "Cargo.toml").touch()
        native = runner
        screens_flags = ["--features", "iptv-app/mixed-screens"]
        for profile, renderer, runner, flags, audit in (
            ([], None, native, [], []),
            (["--linux-mixed-screens"], None, native, screens_flags, ["--linux-mixed-screens"]),
            (["--android"], None, android, screens_flags, ["--android-mixed-screens"]),
            (["--android"], "previous-tsx", android, screens_flags, ["--android-mixed-screens"]),
        ):
            env.pop("PATINA_ANDROID_RENDERER", None)
            if renderer:
                env["PATINA_ANDROID_RENDERER"] = renderer
            with self.subTest(profile=profile):
                log = self.root / "cargo-args.jsonl"
                log.unlink(missing_ok=True)
                result = subprocess.run(
                    ["/bin/bash", str(ci / "notices.sh"), *profile],
                    env=env, capture_output=True, text=True, timeout=30,
                )
                self.assertEqual(result.returncode, 0, result.stderr)
                calls = [json.loads(line) for line in log.read_text().splitlines()]
                self.assertEqual(calls, [
                    ["about", "generate", "--fail", "--locked", "--config", "about.toml",
                     "tools/ci/notices.hbs", *flags],
                    ["metadata", "--locked", "--format-version", "1", *flags],
                    ["about", "generate", "--fail", "--locked", "--config", "about.toml",
                     "--manifest-path", f"{runner}/Cargo.toml", "tools/ci/notices.hbs"],
                    ["metadata", "--locked", "--manifest-path", f"{runner}/Cargo.toml", "--format-version", "1"],
                ])
                self.assertEqual((self.root / "audit-args.txt").read_text().splitlines(), [runner, *audit])

    def test_candidate_preflight_rejects_dirty_or_unpinned_nsh(self):
        revision = (ROOT / "nsh.rev").read_text().strip()
        with mock.patch.object(HOST.platform, "system", return_value="Linux"), \
             mock.patch.object(HOST.platform, "machine", return_value="x86_64"):
            for values in (["wrong-revision"], [revision, " M tracked.rs"], [revision, "", "nsh 0.9.0 (abcdef0)"]):
                with mock.patch.object(HOST.subprocess, "check_output", side_effect=values):
                    with self.assertRaises(ValueError):
                        HOST.validate_candidate_host("/mock/nsh")
            with mock.patch.object(HOST.subprocess, "check_output", side_effect=[revision, "", f"nsh 0.9.0 ({revision[:7]})"]):
                HOST.validate_candidate_host("/mock/nsh")

    def test_real_prepare_path_with_mocked_compiler_uses_verified_artifact(self):
        self.check_prepare("mixed-screens")

    def test_previous_tsx_embeds_restored_bytes_and_rechecks_pin(self):
        self.check_prepare("previous-tsx")
        stamp = self.native / HOST.PACKAGE_STAMP
        stamp.write_text("deb\n", encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "expected 'rpm'"):
            HOST.verify(self.native, "previous-tsx", self.evidence, package_format="rpm")
        with mock.patch.object(HOST, "restore_previous", return_value=screens_bundle()):
            with self.assertRaisesRegex(ValueError, "previous"):
                HOST.verify(self.native, "previous-tsx", self.evidence)

    def test_failed_restore_stops_before_compilation_or_staging(self):
        with mock.patch.object(HOST, "validate_candidate_host"), \
             mock.patch.dict(os.environ, {"IPTV_REAL_CARGO": "/mock/cargo"}), \
             mock.patch.object(HOST.subprocess, "run", side_effect=subprocess.CalledProcessError(1, "restore")) as run:
            with self.assertRaises(subprocess.CalledProcessError):
                HOST.build_candidate(self.native, self.exe.name, self.evidence, "/mock/nsh", "previous-tsx")
        run.assert_called_once()
        self.assertEqual(run.call_args.args[0][2:4], ["restore", "linux"])
        self.assertTrue(run.call_args.kwargs["check"])
        self.assertEqual(self.exe.read_bytes(), b"\x7fELF native synthetic")
        self.assertFalse((self.native / HOST.MARKER).exists())

    def test_restore_requires_nonempty_regular_output(self):
        with mock.patch.object(HOST.subprocess, "run"):
            with self.assertRaisesRegex(ValueError, "Missing restored"):
                HOST.restore_previous(self.root)
            (self.root / "bundle.js").touch()
            with self.assertRaisesRegex(ValueError, "Missing restored"):
                HOST.restore_previous(self.root)

    def check_prepare(self, mode):
        cargo_target = self.root / "cargo"
        output = cargo_target / "release" / "iptv-app"
        output.parent.mkdir(parents=True)
        calls = []
        bundle = screens_bundle()
        if mode == "previous-tsx":
            bundle += b"/* previous */"

        def run(cmd, **kwargs):
            calls.append(cmd)
            if cmd[0] == sys.executable:
                self.assertEqual(cmd[1:4], [str(ROOT / "tools/ci/verified_ui.py"), "restore", "linux"])
                self.assertTrue(kwargs["check"])
                path = Path(cmd[4])
                self.assertTrue(path.is_absolute())
                self.assertFalse(path.exists())
                path.write_bytes(bundle)
            if cmd[:2] == ["/mock/nsh", "build"]:
                Path(cmd[-1], "bundle.js").write_bytes(bundle)
            if cmd[:2] == ["/mock/cargo", "build"]:
                self.assertEqual(kwargs["env"]["PATINA_LINUX_RELEASE_HOST"], "1")
                self.assertEqual(Path(kwargs["env"]["PATINA_COMPILED_UI"]).read_bytes(), bundle)
                output.write_bytes(b"\x7fELF " + HOST.RELEASE_MARKER + b" " + bundle)
                output.chmod(0o755)
                from mixed.build_desktop import SCREENS_BRIDGE_DEPS
                output.with_suffix(".d").write_text(" ".join((
                    "/screens/settings_view/mixed.rs", "/screens/settings_view/device.rs",
                    "/screens/settings_view/model/contract.rs", *SCREENS_BRIDGE_DEPS,
                )))
                kwargs["stdout"].write((json.dumps({
                    "target": {"name": "iptv-app"}, "executable": str(output),
                    "features": ["mixed-screens"],
                    "profile": {"test": False, "debug_assertions": False, "opt_level": "3"},
                }) + "\n").encode())
            return subprocess.CompletedProcess(cmd, 0)

        with mock.patch.object(HOST, "validate_candidate_host") as validate, \
             mock.patch.object(HOST.subprocess, "run", side_effect=run), \
             mock.patch.dict(os.environ, {"IPTV_REAL_CARGO": "/mock/cargo", "CARGO_TARGET_DIR": str(cargo_target)}):
            HOST.build_candidate(self.native, self.exe.name, self.evidence, "/mock/nsh", mode)
            validate.assert_called_once_with("/mock/nsh")
            expected = [sys.executable] if mode == "previous-tsx" else ["/mock/nsh", "/mock/nsh"]
            self.assertEqual([cmd[0] for cmd in calls], [*expected, "/mock/cargo"])
            self.assertIn("--release", calls[-1])
            HOST.verify(self.native, mode, self.evidence)
        self.assertEqual(self.exe.read_bytes(), output.read_bytes())

    def test_release_packaging_runs_selector_before_notices_and_deploy(self):
        script = (ROOT / "tools/ci/package-linux.sh").read_text()
        self.assertIn('renderer=${PATINA_LINUX_RENDERER-mixed-screens}', script)
        self.assertLess(script.index('linux-release-host.py validate'), script.index('"$NSH" package --target linux'))
        self.assertLess(script.index('linux-release-host.py prepare'), script.index('notices.sh'))
        self.assertLess(script.index('linux-release-host.py prepare'), script.index('fpm --force'))
        self.assertIn('bash "$root/tools/ci/notices.sh" --linux-mixed-screens', script)
        checker = (ROOT / "tools/ci/check-linux-packages.sh").read_text()
        self.assertIn('linux-release-host.py verify', checker)
        self.assertIn('apt-get install --reinstall -y "$prefix.deb"', checker)
        self.assertLess(checker.index('linux-release-host.py verify'), checker.index('apt-get install --reinstall'))
        self.assertIn('--package-format "$format"', checker)
        self.assertIn('--package-format appimage', checker)
        self.assertIn('--package-format deb', checker)

    def test_verify_package_format_stamp_checks_supported_formats_and_rejects_mismatches(self):
        self.fake_candidate()
        HOST.install_candidate(self.native, self.exe.name, self.evidence)
        stamp = self.native / HOST.PACKAGE_STAMP

        # Missing stamp fails closed when a package format is requested.
        with self.assertRaisesRegex(ValueError, "Missing Linux package updater stamp"):
            HOST.verify(self.native, "mixed-screens", self.evidence, package_format="deb")

        # Every supported Linux package format passes when stamped accurately (API + CLI).
        for fmt in HOST.PACKAGE_FORMATS:
            with self.subTest(format=fmt):
                stamp.write_text(f"{fmt}\n", encoding="utf-8")
                HOST.verify(self.native, "mixed-screens", self.evidence, package_format=fmt)
                cli = subprocess.run(
                    [
                        sys.executable,
                        str(ROOT / "tools/ci/linux-release-host.py"),
                        "verify",
                        "mixed-screens",
                        str(self.native),
                        str(self.evidence),
                        "--package-format",
                        fmt,
                    ],
                    capture_output=True,
                    text=True,
                    timeout=30,
                )
                self.assertEqual(cli.returncode, 0, cli.stderr)

        # Wrong format stamp, empty stamp, invalid UTF-8, symlink, and unsupported format fail closed.
        stamp.write_text("appimage\n", encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "updater stamp is 'appimage', expected 'deb'"):
            HOST.verify(self.native, "mixed-screens", self.evidence, package_format="deb")

        stamp.write_text("   \n", encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "updater stamp is '', expected 'rpm'"):
            HOST.verify(self.native, "mixed-screens", self.evidence, package_format="rpm")

        stamp.write_bytes(b"\xff\xfe")
        with self.assertRaisesRegex(ValueError, "Cannot read Linux package updater stamp"):
            HOST.verify(self.native, "mixed-screens", self.evidence, package_format="pacman")

        stamp.write_text("deb\nextra\n", encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "expected 'deb'"):
            HOST.verify(self.native, "mixed-screens", self.evidence, package_format="deb")

        target = self.root / "real-stamp"
        target.write_text("deb\n", encoding="utf-8")
        stamp.unlink()
        try:
            stamp.symlink_to(target)
        except OSError as error:
            if getattr(error, "winerror", None) != 1314:
                raise
        else:
            with self.assertRaisesRegex(ValueError, "Missing Linux package updater stamp"):
                HOST.verify(self.native, "mixed-screens", self.evidence, package_format="deb")
            stamp.unlink()

        stamp.mkdir()
        with self.assertRaisesRegex(ValueError, "Missing Linux package updater stamp"):
            HOST.verify(self.native, "mixed-screens", self.evidence, package_format="deb")
        stamp.rmdir()

        stamp.write_text("rpm\n", encoding="utf-8")
        bad_cli = subprocess.run(
            [
                sys.executable,
                str(ROOT / "tools/ci/linux-release-host.py"),
                "verify",
                "mixed-screens",
                str(self.native),
                str(self.evidence),
                "--package-format",
                "deb",
            ],
            capture_output=True,
            text=True,
            timeout=30,
        )
        self.assertEqual(bad_cli.returncode, 1)
        self.assertIn("updater stamp is 'rpm', expected 'deb'", bad_cli.stderr)

        invalid_choice = subprocess.run(
            [
                sys.executable,
                str(ROOT / "tools/ci/linux-release-host.py"),
                "verify",
                "mixed-screens",
                str(self.native),
                str(self.evidence),
                "--package-format",
                "flatpak",
            ],
            capture_output=True,
            text=True,
            timeout=30,
        )
        self.assertEqual(invalid_choice.returncode, 2)

        with self.assertRaisesRegex(ValueError, "Unsupported Linux package format"):
            HOST.verify_package_stamp(self.native, "flatpak")

    def test_package_and_checker_select_the_same_renderer(self):
        for name in ("package-linux.sh", "check-linux-packages.sh"):
            script = (ROOT / "tools/ci" / name).read_text()
            selection = next(line for line in script.splitlines() if line.startswith("renderer="))
            for value, expected in (
                (None, "mixed-screens"), ("previous-tsx", "previous-tsx"), ("rust", "rust"), ("", ""), ("bad", "bad"),
            ):
                with self.subTest(script=name, renderer=value):
                    env = {} if value is None else {"PATINA_LINUX_RENDERER": value}
                    result = subprocess.run(
                        ["bash", "-uc", selection + '\nprintf "%s" "$renderer"'],
                        env=env, text=True, capture_output=True, check=True, timeout=5,
                    )
                    self.assertEqual(result.stdout, expected)
                    if expected not in ("previous-tsx", "mixed-screens"):
                        with self.assertRaises(ValueError):
                            HOST.validate_mode(result.stdout, env)


if __name__ == "__main__":
    unittest.main()
