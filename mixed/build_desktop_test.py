"""Exercise distribution checks before publishing a desktop executable."""
import hashlib
import json
import os
import re
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest import mock

import build_desktop
from build_desktop import build_plan, publish, resolve_options, resolve_profile


SETTINGS_BUNDLE = b'const profile = "tsx-root-mixed-ui-v1";'
SCREENS_BUNDLE = (
    b'const profile = "tsx-root-mixed-screens-v1";'
    b'const backupFn = () => View({testID:"tsx-backup"});'
    b'const inspectFn = () => View({testID:"tsx-guide-inspect"});'
    b'const missingFavFn = () => View({testID:"tsx-missing-favorites-banner"});'
    b'const repairFn = () => View({testID:"tsx-guide-repair"});'
    b'const playlistsFn = () => View({testID:"tsx-playlists"});'
    b'const playlistsModalFn = () => View({testID:"tsx-playlists-modal"});'
    b'const wizardFn = () => View({testID:"tsx-wizard"});'
    b'const status = () => View({testID:"tsx-player-status"});'
    b'const recovery = () => View({testID:"tsx-startup-recovery"});'
    b'const vodBrowseFn = () => View({testID:"tsx-vod-browse-nav"});'
    b'const vodDetailFn = () => View({testID:"tsx-vod-detail"});'
    b'const guideAssignTitleFn = () => View({testID:"tsx-guide-assign-title"});'
    b'const guideAssignActionsFn = () => View({testID:"tsx-guide-assign-actions"});'
    b'const channelPickerTitleFn = () => View({testID:"tsx-channel-picker-title"});'
    b'const channelPickerActionsFn = () => View({testID:"tsx-channel-picker-actions"});'
    b'const recordingsFn = () => View({testID:"recording-delete-confirmation"});'
    b'const preview = () => View({testID:"tsx-sports-preview"});'
    b'const rail = () => View({testID:"tsx-sports-rail"});'
    b'const pip = () => View({testID:"tsx-pip-controls"});'
    b'const info = () => View({testID:"tsx-player-info-header"});'
    b'MixedRoot({'
    b'renderBackup:backupFn,'
    b'renderGuideInspect:inspectFn,'
    b'renderMissingFavoritesBanner:missingFavFn,'
    b'renderGuideRepair:repairFn,'
    b'renderPlaylists:playlistsFn,'
    b'renderPlaylistsModal:playlistsModalFn,'
    b'renderWizard:wizardFn,'
    b'renderPlayerStatus:status,'
    b'renderStartupRecovery:recovery,'
    b'renderVodBrowse:vodBrowseFn,'
    b'renderVodDetail:vodDetailFn,'
    b'renderGuideAssignTitle:guideAssignTitleFn,'
    b'renderGuideAssignActions:guideAssignActionsFn,'
    b'renderChannelPickerTitle:channelPickerTitleFn,'
    b'renderChannelPickerActions:channelPickerActionsFn,'
    b'renderRecordings:recordingsFn,renderPlayerInfo:info,renderPipControls:pip,'
    b'renderSportsPreview:preview,renderSportsRail:rail'
    b'});'
)


