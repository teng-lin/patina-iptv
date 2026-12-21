"""Portable controls for the standalone iOS build's artifact checks."""

import json
from pathlib import Path
import plistlib
import tempfile
import unittest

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


if __name__ == "__main__":
    unittest.main()
