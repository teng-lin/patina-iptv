"""Linux SDK gate contracts. No Rust build, JS compiler or display required."""
import importlib.util
import json
import os
from pathlib import Path
import runpy
import subprocess
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("sdk_ci", ROOT / "tools/screen-sdk/ci.py")
sdk = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(sdk)
PASS = "test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 50 filtered out\n"
# Atlas, the backdrop's one Sports case, withdrawal, Beacon and builtin.
LAYOUTS = PASS + PASS.replace("3 passed", "1 passed") + PASS * 3
PROVIDER = ("test host::native::provider::tests::credential_only_reaches_an_exact_get_including_query ... ok\n"
            + PASS.replace("3 passed", "1 passed"))


class ScreenSdkGate(unittest.TestCase):
    def test_sdk_paths_select_the_linux_app_job(self):
        select = runpy.run_path(str(ROOT / "tools/ci/validation-plan.py"))["select"]
        for path in ("tools/screen-sdk/ci.py", "tools/screen-sdk/test.sh", "tools/screen-sdk/build.sh",
                     "tools/screen-sdk/launch_view.py", "tools/screen-sdk/test_launch_view.py",
                     "tools/screen-sdk/Atlas.tsx", "tools/screen-sdk/Backdrop.tsx", "tools/screen-sdk/Plugin.tsx", "mixed/ProviderSDK.ts",
                     "crates/iptv-app/src/host/native/provider.rs"):
            with self.subTest(path=path):
                self.assertTrue(select([path])["host"])
        self.assertFalse(select(["tools/screen-sdk/README.md"])["host"])
        workflow = (ROOT / ".github/workflows/ci.yml").read_text()
        step = workflow.split("- name: Verify provider relay and Screen SDK", 1)[1].split("- name:", 1)[0]
        self.assertIn("if: matrix.part == 'app'", step)
        self.assertIn('python3 tools/screen-sdk/ci.py "$RUNNER_TEMP/patina-harnesses.json"', step)

    def test_reuse_and_feature_gates(self):
        with tempfile.TemporaryDirectory() as temp:
            manifest = Path(temp) / "manifest.json"
            manifest.write_text(json.dumps({"app": __file__}))
            with (patch.dict(os.environ, NSH="/pinned/nsh", IPTV_RS_MPV_LIB_DIR="/pinned/lib"),
                  patch("builtins.print"),
                  patch.object(sdk, "launcher_tests") as launcher,
                  patch.object(sdk, "kit_tests") as kit,
                  patch.object(sdk.subprocess, "run") as run):
                run.side_effect = [subprocess.CompletedProcess([], 0, stdout=text)
                                   for text in ("", LAYOUTS, PROVIDER)]
                sdk.main(manifest)
        launcher.assert_called_once_with()
        self.assertEqual(kit.call_args.args[0]["NSH_CLI"], "/pinned/nsh")
        split, layouts, rust = run.call_args_list
        self.assertEqual(split.args[0], ["bash", "mixed/run.sh", "--split-desktop"])
        self.assertTrue(split.kwargs["check"])
        self.assertEqual(layouts.args[0], ["bash", "tools/screen-sdk/test.sh", __file__,
                                           str(ROOT / "target/mixed/split-desktop/bundle.js")])
        self.assertEqual(layouts.kwargs["env"]["PATINA_MPV_LIB"], "/pinned/lib")
        self.assertEqual(layouts.kwargs["env"]["NSH_CLI"], "/pinned/nsh")
        self.assertEqual(rust.args[0][:9], ["cargo", "test", "--locked", "-p", "iptv-app", "--lib",
                                           "--features", "mixed-pilot,provider-lab", "host::native::provider::"])
        self.assertNotIn("--release", rust.args[0])

    def test_empty_ignored_missing_or_wrong_suite_fails(self):
        zero = PASS.replace("3 passed", "0 passed")
        for output in ("", zero, PASS, PROVIDER.replace("credential_only", "other"),
                       PROVIDER.replace("0 ignored", "1 ignored")):
            with self.assertRaises(RuntimeError):
                sdk.check_provider(output)
        for output in ("", PASS * 3, PASS * 4, PASS * 5, PASS + zero + PASS * 3, LAYOUTS + zero,
                       LAYOUTS.replace("0 ignored", "1 ignored", 1)):
            with self.assertRaises(RuntimeError):
                sdk.check_layouts(output)
        with (patch("builtins.print"),
              patch.object(sdk.subprocess, "run", return_value=subprocess.CompletedProcess([], 1, PROVIDER))):
            with self.assertRaises(subprocess.CalledProcessError):
                sdk.checked_output([], {})

    def test_launcher_must_run_without_skips(self):
        with (patch.object(unittest.defaultTestLoader, "discover") as discover,
              patch.object(unittest.TextTestRunner, "run") as run):
            for total, skipped in ((0, []), (2, [("case", "unsupported")])):
                run.return_value.testsRun = total
                run.return_value.skipped = skipped
                with self.assertRaises(RuntimeError):
                    sdk.launcher_tests()
            discover.assert_any_call(str(sdk.SDK), pattern="test_launch_view.py")
            discover.assert_any_call(str(sdk.SDK), pattern="test_default_install.py")


if __name__ == "__main__":
    unittest.main()
