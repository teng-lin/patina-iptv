#!/usr/bin/env python3
"""Exercise the desktop build-script staging guard with real NSH bundles."""
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
NSH = Path(os.environ.get(
    "NSH_CLI", ROOT.parent / "nsh-patina/target/release" / ("nsh.exe" if os.name == "nt" else "nsh")
)).resolve()


class EmbeddedUiTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        tmp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(tmp.cleanup)
        cls.root = Path(tmp.name)
        shutil.copy2(ROOT / "crates/iptv-app/desktop_bundle.rs", cls.root / "desktop_bundle.rs")
        harness = cls.root / "guard.rs"
        harness.write_text(
            '''
mod desktop_bundle;
use std::{env, path::Path};
fn main() {
    let args: Vec<_> = env::args_os().collect();
    let screens = args[1] == "screens";
    if let Err(error) = desktop_bundle::stage(Path::new(&args[2]), Path::new(&args[3]), screens) {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
''',
            encoding="utf-8",
        )
        cls.guard = cls.root / ("guard.exe" if os.name == "nt" else "guard")
        subprocess.run(
            ["rustc", "--edition=2024", str(harness), "-o", str(cls.guard)],
            check=True, cwd=ROOT, timeout=60,
        )
        cls.bundles = {}
        for profile, entry in (("settings", "mixed/App.tsx"), ("screens", "mixed/Lab.tsx")):
            for release in (False, True):
                stage = cls.root / f"{profile}-{release}"
                command = [str(NSH), "build", entry, "-o", str(stage)]
                if release:
                    command.append("--release")
                subprocess.run(command, check=True, cwd=ROOT, timeout=60)
                cls.bundles[profile, release] = stage / "bundle.js"

    def setUp(self):
        tmp = tempfile.TemporaryDirectory(dir=self.root)
        self.addCleanup(tmp.cleanup)
        self.stage = Path(tmp.name)
        self.output = self.stage / "patina-ui.js"

    def run_guard(self, profile, bundle):
        return subprocess.run(
            [str(self.guard), profile, str(bundle), str(self.output)],
            capture_output=True, text=True, timeout=10,
        )

    def assert_rejected(self, profile, bundle):
        self.output.write_bytes(b"previous valid stage")
        result = self.run_guard(profile, bundle)
        self.assertNotEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.output.read_bytes(), b"previous valid stage")

    def test_both_real_bundle_profiles_stage_exact_bytes(self):
        for (profile, release), bundle in self.bundles.items():
            with self.subTest(profile=profile, release=release):
                result = self.run_guard(profile, bundle)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(self.output.read_bytes(), bundle.read_bytes())

    def test_cross_profile_substitution_is_rejected(self):
        for (profile, release), bundle in self.bundles.items():
            with self.subTest(profile=profile, release=release):
                self.assert_rejected("screens" if profile == "settings" else "settings", bundle)

    def test_reused_input_path_cannot_replace_verified_stage_with_wrong_profile(self):
        reused = self.stage / "bundle.js"
        settings = self.bundles["settings", False].read_bytes()
        screens = self.bundles["screens", False].read_bytes()
        reused.write_bytes(settings)
        self.assertEqual(self.run_guard("settings", reused).returncode, 0)
        reused.write_bytes(screens)
        result = self.run_guard("settings", reused)
        self.assertNotEqual(result.returncode, 0, result.stderr)
        self.assertIn("tsx-root-mixed-ui-v1", result.stderr)
        self.assertEqual(self.output.read_bytes(), settings)
        self.assertEqual(self.run_guard("screens", reused).returncode, 0)
        self.assertEqual(self.output.read_bytes(), screens)

    def test_empty_stale_unmarked_and_ambiguous_bundles_are_rejected(self):
        settings = self.bundles["settings", False].read_bytes()
        screens = self.bundles["screens", False].read_bytes()
        stale_settings = settings.replace(b"tsx-root-mixed-ui-v1", b"tsx-root")
        stale_screens = screens.replace(b"tsx-root-mixed-screens-v1", b"tsx-root")
        unknown_version = settings.replace(b"tsx-root-mixed-ui-v1", b"tsx-root-mixed-ui-v10")
        self.assertNotEqual(stale_settings, settings)
        self.assertNotEqual(stale_screens, screens)
        self.assertNotEqual(unknown_version, settings)
        broken = self.stage / "broken.js"
        for data in (b"", b" \n", b"\xff", stale_settings, stale_screens, unknown_version, settings + screens):
            for profile in ("settings", "screens"):
                with self.subTest(data=data[:40], profile=profile):
                    broken.write_bytes(data)
                    self.assert_rejected(profile, broken)


if __name__ == "__main__":
    unittest.main()
