#!/usr/bin/env python3
"""Inspect the distributed APK and every module manifest in the store bundle."""
from pathlib import Path
import importlib.util
import os
import subprocess
import sys
import xml.etree.ElementTree as ET
import zipfile

PERMISSION = "android.permission.REQUEST_INSTALL_PACKAGES"
RECEIVER = "com.hantekllc.iptvrs.host.InstallResultReceiver"
ANDROID = "{http://schemas.android.com/apk/res/android}"


def check(apk, aab, code):
    analyzer = Path(os.environ["ANDROID_HOME"]) / "cmdline-tools/latest/bin/apkanalyzer"
    manifest = ET.fromstring(subprocess.check_output([analyzer, "manifest", "print", apk]))
    # The update manifest offers this APK under the version's code, and the
    # device trusts that code. Android also lets the same code reinstall, so
    # an APK built with another one would be offered again forever.
    if manifest.get(ANDROID + "versionCode") != str(code):
        raise ValueError(f"direct APK version code {manifest.get(ANDROID + 'versionCode')} is not {code}")
    if not any(p.get(ANDROID + "name") == PERMISSION for p in manifest.findall("uses-permission")):
        raise ValueError("direct APK lacks install permission")
    # The PackageInstaller session's result: only our explicit PendingIntent
    # may reach it.
    receivers = [r for r in manifest.findall("application/receiver") if r.get(ANDROID + "name") == RECEIVER]
    if len(receivers) != 1 or receivers[0].get(ANDROID + "exported") != "false":
        raise ValueError("direct APK install result receiver must be private")
    with zipfile.ZipFile(aab) as bundle:
        # AAPT2's protobuf XmlNode stores element and attribute strings as UTF-8.
        # Requiring the base manifest and a known cleartext permission also
        # rejects an unrecognized manifest encoding.
        base = bundle.read("base/manifest/AndroidManifest.xml")
        if b"android.permission.INTERNET" not in base:
            raise ValueError("unknown store manifest encoding")
        for name in bundle.namelist():
            if name.endswith("/manifest/AndroidManifest.xml"):
                data = bundle.read(name)
                if PERMISSION.encode() in data or b"InstallResultReceiver" in data:
                    raise ValueError(f"store module contains direct install capability: {name}")


def version_code(version):
    spec = importlib.util.spec_from_file_location("release_version", Path(__file__).with_name("version.py"))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module.android_version_code(version)


if __name__ == "__main__":
    # The code the update manifest gives this version (tools/ci/version.py).
    check(*sys.argv[1:3], version_code(os.environ["VERSION"]))
