"""Portable controls for the standalone iOS build's artifact checks."""

import json
import os
from pathlib import Path
import plistlib
import subprocess
import tempfile
import unittest
from unittest import mock

import build_ios
from mixed.desktop_artifact import SHARED_SCREENS_RENDERERS
from mixed.mobile_library import (
    ANDROID_EXIT_MARKER, ANDROID_EXIT_PROP, ANDROID_UPDATES_MARKERS, DESKTOP_NAVIGATION_MARKERS, DESKTOP_PIP_MARKERS,
    EDITOR_SLOTS,
    MOBILE_RENDERER_MARKERS, MOBILE_CONTENT_MARKERS, MOBILE_MARKERS, MOBILE_PILOTS,
    MOBILE_SLOTS, NAVIGATION_SLOTS, PLAYBACK_SLOTS, SPORTS_STALE_MARKERS,
    RECOVERY_BRIDGE_MARKERS, RECOVERY_IDS, RECOVERY_MARKERS,
)


class ArtifactIdentity(unittest.TestCase):
    def cargo_records(self, runner_manifest):
        manifests = {
            build_ios.ROOT / "crates/iptv-app/Cargo.toml": "mixed-ui",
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
        with tempfile.TemporaryDirectory() as scratch:
            manifest = (Path(scratch) / "Cargo.toml").resolve()
            records = self.cargo_records(manifest)
            self.assertEqual(
                build_ios.checked_runner(records, manifest), manifest.parent / build_ios.RUNNER
            )
            records[0]["features"].append("test-support")
            with self.assertRaisesRegex(ValueError, "test-support"):
                build_ios.checked_runner(records, manifest)
            records[0]["features"].remove("test-support")
            records[2]["features"] = ["svg"]
            with self.assertRaisesRegex(ValueError, "nsh-platform-ios"):
                build_ios.checked_runner(records, manifest)

    def test_transitive_fixture_features_and_harness_are_rejected(self):
        with tempfile.TemporaryDirectory() as scratch:
            manifest = (Path(scratch) / "Cargo.toml").resolve()
            for crate, features in (
                ("iptv-runtime", ["native", "test-pin-cost"]),
                ("iptv-import", ["work-ledger"]),
                ("iptv-store-sqlite", ["test-support"]),
                ("iptv-test-headless", []),
                ("nsh-testing", ["agent"]),
            ):
                with self.subTest(crate=crate, features=features):
                    records = self.cargo_records(manifest)
                    records.insert(-1, {
                        "reason": "compiler-artifact",
                        "manifest_path": str(build_ios.ROOT / "crates" / crate / "Cargo.toml"),
                        "features": features,
                        "target": {"kind": ["lib"], "name": crate.replace("-", "_")},
                        "executable": None,
                    })
                    with self.assertRaisesRegex(ValueError, crate):
                        build_ios.checked_runner(records, manifest)

    def test_settings_runner_rejects_mixed_screen_features(self):
        with tempfile.TemporaryDirectory() as scratch:
            manifest = (Path(scratch) / "Cargo.toml").resolve()
            for feature in ("mixed-screens", "mixed-pilot"):
                with self.subTest(feature=feature):
                    records = self.cargo_records(manifest)
                    records[0]["features"].append(feature)
                    with self.assertRaisesRegex(ValueError, feature):
                        build_ios.checked_runner(records, manifest)

    def test_screens_requires_matching_app_and_runner_features(self):
        with tempfile.TemporaryDirectory() as scratch:
            manifest = (Path(scratch) / "Cargo.toml").resolve()
            records = self.cargo_records(manifest)
            records[-1]["features"] = ["screens"]
            with self.assertRaisesRegex(ValueError, "missing iptv-app/mixed-screens"):
                build_ios.checked_runner(records, manifest, screens=True)

            records[0]["features"].append("mixed-screens")
            self.assertEqual(
                build_ios.checked_runner(records, manifest, screens=True), manifest.parent / build_ios.RUNNER
            )
            with self.assertRaisesRegex(ValueError, "Wrong runner tier"):
                build_ios.checked_runner(records, manifest)

            records.insert(-1, {
                "reason": "compiler-artifact",
                "manifest_path": str(build_ios.ROOT / "crates/iptv-runtime/Cargo.toml"),
                "features": ["native", "test-pin-cost"],
                "target": {"kind": ["lib"], "name": "iptv_runtime"},
                "executable": None,
            })
            with self.assertRaisesRegex(ValueError, "iptv-runtime/test-pin-cost"):
                build_ios.checked_runner(records, manifest, screens=True)

    def test_requires_the_dev_simulator_profile(self):
        with tempfile.TemporaryDirectory() as scratch:
            manifest = (Path(scratch) / "Cargo.toml").resolve()
            records = self.cargo_records(manifest)
            records[-1]["profile"]["opt_level"] = "3"
            with self.assertRaisesRegex(ValueError, "simulator dev profile"):
                build_ios.checked_runner(records, manifest)

    def test_mobile_bundle_tiers_reject_each_other_and_desktop_symbols(self):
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
        with tempfile.TemporaryDirectory() as scratch:
            bundle = Path(scratch)
            js = bundle / "bundle.js"
            (bundle / "bundle.nshc").write_bytes(b"synthetic bytecode")
            js.write_text(settings)
            build_ios.check_bundle(bundle)
            with self.assertRaisesRegex(ValueError, "missing SearchPilot"):
                build_ios.check_bundle(bundle, screens=True)
            js.write_text(screens)
            build_ios.check_bundle(bundle, screens=True)
            for original, changed, expected in (
                ("renderRecordings:recordingsChrome", "renderRecordings:undefined", "renderRecordings"),
                ('"recording-delete-confirmation"', '"recording-delete-confirmation-placeholder"',
                 "recording-delete-confirmation"),
            ):
                with self.subTest(changed=changed):
                    self.assertIn(original, screens)
                    js.write_text(screens.replace(original, changed))
                    with self.assertRaisesRegex(ValueError, expected):
                        build_ios.check_bundle(bundle, screens=True)
            # iOS can carry the shared exit-renderer prop without Android's visual marker.
            js.write_text(screens + ";({playlistMenu:() => null,renderExitConfirmation:undefined});")
            build_ios.check_bundle(bundle, screens=True)
            with self.assertRaisesRegex(ValueError, "unexpected SearchPilot"):
                build_ios.check_bundle(bundle)
            for token in (
                ANDROID_EXIT_MARKER, *ANDROID_UPDATES_MARKERS, "nsh/desktop", "peerSettings", "NativeGuideGrid",
                "peerGuideInspect", "peerGuideSources", "guideAssignPeer", "channelPickerPeer",
                "peerPlayBar", "peerPlayerPanel", "peerToast",
                *DESKTOP_NAVIGATION_MARKERS, *SPORTS_STALE_MARKERS,
            ):
                with self.subTest(token=token):
                    js.write_text(f'{screens} "{token}";')
                    with self.assertRaisesRegex(ValueError, token):
                        build_ios.check_bundle(bundle, screens=True)
            for value in ("false", "!1", "0"):
                with self.subTest(value=value):
                    js.write_text(screens.replace("primarySettingsOnly;", f"({{primarySettingsOnly:{value}}});"))
                    with self.assertRaisesRegex(ValueError, "primarySettingsOnly"):
                        build_ios.check_bundle(bundle, screens=True)
            for marker in (*MOBILE_MARKERS, *MOBILE_CONTENT_MARKERS, "renderSports"):
                with self.subTest(marker=marker):
                    literal = f"`{marker}`" if marker in (*MOBILE_SLOTS.values(), *RECOVERY_IDS) else marker
                    js.write_text(screens.replace(literal, ""))
                    with self.assertRaisesRegex(ValueError, f"missing {marker}"):
                        build_ios.check_bundle(bundle, screens=True)
            for prop, _ in SHARED_SCREENS_RENDERERS:
                with self.subTest(binding=prop):
                    js.write_text(screens.replace(f"{prop}:renderer", f"{prop}:undefined"))
                    with self.assertRaisesRegex(ValueError, f"renderer binding: {prop}"):
                        build_ios.check_bundle(bundle, screens=True)
            for control in ("missing-favorites-review", "missing-favorites-dismiss"):
                with self.subTest(control=control):
                    js.write_text(screens.replace(f'"{control}"', f'"{control}-placeholder"'))
                    with self.assertRaisesRegex(ValueError, f"missing {control}"):
                        build_ios.check_bundle(bundle, screens=True)
            for screens_mode, original in ((False, settings), (True, screens)):
                for token in DESKTOP_PIP_MARKERS:
                    with self.subTest(screens=screens_mode, desktop_pip=token):
                        js.write_text(f'{original} "{token}";')
                        with self.assertRaisesRegex(ValueError, token):
                            build_ios.check_bundle(bundle, screens=screens_mode)
                for prop in (
                    "guideHeaderDetails", "guideRulerLabel", "guideEmptyState",
                    "playerStatus", "startupRecovery",
                ):
                    for binding in (f"get {prop}(){{return null}}", f"{prop}:null"):
                        with self.subTest(screens=screens_mode, prop=prop, binding=binding):
                            js.write_text(original + f";({{{binding}}});")
                            with self.assertRaisesRegex(ValueError, f"stale renderer prop {prop}"):
                                build_ios.check_bundle(bundle, screens=screens_mode)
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
                    js.write_text(f"{screens} {stale}")
                    with self.assertRaisesRegex(ValueError, "stale renderer prop"):
                        build_ios.check_bundle(bundle, screens=True)
            for marker in (
                *EDITOR_SLOTS.values(),
                *PLAYBACK_SLOTS.values(),
                *NAVIGATION_SLOTS.values(),
                ANDROID_EXIT_MARKER,
                ANDROID_EXIT_PROP,
                *RECOVERY_MARKERS,
                *ANDROID_UPDATES_MARKERS,
                "renderSports",
                "SportsPilot",
            ):
                with self.subTest(marker=marker):
                    js.write_text(f'{settings} "{marker}";')
                    with self.assertRaisesRegex(ValueError, f"unexpected {marker}"):
                        build_ios.check_bundle(bundle)

    def test_requires_the_selected_runner_manifest(self):
        with tempfile.TemporaryDirectory() as scratch:
            manifest = (Path(scratch) / "Cargo.toml").resolve()
            records = self.cargo_records(manifest)
            records[-1]["manifest_path"] = str(manifest.parent / "other/Cargo.toml")
            with self.assertRaisesRegex(ValueError, "expected mixed simulator runner"):
                build_ios.checked_runner(records, manifest)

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
            (bundle / "bundle.nshc").write_bytes(b"synthetic settings bytecode")
            bytecode = app / "nsh/bundle.nshc"
            bytecode.write_bytes((bundle / "bundle.nshc").read_bytes())
            build_ios.check_payload(app, bundle, app_id)

            bytecode.write_bytes(b"different settings bytecode")
            with self.assertRaisesRegex(ValueError, "bytecode differs"):
                build_ios.check_payload(app, bundle, app_id)
            bytecode.write_bytes((bundle / "bundle.nshc").read_bytes())
            (app / "nsh/app.json").write_text(json.dumps({"id": "org.example.other"}))
            with self.assertRaisesRegex(ValueError, "simulator identity"):
                build_ios.check_payload(app, bundle, app_id)


class PinnedCompiler(unittest.TestCase):
    def test_runner_uses_pinned_cargo_and_rustc_in_private_workspace(self):
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch) / "repo"
            root.mkdir()
            build = root / "target/mixed-ios"
            mpvkit = Path(scratch) / "mpvkit"
            toolchain = "synthetic-pinned"
            (root / "Cargo.lock").write_text("version = 4\n")
            (root / "rust-toolchain.toml").write_text(f'[toolchain]\nchannel = "{toolchain}"\n')

            def pinned_executable(args):
                self.assertEqual(args[:4], ["rustup", "which", "--toolchain", toolchain])
                return f"/synthetic/pinned/{args[-1]}"

            with (
                mock.patch.object(build_ios, "ROOT", root),
                mock.patch.object(build_ios, "BUILD", build),
                mock.patch.object(build_ios, "output", side_effect=pinned_executable) as which,
                mock.patch.object(build_ios, "run", return_value=subprocess.CompletedProcess(
                    [], 0, stdout="iptv-app v0.1.0|mixed-ui\niptv-runtime v0.1.0|native\n"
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
            self.assertEqual(command[command.index("--target-dir") + 1], build / "cargo")

    def test_transitive_feature_leak_stops_before_build(self):
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            build = root / "target/mixed-ios"
            (root / "Cargo.lock").write_text("version = 4\n")
            (root / "rust-toolchain.toml").write_text('[toolchain]\nchannel = "synthetic-pinned"\n')
            for screens, features in ((False, "mixed-ui"), (True, "mixed-ui,mixed-screens")):
                graph = f"iptv-app v0.1.0|{features}\niptv-runtime v0.1.0|native,test-pin-cost\n"
                with (
                    self.subTest(screens=screens),
                    mock.patch.object(build_ios, "ROOT", root),
                    mock.patch.object(build_ios, "BUILD", build),
                    mock.patch.object(build_ios, "output", return_value="/synthetic/pinned/tool"),
                    mock.patch.object(build_ios, "run", return_value=subprocess.CompletedProcess(
                        [], 0, stdout=graph,
                    )) as run,
                ):
                    with self.assertRaisesRegex(ValueError, "iptv-runtime/test-pin-cost"):
                        build_ios.build_runner(root / "mpvkit", screens=screens)
                    run.assert_called_once()
                    command = run.call_args.args[0]
                    self.assertEqual(command[1], "tree")
                    self.assertEqual("--features" in command, screens)
                    if screens:
                        self.assertEqual(command[command.index("--features") + 1], "screens")

    def test_mobile_source_and_wrapper_reject_desktop_and_stale_slots(self):
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            source, wrapper = root / "MobileScreens.tsx", root / "Screens.tsx"
            original = (build_ios.ROOT / "mixed/MobileScreens.tsx").read_text()
            original_wrapper = (build_ios.ROOT / "mixed/ios/Screens.tsx").read_text()
            source.write_text(original)
            wrapper.write_text(original_wrapper)
            build_ios.check_entry_source(source, screens=True, wrapper_path=wrapper)
            for mutation in ("<Window />", "peerPlayBar={null}", "guideAssignTitle={null}",
                             "missingFavoritesBanner={null}", "vodBrowse={null}", "exitConfirmation={null}",
                             "guideHeaderDetails={null}", "guideRulerLabel={null}", "guideEmptyState={null}",
                             "playerStatus={null}", "startupRecovery={null}"):
                with self.subTest(mutation=mutation):
                    source.write_text(original + "\n" + mutation)
                    with self.assertRaisesRegex(ValueError, "must not include"):
                        build_ios.check_entry_source(source, screens=True, wrapper_path=wrapper)
            source.write_text(original)
            for mutation in ('<View testID="tsx-exit-confirmation" />', '<Window />'):
                with self.subTest(mutation=mutation):
                    wrapper.write_text(original_wrapper + "\n" + mutation)
                    with self.assertRaisesRegex(ValueError, "must not include"):
                        build_ios.check_entry_source(source, screens=True, wrapper_path=wrapper)
                    # Verify the real bundling entry refuses this wrapper before invoking the compiler.
                    with tempfile.TemporaryDirectory(dir=root) as stage, \
                            mock.patch.object(build_ios, "__file__", str(root / "build_ios.py")), \
                            mock.patch.object(build_ios, "run") as run:
                        with self.assertRaisesRegex(ValueError, "must not include"):
                            build_ios.bundle_ui("unused", Path(stage), {}, screens=True)
                        run.assert_not_called()

    def test_settings_source_rejects_migrated_renderer_props(self):
        original = (build_ios.ROOT / "mixed/android/App.tsx").read_text()
        with tempfile.TemporaryDirectory() as scratch:
            source = Path(scratch) / "App.tsx"
            for prop in (
                "guideHeaderDetails", "guideRulerLabel", "guideEmptyState",
                "playerStatus", "startupRecovery",
            ):
                with self.subTest(prop=prop):
                    source.write_text(original.replace("renderSettings=", f"{prop}={{null}}\n    renderSettings="))
                    with self.assertRaisesRegex(ValueError, f"must not include '{prop}='"):
                        build_ios.check_entry_source(source)

    def test_primary_settings_only_source_and_bundle_mutations_are_rejected(self):
        build_ios.check_entry_source(build_ios.ROOT / "mixed/android/App.tsx", screens=False)
        build_ios.check_entry_source(build_ios.ROOT / "mixed/MobileScreens.tsx", screens=True)
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            for screens, rel in ((False, "mixed/android/App.tsx"), (True, "mixed/MobileScreens.tsx")):
                with self.subTest(screens=screens):
                    original = (build_ios.ROOT / rel).read_text(encoding="utf-8")
                    mutated = root / f"entry-{int(screens)}.tsx"
                    for spoof in (
                        "// primarySettingsOnly={true}\nprimarySettingsOnly={allowPeers}",
                        "{/* primarySettingsOnly={true} */}\nprimarySettingsOnly={allowPeers}",
                        'primarySettingsOnly={"primarySettingsOnly={true}"}',
                    ):
                        with self.subTest(spoof=spoof):
                            mutated.write_text(original.replace("primarySettingsOnly={true}", spoof))
                            with self.assertRaisesRegex(ValueError, "primarySettingsOnly"):
                                build_ios.check_entry_source(mutated, screens=screens)
                    mutated.write_text(original.replace("primarySettingsOnly={true}", ""), encoding="utf-8")
                    with self.assertRaisesRegex(ValueError, "missing 'primarySettingsOnly=\\{true\\}'"):
                        build_ios.check_entry_source(mutated, screens=screens)
                    mutated.write_text(
                        original.replace("primarySettingsOnly={true}", "primarySettingsOnly={false}"),
                        encoding="utf-8",
                    )
                    with self.assertRaisesRegex(ValueError, "must not include 'primarySettingsOnly=\\{false\\}'"):
                        build_ios.check_entry_source(mutated, screens=screens)

            bundle = root / "bundle"
            bundle.mkdir()
            (bundle / "bundle.nshc").write_bytes(b"synthetic bytecode")
            (bundle / "bundle.js").write_text(
                'nativeModule("patina/desktop").SettingsBridge; renderSettings; "tsx-settings";'
            )
            with self.assertRaisesRegex(ValueError, "missing primarySettingsOnly"):
                build_ios.check_bundle(bundle, screens=False)
            original_js = (bundle / "bundle.js").read_text()
            for value in ("false", "!1", "0"):
                with self.subTest(value=value):
                    (bundle / "bundle.js").write_text(original_js + f"({{primarySettingsOnly:{value}}});")
                    with self.assertRaisesRegex(ValueError, "primarySettingsOnly"):
                        build_ios.check_bundle(bundle, screens=False)


if __name__ == "__main__":
    unittest.main()
