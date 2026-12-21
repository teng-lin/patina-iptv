"""Focused unit tests and negative controls for mixed/android/build_android.py."""
import json
from pathlib import Path
import tempfile
import unittest

import build_android as mod


def write_valid_fixture(root: Path):
    app_tsx = root / "App.tsx"
    app_tsx.write_text(
        'import { mount, nativeModule, View } from "nsh";\n'
        'import { editorFor } from "../TextEditor";\n'
        'import { SettingsBridge, Settings, Pages } from "../Settings";\n'
        'const { MixedRoot } = nativeModule<typeof import("../native")>("patina/desktop");\n'
        'const main = await SettingsBridge.frame(0);\n'
        'mount(() => <MixedRoot settings={<View testID="tsx-settings">{editorFor(main, SettingsBridge, Settings, Pages)}</View>} />);\n',
        encoding="utf-8",
    )
    manifest = root / "nsh.json"
    manifest.write_text(
        json.dumps({"entry": "App.tsx", "rust": "bridge"}),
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
        'nativeModule("patina/desktop"); SettingsBridge; MixedRoot; "tsx-settings";',
        encoding="utf-8",
    )
    (stage / "bundle.nshc").write_bytes(b"NSHC\x01\x00\x00\x00")

    runner_lib = root / "lib.rs"
    runner_lib.write_text(
        "#[cfg(target_os = \"android\")]\n"
        "nsh::ui_sets!(vec![nsh_base::registry(), set_app_patina_android_mixed()]);\n"
        "#[cfg(target_os = \"android\")]\n"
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
        "/repo/crates/iptv-app/src/screens/settings_view/model/contract.rs\n",
        encoding="utf-8",
    )
    jsonl = root / "check.jsonl"
    records = [
        {
            "reason": "compiler-artifact",
            "package_id": "path+file:///repo/crates/iptv-app#0.2.5",
            "target": {"name": "iptv_app", "kind": ["lib"]},
            "features": ["mixed-ui"],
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
            "package_id": "path+file:///repo/mixed/android/.nsh/rust-describe/android#nsh-app-patina-android-mixed-0000-android@0.0.0",
            "target": {"name": "nsh_app_patina_android_mixed_0000_android", "kind": ["cdylib"]},
            "features": ["js", "svg"],
            "filenames": [str(root / "librunner.rmeta")],
        },
    ]
    jsonl.write_text("\n".join(json.dumps(r) for r in records) + "\n", encoding="utf-8")
    return app_tsx, manifest, shipping, stage, runner_lib, dep, jsonl


class AndroidMixedChecksTest(unittest.TestCase):
    def test_real_repo_files_pass_static_checks(self):
        mod.check_app_entry(
            mod.ANDROID_DIR / "App.tsx",
            mod.ANDROID_DIR / "nsh.json",
            mod.ROOT / "crates/iptv-app/nsh.json",
        )

    def test_valid_fixture_passes_all_verifiers(self):
        with tempfile.TemporaryDirectory() as tmp:
            app_tsx, manifest, shipping, stage, runner_lib, _, jsonl = write_valid_fixture(Path(tmp))
            mod.check_app_entry(app_tsx, manifest, shipping)
            mod.check_bundle_stage(stage)
            mod.check_generated_android_runner(runner_lib)
            mod.check_cargo_artifacts(jsonl, expect_embedded_ui=True)

    def test_negative_rejects_desktop_window_or_peer_slots(self):
        with tempfile.TemporaryDirectory() as tmp:
            app_tsx, manifest, shipping, _, _, _, _ = write_valid_fixture(Path(tmp))
            app_tsx.write_text(
                app_tsx.read_text(encoding="utf-8") + '\nimport { Window } from "nsh/desktop";\n',
                encoding="utf-8",
            )
            with self.assertRaisesRegex(ValueError, "nsh/desktop"):
                mod.check_app_entry(app_tsx, manifest, shipping)

    def test_negative_rejects_root_in_mixed_manifest(self):
        with tempfile.TemporaryDirectory() as tmp:
            app_tsx, manifest, shipping, _, _, _, _ = write_valid_fixture(Path(tmp))
            manifest.write_text(
                json.dumps({"entry": "App.tsx", "rust": "bridge", "root": "App"}),
                encoding="utf-8",
            )
            with self.assertRaisesRegex(ValueError, "root"):
                mod.check_app_entry(app_tsx, manifest, shipping)

    def test_negative_rejects_rust_main_in_generated_runner(self):
        with tempfile.TemporaryDirectory() as tmp:
            _, _, _, _, runner_lib, _, _ = write_valid_fixture(Path(tmp))
            runner_lib.write_text(
                runner_lib.read_text(encoding="utf-8") + "nsh::main!(app_root());\n",
                encoding="utf-8",
            )
            with self.assertRaisesRegex(ValueError, "app_root"):
                mod.check_generated_android_runner(runner_lib)

    def test_negative_rejects_native_settings_view_in_dep_info(self):
        with tempfile.TemporaryDirectory() as tmp:
            _, _, _, _, _, dep, jsonl = write_valid_fixture(Path(tmp))
            dep.write_text(
                dep.read_text(encoding="utf-8")
                + " /repo/crates/iptv-app/src/screens/settings_view/view.rs\n",
                encoding="utf-8",
            )
            with self.assertRaisesRegex(ValueError, "view"):
                mod.check_cargo_artifacts(jsonl, expect_embedded_ui=True)

    def test_negative_rejects_native_settings_editors_in_dep_info(self):
        with tempfile.TemporaryDirectory() as tmp:
            _, _, _, _, _, dep, jsonl = write_valid_fixture(Path(tmp))
            dep.write_text(
                dep.read_text(encoding="utf-8")
                + " /repo/crates/iptv-app/src/screens/settings_view/editors.rs\n",
                encoding="utf-8",
            )
            with self.assertRaisesRegex(ValueError, "editors"):
                mod.check_cargo_artifacts(jsonl, expect_embedded_ui=True)

    def test_negative_rejects_missing_bundle_bytecode(self):
        with tempfile.TemporaryDirectory() as tmp:
            _, _, _, stage, _, _, _ = write_valid_fixture(Path(tmp))
            (stage / "bundle.nshc").unlink()
            with self.assertRaisesRegex(ValueError, "bundle.nshc"):
                mod.check_bundle_stage(stage)

    def test_negative_rejects_experimental_lab_dependencies(self):
        for lab_only in (
            "/shell/mixed/search.rs",
            "/shell/mixed/sports.rs",
            "/shell/mixed/recordings.rs",
            "/screens/search_view/model.rs",
            "/screens/recordings_view/model.rs",
            "/screens/recordings_view/model/pilot.rs",
            "/screens/sports_view/model.rs",
            "/screens/sports_view/model/pilot.rs",
        ):
            with tempfile.TemporaryDirectory() as tmp:
                _, _, _, _, _, dep, jsonl = write_valid_fixture(Path(tmp))
                dep.write_text(
                    dep.read_text(encoding="utf-8") + f" /repo/crates/iptv-app/src{lab_only}\n",
                    encoding="utf-8",
                )
                with self.assertRaisesRegex(ValueError, "experimental lab dependency"):
                    mod.check_cargo_artifacts(jsonl, expect_embedded_ui=True)


if __name__ == "__main__":
    unittest.main()
