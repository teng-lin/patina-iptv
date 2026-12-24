"""Focused unit tests and negative controls for mixed/android/build_android.py."""
import contextlib
import io
import json
from pathlib import Path
import tempfile
import unittest

import build_android as mod
from mixed.desktop_artifact import SHARED_SCREENS_RENDERERS
from mixed.mobile_library import (
    ANDROID_EXIT_MARKER, ANDROID_EXIT_PROP, ANDROID_UPDATES_MARKERS,
    DESKTOP_NAVIGATION_MARKERS, DESKTOP_PIP_MARKERS,
    MOBILE_CONTENT_MARKERS, MOBILE_PILOTS, MOBILE_RENDERER_MARKERS,
    MOBILE_SLOT_BRIDGE_DEPS, MOBILE_SLOTS, MOBILE_VIEW_SLOTS, PLAYBACK_SLOTS,
    RECOVERY_BRIDGE_MARKERS, RECOVERY_IDS, RECOVERY_MARKERS,
    RECOVERY_SOURCE_TOKENS, SPORTS_STALE_MARKERS,
)


def write_valid_screens_fixture(root: Path):
    screens_tsx = root / "Screens.tsx"
    screens_tsx.write_text(
        'import { mount, nativeModule, View } from "nsh";\n'
        'import { recordingsChrome } from "./Recordings";\n'
        'import { Confirmation } from "./Confirmation";\n'
        'import { startupRecoveryChrome } from "./Recovery";\n'
        'import { sportsChrome } from "./Sports";\n'
        'import { playerStatusChrome } from "./PlayerStatus";\n'
        'import { playerInfoChrome } from "./PlayerInfo";\n'
        'import { vodBrowseText } from "./VodBrowse";\n'
        'import { searchChromeRenderers } from "./Search";\n'
        'import { editorFor } from "./TextEditor";\n'
        'import { SettingsBridge, Settings, Pages } from "./Settings";\n'
        'const { MixedRoot, SearchPilot, DialogPilot } = nativeModule<typeof import("./native")>("patina/desktop");\n'
        'const [main, recoveryDialog] = await Promise.all([\n'
        '  SettingsBridge.frame(0), DialogPilot.recoveryFrame(),\n'
        + "".join(f"  {pilot}.frame(0),\n" for pilot in mod.LIBRARY_FRAME_PILOTS)
        + "".join(f"  {call},\n" for call in (*mod.EDITOR_FRAME_CALLS, *mod.PLAYBACK_FRAME_CALLS, *mod.NAVIGATION_FRAME_CALLS))
        + ']);\n'
        'const sendSearch = (c) => SearchPilot.send(c);\n'
        'const search = searchChromeRenderers(sendSearch);\n'
        'const menu = menuChromeRenderers();\n'
        'const guide = pickerChromeRenderers(true);\n'
        'const channel = pickerChromeRenderers(false);\n'
        'mount(() => {\n'
        '  return (\n'
        '    <MixedRoot\n'
        '      primarySettingsOnly={true}\n'
        + "".join(f'      {slot}={{<View testID="{marker}" />}}\n'
                  for slot, marker in MOBILE_VIEW_SLOTS.items())
        + "".join(f"      {prop}\n" for prop in mod.LIBRARY_RENDERER_PROPS)
        + '      recoveryDialog={<View>{() => Confirmation(recoveryDialog(), DialogPilot.sendRecovery)}</View>}\n'
        '      renderStartupRecovery={startupRecoveryChrome}\n'
        '      renderMenu={menu.menu}\n'
        '      renderPlaylistMenu={menu.playlistMenu}\n'
        '      renderDescription={menu.description}\n'
        '      renderGuideHeader={header.header}\n'
        '      renderGuideRuler={header.ruler}\n'
        '      renderGuideEmpty={header.empty}\n'
        '      renderGuideAssignTitle={guide.title}\n'
        '      renderGuideAssignActions={guide.actions}\n'
        '      renderChannelPickerTitle={channel.title}\n'
        '      renderChannelPickerActions={channel.actions}\n'
        '      renderCustomGroups={customGroupsChrome}\n'
        '      renderRemoteEditor={remoteEditorChrome}\n'
        + f'      {ANDROID_EXIT_PROP}={{ExitConfirmation}}\n'
        '      updates={renderUpdates?.()}\n'
        '      renderSearchTitle={search.title}\n'
        '      renderSearchControls={search.controls}\n'
        '      renderSearchHint={search.hint}\n'
        '      renderSearchHistory={search.history}\n'
        '      renderSearchResults={search.results}\n'
        '      renderVodBrowse={vodBrowseText}\n'
        '      renderPlayerStatus={playerStatusChrome}\n'
        '      renderVodDetail={renderVodDetail}\n'
        '      renderPlayerInfo={playerInfoChrome}\n'
        '      renderSports={sportsChrome}\n'
        '      renderRecordings={recordingsChrome}\n'
        '      renderSettings={({ surface }) => surface === 0 ? <View testID="tsx-settings" style={{ flex: 1, pointerEvents: "box-none" }}>{editorFor(main, SettingsBridge, Settings, Pages)}</View> : null}\n'
        '    />\n'
        '  );\n'
        '});\n',
        encoding="utf-8",
    )
    manifest = root / "nsh.json"
    manifest.write_text(
        json.dumps({"entry": "Screens.tsx", "rust": "bridge"}),
        encoding="utf-8",
    )
    shipping = root / "shipping-nsh.json"
    shipping.write_text(
        json.dumps({"rust": ".", "root": "App"}),
        encoding="utf-8",
    )
    stage = root / "stage"
    stage.mkdir()
    (stage / "app.json").write_text('{"entry":"bundle.js"}', encoding="utf-8")
    (stage / "bundle.js").write_text(
        'nativeModule("patina/desktop"); SettingsBridge; RecordingsPilot; SearchPilot; SportsPilot; '
        'MixedRoot; primarySettingsOnly; renderSettings; ({renderRecordings:recordingsChrome}); renderGuideInspect; renderSports; "tsx-settings"; "tsx-sports"; "tsx-recordings"; "recording-delete-confirmation"; "tsx-search-title"; '
        '"tsx-search-results"; "tsx-search-status"; renderSearchTitle; renderSearchControls; '
        'renderSearchHint; renderSearchHistory; renderSearchResults; renderGuideInspect; '
        'renderMissingFavoritesBanner; renderPlayerStatus; renderPlayerInfo; '
        '"missing-favorites-review"; "missing-favorites-dismiss"; '
        'renderGuideAssignTitle; renderGuideAssignActions; renderChannelPickerTitle; renderChannelPickerActions; '
        'renderMenu; renderPlaylistMenu; renderDescription; '
        'renderGuideHeader; renderGuideRuler; renderGuideEmpty; '
        'renderCustomGroups; renderRemoteEditor; '
        f'{ANDROID_EXIT_PROP}; "{ANDROID_EXIT_MARKER}"; '
        + "; ".join((
            *MOBILE_PILOTS, *MOBILE_RENDERER_MARKERS,
            *RECOVERY_BRIDGE_MARKERS,
            *(json.dumps(id_) for id_ in (*MOBILE_SLOTS.values(), *RECOVERY_IDS)),
            *(json.dumps(marker) for marker in ANDROID_UPDATES_MARKERS),
            *(json.dumps(marker) for marker in MOBILE_CONTENT_MARKERS),
        )) + ";({" + ",".join(f"{prop}:renderer" for prop, _ in SHARED_SCREENS_RENDERERS) + "});",
        encoding="utf-8",
    )
    (stage / "bundle.nshc").write_bytes(b"NSHC\x01\x00\x00\x00")

    runner_lib = root / "lib.rs"
    runner_lib.write_text(
        '#[cfg(target_os = "android")]\n'
        "nsh::ui_sets!(vec![nsh_base::registry(), set_app_patina_android_mixed_screens()]);\n"
        '#[cfg(target_os = "android")]\n'
        "nsh::components!(app_components);\n",
        encoding="utf-8",
    )

    out_dir = root / "iptv-out"
    out_dir.mkdir()
    rmeta = out_dir / "libiptv_app-abc.rmeta"
    rmeta.write_bytes(b"")
    dep = out_dir / "iptv_app-abc.d"
    dep.write_text(
        "libiptv_app-abc.rmeta: "
        "/repo/crates/iptv-app/src/screens/settings_view/mixed.rs "
        "/repo/crates/iptv-app/src/screens/settings_view/device.rs "
        "/repo/crates/iptv-app/src/screens/settings_view/model/contract.rs "
        + " ".join(f"/repo/crates/iptv-app/src{p}" for p in mod.SCREENS_BRIDGE_DEPS)
        + "\n",
        encoding="utf-8",
    )
    jsonl = root / "check.jsonl"
    records = [
        {
            "reason": "compiler-artifact",
            "package_id": "path+file:///repo/crates/iptv-app#0.2.5",
            "target": {"name": "iptv_app", "kind": ["lib"]},
            "features": ["mixed-screens"],
            "filenames": [str(rmeta)],
        },
        {
            "reason": "compiler-artifact",
            "package_id": "path+file:///nsh/crates/nsh-platform-android#0.9.0",
            "target": {"name": "nsh", "kind": ["cdylib", "rlib"]},
            "features": ["js", "svg"],
            "filenames": [str(root / "libnsh.rmeta")],
        },
        {
            "reason": "compiler-artifact",
            "package_id": "path+file:///repo/mixed/android/screens/.nsh/rust-describe/android#nsh-app-patina-android-mixed-screens-0000-android@0.0.0",
            "target": {"name": "nsh_app_patina_android_mixed_screens_0000_android", "kind": ["cdylib"]},
            "features": ["js", "svg"],
            "filenames": [str(root / "librunner.rmeta")],
        },
    ]
    jsonl.write_text("\n".join(json.dumps(r) for r in records) + "\n", encoding="utf-8")
    return screens_tsx, manifest, shipping, stage, runner_lib, dep, jsonl