class DesktopArtifact(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.stage = self.root / "stage"
        self.stage.mkdir()
        self.output = self.root / "patina"
        self.output.write_bytes(b"known good")
        self.binary = self.root / "debug" / "iptv-app.exe"
        self.binary.parent.mkdir()
        self.binary.write_bytes(b"header:" + SETTINGS_BUNDLE + b":footer")
        (self.stage / "bundle.js").write_bytes(SETTINGS_BUNDLE)
        self.dep = self.binary.with_suffix(".d")
        self.dep.write_text(
            " ".join(f"C:\\src\\screens\\settings_view\\{part}.rs"
                     for part in ("mixed", "device", "model\\contract"))
        )
        self.artifact = {"executable": str(self.binary), "features": ["mixed-ui"],
                         "target": {"name": "iptv-app"}, "profile": {
                             "opt_level": "0", "debuginfo": 2, "debug_assertions": True,
                             "overflow_checks": True, "test": False,
                         }}

    def publish(self):
        (self.stage / "build.jsonl").write_text(json.dumps(self.artifact) + "\n")
        publish(self.stage, self.output)

    def reject(self, message):
        with self.assertRaisesRegex(ValueError, message):
            self.publish()
        self.assertEqual(self.output.read_bytes(), b"known good")

    def test_windows_dependency_paths(self):
        self.publish()
        self.assertEqual(self.output.read_bytes(), self.binary.read_bytes())

    def test_reject_native_renderer_and_missing_contract(self):
        inputs = self.dep.read_text()
        for file in ["view", "editors"]:
            self.dep.write_text(inputs + f" /screens/settings_view/{file}.rs")
            self.reject("renderer dependency")
        self.dep.write_text(inputs.replace("contract", "missing"))
        self.reject("renderer dependency")

    def test_reject_fixture_build(self):
        self.artifact["features"].append("test-support")
        self.reject("artifact or features")

    def test_reject_stale_and_empty_bundle(self):
        for bundle in [b"another script", b""]:
            (self.stage / "bundle.js").write_bytes(bundle)
            self.reject("requested bundle")

    def test_reject_experimental_lab_dependencies(self):
        inputs = self.dep.read_text()
        for lab_only in build_desktop.SETTINGS_ONLY_EXCLUDED_DEPS:
            with self.subTest(lab_only=lab_only):
                self.dep.write_text(inputs + f" C:{lab_only.replace('/', chr(92))}")
                self.reject("experimental lab dependency")

    def test_bridge_and_marker_inventories_are_unique(self):
        from mobile_library import DESKTOP_BUNDLE_MARKERS
        for inventory in (build_desktop.SCREENS_BRIDGE_DEPS, build_desktop.SETTINGS_ONLY_EXCLUDED_DEPS,
                          DESKTOP_BUNDLE_MARKERS):
            self.assertEqual(len(inventory), len(set(inventory)))

    def test_screens_bridge_inventory_matches_the_branch_modules(self):
        source = (build_desktop.ROOT / "crates/iptv-app/src/shell/mixed.rs").read_text()
        declared = re.findall(r'#\[cfg\(feature = "mixed-screens"\)\]\s*mod (\w+);', source)
        expected = {f"/shell/mixed/{name}.rs" for name in declared}
        actual = {path for path in build_desktop.SCREENS_BRIDGE_DEPS if path.startswith("/shell/mixed/")}
        self.assertEqual(actual, expected)

    def test_profile_selection_preserves_debug_default_and_allows_release_opt_in(self):
        self.assertEqual(resolve_profile([], {}), "debug")
        self.assertEqual(resolve_profile(["--release"], {}), "release")
        self.assertEqual(resolve_profile(["--profile", "release"], {}), "release")
        self.assertEqual(resolve_profile(["--profile", "debug"], {"PATINA_MIXED_PROFILE": "release"}), "debug")
        self.assertEqual(resolve_profile([], {"PATINA_MIXED_PROFILE": "release"}), "release")
        with self.assertRaisesRegex(ValueError, "Unsupported profile"):
            resolve_profile([], {"PATINA_MIXED_PROFILE": "nightly"})

    def test_build_plan_separates_debug_and_release_outputs_and_flags(self):
        debug = build_plan("Linux", "x86_64", "debug", root=self.root)
        release = build_plan("Linux", "x86_64", "release", root=self.root)
        self.assertEqual(debug["directory"], self.root / "target/mixed-desktop")
        self.assertEqual(release["directory"], self.root / "target/mixed-desktop-release")
        self.assertNotIn("--release", debug["cargo_cmd"])
        self.assertIn("--release", release["cargo_cmd"])
        self.assertIn("mixed-ui", release["cargo_cmd"])
        self.assertNotIn("test-support", release["cargo_cmd"])

    def test_release_publish_accepts_verified_release_artifact_and_writes_manifest(self):
        release_dir = self.root / "cargo" / "release"
        release_dir.mkdir(parents=True)
        release_bin = release_dir / "iptv-app"
        release_bin.write_bytes(b"header:" + SETTINGS_BUNDLE + b":footer")
        release_bin.with_suffix(".d").write_text(self.dep.read_text())
        self.artifact["executable"] = str(release_bin)
        self.artifact["profile"] = {
            "opt_level": "3",
            "debug_assertions": False,
            "test": False,
        }
        (self.stage / "build.jsonl").write_text(json.dumps(self.artifact) + "\n")
        manifest = publish(self.stage, self.output, profile="release")
        self.assertEqual(self.output.read_bytes(), release_bin.read_bytes())
        self.assertEqual(manifest["profile"], "release")
        self.assertEqual(manifest["opt_level"], "3")
        self.assertFalse(manifest["debug_assertions"])

    def test_release_publish_rejects_debug_or_unoptimized_or_test_artifacts(self):
        # Negative control 1: missing profile metadata in release mode
        del self.artifact["profile"]
        (self.stage / "build.jsonl").write_text(json.dumps(self.artifact) + "\n")
        with self.assertRaisesRegex(ValueError, "release profile"):
            publish(self.stage, self.output, profile="release")
        self.assertEqual(self.output.read_bytes(), b"known good")

        # Negative control 2: debug_assertions=True in release mode
        self.artifact["profile"] = {"opt_level": "3", "debug_assertions": True, "test": False}
        (self.stage / "build.jsonl").write_text(json.dumps(self.artifact) + "\n")
        with self.assertRaisesRegex(ValueError, "release profile"):
            publish(self.stage, self.output, profile="release")
        self.assertEqual(self.output.read_bytes(), b"known good")

        # Negative control 3: opt_level="0" in release mode
        self.artifact["profile"] = {"opt_level": "0", "debug_assertions": False, "test": False}
        (self.stage / "build.jsonl").write_text(json.dumps(self.artifact) + "\n")
        with self.assertRaisesRegex(ValueError, "release profile"):
            publish(self.stage, self.output, profile="release")
        self.assertEqual(self.output.read_bytes(), b"known good")

        # Negative control 4: binary located under /debug/ when release requested
        debug_dir = self.root / "cargo" / "debug"
        debug_dir.mkdir(parents=True)
        debug_bin = debug_dir / "iptv-app"
        debug_bin.write_bytes(b"header:" + SETTINGS_BUNDLE + b":footer")
        debug_bin.with_suffix(".d").write_text(self.dep.read_text())
        self.artifact["executable"] = str(debug_bin)
        self.artifact["profile"] = {"opt_level": "3", "debug_assertions": False, "test": False}
        (self.stage / "build.jsonl").write_text(json.dumps(self.artifact) + "\n")
        with self.assertRaisesRegex(ValueError, "release path"):
            publish(self.stage, self.output, profile="release")
        self.assertEqual(self.output.read_bytes(), b"known good")

        # Negative control 5: test=True artifact in release mode
        release_dir = self.root / "cargo" / "release"
        release_dir.mkdir(parents=True)
        release_bin = release_dir / "iptv-app"
        release_bin.write_bytes(b"header:" + SETTINGS_BUNDLE + b":footer")
        release_bin.with_suffix(".d").write_text(self.dep.read_text())
        self.artifact["executable"] = str(release_bin)
        self.artifact["profile"] = {"opt_level": "3", "debug_assertions": False, "test": True}
        (self.stage / "build.jsonl").write_text(json.dumps(self.artifact) + "\n")
        with self.assertRaisesRegex(ValueError, "release profile"):
            publish(self.stage, self.output, profile="release")
        self.assertEqual(self.output.read_bytes(), b"known good")

    def test_profile_uses_the_cargo_output_directory_only(self):
        # The checkout or target directory may itself be named debug or release.
        for ancestor, profile in (("debug", "release"), ("release", "debug")):
            binary = self.root / ancestor / "target" / profile / "iptv-app"
            binary.parent.mkdir(parents=True)
            binary.write_bytes(self.binary.read_bytes())
            binary.with_suffix(".d").write_text(self.dep.read_text())
            self.artifact["executable"] = str(binary)
            self.artifact["profile"] = {
                "opt_level": "3" if profile == "release" else "0",
                "debug_assertions": profile == "debug",
                "test": False,
            }
            (self.stage / "bundle.js").write_bytes(SETTINGS_BUNDLE)
            (self.stage / "build.jsonl").write_text(json.dumps(self.artifact))
            self.assertEqual(publish(self.stage, self.output, profile)["profile"], profile)

    def test_debug_publish_rejects_release_artifact_masquerading_as_debug(self):
        release_dir = self.root / "cargo" / "release"
        release_dir.mkdir(parents=True)
        release_bin = release_dir / "iptv-app"
        release_bin.write_bytes(b"header:" + SETTINGS_BUNDLE + b":footer")
        release_bin.with_suffix(".d").write_text(self.dep.read_text())
        self.artifact["executable"] = str(release_bin)
        self.artifact["profile"] = {"opt_level": "3", "debug_assertions": False, "test": False}
        (self.stage / "build.jsonl").write_text(json.dumps(self.artifact) + "\n")
        with self.assertRaisesRegex(ValueError, "debug profile"):
            publish(self.stage, self.output, profile="debug")
        self.assertEqual(self.output.read_bytes(), b"known good")


    def _screens_deps(self):
        return self.dep.read_text() + " " + " ".join(
            f"C:{path.replace('/', chr(92))}" for path in build_desktop.SCREENS_BRIDGE_DEPS
        )

    def test_options_resolution_defaults_settings_only_and_supports_screens_opt_in(self):
        self.assertEqual(resolve_options([], {}), ("debug", False))
        self.assertEqual(resolve_options(["--screens"], {}), ("debug", True))
        self.assertEqual(resolve_options(["--screens", "--release"], {}), ("release", True))
        self.assertEqual(
            resolve_options(["--profile", "release", "--screens"], {}),
            ("release", True),
        )
        self.assertEqual(
            resolve_options(["--screens"], {"PATINA_MIXED_PROFILE": "release"}),
            ("release", True),
        )

    def test_build_plan_separates_screens_outputs_entry_and_feature(self):
        settings_debug = build_plan("Linux", "x86_64", "debug", root=self.root)
        settings_release = build_plan("Linux", "x86_64", "release", root=self.root)
        screens_debug = build_plan("Linux", "x86_64", "debug", root=self.root, screens=True)
        screens_release = build_plan("Linux", "x86_64", "release", root=self.root, screens=True)

        self.assertEqual(settings_debug["entry"], "mixed/App.tsx")
        self.assertEqual(settings_release["entry"], "mixed/App.tsx")
        self.assertEqual(screens_debug["entry"], "mixed/Lab.tsx")
        self.assertEqual(screens_release["entry"], "mixed/Lab.tsx")

        self.assertEqual(screens_debug["directory"], self.root / "target/mixed-desktop-screens")
        self.assertEqual(
            screens_release["directory"], self.root / "target/mixed-desktop-screens-release"
        )
        self.assertEqual(screens_debug["output"], screens_debug["directory"] / "patina")
        self.assertEqual(screens_release["output"], screens_release["directory"] / "patina")

        self.assertNotIn("--release", screens_debug["cargo_cmd"])
        self.assertIn("--release", screens_release["cargo_cmd"])
        for plan in (screens_debug, screens_release):
            self.assertIn("mixed-screens", plan["cargo_cmd"])
            self.assertNotIn("mixed-ui", plan["cargo_cmd"])
            self.assertNotIn("mixed-pilot", plan["cargo_cmd"])
            self.assertNotIn("test-support", plan["cargo_cmd"])

    def test_publish_records_entry_for_settings_only_and_screens_builds(self):
        (self.stage / "build.jsonl").write_text(json.dumps(self.artifact) + "\n")
        settings_manifest = publish(self.stage, self.output, entry="mixed/App.tsx")
        self.assertEqual(settings_manifest["entry"], "mixed/App.tsx")
        (self.stage / "bundle.js").write_bytes((self.output.parent / "bundle.js").read_bytes())

        self.output.write_bytes(b"known good")
        (self.stage / "bundle.js").write_bytes(SCREENS_BUNDLE)
        self.binary.write_bytes(b"header:" + SCREENS_BUNDLE + b":footer")
        self.dep.write_text(self._screens_deps())
        self.artifact["features"] = ["mixed-ui", "mixed-screens"]
        (self.stage / "build.jsonl").write_text(json.dumps(self.artifact) + "\n")
        screens_manifest = publish(
            self.stage, self.output, profile="debug", screens=True, entry="mixed/Lab.tsx"
        )
        self.assertEqual(self.output.read_bytes(), self.binary.read_bytes())
        self.assertEqual(screens_manifest["entry"], "mixed/Lab.tsx")
        self.assertIn("mixed-screens", screens_manifest["features"])

    def test_screens_release_publish_accepts_verified_artifact(self):
        release_dir = self.root / "cargo" / "release"
        release_dir.mkdir(parents=True)
        release_bin = release_dir / "iptv-app"
        script = SCREENS_BUNDLE.replace(
            b"renderPlayerStatus:status", b'"renderPlayerStatus" : status'
        ).replace(b"renderStartupRecovery:recovery", b"'renderStartupRecovery': recovery")
        (self.stage / "bundle.js").write_bytes(script)
        release_bin.write_bytes(b"header:" + script + b":footer")
        release_bin.with_suffix(".d").write_text(self._screens_deps())
        self.artifact["executable"] = str(release_bin)
        self.artifact["features"] = ["mixed-ui", "mixed-screens"]
        self.artifact["profile"] = {
            "opt_level": "3",
            "debug_assertions": False,
            "test": False,
        }
        (self.stage / "build.jsonl").write_text(json.dumps(self.artifact) + "\n")
        manifest = publish(
            self.stage, self.output, profile="release", screens=True, entry="mixed/Lab.tsx"
        )
        self.assertEqual(self.output.read_bytes(), release_bin.read_bytes())
        self.assertEqual(manifest["profile"], "release")
        self.assertEqual(manifest["entry"], "mixed/Lab.tsx")

    def test_screens_publish_rejects_native_pip_chrome_dependency(self):
        self.artifact["features"] = ["mixed-ui", "mixed-screens"]
        (self.stage / "build.jsonl").write_text(json.dumps(self.artifact) + "\n")
        full_deps = self._screens_deps()
        self.dep.write_text(
            full_deps + r" C:\src\crates\iptv-app\src\playback\pip_window\native.rs"
        )
        with self.assertRaisesRegex(ValueError, "native PiP chrome dependency"):
            publish(self.stage, self.output, screens=True, entry="mixed/Lab.tsx")
        self.assertEqual(self.output.read_bytes(), b"known good")

    def test_settings_only_publish_allows_native_pip_chrome_dependency(self):
        self.dep.write_text(
            self.dep.read_text() + r" C:\src\crates\iptv-app\src\playback\pip_window\native.rs"
        )
        self.publish()
        self.assertEqual(self.output.read_bytes(), self.binary.read_bytes())

    def test_screens_publish_rejects_missing_bridge_dependencies(self):
        self.artifact["features"] = ["mixed-ui", "mixed-screens"]
        (self.stage / "build.jsonl").write_text(json.dumps(self.artifact) + "\n")
        full_deps = self._screens_deps()
        for required in build_desktop.SCREENS_BRIDGE_DEPS:
            with self.subTest(required=required):
                win_path = f"C:{required.replace('/', chr(92))}"
                self.dep.write_text(full_deps.replace(win_path, ""))
                with self.assertRaisesRegex(ValueError, "screens bridge dependency"):
                    publish(self.stage, self.output, screens=True, entry="mixed/Lab.tsx")
                self.assertEqual(self.output.read_bytes(), b"known good")

    def test_screens_publish_rejects_missing_required_renderers(self):
        self.artifact["features"] = ["mixed-ui", "mixed-screens"]
        (self.stage / "build.jsonl").write_text(json.dumps(self.artifact) + "\n")
        self.dep.write_text(self._screens_deps())
        previous_bundle = self.output.parent / "bundle.js"
        previous_manifest = self.output.parent / "artifact.json"
        previous_bundle.write_bytes(b"known good bundle")
        previous_manifest.write_bytes(b"known good manifest")
        for prop, binding, marker in (
            (b"renderBackup", b"backupFn", b"tsx-backup"),
            (b"renderGuideInspect", b"inspectFn", b"tsx-guide-inspect"),
            (b"renderMissingFavoritesBanner", b"missingFavFn", b"tsx-missing-favorites-banner"),
            (b"renderGuideRepair", b"repairFn", b"tsx-guide-repair"),
            (b"renderPlaylists", b"playlistsFn", b"tsx-playlists"),
            (b"renderPlaylistsModal", b"playlistsModalFn", b"tsx-playlists-modal"),
            (b"renderWizard", b"wizardFn", b"tsx-wizard"),
            (b"renderPlayerStatus", b"status", b"tsx-player-status"),
            (b"renderPlayerInfo", b"info", b"tsx-player-info-header"),
            (b"renderStartupRecovery", b"recovery", b"tsx-startup-recovery"),
            (b"renderVodBrowse", b"vodBrowseFn", b"tsx-vod-browse-nav"),
            (b"renderVodDetail", b"vodDetailFn", b"tsx-vod-detail"),
            (b"renderGuideAssignTitle", b"guideAssignTitleFn", b"tsx-guide-assign-title"),
            (b"renderGuideAssignActions", b"guideAssignActionsFn", b"tsx-guide-assign-actions"),
            (b"renderChannelPickerTitle", b"channelPickerTitleFn", b"tsx-channel-picker-title"),
            (b"renderChannelPickerActions", b"channelPickerActionsFn", b"tsx-channel-picker-actions"),
            (b"renderRecordings", b"recordingsFn", b"recording-delete-confirmation"),
            (b"renderSportsPreview", b"preview", b"tsx-sports-preview"),
            (b"renderSportsRail", b"rail", b"tsx-sports-rail"),
            (b"renderPipControls", b"pip", b"tsx-pip-controls"),
        ):
            assignment = prop + b":" + binding
            for missing, script in (
                (prop, SCREENS_BUNDLE.replace(assignment, b"unused:" + binding)),
                (prop, SCREENS_BUNDLE.replace(assignment, prop + b":undefined")),
                (prop, SCREENS_BUNDLE.replace(assignment, prop + b":null")),
                (prop, SCREENS_BUNDLE.replace(assignment, prop + b":void 0")),
                (prop, SCREENS_BUNDLE.replace(assignment, prop + b":(void 0)")),
                (prop, SCREENS_BUNDLE.replace(assignment, prop + b":()=>null")),
                (prop, b"const shadow={" + assignment + b"};" + SCREENS_BUNDLE.replace(assignment, prop + b":undefined")),
                (marker, SCREENS_BUNDLE.replace(marker, marker + b"-other")),
            ):
                with self.subTest(missing=missing, script=script):
                    (self.stage / "bundle.js").write_bytes(script)
                    self.binary.write_bytes(b"header:" + script + b":footer")
                    with self.assertRaisesRegex(ValueError, missing.decode()):
                        publish(self.stage, self.output, screens=True)
                    self.assertEqual(self.output.read_bytes(), b"known good")
                    self.assertEqual(previous_bundle.read_bytes(), b"known good bundle")
                    self.assertEqual(previous_manifest.read_bytes(), b"known good manifest")

    def test_publish_rejects_profile_drift_and_settings_leakage(self):
        self.dep.write_text(self._screens_deps())
        self.artifact["features"] = ["mixed-ui", "mixed-screens"]
        (self.stage / "build.jsonl").write_text(json.dumps(self.artifact) + "\n")
        for drifted in (
            SCREENS_BUNDLE.replace(b"tsx-root-mixed-screens-v1", b"unmarked"),
            SCREENS_BUNDLE + b' "tsx-root-mixed-ui-v1";',
        ):
            with self.subTest(drifted=drifted[:48]):
                (self.stage / "bundle.js").write_bytes(drifted)
                self.binary.write_bytes(b"header:" + drifted + b":footer")
                with self.assertRaisesRegex(ValueError, "profile"):
                    publish(self.stage, self.output, screens=True, entry="mixed/Lab.tsx")
                self.assertEqual(self.output.read_bytes(), b"known good")

        self.dep.write_text(
            " ".join(f"C:\\src\\screens\\settings_view\\{part}.rs"
                     for part in ("mixed", "device", "model\\contract"))
        )
        self.artifact["features"] = ["mixed-ui"]
        (self.stage / "build.jsonl").write_text(json.dumps(self.artifact) + "\n")
        for leaked, expected_err in (
            (SETTINGS_BUNDLE + b' renderBackup; "tsx-backup";', "must not contain Library renderer"),
            (SETTINGS_BUNDLE + b' renderPlayerStatus:fn; "tsx-player-status";', "must not contain screens renderer"),
            (
                SETTINGS_BUNDLE + b' renderGuideAssignTitle:fn; "tsx-guide-assign-title";',
                "must not contain screens renderer",
            ),
            (
                SETTINGS_BUNDLE + b' renderChannelPickerActions:fn; "tsx-channel-picker-actions";',
                "must not contain screens renderer",
            ),
            (b'const p = "unmarked";', "profile"),
        ):
            with self.subTest(leaked=leaked):
                (self.stage / "bundle.js").write_bytes(leaked)
                self.binary.write_bytes(b"header:" + leaked + b":footer")
                with self.assertRaisesRegex(ValueError, expected_err):
                    publish(self.stage, self.output, screens=False, entry="mixed/App.tsx")
                self.assertEqual(self.output.read_bytes(), b"known good")

    def test_required_renderer_registry_matches_lab_sources(self):
        lab = (build_desktop.ROOT / build_desktop.SCREENS_ENTRY).read_text()
        for prop, binding, component in (
            ("renderPlayerStatus", "playerStatusChrome", "PlayerStatus.tsx"),
            ("renderPlayerInfo", "playerInfoChrome", "PlayerInfo.tsx"),
            ("renderStartupRecovery", "startupRecoveryChrome", "Recovery.tsx"),
            ("renderVodBrowse", "vodBrowseText", "VodBrowse.tsx"),
            ("renderVodDetail", "renderVodDetail", "Vod.tsx"),
            ("renderRecordings", "recordingsChrome", "Recordings.tsx"),
            ("renderSportsPreview", "sportsPreviewChrome", "Sports.tsx"),
            ("renderSportsRail", "sportsRailChrome", "Sports.tsx"),
            ("renderPipControls", "pipControlsChrome", "PipControls.tsx"),
        ):
            with self.subTest(prop=prop):
                self.assertIn(f"{prop}={{{binding}}}", lab)
                source = (build_desktop.ROOT / "mixed" / component).read_text()
                self.assertIn(f'testID="{build_desktop.SCREENS_REQUIRED_RENDERERS[prop]}"', source)
        picker_source = (build_desktop.ROOT / "mixed" / "PickerChrome.tsx").read_text()
        for prop, binding in (
            ("renderGuideAssignTitle", "guidePicker.title"),
            ("renderGuideAssignActions", "guidePicker.actions"),
            ("renderChannelPickerTitle", "channelPicker.title"),
            ("renderChannelPickerActions", "channelPicker.actions"),
        ):
            with self.subTest(prop=prop):
                self.assertIn(f"{prop}={{{binding}}}", lab)
                self.assertIn(f'"{build_desktop.SCREENS_REQUIRED_RENDERERS[prop]}"', picker_source)

    def test_publish_rejects_test_only_and_mismatched_features(self):
        self.dep.write_text(self._screens_deps())
        # --screens missing mixed-screens feature
        self.artifact["features"] = ["mixed-ui"]
        (self.stage / "build.jsonl").write_text(json.dumps(self.artifact) + "\n")
        with self.assertRaisesRegex(ValueError, "artifact or features"):
            publish(self.stage, self.output, screens=True, entry="mixed/Lab.tsx")
        self.assertEqual(self.output.read_bytes(), b"known good")

        # --screens with test-support or mixed-pilot forbidden
        for forbidden in ("test-support", "mixed-pilot"):
            self.artifact["features"] = ["mixed-ui", "mixed-screens", forbidden]
            (self.stage / "build.jsonl").write_text(json.dumps(self.artifact) + "\n")
            with self.assertRaisesRegex(ValueError, "artifact or features"):
                publish(self.stage, self.output, screens=True, entry="mixed/Lab.tsx")
            self.assertEqual(self.output.read_bytes(), b"known good")

        # Settings-only with mixed-screens or mixed-pilot forbidden
        self.dep.write_text(
            " ".join(f"C:\\src\\screens\\settings_view\\{part}.rs"
                     for part in ("mixed", "device", "model\\contract"))
        )
        for forbidden in ("mixed-screens", "mixed-pilot"):
            self.artifact["features"] = ["mixed-ui", forbidden]
            (self.stage / "build.jsonl").write_text(json.dumps(self.artifact) + "\n")
            with self.assertRaisesRegex(ValueError, "artifact or features"):
                publish(self.stage, self.output, screens=False, entry="mixed/App.tsx")
            self.assertEqual(self.output.read_bytes(), b"known good")

    def test_publish_rejects_wrong_entry_point(self):
        # Wrong entry for Settings-only build
        (self.stage / "build.jsonl").write_text(json.dumps(self.artifact) + "\n")
        with self.assertRaisesRegex(ValueError, "entry point"):
            publish(self.stage, self.output, screens=False, entry="mixed/Lab.tsx")
        self.assertEqual(self.output.read_bytes(), b"known good")

        # Wrong entry for --screens build
        self.dep.write_text(self._screens_deps())
        self.artifact["features"] = ["mixed-ui", "mixed-screens"]
        (self.stage / "build.jsonl").write_text(json.dumps(self.artifact) + "\n")
        with self.assertRaisesRegex(ValueError, "entry point"):
            publish(self.stage, self.output, screens=True, entry="mixed/App.tsx")
        self.assertEqual(self.output.read_bytes(), b"known good")

    def test_screens_publish_still_rejects_native_settings_renderers(self):
        self.artifact["features"] = ["mixed-ui", "mixed-screens"]
        (self.stage / "build.jsonl").write_text(json.dumps(self.artifact) + "\n")
        base_deps = self._screens_deps()
        for file in ("view", "editors"):
            self.dep.write_text(base_deps + f" /screens/settings_view/{file}.rs")
            with self.assertRaisesRegex(ValueError, "renderer dependency"):
                publish(self.stage, self.output, screens=True, entry="mixed/Lab.tsx")
            self.assertEqual(self.output.read_bytes(), b"known good")

    def test_debug_requires_complete_cargo_profile(self):
        valid = self.artifact["profile"].copy()
        for metadata in (None, {}, {**valid, "test": 0}, {**valid, "debug_assertions": 1},
                         {**valid, "opt_level": "invalid"}):
            with self.subTest(metadata=metadata):
                self.artifact["profile"] = metadata
                self.reject("debug profile")
        self.artifact["profile"] = valid
        self.binary.rename(self.root / "iptv-app.exe")
        self.dep.rename(self.root / "iptv-app.d")
        self.artifact["executable"] = str(self.root / "iptv-app.exe")
        self.reject("debug profile")

    def test_debug_accepts_optimized_dev_cargo_profile(self):
        self.artifact["profile"]["opt_level"] = "2"
        (self.stage / "build.jsonl").write_text(json.dumps(self.artifact))
        manifest = publish(self.stage, self.output)
        self.assertEqual(manifest["opt_level"], "2")
        self.assertIs(manifest["debug_assertions"], True)


class DesktopPublication(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.addCleanup(os.chdir, Path.cwd())
        self.root = Path(tmp.name)
        (self.root / "nsh.rev").write_text("synthetic-revision")
        self.directory = self.root / "target/mixed-desktop-release"
        self.output = self.directory / "patina"
        self.manifest = self.directory / "artifact.json"
        self.bundle = self.directory / "bundle.js"
        self.builds = 0
        self.bundle_bytes = SETTINGS_BUNDLE
        for patch in (
            mock.patch.object(build_desktop, "ROOT", self.root),
            mock.patch.object(build_desktop.platform, "system", return_value="Linux"),
            mock.patch.object(build_desktop, "git", side_effect=lambda *args: (
                "synthetic-revision" if args[0] == "rev-parse" else ""
            )),
            mock.patch.object(build_desktop.subprocess, "run", side_effect=self.fake_run),
        ):
            patch.start()
            self.addCleanup(patch.stop)

    def fake_run(self, args, **kwargs):
        if args[0] != "cargo":
            if args[1] == "build":
                (Path(args[-1]) / "bundle.js").write_bytes(self.bundle_bytes)
            return
        self.builds += 1
        bundle = Path(kwargs["env"]["PATINA_COMPILED_UI"])
        binary = bundle.parent / "release" / "iptv-app"
        binary.parent.mkdir()
        binary.write_bytes(f"synthetic executable {self.builds}: ".encode() + bundle.read_bytes())
        binary.with_suffix(".d").write_text(" ".join(
            f"/screens/settings_view/{part}.rs" for part in ("mixed", "device", "model/contract")
        ))
        artifact = {"reason": "compiler-artifact", "executable": str(binary),
                    "features": ["mixed-ui"], "target": {"name": "iptv-app"},
                    "profile": {"opt_level": "3", "debuginfo": 0, "debug_assertions": False,
                                "overflow_checks": False, "test": False}}
        kwargs["stdout"].write(json.dumps(artifact).encode() + b"\n")

    def run_builder(self):
        build_desktop.main(["--release"])

    def assert_coherent(self):
        evidence = json.loads(self.manifest.read_text())
        self.assertEqual(evidence["binary_sha256"], hashlib.sha256(self.output.read_bytes()).hexdigest())
        self.assertEqual(evidence["bundle_sha256"], hashlib.sha256(self.bundle.read_bytes()).hexdigest())

    def test_overlapping_builder_cannot_replace_owned_output(self):
        self.run_builder()
        original_replace = Path.replace
        attempted = []

        def interleave(path, target):
            result = original_replace(path, target)
            if target == self.output and not attempted:
                attempted.append(None)
                try:
                    self.run_builder()
                except SystemExit as error:
                    attempted[0] = str(error)
            return result

        with mock.patch.object(Path, "replace", interleave):
            self.run_builder()
        self.assertEqual(len(attempted), 1)
        self.assertIn("already", attempted[0] or "")
        self.assertEqual(self.builds, 2)
        self.assert_coherent()
        self.run_builder()
        self.assertEqual(self.builds, 3)
        self.assert_coherent()

    def test_interrupted_publication_invalidates_evidence_and_releases_owner(self):
        self.run_builder()
        self.assert_coherent()
        original_replace = Path.replace
        previous_bundle = self.bundle.read_bytes()
        self.bundle_bytes = SETTINGS_BUNDLE + b" /* updated */"

        def fail_bundle(path, target):
            if target == self.bundle:
                raise OSError("synthetic bundle publication failure")
            return original_replace(path, target)

        with mock.patch.object(Path, "replace", fail_bundle):
            with self.assertRaisesRegex(OSError, "synthetic bundle publication failure"):
                self.run_builder()
        self.assertFalse(self.manifest.exists())
        self.assertEqual(self.bundle.read_bytes(), previous_bundle)
        self.assertIn(self.bundle_bytes, self.output.read_bytes())
        self.run_builder()
        self.assert_coherent()



    def test_darwin_build_env_propagates_pinned_mpv_lib(self):
        root = Path("/tmp/patina-test")
        bundle = root / "bundle.js"
        env = build_desktop.cargo_build_env(
            "Darwin", {"PATINA_MPV_LIB": "/pinned/runtime/lib"}, bundle, root
        )
        self.assertEqual(env["IPTV_RS_MPV_LIB_DIR"], "/pinned/runtime/lib")
        self.assertEqual(env["PATINA_COMPILED_UI"], str(bundle))
        explicit = build_desktop.cargo_build_env(
            "Darwin",
            {"PATINA_MPV_LIB": "/pinned/runtime/lib", "IPTV_RS_MPV_LIB_DIR": "/explicit/lib"},
            bundle,
            root,
        )
        self.assertEqual(explicit["IPTV_RS_MPV_LIB_DIR"], "/explicit/lib")
        linux = build_desktop.cargo_build_env(
            "Linux", {"PATINA_MPV_LIB": "/pinned/runtime/lib"}, bundle, root
        )
        self.assertNotIn("IPTV_RS_MPV_LIB_DIR", linux)


if __name__ == "__main__":
    unittest.main()
