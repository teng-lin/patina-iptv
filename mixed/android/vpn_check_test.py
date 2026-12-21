"""Focused unit tests and negative controls for mixed/android/vpn_check.py."""
from pathlib import Path
import tempfile
import unittest
import zipfile

import vpn_check as mod


DISASM_COMPILED_VPN_O0 = """\
 37b1050: 90028e61 adrp x1, 0x897d000
 37b1054: 91322021 add x1, x1, #0xc88
 37b1058: aa0103e0 mov x0, x1
 37b105c: 95037ed4 bl 0x7890bac <_RNvYINtNtCs_4core6option6OptionReENtNtB7_3cmp9PartialEq2ne>
 37b10a8: 9400013b bl 0x37b1594 <_RNvNtNtNtNtNtCs_8iptv_app4host6native14credential_key3vpn7control9requested>
"""

DISASM_NO_VPN_O0 = """\
 37b1050: 90028e60 adrp x0, 0x897d000
 37b1054: 91320000 add x0, x0, #0xc00
 37b1058: 90028e61 adrp x1, 0x897d000
 37b105c: 91322021 add x1, x1, #0xc88
 37b1060: 95037ed4 bl 0x7890bac <_RNvYINtNtCs_4core6option6OptionReENtNtB7_3cmp9PartialEq2ne>
 37b10a8: 9400013b bl 0x37b1594 <_RNvNtNtNtNtNtCs_8iptv_app4host6native14credential_key3vpn7control9requested>
"""

DISASM_COMPILED_VPN_OPT = """\
 37b1050: 97c613c6 bl 0x2935f90 <OnceLock::get_or_init>
 37b1078: d65f03c0 ret
"""


class VpnCheckTest(unittest.TestCase):
    def test_distinguishes_compiled_in_vpn_from_non_vpn_disassembly(self):
        ok_o0, _ = mod.inspect_attach_disassembly(DISASM_COMPILED_VPN_O0)
        ok_opt, _ = mod.inspect_attach_disassembly(DISASM_COMPILED_VPN_OPT)
        no_vpn, _ = mod.inspect_attach_disassembly(DISASM_NO_VPN_O0)
        self.assertTrue(ok_o0)
        self.assertTrue(ok_opt)
        self.assertFalse(no_vpn)

    def test_staging_alone_cannot_confirm_vpn(self):
        with self.assertRaisesRegex(ValueError, "--symbols"):
            mod.verify_vpn_consistency(staged_libs=True, compiled_in=None, expect_vpn=True)

    def test_negative_staged_libs_without_compiled_in_vpn_fails(self):
        with self.assertRaisesRegex(ValueError, "compiled WITHOUT PATINA_VPN=1"):
            mod.verify_vpn_consistency(
                staged_libs=True,
                compiled_in=False,
                expect_vpn=True,
            )

    def test_negative_compiled_in_vpn_without_staged_libs_fails(self):
        with self.assertRaisesRegex(ValueError, "missing staged libiptv_tunnel.so"):
            mod.verify_vpn_consistency(
                staged_libs=False,
                compiled_in=True,
                expect_vpn=True,
            )

    def test_staging_alone_cannot_confirm_vpn(self):
        with self.assertRaisesRegex(ValueError, "--symbols"):
            mod.verify_vpn_consistency(staged_libs=True, compiled_in=None, expect_vpn=True)

    def test_negative_staged_libs_but_hidden_runtime_row_fails(self):
        with self.assertRaisesRegex(ValueError, "VPN profile is hidden at runtime"):
            mod.verify_vpn_consistency(
                staged_libs=True,
                compiled_in=True,
                runtime_row_visible=False,
                expect_vpn=True,
            )

    def test_staged_and_compiled_and_visible_passes(self):
        mod.verify_vpn_consistency(
            staged_libs=True,
            compiled_in=True,
            runtime_row_visible=True,
            expect_vpn=True,
        )

    def test_no_vpn_negative_control_passes_and_rejects_leak(self):
        mod.verify_vpn_consistency(
            staged_libs=False,
            compiled_in=False,
            runtime_row_visible=False,
            expect_vpn=False,
        )
        with self.assertRaisesRegex(ValueError, "must not stage"):
            mod.verify_vpn_consistency(staged_libs=True, compiled_in=False, expect_vpn=False)

    def test_inspect_staged_vpn_and_settings_xml(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            apk = root / "test.apk"
            with zipfile.ZipFile(apk, "w") as zf:
                zf.writestr("lib/arm64-v8a/libiptv_tunnel.so", b"\x7fELF")
                zf.writestr("lib/arm64-v8a/libc++_shared.so", b"\x7fELF")
                zf.writestr("assets/notices/NDK-toolchain.txt", b"NOTICE")
            staged, missing = mod.inspect_staged_vpn(apk, "arm64-v8a")
            self.assertTrue(staged)
            self.assertEqual(missing, ())

            xml_with_vpn = root / "with_vpn.xml"
            xml_with_vpn.write_text(
                '<hierarchy><node resource-id="row-general.vpn_profile" content-desc="VPN profile · Not set up" /></hierarchy>',
                encoding="utf-8",
            )
            xml_without_vpn = root / "without_vpn.xml"
            xml_without_vpn.write_text(
                '<hierarchy><node resource-id="row-general.chromecast_http_relay" content-desc="Chromecast HTTP relay · Off" /></hierarchy>',
                encoding="utf-8",
            )
            self.assertTrue(mod.inspect_settings_ui_xml(xml_with_vpn))
            self.assertFalse(mod.inspect_settings_ui_xml(xml_without_vpn))
            for attribute in ("text", "content-desc"):
                xml_with_vpn.write_text(f'<hierarchy><node {attribute}="VPN" /></hierarchy>', encoding="utf-8")
                self.assertTrue(mod.inspect_settings_ui_xml(xml_with_vpn))


if __name__ == "__main__":
    unittest.main()
