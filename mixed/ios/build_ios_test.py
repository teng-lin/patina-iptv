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
            graph = "iptv-app v0.1.0|mixed-ui\niptv-runtime v0.1.0|native,test-pin-cost\n"
            with (
                mock.patch.object(build_ios, "ROOT", root),
                mock.patch.object(build_ios, "BUILD", build),
                mock.patch.object(build_ios, "output", return_value="/synthetic/pinned/tool"),
                mock.patch.object(build_ios, "run", return_value=subprocess.CompletedProcess([], 0, stdout=graph)) as run,
            ):
                with self.assertRaisesRegex(ValueError, "iptv-runtime/test-pin-cost"):
                    build_ios.build_runner(root / "mpvkit")
            run.assert_called_once()
            self.assertEqual(run.call_args.args[0][1], "tree")


if __name__ == "__main__":
    unittest.main()