class AndroidMixedChecksTest(unittest.TestCase):
    def test_real_repo_screens_entry_and_bridge_pass_static_checks(self):
        plan = mod.resolve_build_plan()
        mod.check_bridge_manifest(plan["bridge_cargo"])
        mod.check_app_entry(
            mod.ROOT / plan["entry"],
            plan["manifest"],
            mod.ROOT / "crates/iptv-app/nsh.json",
            shared_mobile_tsx=mod.ROOT / mod.MOBILE_SCREENS_SHARED,
        )

    def test_cli_and_build_plan_default_to_screens_and_reject_obsolete_flag(self):
        default_args = mod.parse_args([])
        self.assertIsNone(default_args.target_dir)
        with contextlib.redirect_stderr(io.StringIO()):
            with self.assertRaises(SystemExit) as error:
                mod.parse_args(["--screens"])
        self.assertEqual(error.exception.code, 2)

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp).resolve()
            default_plan = mod.resolve_build_plan(root=root)
            self.assertEqual(default_plan["entry"], "mixed/android/Screens.tsx")
            self.assertEqual(default_plan["nsh_entry"], "mixed/android/screens/Screens.tsx")
            self.assertEqual(default_plan["manifest"], root / "mixed/android/screens/nsh.json")
            self.assertEqual(default_plan["bridge_cargo"], root / "mixed/android/screens/bridge/Cargo.toml")
            self.assertEqual(default_plan["runner_dir"], root / "mixed/android/screens/.nsh/rust-describe/android")
            self.assertEqual(default_plan["target_dir"], root / "target/mixed-android-screens")

    def test_retired_settings_only_mode_is_rejected(self):
        self.assertFalse(hasattr(mod, "_require_screens"))
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            screens_tsx, manifest, shipping, stage, runner_lib, _, jsonl = write_valid_screens_fixture(root)
            bridge = root / "Cargo.toml"
            bridge.write_text(
                '[package]\nname = "patina-android-mixed-screens"\n'
                '[dependencies]\niptv-app = { path = "...", features = ["mixed-screens"] }\n',
                encoding="utf-8",
            )
            for value in (False, True):
                with self.subTest(obsolete_screens_arg=value):
                    with self.assertRaises(TypeError):
                        mod.resolve_build_plan(value, root=root)
                    with self.assertRaises(TypeError):
                        mod.resolve_build_plan(screens=value, root=root)
                    with self.assertRaises(TypeError):
                        mod.check_bridge_manifest(bridge, value)
                    with self.assertRaises(TypeError):
                        mod.check_bridge_manifest(bridge, screens=value)
                    with self.assertRaises(TypeError):
                        mod.check_app_entry(screens_tsx, manifest, shipping, value)
                    with self.assertRaises(TypeError):
                        mod.check_app_entry(screens_tsx, manifest, shipping, screens=value)
                    with self.assertRaises(TypeError):
                        mod.check_bundle_stage(stage, value)
                    with self.assertRaises(TypeError):
                        mod.check_bundle_stage(stage, screens=value)
                    with self.assertRaises(TypeError):
                        mod.check_generated_android_runner(runner_lib, value)
                    with self.assertRaises(TypeError):
                        mod.check_generated_android_runner(runner_lib, screens=value)
                    with self.assertRaises(TypeError):
                        mod.check_cargo_artifacts(jsonl, value)
                    with self.assertRaises(TypeError):
                        mod.check_cargo_artifacts(jsonl, screens=value)

    def test_valid_screens_fixture_passes_all_verifiers(self):
        with tempfile.TemporaryDirectory() as tmp:
            screens_tsx, manifest, shipping, stage, runner_lib, _, jsonl = write_valid_screens_fixture(Path(tmp))
            mod.check_app_entry(screens_tsx, manifest, shipping)
            mod.check_bundle_stage(stage)
            mod.check_generated_android_runner(runner_lib)
            mod.check_cargo_artifacts(jsonl)

    def test_negative_rejects_root_in_mixed_manifest_and_non_app_shipping_manifest(self):
        with tempfile.TemporaryDirectory() as tmp:
            screens_tsx, manifest, shipping, _, _, _, _ = write_valid_screens_fixture(Path(tmp))
            manifest.write_text(
                json.dumps({"entry": "Screens.tsx", "rust": "bridge", "root": "App"}),
                encoding="utf-8",
            )
            with self.assertRaisesRegex(ValueError, "root"):
                mod.check_app_entry(screens_tsx, manifest, shipping)

            manifest.write_text(
                json.dumps({"entry": "App.tsx", "rust": "bridge"}),
                encoding="utf-8",
            )
            with self.assertRaisesRegex(ValueError, "Screens.tsx"):
                mod.check_app_entry(screens_tsx, manifest, shipping)

            manifest.write_text(
                json.dumps({"entry": "Screens.tsx", "rust": "bridge"}),
                encoding="utf-8",
            )
            shipping.write_text(json.dumps({"rust": ".", "root": "Other"}), encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "root='App'"):
                mod.check_app_entry(screens_tsx, manifest, shipping)

    def test_negative_rejects_rust_main_and_legacy_settings_runner(self):
        with tempfile.TemporaryDirectory() as tmp:
            _, _, _, _, runner_lib, _, _ = write_valid_screens_fixture(Path(tmp))
            original = runner_lib.read_text(encoding="utf-8")
            runner_lib.write_text(original + "nsh::main!(app_root());\n", encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "app_root"):
                mod.check_generated_android_runner(runner_lib)
            runner_lib.write_text(original + "nsh::root!(app_root());\n", encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "app_root"):
                mod.check_generated_android_runner(runner_lib)
            runner_lib.write_text(
                "nsh::ui_sets!(vec![nsh_base::registry(), set_app_patina_android_mixed()]);\n"
                "nsh::components!(app_components);\n",
                encoding="utf-8",
            )
            with self.assertRaisesRegex(ValueError, "set_app_patina_android_mixed_screens"):
                mod.check_generated_android_runner(runner_lib)
            runner_lib.write_text(
                original + "set_app_patina_android_mixed();\n",
                encoding="utf-8",
            )
            with self.assertRaisesRegex(ValueError, "set_app_patina_android_mixed"):
                mod.check_generated_android_runner(runner_lib)

    def test_negative_rejects_native_settings_view_and_editors_in_dep_info(self):
        for forbidden in ("view", "editors"):
            with self.subTest(forbidden=forbidden), tempfile.TemporaryDirectory() as tmp:
                _, _, _, _, _, dep, jsonl = write_valid_screens_fixture(Path(tmp))
                dep.write_text(
                    dep.read_text(encoding="utf-8")
                    + f" /repo/crates/iptv-app/src/screens/settings_view/{forbidden}.rs\n",
                    encoding="utf-8",
                )
                with self.assertRaisesRegex(ValueError, forbidden):
                    mod.check_cargo_artifacts(jsonl)

    def test_negative_rejects_missing_bundle_bytecode(self):
        with tempfile.TemporaryDirectory() as tmp:
            _, _, _, stage, _, _, _ = write_valid_screens_fixture(Path(tmp))
            (stage / "bundle.nshc").unlink()
            with self.assertRaisesRegex(ValueError, "bundle.nshc"):
                mod.check_bundle_stage(stage)

    def test_bundle_rejects_migrated_renderer_props(self):
        with tempfile.TemporaryDirectory() as tmp:
            _, _, _, stage, _, _, _ = write_valid_screens_fixture(Path(tmp))
            bundle = stage / "bundle.js"
            original = bundle.read_text(encoding="utf-8")
            mod.check_bundle_stage(stage)
            # The menu renderer's helper member is still live in compiled JS.
            bundle.write_text(original + ";({playlistMenu:() => null});", encoding="utf-8")
            mod.check_bundle_stage(stage)
            for prop in (
                "guideHeaderDetails", "guideRulerLabel", "guideEmptyState",
                "playerStatus", "startupRecovery",
            ):
                for binding in (f"get {prop}(){{return null}}", f"{prop}:null"):
                    with self.subTest(prop=prop, binding=binding):
                        bundle.write_text(original + f";({{{binding}}});", encoding="utf-8")
                        with self.assertRaisesRegex(ValueError, f"stale renderer prop {prop}"):
                            mod.check_bundle_stage(stage)

    def test_android_exit_renderer_is_required_from_wrapper_and_shared_root(self):
        with tempfile.TemporaryDirectory() as tmp:
            wrapper = Path(tmp) / "Screens.tsx"
            original = (mod.ANDROID_DIR / "Screens.tsx").read_text(encoding="utf-8")
            mobile = Path(tmp) / "MobileScreens.tsx"
            source = (mod.ROOT / mod.MOBILE_SCREENS_SHARED).read_text(encoding="utf-8")
            wrapper.write_text(original.replace("renderExitConfirmation: ExitConfirmation,", ""))
            mobile.write_text(source)
            with self.assertRaisesRegex(ValueError, "ExitConfirmation"):
                mod.check_app_entry(
                    wrapper, mod.SCREENS_DIR / "nsh.json", mod.ROOT / "crates/iptv-app/nsh.json",
                    shared_mobile_tsx=mobile,
                )
            wrapper.write_text(original)
            mobile.write_text(source.replace(f"{ANDROID_EXIT_PROP}={{renderExitConfirmation}}", ""))
            with self.assertRaisesRegex(ValueError, ANDROID_EXIT_PROP):
                mod.check_app_entry(
                    wrapper, mod.SCREENS_DIR / "nsh.json", mod.ROOT / "crates/iptv-app/nsh.json",
                    shared_mobile_tsx=mobile,
                )

    def test_android_updates_requires_the_primary_frame_and_shared_slot(self):
        with tempfile.TemporaryDirectory() as tmp:
            wrapper = Path(tmp) / "Screens.tsx"
            shared = Path(tmp) / "MobileScreens.tsx"
            source = (mod.ANDROID_DIR / "Screens.tsx").read_text(encoding="utf-8")
            root = (mod.ROOT / mod.MOBILE_SCREENS_SHARED).read_text(encoding="utf-8")
            for wrapper_source, shared_source, marker in (
                (source.replace("UpdatesPilot.frame(0)", "UpdatesPilot.frame(1)"), root, "frame"),
                (source.replace("renderUpdates:", "unused:"), root, "renderUpdates"),
                (source, root.replace("updates={renderUpdates?.()}", ""), "updates="),
            ):
                with self.subTest(marker=marker):
                    wrapper.write_text(wrapper_source, encoding="utf-8")
                    shared.write_text(shared_source, encoding="utf-8")
                    with self.assertRaisesRegex(ValueError, marker):
                        mod.check_app_entry(
                            wrapper, mod.SCREENS_DIR / "nsh.json", mod.ROOT / "crates/iptv-app/nsh.json",
                            shared_mobile_tsx=shared,
                        )

    def test_android_exit_bundle_marker_and_renderer_are_required(self):
        with tempfile.TemporaryDirectory() as tmp:
            _, _, _, stage, _, _, _ = write_valid_screens_fixture(Path(tmp))
            bundle = stage / "bundle.js"
            original = bundle.read_text(encoding="utf-8")
            for marker in (ANDROID_EXIT_PROP, ANDROID_EXIT_MARKER):
                with self.subTest(marker=marker):
                    bundle.write_text(original.replace(marker, ""), encoding="utf-8")
                    with self.assertRaisesRegex(ValueError, f"missing {marker}"):
                        mod.check_bundle_stage(stage)

    def test_negative_screens_entry_rejects_desktop_window_and_unsupported_slots(self):
        for forbidden in (
            'import { Window } from "nsh/desktop";',
            '<Window id="tsx-root" open={false}>{null}</Window>',
            'guide={<NativeGuideGrid />}',
            'channels={<NativeChannelList />}',
            'peerSettings={<View />}',
            'peerRecordings={<View />}',
            'peerSearchControls={<View />}',
            'peerGuideInspect={<View />}',
            "GuideInspectPilot.frame(0)", "guideInspect={<View />}",
            'RecordingsPilot.frame(0)',
            'recordings={<View />}',
            'settings={<View />}',
            "MissingFavoritesPilot.frame(0)",
            "GuideRepairPilot.frame(0)", "guideRepair={<View />}",
            "PlaylistsPilot.frame(0)", "playlists={<View />}", "playlistsModal={<View />}",
            "BackupPilot.frame(0)", "backup={<View />}",
            "WizardPilot.frame(0)", "wizard={<View />}",
            "sportsFrame(0)", "SportsPilot.frame(0)", "sports={<View />}",
            'peerGuideSourcesModal={<View />}',
            'guideAssignPeerTitle={<View />}',
            'channelPickerPeerActions={<View />}',
            'PickerChrome.guideFrame(0)',
            'PickerChrome.channelFrame(0)',
            'guideAssignTitle={<View />}',
            'channelPickerActions={<View />}',
            'customGroupsFrame()',
            'customGroups={<View />}',
            'RemoteEditorPilot.frame()',
            'remoteEditor={<View />}',
            'searchStatus={<View />}',
            'SettingsBridge.frame(1)',
            'peerPlayBar={<View />}', 'peerPlayerPanel={<View />}', 'peerToast={<View />}',
            'UpdatesPilot.frame(1)', 'NotificationsPilot.toast(1)', 'vodFrame(2)',
            'vodFrame(0)', 'VodPilot.frame(0)', 'vodDetail={<View />}',
            'railFrame(1)',
            'MenuPilot.menuFrame(0)',
            'MenuPilot.playlistMenuFrame(2)',
            'ChooserPilot.frame(1, false)',
            'ChooserPilot.frame(0, true)',
            'MenuPilot.descriptionFrame(0)',
            'renderSportsRail={null}', '<View testID="tsx-sports-rail" />',
            'menu={<View />}',
            'playlistMenu={<View />}',
            'description={<View />}',
            'guideHeaderDetails={<View />}', 'guideRulerLabel={<View />}', 'guideEmptyState={<View />}',
            'playerStatus={<View />}', 'startupRecovery={<View />}',
            *DESKTOP_NAVIGATION_MARKERS,
        ):
            with self.subTest(forbidden=forbidden), tempfile.TemporaryDirectory() as tmp:
                screens_tsx, manifest, shipping, _, _, _, _ = write_valid_screens_fixture(Path(tmp))
                screens_tsx.write_text(
                    screens_tsx.read_text(encoding="utf-8") + f"\n// {forbidden}\n",
                    encoding="utf-8",
                )
                with self.assertRaisesRegex(ValueError, "must not include"):
                    mod.check_app_entry(screens_tsx, manifest, shipping)

    def test_mobile_guide_sources_modal_must_be_wired_on_surface_zero(self):
        with tempfile.TemporaryDirectory() as tmp:
            screens, manifest, shipping, _, _, _, _ = write_valid_screens_fixture(Path(tmp))
            source = screens.read_text(encoding="utf-8")
            screens.write_text(source.replace("guideSourcesModal=", "otherSlot="), encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "guideSourcesModal="):
                mod.check_app_entry(screens, manifest, shipping)
            screens.write_text(source.replace("GuideSourcesPilot.frame(0)", "GuideSourcesPilot.frame(1)"))
            with self.assertRaisesRegex(ValueError, r"frame\(1\)"):
                mod.check_app_entry(screens, manifest, shipping)

    def test_mobile_playlists_renderers_must_both_be_wired(self):
        with tempfile.TemporaryDirectory() as tmp:
            screens, manifest, shipping, _, _, _, _ = write_valid_screens_fixture(Path(tmp))
            source = screens.read_text(encoding="utf-8")
            screens.write_text(
                source.replace("renderPlaylistsModal={playlistsModalChrome}", ""),
                encoding="utf-8",
            )
            with self.assertRaisesRegex(ValueError, "renderPlaylistsModal="):
                mod.check_app_entry(screens, manifest, shipping)
            screens.write_text(
                source.replace("renderPlaylists={playlistsHeaderChrome}", ""),
                encoding="utf-8",
            )
            with self.assertRaisesRegex(ValueError, "renderPlaylists="):
                mod.check_app_entry(screens, manifest, shipping)
            screens.write_text(
                source.replace("renderGuideRepair={guideRepairChrome}", ""),
                encoding="utf-8",
            )
            with self.assertRaisesRegex(ValueError, "renderGuideRepair="):
                mod.check_app_entry(screens, manifest, shipping)

    def test_mobile_playback_slots_are_primary_only(self):
        with tempfile.TemporaryDirectory() as tmp:
            screens, manifest, shipping, _, _, _, _ = write_valid_screens_fixture(Path(tmp))
            source = screens.read_text(encoding="utf-8")
            for slot in PLAYBACK_SLOTS:
                with self.subTest(slot=slot):
                    screens.write_text(source.replace(f"{slot}=", "otherSlot="), encoding="utf-8")
                    with self.assertRaisesRegex(ValueError, f"{slot}="):
                        mod.check_app_entry(screens, manifest, shipping)
            for call in ("PlayBarPilot.frame(0)", "PlayerPanelsPilot.frame(0)", "NotificationsPilot.toast(0)"):
                with self.subTest(call=call):
                    screens.write_text(source.replace(call, call.replace("(0)", "(1)")), encoding="utf-8")
                    with self.assertRaises(ValueError):
                        mod.check_app_entry(screens, manifest, shipping)

    def test_screens_entry_requires_recovery_wiring(self):
        with tempfile.TemporaryDirectory() as tmp:
            screens, manifest, shipping, _, _, _, _ = write_valid_screens_fixture(Path(tmp))
            source = screens.read_text(encoding="utf-8")
            for token in RECOVERY_SOURCE_TOKENS:
                with self.subTest(token=token):
                    screens.write_text(source.replace(token, ""), encoding="utf-8")
                    with self.assertRaisesRegex(ValueError, "missing"):
                        mod.check_app_entry(screens, manifest, shipping)

    def test_bundle_allows_shared_sports_layouts_but_not_desktop_sports_renderers(self):
        with tempfile.TemporaryDirectory() as tmp:
            _, _, _, stage, _, _, _ = write_valid_screens_fixture(Path(tmp))
            bundle = stage / "bundle.js"
            shared = bundle.read_text(encoding="utf-8") + '"tsx-sports-preview"; "tsx-sports-rail";'
            bundle.write_text(shared, encoding="utf-8")
            mod.check_bundle_stage(stage)
            for prop in ("renderSportsPreview", "renderSportsRail"):
                with self.subTest(prop=prop):
                    bundle.write_text(f"{shared} ({{{prop}:renderer}});", encoding="utf-8")
                    with self.assertRaisesRegex(ValueError, prop):
                        mod.check_bundle_stage(stage)

    def test_negative_screens_bundle_rejects_missing_screen_or_desktop_leak(self):
        with tempfile.TemporaryDirectory() as tmp:
            _, _, _, stage, _, _, _ = write_valid_screens_fixture(Path(tmp))
            bundle = stage / "bundle.js"
            original = bundle.read_text(encoding="utf-8")
            bundle.write_text(original.replace("SportsPilot", ""), encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "SportsPilot"):
                mod.check_bundle_stage(stage)

            for marker in RECOVERY_MARKERS:
                with self.subTest(marker=marker):
                    bundle.write_text(original.replace(marker, ""), encoding="utf-8")
                    with self.assertRaisesRegex(ValueError, f"missing {marker}"):
                        mod.check_bundle_stage(stage)
            bundle.write_text(original.replace("renderSports;", ""), encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "missing 'renderSports'"):
                mod.check_bundle_stage(stage)

            for marker in (*MOBILE_SLOTS.values(), *MOBILE_CONTENT_MARKERS):
                with self.subTest(marker=marker):
                    literal = marker if marker in dict(SHARED_SCREENS_RENDERERS) else json.dumps(marker)
                    bundle.write_text(original.replace(literal, ""), encoding="utf-8")
                    with self.assertRaisesRegex(ValueError, f"missing '?{marker}"):
                        mod.check_bundle_stage(stage)
            for control in ("missing-favorites-review", "missing-favorites-dismiss"):
                with self.subTest(control=control):
                    bundle.write_text(
                        original.replace(json.dumps(control), json.dumps(f"{control}-placeholder")),
                        encoding="utf-8",
                    )
                    with self.assertRaisesRegex(ValueError, f"missing {control}"):
                        mod.check_bundle_stage(stage)

            for prop, _ in SHARED_SCREENS_RENDERERS:
                with self.subTest(binding=prop):
                    bundle.write_text(original.replace(f"{prop}:renderer", f"{prop}:undefined"), encoding="utf-8")
                    with self.assertRaisesRegex(ValueError, f"renderer binding: {prop}"):
                        mod.check_bundle_stage(stage)

            for marker in MOBILE_RENDERER_MARKERS:
                with self.subTest(renderer=marker):
                    bundle.write_text(original.replace(marker, ""), encoding="utf-8")
                    with self.assertRaisesRegex(ValueError, marker):
                        mod.check_bundle_stage(stage)

            for marker in ANDROID_UPDATES_MARKERS:
                with self.subTest(android_updates_marker=marker):
                    bundle.write_text(
                        original.replace(json.dumps(marker), json.dumps(f"{marker}-placeholder")),
                        encoding="utf-8",
                    )
                    with self.assertRaisesRegex(ValueError, f"missing {marker}"):
                        mod.check_bundle_stage(stage)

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
                "get missingFavoritesBanner(){}",
                "get vodBrowse(){}",
                "get exitConfirmation(){}",
                "get vodDetail(){}",
            ):
                with self.subTest(stale=stale):
                    bundle.write_text(original + f" {stale}", encoding="utf-8")
                    with self.assertRaisesRegex(ValueError, "stale renderer prop"):
                        mod.check_bundle_stage(stage)

            for marker in (
                "NativeGuideGrid",
                "NativeChannelList",
                *DESKTOP_NAVIGATION_MARKERS,
                *SPORTS_STALE_MARKERS,
                *DESKTOP_PIP_MARKERS,
            ):
                with self.subTest(desktop_marker=marker):
                    bundle.write_text(original + "; " + json.dumps(marker), encoding="utf-8")
                    with self.assertRaisesRegex(ValueError, marker):
                        mod.check_bundle_stage(stage)

    def test_negative_screens_cargo_rejects_missing_feature_legacy_runner_and_missing_bridges(self):
        with tempfile.TemporaryDirectory() as tmp:
            _, _, _, _, _, dep, jsonl = write_valid_screens_fixture(Path(tmp))
            records = [json.loads(line) for line in jsonl.read_text(encoding="utf-8").splitlines() if line.strip()]

            # Missing mixed-screens
            records[0]["features"] = ["mixed-ui"]
            jsonl.write_text("\n".join(json.dumps(r) for r in records) + "\n", encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "mixed-screens"):
                mod.check_cargo_artifacts(jsonl)

            # Forbidden mixed-pilot or test-support
            for forbidden in ("mixed-pilot", "test-support", "mixed-ui"):
                records[0]["features"] = ["mixed-screens", forbidden]
                jsonl.write_text("\n".join(json.dumps(r) for r in records) + "\n", encoding="utf-8")
                with self.assertRaisesRegex(ValueError, forbidden):
                    mod.check_cargo_artifacts(jsonl)

            # Legacy Settings-only runner cdylib must not satisfy Screens check
            records[0]["features"] = ["mixed-screens"]
            legacy_records = [dict(r) for r in records]
            legacy_records[2] = {
                **records[2],
                "package_id": "path+file:///repo/mixed/android/.nsh/rust-describe/android#nsh-app-patina-android-mixed-0000-android@0.0.0",
            }
            jsonl.write_text("\n".join(json.dumps(r) for r in legacy_records) + "\n", encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "mixed-screens cdylib runner"):
                mod.check_cargo_artifacts(jsonl)

            # Missing mandatory bridge dependency
            jsonl.write_text("\n".join(json.dumps(r) for r in records) + "\n", encoding="utf-8")
            full_dep = dep.read_text(encoding="utf-8")
            # Keep this independently enumerated: removing a playback bridge
            # from both the fixture and the checked dependency list must fail.
            playback_bridges = {
                "/shell/mixed/play_bar.rs", "/shell/mixed/player_panels.rs",
                "/shell/mixed/multiview.rs", "/shell/mixed/notifications.rs",
                "/shell/mixed/game_check.rs", "/shell/mixed/rate_match.rs",
                "/shell/mixed/cast_pairing.rs", "/shell/mixed/parental.rs",
                "/shell/mixed/vod.rs", "/shell/mixed/updates.rs",
            }
            self.assertLessEqual(playback_bridges, set(mod.SCREENS_BRIDGE_DEPS))
            for required in mod.SCREENS_BRIDGE_DEPS:
                dep.write_text(full_dep.replace(required, "/removed.rs"), encoding="utf-8")
                with self.assertRaisesRegex(ValueError, "screens bridge dependency"):
                    mod.check_cargo_artifacts(jsonl)

    def test_rejects_transitive_fixture_artifacts(self):
        with tempfile.TemporaryDirectory() as tmp:
            *_, jsonl = write_valid_screens_fixture(Path(tmp))
            original = jsonl.read_text(encoding="utf-8")
            mod.check_cargo_artifacts(jsonl)
            for package, features, problem in (
                ("iptv-runtime", ["native", "test-pin-cost"], "iptv-runtime/test-pin-cost"),
                ("iptv-import", ["work-ledger"], "iptv-import/work-ledger"),
                ("iptv-store-sqlite", ["test-support"], "iptv-store-sqlite/test-support"),
                ("iptv-test-headless", [], "package iptv-test-headless"),
                ("nsh-testing", [], "package nsh-testing"),
                ("nsh-dev", [], "package nsh-dev"),
            ):
                with self.subTest(package=package):
                    record = {
                        "reason": "compiler-artifact",
                        "package_id": f"path+file:///repo/crates/{package}#0.1.0",
                        "target": {"name": package.replace("-", "_"), "kind": ["lib"]},
                        "manifest_path": f"/repo/crates/{package}/Cargo.toml",
                        "features": features,
                    }
                    jsonl.write_text(original + json.dumps(record) + "\n", encoding="utf-8")
                    with self.assertRaisesRegex(ValueError, problem):
                        mod.check_cargo_artifacts(jsonl)

    def test_negative_bridge_manifest_rejects_feature_leaks(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for forbidden in ("mixed-pilot", "test-support", "mixed-ui"):
                with self.subTest(forbidden=forbidden):
                    screens_cargo = root / f"screens_{forbidden}.toml"
                    screens_cargo.write_text(
                        '[package]\nname = "patina-android-mixed-screens"\n'
                        f'[dependencies]\niptv-app = {{ path = "...", features = ["mixed-screens", "{forbidden}"] }}\n',
                        encoding="utf-8",
                    )
                    with self.assertRaisesRegex(ValueError, forbidden):
                        mod.check_bridge_manifest(screens_cargo)

            screens_missing = root / "screens_missing.toml"
            screens_missing.write_text(
                '[package]\nname = "patina-android-mixed-screens"\n'
                '[dependencies]\niptv-app = { path = "...", features = ["mixed-ui"] }\n',
                encoding="utf-8",
            )
            with self.assertRaisesRegex(ValueError, "mixed-screens"):
                mod.check_bridge_manifest(screens_missing)

    def test_rejects_malformed_search_role_and_peer_leakage(self):
        with tempfile.TemporaryDirectory() as tmp:
            screens_tsx, manifest, shipping, _, _, _, _ = write_valid_screens_fixture(Path(tmp))
            orig = screens_tsx.read_text(encoding="utf-8")
            for bad in ("SearchPilot.frame(0)", "searchTitle={search.title}", "peerSearch"):
                with self.subTest(screens_bad=bad):
                    screens_tsx.write_text(orig + f"\n// {bad}\n", encoding="utf-8")
                    with self.assertRaisesRegex(ValueError, "must not include"):
                        mod.check_app_entry(screens_tsx, manifest, shipping)

    def test_recordings_requires_live_binding_and_delete_confirmation_marker(self):
        with tempfile.TemporaryDirectory() as tmp:
            _, _, _, stage, _, _, _ = write_valid_screens_fixture(Path(tmp))
            bundle = stage / "bundle.js"
            source = bundle.read_text(encoding="utf-8")
            mod.check_bundle_stage(stage)
            for original, changed, expected in (
                ("renderRecordings:recordingsChrome", "renderRecordings:undefined", "renderRecordings"),
                ('"recording-delete-confirmation"', '"recording-delete-confirmation-placeholder"',
                 "recording-delete-confirmation"),
            ):
                with self.subTest(changed=changed):
                    self.assertIn(original, source)
                    bundle.write_text(source.replace(original, changed), encoding="utf-8")
                    with self.assertRaisesRegex(ValueError, expected):
                        mod.check_bundle_stage(stage)

    def test_mobile_slot_bridge_deps_include_navigation_parity_and_missing_favorites(self):
        required_deps = (
            "/shell/mixed/guide_header.rs",
            "/shell/mixed/group_browser.rs",
            "/shell/mixed/catalogs.rs",
            "/shell/mixed/favorites.rs",
            "/shell/mixed/organization.rs",
            "/shell/mixed/chooser.rs",
            "/shell/mixed/device_sync.rs",
            "/shell/mixed/missing_favorites.rs",
        )
        for dep_path in required_deps:
            self.assertIn(dep_path, MOBILE_SLOT_BRIDGE_DEPS)
            with self.subTest(missing_screens_dep=dep_path):
                with tempfile.TemporaryDirectory() as tmp:
                    _, _, _, _, _, dep, jsonl = write_valid_screens_fixture(Path(tmp))
                    dep.write_text(
                        dep.read_text(encoding="utf-8").replace(
                            f"/repo/crates/iptv-app/src{dep_path}", ""
                        ),
                        encoding="utf-8",
                    )
                    with self.assertRaisesRegex(ValueError, dep_path):
                        mod.check_cargo_artifacts(jsonl)

        with tempfile.TemporaryDirectory() as tmp:
            _, _, _, stage, _, _, _ = write_valid_screens_fixture(Path(tmp))
            bundle = stage / "bundle.js"
            orig = bundle.read_text(encoding="utf-8")
            for desktop_only in (
                "peerUpdates",
                "updatesNotes",
                "leaveItems",
                "quitDialog",
                "peerGuideHeader",
                "peerFavorites",
                "peerOrganization",
                "peerChooserItems",
                "peerLeaveItems",
            ):
                with self.subTest(desktop_only=desktop_only):
                    bundle.write_text(orig + f" {desktop_only};", encoding="utf-8")
                    with self.assertRaisesRegex(ValueError, desktop_only):
                        mod.check_bundle_stage(stage)

    def test_primary_settings_only_rejects_spoofed_sources_and_false_bundle_values(self):
        with tempfile.TemporaryDirectory() as tmp:
            source, manifest, shipping, stage, *_ = write_valid_screens_fixture(Path(tmp))
            original = source.read_text(encoding="utf-8")
            for replacement in (
                "// primarySettingsOnly={true}\nprimarySettingsOnly={allowPeers}",
                "{/* primarySettingsOnly={true} */}\nprimarySettingsOnly={allowPeers}",
                'primarySettingsOnly={"primarySettingsOnly={true}"}',
            ):
                with self.subTest(replacement=replacement):
                    source.write_text(original.replace("primarySettingsOnly={true}", replacement), encoding="utf-8")
                    with self.assertRaisesRegex(ValueError, "primarySettingsOnly"):
                        mod.check_app_entry(source, manifest, shipping)
            source.write_text(
                original.replace("primarySettingsOnly={true}", "primarySettingsOnly = { /* mobile only */ true }"),
                encoding="utf-8",
            )
            mod.check_app_entry(source, manifest, shipping)
            bundle = stage / "bundle.js"
            original_js = bundle.read_text(encoding="utf-8")
            for value in ("false", "!1", "0"):
                with self.subTest(value=value):
                    bundle.write_text(original_js.replace("primarySettingsOnly;", f"({{primarySettingsOnly:{value}}});"), encoding="utf-8")
                    with self.assertRaisesRegex(ValueError, "primarySettingsOnly"):
                        mod.check_bundle_stage(stage)

    def test_primary_settings_only_absence_and_false_mutations_are_rejected(self):
        with tempfile.TemporaryDirectory() as tmp:
            screens_tsx, smanifest, sshipping, sstage, _, _, _ = write_valid_screens_fixture(Path(tmp))
            orig_screens = screens_tsx.read_text(encoding="utf-8")
            screens_tsx.write_text(orig_screens.replace("primarySettingsOnly={true}", ""), encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "missing 'primarySettingsOnly=\\{true\\}'"):
                mod.check_app_entry(screens_tsx, smanifest, sshipping)
            screens_tsx.write_text(
                orig_screens.replace("primarySettingsOnly={true}", "primarySettingsOnly={false}"),
                encoding="utf-8",
            )
            with self.assertRaisesRegex(ValueError, "must not include 'primarySettingsOnly=\\{false\\}'"):
                mod.check_app_entry(screens_tsx, smanifest, sshipping)
            sbundle = sstage / "bundle.js"
            sbundle.write_text(sbundle.read_text(encoding="utf-8").replace("primarySettingsOnly;", ""), encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "missing 'primarySettingsOnly'"):
                mod.check_bundle_stage(sstage)


if __name__ == "__main__":
    unittest.main()
