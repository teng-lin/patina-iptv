"""Portable controls for the standalone iOS build's artifact checks."""

import json
import os
from pathlib import Path
import plistlib
import re
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

import build_ios
from mixed.desktop_artifact import SHARED_SCREENS_RENDERERS
from mixed.mobile_library import (
    ANDROID_EXIT_MARKER, ANDROID_UPDATES_MARKERS, DESKTOP_NAVIGATION_MARKERS, DESKTOP_PIP_MARKERS,
    MOBILE_RENDERER_MARKERS, MOBILE_CONTENT_MARKERS, MOBILE_MARKERS, MOBILE_PILOTS,
    MOBILE_SLOTS, SPORTS_STALE_MARKERS,
    RECOVERY_BRIDGE_MARKERS, RECOVERY_IDS,
)


class ArtifactIdentity(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.scratch = Path(temporary.name)
        self.manifest = (self.scratch / "Cargo.toml").resolve()

    def cargo_records(self, runner_manifest=None):
        runner_manifest = self.manifest if runner_manifest is None else runner_manifest
        manifests = {
            build_ios.ROOT / "crates/iptv-app/Cargo.toml": "mixed-screens",
            build_ios.NSH / "crates/nsh-ios-app/Cargo.toml": "js",
            build_ios.NSH / "crates/nsh-platform-ios/Cargo.toml": "js",
            build_ios.NSH / "crates/nsh-engine/Cargo.toml": "js-core",
        }
        artifacts = [
            {
                "reason": "compiler-artifact",
                "manifest_path": str(path),
                "features": [feature],
                "target": {"kind": ["lib"], "name": path.parent.name},
                "executable": None,
            }
            for path, feature in manifests.items()
        ]
        return artifacts + [{
            "reason": "compiler-artifact",
            "manifest_path": str(runner_manifest),
            "features": [],
            "target": {"kind": ["bin"], "name": build_ios.RUNNER},
            "profile": {"opt_level": "0", "debug_assertions": True, "test": False},
            "executable": str(runner_manifest.parent / build_ios.RUNNER),
        }]

    def test_requires_native_broker_and_ios_js(self):
        records = self.cargo_records()
        self.assertEqual(
            build_ios.checked_runner(records, self.manifest), self.manifest.parent / build_ios.RUNNER
        )
        records[0]["features"].append("test-support")
        with self.assertRaisesRegex(ValueError, "test-support"):
            build_ios.checked_runner(records, self.manifest)
        records[0]["features"].remove("test-support")
        records[2]["features"] = ["svg"]
        with self.assertRaisesRegex(ValueError, "nsh-platform-ios"):
            build_ios.checked_runner(records, self.manifest)

    def test_transitive_fixture_features_and_harness_are_rejected(self):
        for crate, features in (
            ("iptv-runtime", ["native", "test-pin-cost"]),
            ("iptv-import", ["work-ledger"]),
            ("iptv-store-sqlite", ["test-support"]),
            ("iptv-test-headless", []),
            ("nsh-testing", ["agent"]),
        ):
            with self.subTest(crate=crate, features=features):
                records = self.cargo_records()
                records.insert(-1, {
                    "reason": "compiler-artifact",
                    "manifest_path": str(build_ios.ROOT / "crates" / crate / "Cargo.toml"),
                    "features": features,
                    "target": {"kind": ["lib"], "name": crate.replace("-", "_")},
                    "executable": None,
                })
                with self.assertRaisesRegex(ValueError, crate):
                    build_ios.checked_runner(records, self.manifest)

    def test_requires_full_screens_without_pilot_or_runner_features(self):
        records = self.cargo_records()
        records[0]["features"].clear()
        with self.assertRaisesRegex(ValueError, "Unexpected features for iptv-app"):
            build_ios.checked_runner(records, self.manifest)
        records[0]["features"] = ["mixed-screens", "mixed-pilot"]
        with self.assertRaisesRegex(ValueError, "mixed-pilot"):
            build_ios.checked_runner(records, self.manifest)
        records[0]["features"] = ["mixed-screens"]
        records[-1]["features"] = ["screens"]
        with self.assertRaisesRegex(ValueError, "Unexpected simulator runner features"):
            build_ios.checked_runner(records, self.manifest)

    def test_requires_the_dev_simulator_profile(self):
        records = self.cargo_records()
        records[-1]["profile"]["opt_level"] = "3"
        with self.assertRaisesRegex(ValueError, "simulator dev profile"):
            build_ios.checked_runner(records, self.manifest)

    def test_mobile_screens_bundle_checks_required_and_forbidden_bindings(self):
        settings = 'nativeModule("patina/desktop").SettingsBridge; primarySettingsOnly; renderSettings; "tsx-settings";'
        screens = (
            settings + " SearchPilot; RecordingsPilot; SportsPilot; ({renderRecordings:recordingsChrome}); renderGuideInspect; "
            '"tsx-search-title"; "tsx-search-results"; "tsx-search-status"; "tsx-sports"; '
            '"tsx-recordings"; "recording-delete-confirmation";'
            "renderSports; renderSearchTitle; renderSearchControls; renderSearchHint; "
            "renderSearchHistory; renderSearchResults; renderGuideInspect; "
            "renderMissingFavoritesBanner; renderPlayerStatus; renderPlayerInfo; "
            '"missing-favorites-review"; "missing-favorites-dismiss"; '
            "renderGuideAssignTitle; renderGuideAssignActions; "
            "renderChannelPickerTitle; renderChannelPickerActions; "
            "renderMenu; renderPlaylistMenu; renderDescription; "
            "renderGuideHeader; renderGuideRuler; renderGuideEmpty; "
            "renderCustomGroups; renderRemoteEditor; "
            + "; ".join((
                *MOBILE_PILOTS, *MOBILE_RENDERER_MARKERS,
                *RECOVERY_BRIDGE_MARKERS,
                *(f"`{id_}`" for id_ in (*MOBILE_SLOTS.values(), *RECOVERY_IDS)),
                *(f"`{marker}`" for marker in MOBILE_CONTENT_MARKERS),
            )) + ";({" + ",".join(f"{prop}:renderer" for prop, _ in SHARED_SCREENS_RENDERERS) + "});"
        )
        bundle = self.scratch / "bundle"
        bundle.mkdir()
        js = bundle / "bundle.js"
        (bundle / "bundle.nshc").write_bytes(b"synthetic bytecode")

        def assert_rejected(content, pattern):
            js.write_text(content)
            with self.assertRaisesRegex(ValueError, pattern):
                build_ios.check_bundle(bundle)

        assert_rejected(settings, "missing SearchPilot")
        js.write_text(screens)
        build_ios.check_bundle(bundle)
        for original, changed, expected in (
            ("renderRecordings:recordingsChrome", "renderRecordings:undefined", "renderRecordings"),
            ('"recording-delete-confirmation"', '"recording-delete-confirmation-placeholder"',
             "recording-delete-confirmation"),
        ):
            with self.subTest(changed=changed):
                self.assertIn(original, screens)
                assert_rejected(screens.replace(original, changed), expected)
        # iOS can carry the shared exit-renderer prop without Android's visual marker.
        js.write_text(screens + ";({playlistMenu:() => null,renderExitConfirmation:undefined});")
        build_ios.check_bundle(bundle)
        # The shared Sports layouts draw the preview and rail on mobile too.
        js.write_text(screens + '"tsx-sports-preview"; "tsx-sports-rail";')
        build_ios.check_bundle(bundle)
        for token in (
            "renderSportsPreview", "renderSportsRail",
            ANDROID_EXIT_MARKER, *ANDROID_UPDATES_MARKERS, "nsh/desktop", "peerSettings", "NativeGuideGrid",
            "peerGuideInspect", "peerGuideSources", "guideAssignPeer", "channelPickerPeer",
            "peerPlayBar", "peerPlayerPanel", "peerToast",
            *DESKTOP_NAVIGATION_MARKERS, *SPORTS_STALE_MARKERS, *DESKTOP_PIP_MARKERS,
        ):
            with self.subTest(token=token):
                assert_rejected(f'{screens} "{token}";', token)
        assert_rejected(screens.replace("primarySettingsOnly;", ""), "missing primarySettingsOnly")
        for value in ("false", "!1", "0"):
            with self.subTest(value=value):
                assert_rejected(
                    screens.replace("primarySettingsOnly;", f"({{primarySettingsOnly:{value}}});"),
                    "primarySettingsOnly",
                )
        for marker in (*MOBILE_MARKERS, *MOBILE_CONTENT_MARKERS, "renderSports"):
            with self.subTest(marker=marker):
                literal = f"`{marker}`" if marker in (*MOBILE_SLOTS.values(), *RECOVERY_IDS) else marker
                assert_rejected(screens.replace(literal, ""), f"missing {marker}")
        for prop, _ in SHARED_SCREENS_RENDERERS:
            with self.subTest(binding=prop):
                assert_rejected(screens.replace(f"{prop}:renderer", f"{prop}:undefined"), f"renderer binding: {prop}")
        for control in ("missing-favorites-review", "missing-favorites-dismiss"):
            with self.subTest(control=control):
                assert_rejected(screens.replace(f'"{control}"', f'"{control}-placeholder"'), f"missing {control}")
        for prop in (
            "guideHeaderDetails", "guideRulerLabel", "guideEmptyState",
            "playerStatus", "startupRecovery",
        ):
            for binding in (f"get {prop}(){{return null}}", f"{prop}:null"):
                with self.subTest(prop=prop, binding=binding):
                    assert_rejected(screens + f";({{{binding}}});", f"stale renderer prop {prop}")
        for stale in (
            "get guideInspect(){}",
            "get guideAssignTitle(){}",
            "get channelPickerActions(){}",
            "get guideRepair(){}",
            "get playlists(){}",
            "get playlistsModal(){}",
            "get customGroups(){}",
            "get remoteEditor(){}",
            "get searchTitle(){}",
            "guideInspect:ae",
            "missingFavoritesBanner:ae",
            "vodBrowse:ae",
            "exitConfirmation:ae",
            "vodDetail:ae",
        ):
            with self.subTest(stale=stale):
                assert_rejected(f"{screens} {stale}", "stale renderer prop")

    def test_requires_the_selected_runner_manifest(self):
        records = self.cargo_records()
        records[-1]["manifest_path"] = str(self.manifest.parent / "other/Cargo.toml")
        with self.assertRaisesRegex(ValueError, "expected mixed simulator runner"):
            build_ios.checked_runner(records, self.manifest)

    def test_rejects_changed_payload_and_bundle_id(self):
        app_id = "org.example.synthetic"
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            bundle = root / "staged"
            app = root / "Pilot.app"
            bundle.mkdir()
            (app / "nsh").mkdir(parents=True)
            (app / "Info.plist").write_bytes(plistlib.dumps({
                "CFBundleIdentifier": app_id,
                "CFBundleExecutable": build_ios.RUNNER,
                "CFBundleSupportedPlatforms": ["iPhoneSimulator"],
            }))
            (app / "nsh/app.json").write_text(json.dumps({"id": app_id}))
            (bundle / "bundle.nshc").write_bytes(b"synthetic Screens bytecode")
            (bundle / "bundle.js").write_bytes(b"synthetic Screens JavaScript")
            build_ios.write_renderer_marker(app, bundle, "mixed-screens")
            bytecode = app / "nsh/bundle.nshc"
            bytecode.write_bytes((bundle / "bundle.nshc").read_bytes())
            build_ios.check_payload(app, bundle, app_id, "mixed-screens")

            bytecode.write_bytes(b"different Screens bytecode")
            with self.assertRaisesRegex(ValueError, "bytecode differs"):
                build_ios.check_payload(app, bundle, app_id, "mixed-screens")
            bytecode.write_bytes((bundle / "bundle.nshc").read_bytes())
            (app / "nsh/app.json").write_text(json.dumps({"id": "org.example.other"}))
            with self.assertRaisesRegex(ValueError, "simulator identity"):
                build_ios.check_payload(app, bundle, app_id, "mixed-screens")


class RendererSelection(unittest.TestCase):
    config = {"id": "org.example.synthetic", "schemes": ["synthetic"], "name": "Synthetic"}

    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.scratch = Path(temporary.name)

    def app(self, bundle, renderer):
        app = self.scratch / "Pilot.app"
        (app / "nsh").mkdir(parents=True)
        (app / "Info.plist").write_bytes(plistlib.dumps({
            "CFBundleIdentifier": "org.example.synthetic",
            "CFBundleExecutable": build_ios.RUNNER,
            "CFBundleSupportedPlatforms": ["iPhoneSimulator"],
        }))
        (app / "nsh/app.json").write_text(json.dumps({"id": "org.example.synthetic"}))
        (app / "nsh/bundle.nshc").write_bytes((bundle / "bundle.nshc").read_bytes())
        build_ios.write_renderer_marker(app, bundle, renderer)
        return app

    def test_selection_defaults_to_current_and_rejects_unknown_renderers(self):
        self.assertEqual(build_ios.selected_renderer({}), "mixed-screens")
        self.assertEqual(
            build_ios.selected_renderer({"PATINA_IOS_RENDERER": "previous-tsx"}), "previous-tsx"
        )
        for bad in ("", "rust", "previous"):
            with self.subTest(bad=bad), self.assertRaisesRegex(ValueError, "PATINA_IOS_RENDERER"):
                build_ios.selected_renderer({"PATINA_IOS_RENDERER": bad})

    def test_previous_restores_the_pinned_pair_without_the_compiler(self):
        with mock.patch.object(build_ios, "run", side_effect=AssertionError("compiled")):
            bundle = build_ios.select_bundle("previous-tsx", None, self.scratch, self.config)
        pinned = build_ios.verified_files("ios")
        self.assertEqual((bundle / "bundle.js").read_bytes(), pinned["js"])
        self.assertEqual((bundle / "bundle.nshc").read_bytes(), pinned["nshc"])
        # The package copies this directory, and the runner needs its identity.
        self.assertEqual(
            json.loads((bundle / "app.json").read_text()),
            {"id": "org.example.synthetic", "schemes": ["synthetic"]},
        )

    def test_current_renderer_compiles_the_checkout(self):
        with mock.patch.object(build_ios, "bundle_ui") as compile_ui:
            self.assertEqual(
                build_ios.select_bundle("mixed-screens", "cli", self.scratch, {}),
                compile_ui.return_value,
            )
        compile_ui.assert_called_once_with("cli", self.scratch, {})

    def test_previous_payload_must_match_the_pin(self):
        bundle = build_ios.select_bundle("previous-tsx", None, self.scratch, self.config)
        app = self.app(bundle, "previous-tsx")
        build_ios.check_payload(app, bundle, "org.example.synthetic", "previous-tsx")
        for name in ("bundle.js", "bundle.nshc"):
            with self.subTest(name=name):
                original = (bundle / name).read_bytes()
                # The stage, package and marker agree. Only the pin can reject this pair.
                (bundle / name).write_bytes(original + b" ")
                (app / "nsh/bundle.nshc").write_bytes((bundle / "bundle.nshc").read_bytes())
                build_ios.write_renderer_marker(app, bundle, "previous-tsx")
                with self.assertRaisesRegex(ValueError, "verified pin"):
                    build_ios.check_payload(app, bundle, "org.example.synthetic", "previous-tsx")
                (bundle / name).write_bytes(original)

    def test_payload_marker_must_name_the_selected_renderer_and_digests(self):
        bundle = self.scratch / "bundle"
        bundle.mkdir()
        (bundle / "bundle.js").write_bytes(b"synthetic JavaScript")
        (bundle / "bundle.nshc").write_bytes(b"synthetic bytecode")
        app = self.app(bundle, "mixed-screens")
        build_ios.check_payload(app, bundle, "org.example.synthetic", "mixed-screens")
        marker = app / build_ios.MARKER_REL
        original = json.loads(marker.read_text())
        for key in ("renderer", "js_sha256", "bundle_sha256"):
            with self.subTest(key=key):
                marker.write_text(json.dumps({**original, key: "0" * 64}))
                with self.assertRaisesRegex(ValueError, "renderer marker"):
                    build_ios.check_payload(app, bundle, "org.example.synthetic", "mixed-screens")


class PinnedCompiler(unittest.TestCase):
    def pinned_repo(self, toolchain="synthetic-pinned"):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        scratch = Path(temporary.name)
        root = scratch / "repo"
        root.mkdir()
        (root / "Cargo.lock").write_text("version = 4\n")
        (root / "rust-toolchain.toml").write_text(f'[toolchain]\nchannel = "{toolchain}"\n')
        return root, root / "target/mixed-ios", scratch / "mpvkit"

    def test_runner_uses_pinned_cargo_and_rustc_in_private_workspace(self):
        toolchain = "synthetic-pinned"
        root, build, mpvkit = self.pinned_repo(toolchain)

        def pinned_executable(args):
            self.assertEqual(args[:4], ["rustup", "which", "--toolchain", toolchain])
            return f"/synthetic/pinned/{args[-1]}"

        with (
            mock.patch.object(build_ios, "ROOT", root),
            mock.patch.object(build_ios, "BUILD", build),
            mock.patch.object(build_ios, "output", side_effect=pinned_executable) as which,
            mock.patch.object(build_ios, "run", return_value=subprocess.CompletedProcess(
                [], 0, stdout="iptv-app v0.1.0|mixed-screens\niptv-runtime v0.1.0|native\n"
            )) as run,
            mock.patch.object(build_ios, "checked_runner", return_value=build / "binary"),
            mock.patch.dict(os.environ, {"RUSTC": "/synthetic/wrong/rustc", "PATINA_AIRPLAY_PROBE": "1"}),
        ):
            self.assertEqual(build_ios.build_runner(mpvkit), build / "binary")
        which.assert_any_call(["rustup", "which", "--toolchain", toolchain, "cargo"])
        which.assert_any_call(["rustup", "which", "--toolchain", toolchain, "rustc"])
        self.assertEqual(run.call_count, 2)
        for call in run.call_args_list:
            self.assertEqual(call.args[0][0], "/synthetic/pinned/cargo")
            self.assertEqual(call.kwargs["env"]["RUSTC"], "/synthetic/pinned/rustc")
            self.assertEqual(call.kwargs["env"]["RUSTUP_TOOLCHAIN"], toolchain)
            self.assertIn("--offline", call.args[0])
            self.assertNotIn("PATINA_AIRPLAY_PROBE", call.kwargs["env"])
        self.assertEqual(run.call_args_list[0].args[0][run.call_args_list[0].args[0].index("-e") + 1], "normal,features")
        command = run.call_args_list[-1].args[0]
        self.assertIn("--locked", command)
        self.assertNotIn("--features", command)
        self.assertEqual(command[command.index("--target-dir") + 1], build / "cargo")

    def test_transitive_feature_leak_stops_before_build(self):
        root, build, mpvkit = self.pinned_repo()
        graph = "iptv-app v0.1.0|mixed-screens\niptv-runtime v0.1.0|native,test-pin-cost\n"
        with (
            mock.patch.object(build_ios, "ROOT", root),
            mock.patch.object(build_ios, "BUILD", build),
            mock.patch.object(build_ios, "output", return_value="/synthetic/pinned/tool"),
            mock.patch.object(build_ios, "run", return_value=subprocess.CompletedProcess(
                [], 0, stdout=graph,
            )) as run,
        ):
            with self.assertRaisesRegex(ValueError, "iptv-runtime/test-pin-cost"):
                build_ios.build_runner(mpvkit)
            run.assert_called_once()
            command = run.call_args.args[0]
            self.assertEqual(command[1], "tree")
            self.assertNotIn("--features", command)

    def test_mobile_source_and_wrapper_reject_desktop_and_stale_slots(self):
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            source, wrapper = root / "MobileScreens.tsx", root / "Screens.tsx"
            original = (build_ios.ROOT / "mixed/MobileScreens.tsx").read_text()
            original_wrapper = (build_ios.ROOT / "mixed/ios/Screens.tsx").read_text()
            source.write_text(original)
            wrapper.write_text(original_wrapper)
            build_ios.check_entry_source(source, wrapper_path=wrapper)
            for mutation in ("<Window />", "peerPlayBar={null}", "guideAssignTitle={null}",
                             "missingFavoritesBanner={null}", "vodBrowse={null}", "exitConfirmation={null}",
                             "guideHeaderDetails={null}", "guideRulerLabel={null}", "guideEmptyState={null}",
                             "playerStatus={null}", "startupRecovery={null}",
                             "renderSportsRail={null}", '<View testID="tsx-sports-rail" />'):
                with self.subTest(mutation=mutation):
                    source.write_text(original + "\n" + mutation)
                    with self.assertRaisesRegex(ValueError, "must not include"):
                        build_ios.check_entry_source(source, wrapper_path=wrapper)
            source.write_text(original)
            for mutation in ('<View testID="tsx-exit-confirmation" />', '<Window />'):
                with self.subTest(mutation=mutation):
                    wrapper.write_text(original_wrapper + "\n" + mutation)
                    with self.assertRaisesRegex(ValueError, "must not include"):
                        build_ios.check_entry_source(source, wrapper_path=wrapper)
                    # Verify the real bundling entry refuses this wrapper before invoking the compiler.
                    with tempfile.TemporaryDirectory(dir=root) as stage, \
                            mock.patch.object(build_ios, "__file__", str(root / "build_ios.py")), \
                            mock.patch.object(build_ios, "run") as run:
                        with self.assertRaisesRegex(ValueError, "must not include"):
                            build_ios.bundle_ui("unused", Path(stage), {})
                        run.assert_not_called()

    def test_primary_settings_only_source_mutations_are_rejected(self):
        source = build_ios.ROOT / "mixed/MobileScreens.tsx"
        wrapper = build_ios.ROOT / "mixed/ios/Screens.tsx"
        build_ios.check_entry_source(source, wrapper_path=wrapper)
        original = source.read_text(encoding="utf-8")
        with tempfile.TemporaryDirectory() as scratch:
            mutated = Path(scratch) / source.name
            for spoof in (
                "// primarySettingsOnly={true}\nprimarySettingsOnly={allowPeers}",
                "{/* primarySettingsOnly={true} */}\nprimarySettingsOnly={allowPeers}",
                'primarySettingsOnly={"primarySettingsOnly={true}"}',
            ):
                with self.subTest(spoof=spoof):
                    mutated.write_text(original.replace("primarySettingsOnly={true}", spoof))
                    with self.assertRaisesRegex(ValueError, "primarySettingsOnly"):
                        build_ios.check_entry_source(mutated, wrapper_path=wrapper)
            mutated.write_text(original.replace("primarySettingsOnly={true}", ""))
            with self.assertRaisesRegex(ValueError, r"missing 'primarySettingsOnly=\{true\}'"):
                build_ios.check_entry_source(mutated, wrapper_path=wrapper)
            mutated.write_text(original.replace("primarySettingsOnly={true}", "primarySettingsOnly={false}"))
            with self.assertRaisesRegex(ValueError, r"must not include 'primarySettingsOnly=\{false\}'"):
                build_ios.check_entry_source(mutated, wrapper_path=wrapper)


class BundleCli(unittest.TestCase):
    def test_bundle_only_uses_default_bundle_builder(self):
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            cli = root / "nsh"
            config = root / "nsh.json"
            config.write_text('{"id":"org.example.synthetic"}')
            with (
                mock.patch.object(sys, "argv", ["build_ios.py", "--nsh", str(cli), "--bundle-only"]),
                mock.patch.object(build_ios, "BUILD", root / "target"),
                mock.patch.object(build_ios, "SHIPPING", config),
                mock.patch.object(build_ios, "pinned_revision", return_value="synthetic"),
                mock.patch.object(build_ios, "check_cli"),
                mock.patch.object(build_ios, "bundle_ui") as build,
            ):
                build_ios.main()
            build.assert_called_once()
            self.assertEqual(build.call_args.args[0], cli.resolve())
            self.assertEqual(build.call_args.args[2], {"id": "org.example.synthetic"})
            self.assertEqual(build.call_args.kwargs, {})

    def test_obsolete_screens_flag_is_rejected(self):
        with (
            mock.patch.object(sys, "argv", ["build_ios.py", "--nsh", "unused", "--bundle-only", "--screens"]),
            mock.patch.object(build_ios, "bundle_ui") as build,
            mock.patch("sys.stderr"),
        ):
            with self.assertRaises(SystemExit) as exited:
                build_ios.main()
        self.assertEqual(exited.exception.code, 2)
        build.assert_not_called()

    def test_staged_sources_cover_every_mobile_import(self):
        mixed = build_ios.ROOT / "mixed"
        seen, pending = set(), ["MobileScreens.tsx"]
        while pending:
            name = pending.pop()
            if name in seen:
                continue
            seen.add(name)
            source = (mixed / name).read_text(encoding="utf-8")
            for module in re.findall(r'(?:from\s+|import\()"\./([^"]+)"', source):
                found = [module + ext for ext in (".tsx", ".ts", ".d.ts") if (mixed / (module + ext)).is_file()]
                if module.endswith(".js"):
                    # A bundled guide is plain JavaScript beside its declaration.
                    seen.update((module, module.removesuffix(".js") + ".d.ts"))
                    continue
                self.assertTrue(found, f"{name} imports ./{module}")
                pending.append(found[0])
        self.assertIn("ScreenSlot.tsx", seen)
        self.assertEqual(sorted(seen - set(build_ios.MOBILE_SCREENS_TSX)), [])

    def test_obsolete_screens_keyword_is_rejected_before_staging(self):
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            stage = root / "stage"
            for value in (False, True):
                with self.subTest(fn="bundle_ui", screens=value), self.assertRaises(TypeError):
                    build_ios.bundle_ui("unused", stage, {}, screens=value)
                with self.subTest(fn="check_bundle", screens=value), self.assertRaises(TypeError):
                    build_ios.check_bundle(stage, screens=value)
                with self.subTest(fn="check_fixture_isolation", screens=value), self.assertRaises(TypeError):
                    build_ios.check_fixture_isolation({}, screens=value)
                with self.subTest(fn="app_feature_problems", screens=value), self.assertRaises(TypeError):
                    build_ios.app_feature_problems(set(), screens=value)
            self.assertFalse(stage.exists())


if __name__ == "__main__":
    unittest.main()
