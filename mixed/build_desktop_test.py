"""Exercise distribution checks before publishing a desktop executable."""
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from build_desktop import publish


class DesktopArtifact(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.stage = self.root / "stage"
        self.stage.mkdir()
        self.output = self.root / "patina"
        self.output.write_bytes(b"known good")
        self.binary = self.root / "iptv-app.exe"
        self.binary.write_bytes(b"header:expected script:footer")
        (self.stage / "bundle.js").write_bytes(b"expected script")
        self.dep = self.binary.with_suffix(".d")
        self.dep.write_text(
            " ".join(f"C:\\src\\screens\\settings_view\\{part}.rs"
                     for part in ("mixed", "device", "model\\contract"))
        )
        self.artifact = {"executable": str(self.binary), "features": ["mixed-ui"],
                         "target": {"name": "iptv-app"}}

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
            self.dep.write_text(inputs + f" C:{lab_only.replace('/', chr(92))}")
            self.reject("experimental lab dependency")


if __name__ == "__main__":
    unittest.main()
