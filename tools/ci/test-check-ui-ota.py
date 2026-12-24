"""The UI update host check must run in CI and reject a build without the adapter."""
import importlib.util
import json
from pathlib import Path
import unittest

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("ui_ota", Path(__file__).with_name("check-ui-ota.py"))
check = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(check)
APP = "path+file:///w/crates/iptv-app#0.3.0"


def records(cfgs=("patina_ui_ota", "patina_embedded_ui"), features=("ui-ota",), kind="bin", package=APP):
    return "\n".join(json.dumps(record) for record in (
        {"reason": "build-script-executed", "package_id": package, "cfgs": list(cfgs)},
        {"reason": "compiler-artifact", "package_id": package, "target": {"kind": [kind]},
         "features": list(features)},
        {"reason": "build-finished", "success": True},
    ))


class UiOtaCheck(unittest.TestCase):
    def test_evidence(self):
        check.check_evidence(records())
        for name, output in {
            "feature without a configuration": records(cfgs=("patina_embedded_ui",)),
            "no embedded UI": records(cfgs=("patina_ui_ota",)),
            "library only": records(kind="lib"),
            "other feature": records(features=("mixed-screens",)),
            "other package": records(package="path+file:///w/crates/iptv-core#0.3.0"),
            "nothing": "",
        }.items():
            with self.subTest(name), self.assertRaises(ValueError):
                check.check_evidence(output)

    def test_ci_runs_it_in_the_linux_app_part(self):
        workflow = (ROOT / ".github/workflows/ci.yml").read_text(encoding="utf-8")
        step = workflow.split("- name: Compile the signed UI update host", 1)[1].split("- name:", 1)[0]
        self.assertIn("if: matrix.part == 'app'", step)
        self.assertIn('NSH_CLI="$NSH" python3 tools/ci/check-ui-ota.py', step)
        self.assertIn("ui-ota", check.CARGO)


if __name__ == "__main__":
    unittest.main()
