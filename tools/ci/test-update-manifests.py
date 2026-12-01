#!/usr/bin/env python3
"""The release packaging check of the direct APK and the Play bundle."""
import importlib.util
import os
import stat
import tempfile
import unittest
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
SPEC = importlib.util.spec_from_file_location("check_update_manifests", HERE / "check-update-manifests.py")
checker = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(checker)

ANDROID = "http://schemas.android.com/apk/res/android"


def apk_manifest(permission=True, receiver="false"):
    uses = '<uses-permission android:name="android.permission.REQUEST_INSTALL_PACKAGES"/>' if permission else ""
    result = (
        f'<receiver android:name="com.hantekllc.iptvrs.host.InstallResultReceiver" android:exported="{receiver}"/>'
        if receiver is not None
        else ""
    )
    return (
        f'<manifest xmlns:android="{ANDROID}" package="com.hantekllc.iptvrs">{uses}'
        f"<application>{result}</application></manifest>"
    )


class UpdateManifestTest(unittest.TestCase):
    def setUp(self):
        self.dir = Path(tempfile.mkdtemp())
        tools = self.dir / "sdk/cmdline-tools/latest/bin"
        tools.mkdir(parents=True)
        self.manifest = self.dir / "manifest.xml"
        analyzer = tools / "apkanalyzer"
        analyzer.write_text(f'#!/bin/sh\ncat "{self.manifest}"\n')
        analyzer.chmod(analyzer.stat().st_mode | stat.S_IEXEC)
        os.environ["ANDROID_HOME"] = str(self.dir / "sdk")

    def bundle(self, extra=b""):
        aab = self.dir / "app.aab"
        with zipfile.ZipFile(aab, "w") as bundle:
            bundle.writestr("base/manifest/AndroidManifest.xml", b"android.permission.INTERNET" + extra)
            bundle.writestr("tv/manifest/AndroidManifest.xml", b"module")
        return aab

    def check(self, manifest, extra=b""):
        self.manifest.write_text(manifest)
        checker.check("app.apk", self.bundle(extra))

    def test_the_direct_apk_needs_the_permission_and_a_private_result_receiver(self):
        self.check(apk_manifest())
        with self.assertRaisesRegex(ValueError, "lacks install permission"):
            self.check(apk_manifest(permission=False))
        with self.assertRaisesRegex(ValueError, "must be private"):
            self.check(apk_manifest(receiver="true"))
        with self.assertRaisesRegex(ValueError, "must be private"):
            self.check(apk_manifest(receiver=None))

    def test_the_play_bundle_carries_no_install_capability(self):
        for extra in (b"android.permission.REQUEST_INSTALL_PACKAGES", b"InstallResultReceiver"):
            with self.assertRaisesRegex(ValueError, "store module contains"):
                self.check(apk_manifest(), extra)


if __name__ == "__main__":
    unittest.main()
