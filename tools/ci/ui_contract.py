"""Derive the NSH app ID shared by a host and compatible UI updates."""

import argparse
import hashlib
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
PLATFORMS = ("desktop", "android")


def app_id(platform: str, root: Path = ROOT) -> str:
    """Bind the ID to the host contract.

    Screens in mixed/ may change freely. The Default views may not: they are
    part of the public SDK, and sdk.pin covers every byte of it. The pin
    cannot tell an interface change from an edit inside a view, so any SDK
    change needs a new native build.
    """
    if platform not in PLATFORMS:
        raise ValueError(f"Unsupported UI platform: {platform}")

    root = Path(root)
    bridge = (root / "mixed/native.d.ts").read_bytes().replace(b"\r\n", b"\n")
    sdk = (root / "tools/screen-sdk/kit/sdk.pin").read_bytes().strip()
    revision = (root / "nsh.rev").read_bytes().strip()
    if not bridge.strip():
        raise ValueError("Empty mixed/native.d.ts")
    if not re.fullmatch(rb"sha256:[0-9a-f]{64}", sdk):
        raise ValueError("Invalid sdk.pin")
    if not re.fullmatch(rb"[0-9a-f]{40}", revision):
        raise ValueError("Invalid nsh.rev")

    contract = b"\0".join((platform.encode("ascii"), bridge, sdk, revision))
    digest = hashlib.sha256(contract).hexdigest()[:32]
    return f"com.patina.ui.{platform}.v{digest}"


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("platform", choices=PLATFORMS)
    args = parser.parse_args()
    try:
        print(app_id(args.platform))
    except (OSError, ValueError) as error:
        parser.error(str(error))
