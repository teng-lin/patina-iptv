"""Verify the Android pilot APK and optionally its visible Settings VPN tab."""
import argparse
from pathlib import Path
import xml.etree.ElementTree as ET

import build_host_apk as host_apk


def inspect_settings_ui_xml(xml_path: Path) -> bool:
    """Return True if the live Settings TSX UI dump exposes a VPN profile row."""
    tree = ET.parse(xml_path)
    for node in tree.iter("node"):
        rid = node.attrib.get("resource-id", "")
        txt = node.attrib.get("text", "")
        desc = node.attrib.get("content-desc", "")
        if "vpn" in rid.lower() or any(
            label.strip().lower() == "vpn" or "vpn profile" in label.lower() for label in (txt, desc)
        ):
            return True
    return False


def check(apk: Path, abi: str, expect_vpn: bool, ui_xml: Path | None = None) -> None:
    host_apk.verify_apk_archive(apk, abi, vpn=expect_vpn)
    if ui_xml is not None:
        visible = inspect_settings_ui_xml(ui_xml)
        if visible != expect_vpn:
            raise ValueError("Settings VPN tab hidden" if expect_vpn else "VPN unexpectedly visible")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--apk", type=Path, required=True)
    parser.add_argument("--abi", choices=host_apk.VALID_ABIS, required=True)
    parser.add_argument("--ui-xml", type=Path, help="Optional live Settings uiautomator XML dump")
    parser.add_argument("--expect-vpn", action="store_true")
    args = parser.parse_args()
    check(args.apk, args.abi, args.expect_vpn, args.ui_xml)
    print("VPN package check passed", "(including Settings)" if args.ui_xml else "(UI unchecked)")


if __name__ == "__main__":
    main()
