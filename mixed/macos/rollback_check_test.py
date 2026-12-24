"""Failing controls for the macOS package rollback check. No app is launched."""
import hashlib
import json
from pathlib import Path
import plistlib
import sys
import tempfile
import unittest
from unittest import mock

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT), str(ROOT / "mixed")]
from mixed.macos import rollback_check as check  # noqa: E402
import rollout  # noqa: E402

LOG = "\n".join(f"iptv startup: {marker} +1 ms" for marker in check.STARTUP)


def saved(value, accent="amber"):
    return {"global": {check.KEY: value, "appearance.accent": accent}}


class Phases(unittest.TestCase):
    def test_accepts_a_complete_phase(self):
        check.check_phase("edit", LOG, saved(75), 75)

    def test_rejects_a_missing_startup_marker(self):
        for marker in check.STARTUP:
            with self.subTest(marker), self.assertRaisesRegex(ValueError, "startup marker"):
                check.check_phase("edit", LOG.replace(marker, "other"), saved(75), 75)

    def test_rejects_a_fatal_error_after_startup(self):
        for marker in check.FATAL:
            with self.subTest(marker), self.assertRaisesRegex(ValueError, "unexpected error"):
                check.check_phase("edit", f"{LOG}\n{marker.upper()}", saved(75), 75)

    def test_rejects_a_stale_or_reset_setting(self):
        for settings in (saved(70), saved("75"), saved(75, "blue"), {}):
            with self.subTest(settings), self.assertRaisesRegex(ValueError, "expected"):
                check.check_phase("edit", LOG, settings, 75)

    def test_sequence_edits_on_both_sides_and_recovers(self):
        self.assertEqual([p[1] for p in check.PHASES].index("previous-tsx"), 3)
        self.assertEqual(check.PHASES[-1][1], "mixed-screens")
        for earlier, later in zip(check.PHASES, check.PHASES[1:]):
            self.assertEqual(earlier[3], later[2])
        edited = {package for _, package, before, after in check.PHASES if before != after}
        self.assertEqual(edited, set(check.MODES))


class Store(unittest.TestCase):
    def verify(self, content):
        with tempfile.TemporaryDirectory() as temporary:
            (Path(temporary) / "iptv.sqlite").write_bytes(content)
            check.check_store(Path(temporary), (check.CHANNEL,))

    def test_store_must_be_encrypted(self):
        self.verify(b"\x91" * 4096)
        for content in (b"", b"\x91" * 100, b"SQLite format 3\0" + b"\x91" * 4096,
                        b"\x91" * 4096 + check.CHANNEL.encode()):
            with self.subTest(content[:16]), self.assertRaises(ValueError):
                self.verify(content)


class Pair(unittest.TestCase):
    CURRENT, PREVIOUS = b"synthetic current bundle", b"synthetic previous bundle"

    def verify(self, current=CURRENT, previous=PREVIOUS, current_image=None, previous_image=None):
        with tempfile.TemporaryDirectory() as temporary:
            apps, evidence = {}, {}
            images = {"mixed-screens": current_image or current, "previous-tsx": previous_image or previous}
            for mode, bundle in (("mixed-screens", current), ("previous-tsx", previous)):
                evidence[mode] = Path(temporary) / mode
                apps[mode] = evidence[mode] / "Patina.app"
                (apps[mode] / "Contents/MacOS").mkdir(parents=True)
                (apps[mode] / "Contents/Info.plist").write_bytes(plistlib.dumps({"CFBundleExecutable": "patina"}))
                (apps[mode] / "Contents/MacOS/patina").write_bytes(images[mode])
                (evidence[mode] / "bundle.js").write_bytes(bundle)
            # The release-host verifier has its own tests. These cover the pair.
            with (mock.patch.dict(check.HOST, verify=lambda *_: None),
                  mock.patch.object(check, "cdhash", return_value="ab"),
                  mock.patch.object(check.verified_ui, "verified_files", return_value={"js": self.PREVIOUS})):
                return check.check_pair(apps, evidence)

    def test_records_both_digests(self):
        result = self.verify()
        self.assertEqual(result["previous-tsx"]["js_sha256"], hashlib.sha256(self.PREVIOUS).hexdigest())

    def test_rejects_an_unpinned_previous_bundle(self):
        with self.assertRaisesRegex(ValueError, "pinned"):
            self.verify(previous=b"another bundle")

    def test_rejects_identical_bundles(self):
        with self.assertRaisesRegex(ValueError, "Identical"):
            self.verify(current=self.PREVIOUS)

    def test_rejects_an_executable_with_both_bundles(self):
        both = self.CURRENT + self.PREVIOUS
        for image in ("current_image", "previous_image"):
            with self.subTest(image), self.assertRaisesRegex(ValueError, "also embeds"):
                self.verify(**{image: both})


class Isolation(unittest.TestCase):
    def test_app_gets_only_the_disposable_home(self):
        with mock.patch.dict(check.os.environ, {"HOME": "/real", "PATINA_X": "1", "IPTV_X": "1"}):
            env = check.app_environment(Path("/disposable"))
        self.assertEqual((env["HOME"], env["CFFIXED_USER_HOME"]), ("/disposable", "/disposable"))
        self.assertFalse([name for name in env if name.startswith(("PATINA_", "IPTV_"))])

    @unittest.skipUnless(sys.platform == "darwin", "requires sandbox-exec")
    def test_sandbox_denies_the_real_profile_and_keychains(self):
        with tempfile.TemporaryDirectory() as temporary:
            home = Path(temporary).resolve()
            profile = home / "sandbox.sb"
            profile.write_text(check.sandbox_profile(home))
            for relative in ("Library/Application Support/iptv-rs/f", "Library/Keychains/f", "allowed/f"):
                path = home / relative
                path.parent.mkdir(parents=True)
                path.write_text("synthetic")
                result = check.subprocess.run(["sandbox-exec", "-f", profile, "/bin/cat", path],
                                              capture_output=True, timeout=30)
                self.assertEqual(result.returncode == 0, relative.startswith("allowed"), relative)


class Report(unittest.TestCase):
    def test_local_report_never_satisfies_the_release_gate(self):
        digest = hashlib.sha256(check.verified_ui.verified_files("macos")["js"]).hexdigest()
        report = check.build_report({"previous-tsx": {"js_sha256": digest}}, [], "0" * 40)
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary) / "report.json"
            path.write_text(json.dumps(report))
            accepted, blockers = rollout._check_rollback_evidence(ROOT, "macos", path)
        self.assertFalse(accepted)
        for text in ("tested=true", "settings edit through rollback", "isolated_package_fallback"):
            self.assertTrue(any(text in blocker for blocker in blockers), text)


if __name__ == "__main__":
    unittest.main()
