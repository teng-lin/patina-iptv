"""Check the actual native library and optional live Settings view in both modes."""
from pathlib import Path
import tempfile
import unittest

from build_host_apk_test import write_fake_apk
import vpn_check as mod


class VpnCheckTest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.apk = Path(temp.name) / "host.apk"
        self.abi = "arm64-v8a"

    def build(self, staged, **options):
        write_fake_apk(self.apk, include_vpn_engine=staged, include_vpn_runtime=staged,
                       include_vpn_notice=staged, **options)

    def test_both_modes_require_the_matching_library(self):
        for enabled in (True, False):
            with self.subTest(enabled=enabled):
                self.build(enabled, compiled_vpn=enabled)
                mod.check(self.apk, self.abi, enabled)
                self.build(enabled, compiled_vpn=not enabled)
                with self.assertRaisesRegex(ValueError, "compiled VPN"):
                    mod.check(self.apk, self.abi, enabled)
                self.build(enabled, compiled_vpn=None)
                with self.assertRaisesRegex(ValueError, "compiled VPN"):
                    mod.check(self.apk, self.abi, enabled)

    def test_no_vpn_rejects_partial_staging(self):
        for part in ("include_vpn_engine", "include_vpn_runtime", "include_vpn_notice"):
            with self.subTest(part=part):
                write_fake_apk(self.apk, **{part: True})
                with self.assertRaisesRegex(ValueError, "stale VPN"):
                    mod.check(self.apk, self.abi, False)

    def test_vpn_rejects_missing_runtime(self):
        write_fake_apk(self.apk, compiled_vpn=True, include_vpn_engine=True)
        with self.assertRaisesRegex(ValueError, "missing non-empty"):
            mod.check(self.apk, self.abi, True)

    def test_generic_input_rejected_before_staging(self):
        self.build(False)
        stage = self.apk.parent / "stage"
        with self.assertRaisesRegex(ValueError, "compiled VPN"):
            mod.host_apk.extract_generic_apk(self.apk, self.abi, stage, vpn=True)
        self.assertFalse(stage.exists())

    def test_conflicting_labels_are_not_a_valid_build(self):
        with self.assertRaisesRegex(ValueError, "compiled VPN"):
            mod.host_apk.check_native_mode(b"patina.mixed.vpn=enabled patina.mixed.vpn=disabled", True)

    def test_wrong_bundle_rejected_after_packaging(self):
        self.build(False)
        with self.assertRaisesRegex(ValueError, "changed"):
            mod.host_apk.verify_apk_archive(self.apk, self.abi, expected_bundle=b"other")

    def test_visible_tab_and_hidden_profile(self):
        xml = self.apk.parent / "ui.xml"
        for field, label in (("text", "VPN"), ("content-desc", "VPN profile · Not set up")):
            xml.write_text(f'<hierarchy><node {field}="{label}" /></hierarchy>')
            self.build(True, compiled_vpn=True)
            mod.check(self.apk, self.abi, True, xml)
            self.build(False)
            with self.assertRaisesRegex(ValueError, "unexpectedly"):
                mod.check(self.apk, self.abi, False, xml)
        xml.write_text('<hierarchy><node text="Chromecast HTTP relay" /></hierarchy>')
        self.build(True, compiled_vpn=True)
        with self.assertRaisesRegex(ValueError, "hidden"):
            mod.check(self.apk, self.abi, True, xml)


if __name__ == "__main__":
    unittest.main()
