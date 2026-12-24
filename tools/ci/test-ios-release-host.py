#!/usr/bin/env python3
"""Exercise shipping iOS release host selection, device checks, and notices without signing."""
import importlib.util
import json
from pathlib import Path
import plistlib
import re
import subprocess
import sys
import tempfile
import tomllib
import unittest
from unittest import mock

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location(
    "ios_release_host", ROOT / "tools/ci/ios-release-host.py"
)
HOST = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(HOST)


def fake_device_tool(args):
    if args[:2] == ["xcrun", "lipo"]:
        return "arm64\n"
    if args[:2] == ["xcrun", "vtool"]:
        return "Build version 1\n    platform IOS\n    minos 15.0\n"
    if args[:2] == ["otool", "-X"]:
        return "Contents of (__TEXT,__entitlements) section\n"
    raise AssertionError(f"unexpected tool command: {args}")


def mobile_screens_js():
    sys.path.insert(0, str(ROOT))
    from mixed.mobile_library import (
        MISSING_FAVORITES_CONTROL_IDS,
        MOBILE_MARKERS,
        SCREENS_BUNDLE_MARKERS,
    )
    from mixed.desktop_artifact import SHARED_SCREENS_RENDERERS

    bindings = ",".join(f'{prop}: () => "{marker}"' for prop, marker in SHARED_SCREENS_RENDERERS)
    tokens = " ".join(
        f'"{tok}"'
        for tok in (
            "patina/desktop",
            "SettingsBridge",
            "primarySettingsOnly",
            "renderSettings",
            "tsx-settings",
            *SCREENS_BUNDLE_MARKERS,
            *MOBILE_MARKERS,
            *MISSING_FAVORITES_CONTROL_IDS,
        )
    )
    return f"const root = {{{bindings}, primarySettingsOnly: !0}}; [{tokens}];".encode()


def frame_bytecode(bytecode):
    return HOST.EMBEDDED_BYTECODE_MAGIC + len(bytecode).to_bytes(8, "little") + bytecode


def mobile_screens_bytecode():
    return b"\x1c\x15NSHC:" + b"\x00".join(HOST.REQUIRED_IOS_BYTECODE_ATOMS) + b":END"


class IosReleaseHostTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        self.manifest = json.loads((ROOT / "crates/iptv-app/nsh.json").read_text())
        self.version = self.manifest["version"]
        self.app = self.root / "Patina.app"
        (self.app / "nsh").mkdir(parents=True)
        (self.app / "Info.plist").write_bytes(
            plistlib.dumps({
                "CFBundleIdentifier": self.manifest["id"],
                "CFBundleExecutable": "Patina",
                "CFBundleSupportedPlatforms": ["iPhoneOS"],
                "UIDeviceFamily": self.manifest["ios"]["infoPlist"]["UIDeviceFamily"],
                "MinimumOSVersion": "15.0",
            })
        )
        (self.app / "nsh/app.json").write_text(
            json.dumps({
                key: self.manifest[key] for key in ("id", "name", "schemes", "window")
            }),
            encoding="utf-8",
        )
        self.exe = self.app / "Patina"
        self.exe.write_bytes(b"\xcf\xfa\xed\xfe native synthetic ios device")
        self.exe.chmod(0o755)
        self.evidence = self.root / "ios-release-host"

    def make_candidate_evidence(self, *, bytecode=None, js=None, extra_payload=b"", mode="mixed-screens"):
        bytecode = mobile_screens_bytecode() if bytecode is None else bytecode
        js = mobile_screens_js() if js is None else js
        self.evidence.mkdir(exist_ok=True)
        (self.evidence / "bundle.nshc").write_bytes(bytecode)
        (self.evidence / "bundle.js").write_bytes(js)
        candidate = self.evidence / "Patina"
        # Include Rust-side schema strings (`renderPipControls`, `supportsPipSoundBadge`,
        # `nsh/desktop`) outside the framed bytecode, matching a real linked Mach-O.
        rust_schema = b" renderPipControls supportsPipSoundBadge nsh/desktop "
        candidate.write_bytes(
            b"\xcf\xfa\xed\xfe "
            + HOST.RELEASE_MARKER
            + rust_schema
            + frame_bytecode(bytecode)
            + extra_payload
        )
        candidate.chmod(0o755)
        artifact = {
            "renderer": mode,
            "profile": "release",
            "debug_assertions": False,
            "opt_level": "3",
            "target": HOST.TARGET,
            "entry": "mixed/ios/Screens.tsx",
            "features": ["mixed-screens", "nsh-platform-ios/js"],
            "binary": "Patina",
            "bundle_sha256": HOST.sha256_file(self.evidence / "bundle.nshc"),
            "js_sha256": HOST.sha256_file(self.evidence / "bundle.js"),
            "binary_sha256": HOST.sha256_file(candidate),
        }
        (self.evidence / "artifact.json").write_text(json.dumps(artifact), encoding="utf-8")
        return candidate, artifact

    def test_mode_selection_and_ambient_env_guards(self):
        self.assertEqual(HOST.MODES, ("mixed-screens", "previous-tsx"))
        for mode in HOST.MODES:
            self.assertEqual(HOST.validate_mode(mode, {}), mode)
            self.assertEqual(HOST.validate_mode(mode, {"VERSION": self.version}), mode)
            with self.assertRaises(ValueError):
                HOST.validate_mode(mode, {"VERSION": "wrong"})
        for bad in ("", "rust", "mixed-ui", "mixed-pilot", "true", "typo"):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                HOST.validate_mode(bad, {})
        for key in (
            "PATINA_COMPILED_UI",
            "PATINA_IOS_COMPILED_UI",
            "PATINA_LINUX_RELEASE_HOST",
            "PATINA_ANDROID_MIXED_UI",
        ):
            with self.subTest(key=key):
                with self.assertRaises(ValueError):
                    HOST.validate_mode("rust", {key: "1"})
                with self.assertRaises(ValueError):
                    HOST.validate_mode("mixed-screens", {key: "1"})

    def test_previous_tsx_uses_embedded_host_and_matching_evidence(self):
        mode = "previous-tsx"
        bundle = HOST.select_bundle(mode, None, self.root, {})
        self.make_candidate_evidence(
            mode=mode,
            js=(bundle / "bundle.js").read_bytes(),
            bytecode=(bundle / "bundle.nshc").read_bytes(),
        )
        with self.assertRaisesRegex(ValueError, "metadata"):
            HOST.install_candidate(self.app, self.evidence, tool_runner=fake_device_tool)
        HOST.install_candidate(self.app, self.evidence, mode=mode, tool_runner=fake_device_tool)
        self.assertEqual(HOST.verify(self.app, mode, self.evidence, tool_runner=fake_device_tool), mode)
        self.assertEqual(HOST.verify(self.app, tool_runner=fake_device_tool), mode)
        with self.assertRaisesRegex(ValueError, "expected"):
            HOST.verify(self.app, "mixed-screens", tool_runner=fake_device_tool)
        marker = self.app / HOST.MARKER_REL
        marker.write_text(json.dumps(dict(json.loads(marker.read_text()), js_sha256="0" * 64)))
        with self.assertRaisesRegex(ValueError, "evidence"):
            HOST.verify(self.app, mode, self.evidence, tool_runner=fake_device_tool)

        # Signing receives only the app, without the build evidence directory.
        with self.assertRaisesRegex(ValueError, "verified pin"):
            HOST.verify(self.app, tool_runner=fake_device_tool)

    def test_previous_signing_rejects_substituted_bytecode_with_matching_marker(self):
        mode = "previous-tsx"
        bundle = HOST.select_bundle(mode, None, self.root, {})
        self.make_candidate_evidence(mode=mode, js=(bundle / "bundle.js").read_bytes())
        HOST.install_candidate(self.app, self.evidence, mode=mode, tool_runner=fake_device_tool)
        with self.assertRaisesRegex(ValueError, "verified pin"):
            HOST.verify(self.app, tool_runner=fake_device_tool)

    def test_previous_restore_is_independent_of_current_sources(self):
        def restore(args, **kwargs):
            self.assertTrue(kwargs["check"])
            self.assertEqual(args[2:4], ["restore", "ios"])
            js = Path(args[4])
            self.assertFalse(js.exists())
            js.write_bytes(mobile_screens_js())
            js.with_suffix(".nshc").write_bytes(mobile_screens_bytecode())

        with mock.patch.object(HOST.subprocess, "run", side_effect=restore) as run:
            bundle = HOST.select_bundle("previous-tsx", None, self.root, {})
            run.assert_called_once()
            self.assertEqual((bundle / "bundle.nshc").read_bytes(), mobile_screens_bytecode())

    def test_previous_restore_requires_bytecode(self):
        def restore_js_only(args, **kwargs):
            Path(args[4]).write_bytes(mobile_screens_js())

        with mock.patch.object(HOST.subprocess, "run", side_effect=restore_js_only):
            with self.assertRaisesRegex(FileNotFoundError, "bundle.nshc"):
                HOST.select_bundle("previous-tsx", None, self.root, {})

    def test_current_mode_still_typechecks_and_builds(self):
        cli = self.root / "nsh"
        with (
            mock.patch.object(HOST, "typecheck_ios_screens") as check,
            mock.patch.object(HOST, "bundle_ui") as build,
        ):
            self.assertEqual(HOST.select_bundle("mixed-screens", cli, self.root, {}), build.return_value)
            check.assert_called_once_with(cli, self.root)
            build.assert_called_once_with(cli.resolve(), self.root, {})

    def test_typecheck_stages_every_module_the_ios_screens_import(self):
        def check(args, **kwargs):
            # Resolved, as the modules below are: macOS temporary folders sit behind a symlink.
            entry = Path(args[2]).resolve()
            waiting, seen = [entry], set()
            while waiting:
                path = waiting.pop()
                if path in seen:
                    continue
                seen.add(path)
                for name in re.findall(r"""(?:from|import)\s*\(?\s*["'](\.[^"']*)["']""", path.read_text(encoding="utf-8")):
                    module = path.parent / name
                    files = [module, *(module.with_name(module.name + end) for end in (".ts", ".tsx", ".d.ts"))]
                    found = next((file for file in files if file.is_file()), None)
                    self.assertIsNotNone(found, f"{path.relative_to(entry.parents[1])} imports {name}")
                    if found.suffix != ".json":
                        waiting.append(found.resolve())
            # The guide list the iOS bundle ships, not the desktop one.
            self.assertIn(entry.parents[1] / "BundledGuides.ts", seen)
            self.assertEqual((entry.parents[1] / "BundledGuides.ts").read_bytes(), (HOST.ROOT / "mixed/ios/BundledGuides.ts").read_bytes())

        with mock.patch.object(HOST.subprocess, "run", side_effect=check) as run:
            HOST.typecheck_ios_screens(self.root / "nsh", self.root)
            run.assert_called_once()

    def test_previous_restore_failure_stops_before_install(self):
        with mock.patch.object(HOST.subprocess, "run", side_effect=subprocess.CalledProcessError(1, "restore")):
            with self.assertRaises(subprocess.CalledProcessError):
                HOST.select_bundle("previous-tsx", None, self.root, {})
        self.assertFalse((self.app / HOST.MARKER_REL).exists())

    def test_scaffold_rejects_embedded_markers_and_sidecar_bytecode(self):
        self.make_candidate_evidence()
        for bad_marker in (*HOST.FORBIDDEN_RUST_MARKERS, b"tsx-root-mixed-ui-v1"):
            self.exe.write_bytes(b"\xcf\xfa\xed\xfe " + bad_marker)
            with self.subTest(bad_marker=bad_marker), self.assertRaises(ValueError):
                HOST.install_candidate(self.app, self.evidence, tool_runner=fake_device_tool)

        self.exe.write_bytes(b"\xcf\xfa\xed\xfe native synthetic ios device")
        (self.app / "nsh/bundle.nshc").write_bytes(b"sidecar")
        with self.assertRaisesRegex(ValueError, "external NSH bytecode"):
            HOST.install_candidate(self.app, self.evidence, tool_runner=fake_device_tool)

    def test_device_macho_rejects_simulator_platform_wrong_arch_and_sim_entitlements(self):
        HOST.verify_macho_device(self.exe, tool_runner=fake_device_tool)

        def wrong_arch(args):
            return "x86_64\n" if args[:2] == ["xcrun", "lipo"] else fake_device_tool(args)

        with self.assertRaisesRegex(ValueError, "thin arm64"):
            HOST.verify_macho_device(self.exe, tool_runner=wrong_arch)

        def simulator_platform(args):
            if args[:2] == ["xcrun", "vtool"]:
                return "Build version 1\n    platform IOSSIMULATOR\n    minos 15.0\n"
            return fake_device_tool(args)

        with self.assertRaisesRegex(ValueError, "IOSSIMULATOR"):
            HOST.verify_macho_device(self.exe, tool_runner=simulator_platform)

        def sim_entitlements(args):
            if args[:2] == ["otool", "-X"]:
                return "0000000100000000\t3c3f786d 6c207665\n"
            return fake_device_tool(args)

        with self.assertRaisesRegex(ValueError, "__TEXT,__entitlements"):
            HOST.verify_macho_device(self.exe, tool_runner=sim_entitlements)

    def test_package_info_enforces_stock_identity_and_device_platform(self):
        plist_path = self.app / "Info.plist"
        original_plist = plistlib.loads(plist_path.read_bytes())
        for field, bad_value, pattern in (
            ("CFBundleIdentifier", "com.example.other", "CFBundleIdentifier"),
            ("CFBundleSupportedPlatforms", ["iPhoneSimulator"], "iPhoneOS"),
            ("UIDeviceFamily", [1], "UIDeviceFamily"),
            ("MinimumOSVersion", "", "MinimumOSVersion"),
        ):
            mutated = dict(original_plist)
            mutated[field] = bad_value
            plist_path.write_bytes(plistlib.dumps(mutated))
            with self.subTest(field=field), self.assertRaisesRegex(ValueError, pattern):
                HOST.package_info(self.app, screens=True)
        plist_path.write_bytes(plistlib.dumps(original_plist))

        app_json_path = self.app / "nsh/app.json"
        original_json = json.loads(app_json_path.read_text())
        for option in ("dataDir", "fileTypes", "application", "links"):
            mutated = dict(original_json, **{option: "unsupported"})
            app_json_path.write_text(json.dumps(mutated))
            with self.subTest(option=option), self.assertRaisesRegex(ValueError, option):
                HOST.package_info(self.app, screens=True)

    def test_candidate_install_and_verify_detect_tampering_and_desktop_leakage(self):
        candidate, _ = self.make_candidate_evidence()
        HOST.install_candidate(self.app, self.evidence, tool_runner=fake_device_tool)
        self.assertEqual(
            HOST.verify(self.app, "mixed-screens", self.evidence, tool_runner=fake_device_tool),
            "mixed-screens",
        )
        # Signing runner verifies Patina.app self-contained without evidence dir.
        self.assertEqual(
            HOST.verify(self.app, tool_runner=fake_device_tool),
            "mixed-screens",
        )
        with self.assertRaises(ValueError):
            HOST.verify(self.app, "rust", tool_runner=fake_device_tool)

        # Missing required bytecode atom inside framed payload fails closed even if
        # the atom appears elsewhere in Rust rodata.
        tampered = candidate.read_bytes().replace(b"renderBackup", b"missingXXXXX") + b"renderBackup"
        self.exe.write_bytes(tampered)
        with self.assertRaisesRegex(ValueError, "renderBackup"):
            HOST.verify(self.app, tool_runner=fake_device_tool)

        # Desktop-only TSX markers (including retired Settings-only profile) fail closed.
        for marker in (b"tsx-pip-controls", HOST.SCREENS_MARKER, b"tsx-root-mixed-ui-v1"):
            self.exe.write_bytes(candidate.read_bytes() + b" " + marker)
            with self.subTest(marker=marker), self.assertRaisesRegex(ValueError, "desktop-only"):
                HOST.verify(self.app, tool_runner=fake_device_tool)

        # Desktop-only atoms leaked into embedded bytecode fail closed (even self-contained).
        for atom in (b"supportsPipSoundBadge", b"renderSportsPreview", b"renderSportsRail"):
            bad_bytecode = mobile_screens_bytecode() + b"\x00" + atom
            self.exe.write_bytes(
                b"\xcf\xfa\xed\xfe " + HOST.RELEASE_MARKER + b" " + frame_bytecode(bad_bytecode)
            )
            with self.subTest(atom=atom), self.assertRaisesRegex(
                ValueError, "bytecode contains desktop-only"
            ):
                HOST.verify(self.app, tool_runner=fake_device_tool)

        # The shared Sports layouts draw the preview and rail on mobile too.
        shared = mobile_screens_bytecode() + b"\x00tsx-sports-preview\x00tsx-sports-rail"
        self.exe.write_bytes(
            b"\xcf\xfa\xed\xfe " + HOST.RELEASE_MARKER + b" " + frame_bytecode(shared)
        )
        HOST.verify_image(self.exe, "mixed-screens", shared, tool_runner=fake_device_tool)

        # Mutated embedded bytecode without updating marker fails self-contained SHA-256 check.
        mutated_bytecode = mobile_screens_bytecode() + b"\x00extra"
        self.exe.write_bytes(
            b"\xcf\xfa\xed\xfe " + HOST.RELEASE_MARKER + b" " + frame_bytecode(mutated_bytecode)
        )
        with self.assertRaisesRegex(ValueError, "embedded bytecode SHA-256"):
            HOST.verify(self.app, tool_runner=fake_device_tool)

        # Restoring executable and tampering evidence fails evidence verification.
        self.exe.write_bytes(candidate.read_bytes())
        (self.evidence / "bundle.nshc").write_bytes(b"corrupted")
        with self.assertRaisesRegex(ValueError, "SHA-256"):
            HOST.verify(self.app, "mixed-screens", self.evidence, tool_runner=fake_device_tool)

    def test_runner_lock_provenance_and_arbitrary_stage_paths(self):
        root_lock = self.root / "root.lock"
        root_lock.write_text(
            'version = 4\n\n'
            '[[package]]\nname = "log"\nversion = "0.4.35"\n'
            'source = "registry+https://github.com/rust-lang/crates.io-index"\n'
            'checksum = "aaa"\n',
            encoding="utf-8",
        )
        runner_lock = self.root / "runner.lock"
        runner_lock.write_text(
            'version = 4\n\n'
            '[[package]]\nname = "log"\nversion = "0.4.35"\n'
            'source = "registry+https://github.com/rust-lang/crates.io-index"\n'
            'checksum = "aaa"\n\n'
            '[[package]]\nname = "patina-ios-release"\nversion = "0.1.0"\n',
            encoding="utf-8",
        )
        HOST.verify_runner_lock(runner_lock, root_lock)

        # Unpinned extra package rejected.
        extra_lock = self.root / "extra.lock"
        extra_lock.write_text(
            runner_lock.read_text(encoding="utf-8")
            + '\n[[package]]\nname = "rogue"\nversion = "0.1.0"\n',
            encoding="utf-8",
        )
        with self.assertRaisesRegex(ValueError, "unpinned package rogue"):
            HOST.verify_runner_lock(extra_lock, root_lock)

        # Checksum drift rejected.
        drift_lock = self.root / "drift.lock"
        drift_lock.write_text(
            runner_lock.read_text(encoding="utf-8").replace('checksum = "aaa"', 'checksum = "bbb"'),
            encoding="utf-8",
        )
        with self.assertRaisesRegex(ValueError, "drifted from root Cargo.lock"):
            HOST.verify_runner_lock(drift_lock, root_lock)

        # Staging manifest rewrites relative paths for arbitrary evidence directory depths.
        staged = self.root / "deep/nested/evidence/runner"
        staged.mkdir(parents=True)
        (staged / "Cargo.toml").write_text(
            (ROOT / "mixed/ios/release-runner/Cargo.toml").read_text(encoding="utf-8"),
            encoding="utf-8",
        )
        rewritten = HOST.stage_runner_manifest(staged).read_text(encoding="utf-8")
        self.assertIn(str(ROOT / "crates/iptv-app"), rewritten)
        self.assertIn(f"{ROOT.parent / 'nsh-patina'}/crates/nsh-platform-ios", rewritten)
        self.assertNotIn("../../../crates/iptv-app", rewritten)
        self.assertNotIn("../../../../nsh-patina/", rewritten)

    def test_checked_release_runner_enforces_release_profile_and_rejects_fixtures(self):
        manifest = self.root / "runner/Cargo.toml"
        exe = self.root / "patina-ios-release"
        base_records = [
            {
                "reason": "compiler-artifact",
                "manifest_path": str(ROOT / "crates/iptv-app/Cargo.toml"),
                "target": {"name": "iptv_app", "kind": ["lib"]},
                "features": ["mixed-screens"],
            },
            {
                "reason": "compiler-artifact",
                "manifest_path": str(HOST.NSH / "crates/nsh-platform-ios/Cargo.toml"),
                "target": {"name": "nsh_platform_ios", "kind": ["lib"]},
                "features": ["js", "svg"],
            },
            {
                "reason": "compiler-artifact",
                "manifest_path": str(HOST.NSH / "crates/nsh-engine/Cargo.toml"),
                "target": {"name": "nsh_engine", "kind": ["lib"]},
                "features": ["js-core"],
            },
            {
                "reason": "compiler-artifact",
                "manifest_path": str(manifest),
                "target": {"name": HOST.RUNNER, "kind": ["bin"]},
                "features": [],
                "profile": {"test": False, "debug_assertions": False, "opt_level": "3"},
                "executable": str(exe),
            },
        ]
        built, opt_level, _ = HOST.checked_release_runner(base_records, manifest)
        self.assertEqual(built, exe)
        self.assertEqual(opt_level, "3")

        # Debug profile rejected.
        bad_debug = [dict(r) for r in base_records]
        bad_debug[-1]["profile"] = {"test": False, "debug_assertions": True, "opt_level": "0"}
        with self.assertRaisesRegex(ValueError, "release profile"):
            HOST.checked_release_runner(bad_debug, manifest)

        # Fixture feature rejected.
        bad_fixture = [dict(r) for r in base_records]
        bad_fixture[0]["features"] = ["mixed-screens", "test-support"]
        with self.assertRaisesRegex(ValueError, "fixture"):
            HOST.checked_release_runner(bad_fixture, manifest)

    def test_check_preflight_device_enforces_screens_and_rejects_fixtures(self):
        good = {
            "iptv-app": {"mixed-screens"},
            "nsh-platform-ios": {"js"},
            "nsh-engine": {"js-core"},
        }
        with mock.patch.object(HOST, "resolved_features", return_value=good) as resolved:
            HOST.check_preflight_device()
            resolved.assert_called_once_with(HOST.TARGET, HOST.IOS_FEATURES)

        for label, bad, pattern in (
            ("missing mixed-screens", {**good, "iptv-app": set()}, "missing iptv-app/mixed-screens"),
            ("mixed-pilot", {**good, "iptv-app": {"mixed-screens", "mixed-pilot"}}, "mixed-pilot"),
            ("missing ios js", {**good, "nsh-platform-ios": set()}, "missing nsh-platform-ios/js"),
            ("fixture", {**good, "iptv-app": {"mixed-screens", "test-support"}}, "unexpected fixture"),
        ):
            with self.subTest(case=label), mock.patch.object(HOST, "resolved_features", return_value=bad):
                with self.assertRaisesRegex(ValueError, pattern):
                    HOST.check_preflight_device()

    def test_notices_audit_and_require_quickjs_inventory_entries(self):
        notices = self.root / "notices"
        notices.mkdir()
        cmds = HOST.notice_commands(notices, {"IPTV_DENY_ADVISORIES": "false"})
        self.assertIn("--features", cmds["deny"])
        self.assertIn(HOST.IOS_FEATURES, cmds["deny"])
        self.assertIn("bans", cmds["deny"])
        # cargo-deny accepts --config as a global option, not after `check`.
        for advisories in ("true", "false"):
            deny = HOST.notice_commands(notices, {"IPTV_DENY_ADVISORIES": advisories})["deny"]
            config, check = deny.index("--config"), deny.index("check")
            self.assertEqual(deny[config + 1], "deny.toml")
            self.assertLess(config, check)
        self.assertIn(HOST.IOS_WORKSPACE_FEATURES, cmds["about"])
        self.assertIn(HOST.IOS_WORKSPACE_FEATURES, cmds["metadata"])

        # Missing quickjs-jit in generated inventory fails closed.
        def fake_run(cmd, **kwargs):
            if "about" in cmd:
                return subprocess.CompletedProcess(cmd, 0, stdout="<html>notices</html>", stderr="")
            if "metadata" in cmd:
                return subprocess.CompletedProcess(cmd, 0, stdout="{}", stderr="")
            if any("component-inventory.py" in str(a) for a in cmd):
                return subprocess.CompletedProcess(
                    cmd, 0, stdout=json.dumps({"components": [{"name": "nsh-js"}]}), stderr=""
                )
            return subprocess.CompletedProcess(cmd, 0, stdout="", stderr="")

        with mock.patch.object(HOST.subprocess, "run", side_effect=fake_run):
            for mode in HOST.MODES:
                with self.subTest(mode=mode), self.assertRaisesRegex(ValueError, "quickjs-jit"):
                    HOST.update_notices(mode, notices)

    def test_ios_scripts_and_runner_contracts(self):
        prepare = (ROOT / "tools/ci/prepare-ios.sh").read_text(encoding="utf-8")
        self.assertIn("renderer=${PATINA_IOS_RENDERER-mixed-screens}", prepare)
        # Unsigned candidates run independently of the normal host check.
        fetch = prepare.index("cargo tree --locked -p iptv-app --features mixed-screens,nsh-platform-ios/js --target aarch64-apple-ios")
        self.assertLess(prepare.index("ios-release-host.py validate"), fetch)
        self.assertLess(fetch, prepare.index("ios-release-host.py prepare"))
        self.assertLess(
            prepare.index("ios-release-host.py validate"),
            prepare.index('"$NSH" package . --target ios'),
        )
        self.assertLess(
            prepare.index("ios-release-host.py prepare"),
            prepare.index("bash tools/ci/notices.sh"),
        )
        self.assertLess(
            prepare.index("ios-release-host.py notices"),
            prepare.index("cp -R target/notices target/ios/Patina.app/notices"),
        )
        self.assertIn('ios-release-host.py verify target/ios/Patina.app --mode "$renderer" --evidence "$evidence"', prepare)
        self.assertNotIn('if [ "$renderer" = mixed-screens ]', prepare)

        package = (ROOT / "tools/ci/package-ios.sh").read_text(encoding="utf-8")
        self.assertIn("renderer=${PATINA_IOS_RENDERER-mixed-screens}", package)
        unsigned = package.index('ios-release-host.py verify target/ios/Patina.app --mode "$renderer"')
        self.assertLess(unsigned, package.index("security create-keychain"))
        signed = package.index('ios-release-host.py verify target/ipa/Payload/Patina.app --mode "$renderer"')
        self.assertLess(package.index("codesign --verify"), signed)
        self.assertLess(package.index("cp -R target/ios/Patina.app"), signed)
        self.assertLess(signed, package.index("zip -qry"))

        check = (ROOT / "tools/ci/check-ios.sh").read_text(encoding="utf-8")
        # A cold runner needs the Screens dependencies before the offline tree check.
        self.assertLess(
            check.index("cargo check --locked -p iptv-app --lib --features mixed-screens,nsh-platform-ios/js --target aarch64-apple-ios"),
            check.index("mixed/ios/preflight.py --target aarch64-apple-ios"),
        )

    def test_ios_release_is_embedded_only(self):
        # Both renderer modes ship the same custom launcher. The stock iOS
        # launcher selects downloaded packages and platform defaults enable updater.
        self.assertNotIn("updater", self.manifest)
        runner_toml = (HOST.RUNNER_SOURCE / "Cargo.toml").read_text(encoding="utf-8")
        self.assertNotIn("nsh-ios-app", runner_toml)
        runner = tomllib.loads(runner_toml)
        device = runner["target"]['cfg(all(target_os = "ios", not(target_abi = "sim")))']

        # Cargo unifies the runner's platform features with iptv-app's.
        workspace = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))
        app = tomllib.loads((ROOT / "crates/iptv-app/Cargo.toml").read_text(encoding="utf-8"))
        ios = app["target"]['cfg(target_os = "ios")']
        for source, table in (("runner", device), ("workspace", workspace["workspace"]), ("app", ios)):
            with self.subTest(source=source):
                platform = table["dependencies"]["nsh-platform-ios"]
                if source == "app":
                    self.assertTrue(platform["workspace"])
                    self.assertIs(platform.get("default-features", False), False)
                else:
                    self.assertIs(platform["default-features"], False)
                for feature in ("default", "dev", "updater"):
                    self.assertNotIn(feature, platform.get("features", []))

        runner_main = (HOST.RUNNER_SOURCE / "src/main.rs").read_text(encoding="utf-8")
        self.assertIn("patina-ios-release-host-v1", runner_main)
        self.assertIn("iptv_app::mixed::screens_registry()", runner_main)
        self.assertIn("iptv_app::components", runner_main)
        self.assertIn("match embedded_bytecode()", runner_main)
        self.assertIn("nsh_platform_ios::Bundle::bytecode(bytecode.to_vec())", runner_main)
        self.assertIn("nsh_platform_ios::run_app(nsh_platform_ios::AppSource::Bundle(bundle)", runner_main)
        self.assertNotIn("updates::launch", runner_main)


if __name__ == "__main__":
    unittest.main()
