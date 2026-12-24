#!/usr/bin/env python3
"""Compare a current Android host APK with its previous-TSX rollback APK.

Both packages must come from one host revision: the same application, version and
native library for every requested ABI. Only the TSX bytecode may select the UI.
This is a package check. It launches nothing and never emits rollout evidence.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import zipfile

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))
from tools.ci import verified_ui  # noqa: E402

ABIS = ("x86_64", "arm64-v8a", "armeabi-v7a")
BUNDLE = "assets/nsh/bundle.nshc"


def digest(data):
    return hashlib.sha256(data).hexdigest()


def read_one(package, name):
    if package.namelist().count(name) != 1:
        raise ValueError(f"expected exactly one {name}")
    data = package.read(name)
    if not data:
        raise ValueError(f"empty {name}")
    return data


def contents(apk, abis):
    with zipfile.ZipFile(apk) as package:
        libraries = {}
        for abi in abis:
            library = read_one(package, f"lib/{abi}/libnsh.so")
            if library[:4] != b"\x7fELF":
                raise ValueError(f"{apk}: lib/{abi}/libnsh.so is not a native library")
            libraries[abi] = digest(library)
        shipped = {name.split("/")[1] for name in package.namelist() if name.startswith("lib/")}
        if shipped != set(abis):
            raise ValueError(f"{apk}: ships {sorted(shipped)}, checked {sorted(abis)}")
        return {"bundle": digest(read_one(package, BUNDLE)), "libraries": libraries}


def compare(current, previous, abis, pin):
    """Return the two package records, or refuse a pair that cannot show rollback."""
    old, new = contents(previous, abis), contents(current, abis)
    if old["bundle"] != pin:
        raise ValueError("previous package does not embed the pinned previous TSX bytecode")
    if new["bundle"] == pin:
        raise ValueError("current package embeds the previous TSX bytecode; nothing to roll back")
    for abi in abis:
        if old["libraries"][abi] != new["libraries"][abi]:
            raise ValueError(f"{abi} native libraries differ; build both packages from one host revision")
    return new, old


def identity(apk):
    """Application, version and signer. Android refuses an in-place swap if these differ."""
    sdk = Path(os.environ.get("ANDROID_HOME", str(Path.home() / "Android/Sdk")))
    tools = sorted((sdk / "build-tools").glob("*"))
    if not tools:
        raise ValueError(f"no Android build-tools under {sdk}")

    def run(name, *arguments):
        return subprocess.check_output([str(tools[-1] / name), *arguments, str(apk)], text=True, timeout=60)

    package = re.search(r"^package: name='([^']+)' versionCode='([^']+)' versionName='([^']+)'",
                        run("aapt", "dump", "badging"), re.MULTILINE)
    signers = re.findall(r"certificate SHA-256 digest: ([0-9a-f]{64})",
                         run("apksigner", "verify", "--print-certs"))
    if not package or not signers:
        raise ValueError(f"{apk}: cannot read package identity")
    return {"package": package[1], "version_code": package[2], "version_name": package[3],
            "signers": sorted(set(signers))}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("current", type=Path)
    parser.add_argument("previous", type=Path)
    parser.add_argument("--abis", default=",".join(ABIS))
    args = parser.parse_args()
    abis = args.abis.split(",")
    if not set(abis) <= set(ABIS):
        parser.error(f"--abis must list {', '.join(ABIS)}")
    try:
        pin = digest(verified_ui.verified_files("android")["nshc"])
        records = compare(args.current, args.previous, abis, pin)
        identities = [identity(apk) for apk in (args.current, args.previous)]
        if identities[0] != identities[1]:
            raise ValueError(f"package identities differ: {identities}")
    except (ValueError, OSError, zipfile.BadZipFile, subprocess.SubprocessError) as error:
        parser.error(str(error))
    report = {"pin_nshc_sha256": pin, "identity": identities[0]}
    for name, apk, record in zip(("current", "previous"), (args.current, args.previous), records):
        report[name] = {"apk_sha256": digest(apk.read_bytes()), **record}
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
