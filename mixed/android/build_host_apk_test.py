"""Focused unit tests and negative controls for mixed/android/build_host_apk.py."""
import json
from pathlib import Path
import tempfile
import unittest
import zipfile

import build_host_apk as mod


def write_fake_apk(
    path: Path,
    *,
    abi: str = "arm64-v8a",
    app_id: str = mod.EXPECTED_APP_ID,
    include_bundle: bool = True,
    include_sig: bool = True,
    extra_abis: tuple[str, ...] = (),
):
    with zipfile.ZipFile(path, "w") as zf:
        zf.writestr(f"lib/{abi}/libnsh.so", b"\x7fELF" + b"\x00" * 60)
        for extra in extra_abis:
            zf.writestr(f"lib/{extra}/libnsh.so", b"\x7fELF" + b"\x00" * 60)
        if include_bundle:
            zf.writestr("assets/nsh/bundle.nshc", b"NSHC\x01\x00\x00\x00")
        zf.writestr("assets/nsh/app.json", json.dumps({"id": app_id, "schemes": ["patina"]}))
        if include_sig:
            zf.writestr("META-INF/ANDROIDD.RSA", b"fake-sig")


class BuildHostApkTest(unittest.TestCase):
    def test_extracts_arm64_and_armv7_generic_apks(self):
        for abi in ("arm64-v8a", "armeabi-v7a"):
            with tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                generic = root / "generic.apk"
                stage = root / "stage"
                write_fake_apk(generic, abi=abi)
                mod.extract_generic_apk(generic, abi, stage)
                self.assertTrue((stage / "jniLibs" / abi / "libnsh.so").is_file())
                self.assertTrue((stage / "assets/nsh/bundle.nshc").is_file())
                self.assertTrue((stage / "assets/nsh/app.json").is_file())

    def test_negative_rejects_missing_bundle(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            generic = root / "generic.apk"
            write_fake_apk(generic, include_bundle=False)
            with self.assertRaisesRegex(ValueError, "bundle.nshc"):
                mod.extract_generic_apk(generic, "arm64-v8a", root / "stage")

    def test_negative_rejects_shipping_app_id(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            generic = root / "generic.apk"
            write_fake_apk(generic, app_id="com.hantekllc.iptvrs")
            with self.assertRaisesRegex(ValueError, "app.json"):
                mod.extract_generic_apk(generic, "arm64-v8a", root / "stage")

    def test_negative_rejects_extra_abi_in_host_apk(self):
        with tempfile.TemporaryDirectory() as tmp:
            apk = Path(tmp) / "host.apk"
            write_fake_apk(apk, abi="arm64-v8a", extra_abis=("armeabi-v7a",))
            with self.assertRaisesRegex(ValueError, "unexpected libnsh.so ABIs"):
                mod.verify_apk_archive(apk, "arm64-v8a")

    def test_manifest_verifier_accepts_valid_and_rejects_bad_authority_or_activity(self):
        good_badging = (
            f"package: name='{mod.EXPECTED_APP_ID}' versionCode='1'\n"
            f"launchable-activity: name='{mod.EXPECTED_ACTIVITY}'\n"
        )
        good_xml = f'A: android:authorities="{mod.EXPECTED_AUTHORITY}"\n'
        mod.verify_manifest_output(good_badging, good_xml)

        with self.assertRaisesRegex(ValueError, "TvActivity"):
            mod.verify_manifest_output(
                good_badging.replace(mod.EXPECTED_ACTIVITY, mod.FORBIDDEN_ACTIVITY),
                good_xml,
            )

        with self.assertRaisesRegex(ValueError, "AppActivity"):
            mod.verify_manifest_output(
                good_badging,
                good_xml + f'A: android:name="{mod.FORBIDDEN_ACTIVITY}"\n',
            )

        with self.assertRaisesRegex(ValueError, "com.hantekllc.iptvrs.files"):
            mod.verify_manifest_output(
                good_badging,
                good_xml + 'A: android:authorities="com.hantekllc.iptvrs.files"\n',
            )


if __name__ == "__main__":
    unittest.main()
