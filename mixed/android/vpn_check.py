"""Automated regression proving distinction between staged VPN libs and compiled-in PATINA_VPN=1."""
import argparse
from dataclasses import dataclass
from pathlib import Path
import re
import subprocess
import xml.etree.ElementTree as ET
import zipfile

import build_host_apk as host_apk

CONTROL_RS = host_apk.ROOT / "crates/iptv-app/src/host/native/credential_key/vpn/control.rs"
ATTACH_SYMBOL_FRAGMENT = "vpn7control6attach"
REQUESTED_SYMBOL_FRAGMENT = "vpn7control9requested"
OPTION_NE_FRAGMENT = "OptionReENtNt"


@dataclass(frozen=True)
class VpnStatus:
    staged_libs: bool
    staged_details: tuple[str, ...]
    compiled_in: bool | None
    compiled_detail: str
    runtime_row_visible: bool | None


def inspect_staged_vpn(apk: Path, abi: str) -> tuple[bool, tuple[str, ...]]:
    """Return whether host APK stages libiptv_tunnel.so, libc++_shared.so, and NDK notice."""
    required = (
        f"lib/{abi}/{host_apk.VPN_ENGINE_LIB}",
        f"lib/{abi}/{host_apk.VPN_RUNTIME_LIB}",
        host_apk.VPN_NOTICE_ASSET,
    )
    missing: list[str] = []
    with zipfile.ZipFile(apk) as zf:
        names = set(zf.namelist())
        for entry in required:
            if entry not in names or zf.getinfo(entry).file_size == 0:
                missing.append(entry)
    return (len(missing) == 0, tuple(missing))


def inspect_attach_disassembly(disasm: str) -> tuple[bool, str]:
    """Inspect disassembly of vpn::control::attach to detect compiled-in PATINA_VPN=1.

    - In optimized builds (`opt-level >= 1`), `option_env!("PATINA_VPN") == Some("1")`
      eliminates the call to `vpn::control::requested`.
    - In unoptimized runner builds (`opt-level = 0`), `Option<&str>::ne` compares
      the same `Some("1")` address against itself (`mov x0, x1` / `mov r0, r1`).
      Without `PATINA_VPN=1`, `None` and `Some("1")` are loaded from distinct addresses.
    """
    lines = disasm.splitlines()
    has_requested_call = any(
        re.search(r"\b(bl|call)\b", line) and REQUESTED_SYMBOL_FRAGMENT in line
        for line in lines
    )
    if not has_requested_call:
        return True, "attach unconditionally initializes VpnControl (requested() elided)"

    # Unoptimized build: look immediately before the Option<&str>::ne call.
    for idx, line in enumerate(lines):
        if re.search(r"\b(bl|call)\b", line) and "PartialEq2ne" in line:
            window = "\n".join(lines[max(0, idx - 6) : idx])
            if re.search(r"\bmov\s+(x0,\s*x1|x1,\s*x0|r0,\s*r1|r1,\s*r0)\b", window):
                return True, "attach compares identical Option constant (PATINA_VPN=1 at opt-level=0)"
            return False, "attach compares distinct Option constants and gates on requested() (PATINA_VPN unset)"

    return False, "attach calls requested() without constant-equal PATINA_VPN=1 comparison"


def inspect_compiled_in_vpn(symbols_so: Path, ndk_bin: Path | None = None) -> tuple[bool, str]:
    """Inspect unstripped symbols/<abi>/libnsh.so for compiled-in PATINA_VPN=1."""
    if ndk_bin is None:
        ndk_home = host_apk.resolve_ndk_home()
        ndk_bin = ndk_home / "toolchains/llvm/prebuilt/linux-x86_64/bin"
    llvm_nm = ndk_bin / "llvm-nm"
    llvm_objdump = ndk_bin / "llvm-objdump"
    nm_out = subprocess.check_output([str(llvm_nm), str(symbols_so)], text=True)
    attach_sym = None
    for line in nm_out.splitlines():
        parts = line.split()
        if len(parts) >= 3 and parts[2].endswith(ATTACH_SYMBOL_FRAGMENT):
            attach_sym = parts[2]
            break
    if not attach_sym:
        raise ValueError(f"Unable to locate {ATTACH_SYMBOL_FRAGMENT} symbol in {symbols_so}")
    disasm = subprocess.check_output(
        [str(llvm_objdump), "-d", f"--disassemble-symbols={attach_sym}", str(symbols_so)],
        text=True,
    )
    return inspect_attach_disassembly(disasm)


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


def verify_vpn_consistency(
    *,
    staged_libs: bool,
    compiled_in: bool | None,
    runtime_row_visible: bool | None = None,
    expect_vpn: bool = True,
) -> None:
    """Enforce that staged libs and compiled-in PATINA_VPN=1 agree (no silent mismatch)."""
    if expect_vpn:
        if not staged_libs:
            raise ValueError(
                "VPN expected, but host APK is missing staged libiptv_tunnel.so / libc++_shared.so / NDK-toolchain.txt"
            )
        if compiled_in is None:
            raise ValueError("Pass --symbols to verify compiled-in VPN with --expect-vpn")
        if compiled_in is False:
            raise ValueError(
                "Staged VPN libs are present in APK, but libnsh.so was compiled WITHOUT PATINA_VPN=1"
            )
        if runtime_row_visible is False:
            raise ValueError(
                "Staged VPN libs are present, but Settings VPN profile is hidden at runtime"
            )
    else:
        if staged_libs:
            raise ValueError("No-VPN build must not stage libiptv_tunnel.so / libc++_shared.so / NDK-toolchain.txt")
        if compiled_in is True:
            raise ValueError("No-VPN build must not compile PATINA_VPN=1 into libnsh.so")
        if runtime_row_visible is True:
            raise ValueError("No-VPN build unexpectedly exposed VPN profile row on fresh profile")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--apk", type=Path, required=True, help="Host APK to inspect")
    parser.add_argument("--abi", choices=host_apk.VALID_ABIS, required=True)
    parser.add_argument("--symbols", type=Path, default=None, help="Unstripped symbols/<abi>/libnsh.so (required with --expect-vpn)")
    parser.add_argument("--ui-xml", type=Path, default=None, help="Optional live Settings uiautomator XML dump")
    parser.add_argument("--expect-vpn", action="store_true", help="Require both staged libs and compiled-in VPN")
    args = parser.parse_args()

    staged, missing = inspect_staged_vpn(args.apk, args.abi)
    compiled_in = None
    compiled_detail = "not inspected (no --symbols)"
    if args.symbols is not None:
        compiled_in, compiled_detail = inspect_compiled_in_vpn(args.symbols)
    runtime_visible = inspect_settings_ui_xml(args.ui_xml) if args.ui_xml is not None else None

    print(f"staged_libs={staged} missing={list(missing)}")
    print(f"compiled_in={compiled_in} ({compiled_detail})")
    print(f"runtime_row_visible={runtime_visible}")

    verify_vpn_consistency(
        staged_libs=staged,
        compiled_in=compiled_in,
        runtime_row_visible=runtime_visible,
        expect_vpn=args.expect_vpn,
    )
    print("VPN check OK")


if __name__ == "__main__":
    main()
