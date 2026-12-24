#!/usr/bin/env python3
"""Exercise macOS release selection without Cargo, NSH builds or DMG signing."""
import importlib.util
import json
import os
from pathlib import Path
import plistlib
import shutil
import subprocess
import tempfile
import unittest
from unittest import mock

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("macos_release_host", ROOT / "tools/ci/macos-release-host.py")
HOST = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(HOST)

MACHO_64_LE = b"\xcf\xfa\xed\xfe"


def screens_bundle():
    from mixed.desktop_artifact import REQUIRED_SCREENS_RENDERERS, SCREENS_PROFILE
    bindings = ",".join(f'{name}: () => "{marker}"' for name, marker in REQUIRED_SCREENS_RENDERERS)
    return f'const profile="{SCREENS_PROFILE}", renderers={{{bindings}}};'.encode()


class MacosReleaseHost(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        self.app = self.root / "Patina.app"
        contents = self.app / "Contents"
        (contents / "MacOS").mkdir(parents=True)
        (contents / "Resources/nsh").mkdir(parents=True)
        self.manifest = json.loads((ROOT / "crates/iptv-app/nsh.json").read_text(encoding="utf-8"))
        self.version = self.manifest["version"]
        self.exe_name = self.manifest["name"]
        plist = {
            **self.manifest["macos"]["infoPlist"],
            "CFBundleName": self.manifest["name"],
            "CFBundleIdentifier": self.manifest["id"],
            "CFBundleShortVersionString": self.version,
            "CFBundleExecutable": self.exe_name,
            "CFBundleURLTypes": [
                {
                    "CFBundleURLName": self.manifest["id"],
                    "CFBundleURLSchemes": list(self.manifest["schemes"]),
                }
            ],
        }
        (contents / "Info.plist").write_bytes(plistlib.dumps(plist))
        (contents / "Resources/nsh/app.json").write_text(
            json.dumps({
                key: self.manifest[key]
                for key in ("name", "id", "appearance", "schemes", "version", "window")
            }),
            encoding="utf-8",
        )
        self.exe = contents / "MacOS" / self.exe_name
        self.exe.write_bytes(MACHO_64_LE + b" native synthetic")
        self.exe.chmod(0o755)
        self.evidence = self.root / "release-host"

    def test_selection_defaults_to_mixed_screens_and_rejects_ambient_embedding(self):
        self.assertEqual(HOST.DEFAULT_MODE, "mixed-screens")
        for mode in ("previous-tsx", "mixed-screens"):
            self.assertEqual(HOST.validate_mode(mode, {}), mode)
            self.assertEqual(HOST.validate_mode(mode, {"VERSION": self.version}), mode)
            with self.assertRaises(ValueError):
                HOST.validate_mode(mode, {"VERSION": "wrong"})
        for mode in ("rust", "", "mixed-ui", "mixed-pilot", "true", "typo"):
            with self.subTest(mode=mode), self.assertRaises(ValueError):
                HOST.validate_mode(mode, {})
        for key in ("PATINA_COMPILED_UI", "PATINA_LINUX_RELEASE_HOST", "PATINA_MACOS_RELEASE_HOST",
                    "PATINA_ANDROID_MIXED_UI"):
            with self.subTest(key=key), self.assertRaises(ValueError):
                HOST.validate_mode("previous-tsx", {key: "1"})
            with self.assertRaises(ValueError):
                HOST.validate_mode("mixed-screens", {key: "1"})

    def test_install_requires_unembedded_macho_scaffold_and_no_sidecar(self):
        self.fake_candidate()
        for marker in (HOST.SCREENS_MARKER, HOST.SETTINGS_MARKER, HOST.RELEASE_MARKER):
            self.exe.write_bytes(MACHO_64_LE + b" " + marker)
            with self.subTest(marker=marker), self.assertRaises(ValueError):
                HOST.install_candidate(self.app, self.evidence)
        self.exe.write_bytes(b"\x7fELF not macho")
        with self.assertRaisesRegex(ValueError, "Mach-O"):
            HOST.install_candidate(self.app, self.evidence)
        self.exe.write_bytes(MACHO_64_LE + b" native synthetic")
        (self.app / "Contents/Resources/nsh/bundle.nshc").write_bytes(b"unexpected bytecode")
        with self.assertRaises(ValueError):
            HOST.install_candidate(self.app, self.evidence)

    def test_previous_restore_failure_stops_before_compilation_or_install(self):
        with mock.patch.object(HOST, "validate_candidate_host"), \
             mock.patch.object(HOST.platform, "machine", return_value="arm64"), \
             mock.patch.object(HOST.subprocess, "run", side_effect=subprocess.CalledProcessError(1, "restore")) as run:
            with self.assertRaises(subprocess.CalledProcessError):
                HOST.build_candidate(self.app, self.evidence, "/mock/nsh", mode="previous-tsx")
        run.assert_called_once()
        self.assertEqual(run.call_args.args[0][2:4], ["restore", "macos"])
        self.assertFalse(HOST.marker_path(self.app).exists())
        self.assertEqual(self.exe.read_bytes(), MACHO_64_LE + b" native synthetic")

    def test_candidate_build_is_release_bin_with_dmg_update_and_deployment_target(self):
        stage = self.root / "build"
        stage.mkdir()
        commands, env = HOST.build_commands(
            "/mock/nsh", "/mock/cargo", stage, self.root / "cargo", {}, machine="arm64"
        )
        self.assertEqual(commands[0], ["/mock/nsh", "check", "mixed/Lab.tsx"])
        self.assertEqual(commands[1], ["/mock/nsh", "build", "mixed/Lab.tsx", "-o", str(stage)])
        self.assertEqual(
            commands[2],
            [
                "/mock/cargo",
                "build",
                "--locked",
                "-p",
                "iptv-app",
                "--bin",
                "iptv-app",
                "--features",
                "mixed-screens",
                "--release",
                "--target",
                "aarch64-apple-darwin",
                "--message-format=json-render-diagnostics",
            ],
        )
        self.assertEqual(env["PATINA_COMPILED_UI"], str(stage / "bundle.js"))
        self.assertEqual(env["PATINA_MACOS_RELEASE_HOST"], "1")
        self.assertEqual(env["PATINA_UPDATE_PACKAGE"], "dmg")
        self.assertEqual(env["MACOSX_DEPLOYMENT_TARGET"], HOST.deployment_target())
        self.assertEqual(env["CARGO_TARGET_DIR"], str(self.root / "cargo"))

    def test_matching_image_with_missing_renderer_is_rejected(self):
        from mixed.desktop_artifact import REQUIRED_SCREENS_RENDERERS
        for prop, _ in REQUIRED_SCREENS_RENDERERS:
            with self.subTest(omitted_renderer=prop):
                bundle = screens_bundle().replace(prop.encode(), b"missing")
                self.exe.write_bytes(MACHO_64_LE + b" " + HOST.RELEASE_MARKER + b" " + bundle)
                with self.assertRaisesRegex(ValueError, prop):
                    HOST.verify_image(self.exe, bundle)

    def fake_candidate(self):
        bundle = screens_bundle()
        payload = MACHO_64_LE + b" " + HOST.RELEASE_MARKER + b" " + bundle
        self.evidence.mkdir()
        (self.evidence / "bundle.js").write_bytes(bundle)
        candidate = self.evidence / self.exe_name
        candidate.write_bytes(payload)
        candidate.chmod(0o755)
        (self.evidence / "artifact.json").write_text(
            json.dumps({
                "profile": "release",
                "debug_assertions": False,
                "opt_level": "3",
                "entry": "mixed/Lab.tsx",
                "features": ["mixed-screens"],
                "binary": self.exe_name,
                "binary_sha256": HOST.sha256_file(candidate),
                "bundle_sha256": HOST.sha256_file(self.evidence / "bundle.js"),
            }),
            encoding="utf-8",
        )
        return candidate

    def test_candidate_install_and_verification_reject_tampering(self):
        candidate = self.fake_candidate()
        HOST.install_candidate(self.app, self.evidence)
        HOST.verify(self.app, "mixed-screens", self.evidence)
        HOST.verify(self.app, "mixed-screens")
        with self.assertRaises(ValueError):
            HOST.verify(self.app, "previous-tsx")
        self.exe.write_bytes(MACHO_64_LE + b" " + HOST.RELEASE_MARKER + b" " + HOST.SCREENS_MARKER)
        with self.assertRaises(ValueError):
            HOST.verify(self.app, "mixed-screens", self.evidence)
        self.exe.write_bytes(candidate.read_bytes())
        (self.evidence / "bundle.js").write_bytes(b"forged bundle")
        with self.assertRaises(ValueError):
            HOST.verify(self.app, "mixed-screens", self.evidence)

    def test_candidate_install_rejects_unverified_or_fixture_build(self):
        candidate = self.fake_candidate()
        manifest_path = self.evidence / "artifact.json"
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
        for bad in (
            {"features": ["mixed-screens", "test-support"]},
            {"entry": "mixed/App.tsx"},
            {"profile": "debug"},
            {"binary_sha256": "wrong"},
        ):
            manifest_path.write_text(json.dumps(dict(manifest, **bad)), encoding="utf-8")
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                HOST.install_candidate(self.app, self.evidence)
        manifest_path.write_text(json.dumps(manifest), encoding="utf-8")
        candidate.write_bytes(MACHO_64_LE + b" " + HOST.SCREENS_MARKER)
        with self.assertRaises(ValueError):
            HOST.install_candidate(self.app, self.evidence)
        self.assertEqual(self.exe.read_bytes(), MACHO_64_LE + b" native synthetic")

    def test_candidate_requires_packaged_host_marker_even_with_valid_build_hash(self):
        candidate = self.fake_candidate()
        bundle = (self.evidence / "bundle.js").read_bytes()
        manifest_path = self.evidence / "artifact.json"
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
        for payload in (
            MACHO_64_LE + b" " + bundle,
            MACHO_64_LE + b" " + HOST.RELEASE_MARKER + bundle + HOST.SETTINGS_MARKER,
        ):
            candidate.write_bytes(payload)
            manifest["binary_sha256"] = HOST.sha256_file(candidate)
            manifest_path.write_text(json.dumps(manifest), encoding="utf-8")
            with self.assertRaises(ValueError):
                HOST.install_candidate(self.app, self.evidence)
        self.assertEqual(self.exe.read_bytes(), MACHO_64_LE + b" native synthetic")

    def test_info_plist_identity_and_schemes_are_enforced(self):
        self.fake_candidate()
        plist_path = self.app / "Contents/Info.plist"
        original = plistlib.loads(plist_path.read_bytes())
        for field, bad_value in (
            ("CFBundleIdentifier", "com.hantekllc.iptvrs.screens-pilot"),
            ("CFBundleName", "Patina Screens Pilot"),
            ("CFBundleShortVersionString", "0.0.0"),
            ("CFBundleURLTypes", []),
            ("NSBonjourServices", []),
        ):
            mutated = dict(original)
            mutated[field] = bad_value
            plist_path.write_bytes(plistlib.dumps(mutated))
            with self.subTest(field=field), self.assertRaises(ValueError):
                HOST.install_candidate(self.app, self.evidence)
        self.assertEqual(self.exe.read_bytes(), MACHO_64_LE + b" native synthetic")

    def test_unexpected_package_option_is_rejected_before_replacing_native(self):
        self.fake_candidate()
        path = self.app / "Contents/Resources/nsh/app.json"
        original = json.loads(path.read_text(encoding="utf-8"))
        for option, value in (
            ("dataDir", "synthetic-other-profile"),
            ("activationPolicy", "accessory"),
            ("links", [{"host": "example.com", "paths": ["/*"]}]),
        ):
            info = dict(original, **{option: value})
            path.write_text(json.dumps(info), encoding="utf-8")
            with self.subTest(option=option), self.assertRaises(ValueError):
                HOST.install_candidate(self.app, self.evidence)
        self.assertEqual(self.exe.read_bytes(), MACHO_64_LE + b" native synthetic")

    def test_window_default_size_mismatch_or_missing_is_rejected(self):
        self.fake_candidate()
        path = self.app / "Contents/Resources/nsh/app.json"
        original = json.loads(path.read_text(encoding="utf-8"))
        for bad_window in (None, {}, {"defaultSize": {"width": 960, "height": 540}}):
            info = dict(original)
            if bad_window is None:
                info.pop("window", None)
            else:
                info["window"] = bad_window
            path.write_text(json.dumps(info), encoding="utf-8")
            with self.subTest(bad_window=bad_window), self.assertRaisesRegex(ValueError, "window"):
                HOST.install_candidate(self.app, self.evidence)
        self.assertEqual(self.exe.read_bytes(), MACHO_64_LE + b" native synthetic")

    def test_notices_and_audit_support_macos_mixed_screens(self):
        ci = self.root / "tools/ci"
        ci.mkdir(parents=True)
        shutil.copyfile(ROOT / "tools/ci/notices.sh", ci / "notices.sh")
        (ci / "component-inventory.py").write_text("import sys\nsys.stdin.read()\nprint('{}')\n")
        (ci / "crypto-native-notices.py").write_text("pass\n")
        (ci / "audit-runners.sh").write_text('printf "%s\\n" "$@" > audit-args.txt\n')
        for name in (
            "LICENSE",
            "crates/iptv-app/fonts/OFL.txt",
            "crates/iptv-cast/NOTICE-pyatv.md",
            "vendor/nsh-tv/LICENSE",
            "vendor/nsh-tv/README.md",
            "vendor/meow-dns/LICENSE",
        ):
            path = self.root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(f"synthetic {name}\n")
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
        for profile, flags in (
            ([], []),
            (["--macos-mixed-screens"], ["--features", "iptv-app/mixed-screens"]),
        ):
            with self.subTest(profile=profile):
                notice = self.root / "target/notices/meow-dns-MIT.txt"
                notice.unlink(missing_ok=True)
                log = self.root / "cargo-args.jsonl"
                log.unlink(missing_ok=True)
                result = subprocess.run(
                    ["/bin/bash", str(ci / "notices.sh"), *profile],
                    env=env,
                    capture_output=True,
                    text=True,
                    timeout=30,
                )
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(notice.read_bytes(), (self.root / "vendor/meow-dns/LICENSE").read_bytes())
                calls = [json.loads(line) for line in log.read_text().splitlines()]
                self.assertEqual(
                    calls,
                    [
                        [
                            "about",
                            "generate",
                            "--fail",
                            "--locked",
                            "--config",
                            "about.toml",
                            "tools/ci/notices.hbs",
                            *flags,
                        ],
                        ["metadata", "--locked", "--format-version", "1", *flags],
                        [
                            "about",
                            "generate",
                            "--fail",
                            "--locked",
                            "--config",
                            "about.toml",
                            "--manifest-path",
                            f"{runner}/Cargo.toml",
                            "tools/ci/notices.hbs",
                        ],
                        [
                            "metadata",
                            "--locked",
                            "--manifest-path",
                            f"{runner}/Cargo.toml",
                            "--format-version",
                            "1",
                        ],
                    ],
                )
                self.assertEqual((self.root / "audit-args.txt").read_text().splitlines(), [runner, *profile])

        audit = (ROOT / "tools/ci/audit-runners.sh").read_text(encoding="utf-8")
        self.assertIn("--features mixed-screens --target aarch64-apple-darwin", audit)

    def test_candidate_preflight_rejects_dirty_or_unpinned_nsh(self):
        revision = (ROOT / "nsh.rev").read_text(encoding="utf-8").strip()
        with mock.patch.object(HOST.platform, "system", return_value="Darwin"), \
             mock.patch.object(HOST.platform, "machine", return_value="arm64"):
            for values in (["wrong-revision"], [revision, " M tracked.rs"], [revision, "", "nsh 0.9.0 (abcdef0)"]):
                with mock.patch.object(HOST.subprocess, "check_output", side_effect=values):
                    with self.assertRaises(ValueError):
                        HOST.validate_candidate_host("/mock/nsh")
            with mock.patch.object(
                HOST.subprocess,
                "check_output",
                side_effect=[revision, "", f"nsh 0.9.0 ({revision[:7]})"],
            ):
                HOST.validate_candidate_host("/mock/nsh")

    def test_real_prepare_path_with_mocked_compiler_uses_verified_artifact(self):
        self.exercise_build("mixed-screens")

    def test_previous_build_and_dmg_verification_require_the_pinned_bundle(self):
        self.exercise_build("previous-tsx")

    def exercise_build(self, mode):
        cargo_target = self.root / "cargo"
        output = cargo_target / "aarch64-apple-darwin" / "release" / "iptv-app"
        output.parent.mkdir(parents=True)
        calls = []
        bundle = screens_bundle() + (b"// previous" if mode == "previous-tsx" else b"")
        revision = (ROOT / "nsh.rev").read_text(encoding="utf-8").strip()

        def run(cmd, **kwargs):
            calls.append(cmd)
            if cmd[2:4] == ["restore", "macos"]:
                self.assertEqual(cmd[1], str(ROOT / "tools/ci/verified_ui.py"))
                path = Path(cmd[4])
                self.assertTrue(path.is_absolute())
                self.assertFalse(path.exists())
                path.write_bytes(bundle)
            if cmd[:2] == ["/mock/nsh", "build"]:
                Path(cmd[-1], "bundle.js").write_bytes(bundle)
            if cmd[:2] == ["/mock/cargo", "build"]:
                self.assertEqual(kwargs["env"]["PATINA_MACOS_RELEASE_HOST"], "1")
                self.assertEqual(kwargs["env"]["PATINA_UPDATE_PACKAGE"], "dmg")
                self.assertEqual(kwargs["env"]["MACOSX_DEPLOYMENT_TARGET"], HOST.deployment_target())
                self.assertEqual(Path(kwargs["env"]["PATINA_COMPILED_UI"]).read_bytes(), bundle)
                output.write_bytes(MACHO_64_LE + b" " + HOST.RELEASE_MARKER + b" " + bundle)
                output.chmod(0o755)
                from mixed.build_desktop import SCREENS_BRIDGE_DEPS
                output.with_suffix(".d").write_text(
                    " ".join((
                        "/screens/settings_view/mixed.rs",
                        "/screens/settings_view/device.rs",
                        "/screens/settings_view/model/contract.rs",
                        *SCREENS_BRIDGE_DEPS,
                    )),
                    encoding="utf-8",
                )
                kwargs["stdout"].write(
                    (
                        json.dumps({
                            "target": {"name": "iptv-app"},
                            "executable": str(output),
                            "features": ["mixed-screens"],
                            "profile": {"test": False, "debug_assertions": False, "opt_level": "3"},
                        })
                        + "\n"
                    ).encode()
                )
            return subprocess.CompletedProcess(cmd, 0)

        with mock.patch.object(HOST.platform, "system", return_value="Darwin"), \
             mock.patch.object(HOST.platform, "machine", return_value="arm64"), \
             mock.patch.object(
                 HOST.subprocess,
                 "check_output",
                 side_effect=[revision, "", f"nsh 0.9.0 ({revision[:7]})"],
             ), \
             mock.patch.object(HOST.subprocess, "run", side_effect=run), \
             mock.patch.dict(
                 os.environ,
                 {"IPTV_REAL_CARGO": "/mock/cargo", "CARGO_TARGET_DIR": str(cargo_target)},
             ):
            HOST.build_candidate(self.app, self.evidence, "/mock/nsh", mode=mode)
            self.assertEqual(calls[-1][0], "/mock/cargo")
            self.assertIn("--release", calls[-1])
            if mode == "previous-tsx":
                self.assertEqual(len(calls), 2)
                self.assertEqual(calls[0][2:4], ["restore", "macos"])
            else:
                self.assertEqual(len(calls), 3)
            HOST.verify(self.app, mode, self.evidence)
            HOST.verify(self.app, mode)
            self.assertEqual(self.exe.read_bytes(), output.read_bytes())
            if mode == "previous-tsx":
                # Preserve the profile and marker, replace only the embedded JS.
                self.exe.write_bytes(output.read_bytes().replace(bundle, screens_bundle()))
                with self.assertRaisesRegex(ValueError, "exact embedded"):
                    HOST.verify(self.app, mode)
                self.exe.write_bytes(output.read_bytes())
                bundle = screens_bundle() + b"// different pin"
                for evidence in (self.evidence, None):
                    with self.subTest(evidence=evidence), self.assertRaisesRegex(ValueError, "previous-tsx"):
                        HOST.verify(self.app, mode, evidence)

    def test_packaging_scripts_and_rust_host_wire_mixed_screens_default(self):
        script = (ROOT / "tools/package-macos.sh").read_text(encoding="utf-8")
        self.assertIn("renderer=${PATINA_MACOS_RENDERER-mixed-screens}", script)
        self.assertLess(
            script.index("macos-release-host.py\" validate"),
            script.index('"$nsh" package --target macos'),
        )
        self.assertLess(
            script.index("macos-release-host.py\" prepare"),
            script.index('notices.sh"'),
        )
        self.assertLess(
            script.index("macos-release-host.py\" prepare"),
            script.index('tools/bundle-macos.py"'),
        )
        self.assertIn("--macos-mixed-screens", script)
        self.assertNotIn('if [ "$renderer" = mixed-screens ]', script)
        self.assertLess(
            script.index('codesign --verify --deep --strict "$out/Patina.app"'),
            script.index('macos-release-host.py" "${verify_args[@]}"'),
        )

        ci_script = (ROOT / "tools/ci/package-macos.sh").read_text(encoding="utf-8")
        self.assertIn("renderer=${PATINA_MACOS_RENDERER-mixed-screens}", ci_script)
        self.assertLess(ci_script.index("verify_renderer target/package/Patina.app"), ci_script.index("security import"))
        self.assertLess(ci_script.index('codesign --verify --deep --strict "$app"'), ci_script.index('verify_renderer "$app"'))
        self.assertNotIn('if [ "$renderer" = mixed-screens ]', ci_script)

        build = (ROOT / "crates/iptv-app/build.rs").read_text(encoding="utf-8")
        self.assertIn("cargo:rustc-check-cfg=cfg(patina_macos_release_host)", build)
        self.assertIn("PATINA_MACOS_RELEASE_HOST", build)
        self.assertIn("cargo:rustc-cfg=patina_macos_release_host", build)

        main = (ROOT / "crates/iptv-app/src/main.rs").read_text(encoding="utf-8")
        self.assertIn("patina-macos-release-host-v1", main)
        self.assertIn("macos_release_options()", main)


if __name__ == "__main__":
    unittest.main()
