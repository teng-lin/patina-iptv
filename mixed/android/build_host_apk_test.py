"""Focused unit tests and negative controls for mixed/android/build_host_apk.py."""
import json
from pathlib import Path
import re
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
    compiled_vpn: bool | None = False,
    include_sig: bool = True,
    extra_abis: tuple[str, ...] = (),
    include_vpn_engine: bool = False,
    include_vpn_runtime: bool = False,
    include_vpn_notice: bool = False,
    extra_vpn_abis: tuple[str, ...] = (),
):
    with zipfile.ZipFile(path, "w") as zf:
        label = {True: b"patina.mixed.vpn=enabled", False: b"patina.mixed.vpn=disabled", None: b""}
        zf.writestr(f"lib/{abi}/libnsh.so", b"\x7fELF" + b"\x00" * 60 + label[compiled_vpn])
        for extra in extra_abis:
            zf.writestr(f"lib/{extra}/libnsh.so", b"\x7fELF" + b"\x00" * 60)
        if include_vpn_engine:
            zf.writestr(f"lib/{abi}/{mod.VPN_ENGINE_LIB}", b"\x7fELF" + b"\x01" * 60)
        if include_vpn_runtime:
            zf.writestr(f"lib/{abi}/{mod.VPN_RUNTIME_LIB}", b"\x7fELF" + b"\x02" * 60)
        for extra in extra_vpn_abis:
            zf.writestr(f"lib/{extra}/{mod.VPN_ENGINE_LIB}", b"\x7fELF" + b"\x01" * 60)
        if include_vpn_notice:
            zf.writestr(mod.VPN_NOTICE_ASSET, b"NDK toolchain notice")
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

    def test_vpn_flag_resolution_mirrors_patina_vpn_env(self):
        self.assertFalse(mod.vpn_requested(False, {}))
        self.assertFalse(mod.vpn_requested(False, {"PATINA_VPN": "0"}))
        self.assertTrue(mod.vpn_requested(False, {"PATINA_VPN": "1"}))
        self.assertTrue(mod.vpn_requested(True, {}))

    def test_vpn_opt_in_stages_and_verifies_arm64_and_armv7_fixtures(self):
        for abi in ("arm64-v8a", "armeabi-v7a"):
            with tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                generic = root / "generic.apk"
                stage = root / "stage"
                ndk = root / "ndk"
                ndk.mkdir()
                (ndk / "NOTICE.toolchain").write_text("Synthetic NDK notice\n", encoding="utf-8")

                write_fake_apk(generic, abi=abi)
                mod.extract_generic_apk(generic, abi, stage)

                def fake_tunnel(jni_dir: Path, target_abi: str):
                    out = jni_dir / target_abi
                    out.mkdir(parents=True, exist_ok=True)
                    (out / mod.VPN_ENGINE_LIB).write_bytes(b"\x7fELF" + b"\x01" * 32)
                    (out / mod.VPN_RUNTIME_LIB).write_bytes(b"\x7fELF" + b"\x02" * 32)

                mod.stage_vpn_artifacts(abi, stage, ndk_home=ndk, run_tunnel=fake_tunnel)
                self.assertTrue((stage / "jniLibs" / abi / mod.VPN_ENGINE_LIB).is_file())
                self.assertTrue((stage / "jniLibs" / abi / mod.VPN_RUNTIME_LIB).is_file())
                self.assertTrue((stage / mod.VPN_NOTICE_ASSET).is_file())

                # Re-running opt-out extraction wipes all stale VPN libs and notices.
                mod.extract_generic_apk(generic, abi, stage)
                self.assertFalse((stage / "jniLibs" / abi / mod.VPN_ENGINE_LIB).exists())
                self.assertFalse((stage / "jniLibs" / abi / mod.VPN_RUNTIME_LIB).exists())
                self.assertFalse((stage / mod.VPN_NOTICE_ASSET).exists())

                # Verified VPN APK archive passes with vpn=True.
                vpn_apk = root / f"host-{abi}-vpn.apk"
                write_fake_apk(
                    vpn_apk, compiled_vpn=True,
                    abi=abi,
                    include_vpn_engine=True,
                    include_vpn_runtime=True,
                    include_vpn_notice=True,
                )
                mod.verify_apk_archive(vpn_apk, abi, vpn=True)

    def test_negative_vpn_rejects_missing_engine_runtime_or_notice(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            ndk = root / "ndk"
            ndk.mkdir()
            (ndk / "NOTICE.toolchain").write_text("Synthetic NDK notice\n", encoding="utf-8")

            # Missing engine lib in staging -> must fail, never succeed silently.
            stage = root / "stage-no-engine"
            with self.assertRaisesRegex(ValueError, mod.VPN_ENGINE_LIB):
                mod.stage_vpn_artifacts(
                    "arm64-v8a",
                    stage,
                    ndk_home=ndk,
                    run_tunnel=lambda jni, a: (
                        (jni / a).mkdir(parents=True, exist_ok=True),
                        (jni / a / mod.VPN_RUNTIME_LIB).write_bytes(b"\x7fELF"),
                    ),
                )

            # Missing runtime lib in staging -> must fail.
            stage2 = root / "stage-no-runtime"
            with self.assertRaisesRegex(ValueError, re.escape(mod.VPN_RUNTIME_LIB)):
                mod.stage_vpn_artifacts(
                    "armeabi-v7a",
                    stage2,
                    ndk_home=ndk,
                    run_tunnel=lambda jni, a: (
                        (jni / a).mkdir(parents=True, exist_ok=True),
                        (jni / a / mod.VPN_ENGINE_LIB).write_bytes(b"\x7fELF"),
                    ),
                )

            # Missing NDK notice -> must fail.
            empty_ndk = root / "empty-ndk"
            empty_ndk.mkdir()
            stage3 = root / "stage-no-notice"
            with self.assertRaisesRegex(ValueError, "NOTICE.toolchain"):
                mod.stage_vpn_artifacts(
                    "arm64-v8a",
                    stage3,
                    ndk_home=empty_ndk,
                    run_tunnel=lambda jni, a: (
                        (jni / a).mkdir(parents=True, exist_ok=True),
                        (jni / a / mod.VPN_ENGINE_LIB).write_bytes(b"\x7fELF"),
                        (jni / a / mod.VPN_RUNTIME_LIB).write_bytes(b"\x7fELF"),
                    ),
                )

            # Archive verifier rejects missing engine, runtime, or notice when vpn=True.
            for label, kwargs, pattern in (
                ("no-engine", dict(include_vpn_runtime=True, include_vpn_notice=True), mod.VPN_ENGINE_LIB),
                ("no-runtime", dict(include_vpn_engine=True, include_vpn_notice=True), re.escape(mod.VPN_RUNTIME_LIB)),
                ("no-notice", dict(include_vpn_engine=True, include_vpn_runtime=True), "NDK-toolchain.txt"),
            ):
                apk = root / f"{label}.apk"
                write_fake_apk(apk, abi="armeabi-v7a", **kwargs)
                with self.assertRaisesRegex(ValueError, pattern):
                    mod.verify_apk_archive(apk, "armeabi-v7a", vpn=True)

    def test_negative_opt_out_rejects_stale_vpn_libs_or_notice(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for label, kwargs in (
                ("stale-engine", dict(include_vpn_engine=True)),
                ("stale-runtime", dict(include_vpn_runtime=True)),
                ("stale-notice", dict(include_vpn_notice=True)),
            ):
                apk = root / f"{label}.apk"
                write_fake_apk(apk, abi="arm64-v8a", **kwargs)
                with self.assertRaisesRegex(ValueError, "stale VPN artifacts"):
                    mod.verify_apk_archive(apk, "arm64-v8a", vpn=False)

    def test_negative_vpn_rejects_extra_abi_tunnel_libs(self):
        with tempfile.TemporaryDirectory() as tmp:
            apk = Path(tmp) / "mixed-abis.apk"
            write_fake_apk(
                apk,
                abi="armeabi-v7a",
                include_vpn_engine=True,
                include_vpn_runtime=True,
                include_vpn_notice=True,
                extra_vpn_abis=("arm64-v8a",),
            )
            with self.assertRaisesRegex(ValueError, "unexpected VPN ABIs"):
                mod.verify_apk_archive(apk, "armeabi-v7a", vpn=True)


if __name__ == "__main__":
    unittest.main()
