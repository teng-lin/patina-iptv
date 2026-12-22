"""Build an opt-in Patina Gradle Android debug host APK from a generic NSH mixed APK."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import zipfile

ROOT = Path(__file__).resolve().parents[2]
HOSTS_ANDROID = ROOT / "hosts/android"
NSH = ROOT.parent / "nsh-patina"
TUNNEL_SCRIPT = ROOT / "tools/ci/android-tunnel.sh"
NDK_ENV_SCRIPT = ROOT / "tools/ci/android-ndk-env.sh"
VALID_ABIS = ("arm64-v8a", "armeabi-v7a", "x86_64")
EXPECTED_APP_ID = "com.hantekllc.iptvrs.mixed"
EXPECTED_AUTHORITY = f"{EXPECTED_APP_ID}.files"
EXPECTED_ACTIVITY = "com.hantekllc.iptvrs.host.TvActivity"
FORBIDDEN_ACTIVITY = "com.longbridge.nsh.AppActivity"
VPN_ENGINE_LIB = "libiptv_tunnel.so"
VPN_RUNTIME_LIB = "libc++_shared.so"
VPN_NOTICE_ASSET = "assets/notices/NDK-toolchain.txt"


def git(*args):
    return subprocess.check_output(["git", *args], cwd=NSH, text=True).strip()


def find_build_tool(name: str) -> Path:
    android_home = Path(os.environ.get("ANDROID_HOME") or (Path.home() / "Android/Sdk"))
    matches = sorted((android_home / "build-tools").glob(f"*/{name}"))
    if not matches:
        raise SystemExit(f"Android build-tool {name!r} not found under {android_home / 'build-tools'}")
    return matches[-1]


def vpn_requested(flag: bool, env: dict[str, str] | None = None) -> bool:
    source = os.environ if env is None else env
    return flag or source.get("PATINA_VPN") == "1"


def resolve_ndk_home(env: dict[str, str] | None = None) -> Path:
    source = os.environ if env is None else env
    if source.get("ANDROID_NDK_HOME"):
        return Path(source["ANDROID_NDK_HOME"])
    out = subprocess.check_output(
        ["bash", "-euo", "pipefail", "-c", f'source "{NDK_ENV_SCRIPT}" && printf "%s" "$ANDROID_NDK_HOME"'],
        cwd=ROOT,
        env=source,
        text=True,
    ).strip()
    if not out:
        raise ValueError("ANDROID_NDK_HOME could not be resolved via tools/ci/android-ndk-env.sh")
    return Path(out)


def check_native_mode(library: bytes, vpn: bool) -> None:
    """Check the label emitted from the same constant used by VPN attach."""
    enabled = b"patina.mixed.vpn=enabled" in library
    disabled = b"patina.mixed.vpn=disabled" in library
    if enabled == disabled or enabled != vpn:
        raise ValueError(f"Missing, ambiguous or mismatched compiled VPN mode (expected {vpn})")


def extract_generic_apk(generic_apk: Path, abi: str, stage_dir: Path, *, vpn: bool = False) -> None:
    if abi not in VALID_ABIS:
        raise ValueError(f"Unsupported ABI {abi!r}; expected one of {VALID_ABIS}")
    if not generic_apk.is_file():
        raise ValueError(f"Generic APK not found: {generic_apk}")

    lib_entry = f"lib/{abi}/libnsh.so"
    bundle_entry = "assets/nsh/bundle.nshc"
    app_json_entry = "assets/nsh/app.json"

    with zipfile.ZipFile(generic_apk) as zf:
        names = set(zf.namelist())
        for required in (lib_entry, bundle_entry, app_json_entry):
            if required not in names:
                raise ValueError(f"Generic APK {generic_apk} missing {required!r}")
        if zf.getinfo(lib_entry).file_size == 0 or zf.getinfo(bundle_entry).file_size == 0:
            raise ValueError(f"Generic APK {generic_apk} has empty {lib_entry} or {bundle_entry}")

        app_json = json.loads(zf.read(app_json_entry).decode("utf-8"))
        if app_json.get("id") != EXPECTED_APP_ID:
            raise ValueError(
                f"Generic APK assets/nsh/app.json id={app_json.get('id')!r}, expected {EXPECTED_APP_ID!r}"
            )

        library = zf.read(lib_entry)
        check_native_mode(library, vpn)
        if stage_dir.exists():
            shutil.rmtree(stage_dir)
        jni_out = stage_dir / "jniLibs" / abi
        assets_out = stage_dir / "assets/nsh"
        jni_out.mkdir(parents=True, exist_ok=True)
        assets_out.mkdir(parents=True, exist_ok=True)

        (jni_out / "libnsh.so").write_bytes(library)
        for name in sorted(names):
            if not name.startswith("assets/nsh/") or name.endswith("/"):
                continue
            rel = Path(name).relative_to("assets/nsh")
            dest = assets_out / rel
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_bytes(zf.read(name))


def stage_vpn_artifacts(
    abi: str,
    stage_dir: Path,
    *,
    env: dict[str, str] | None = None,
    ndk_home: Path | None = None,
    run_tunnel=None,
) -> None:
    """Mirror tools/sync-host.sh PATINA_VPN=1 staging for a single ABI."""
    if abi not in VALID_ABIS:
        raise ValueError(f"Unsupported ABI {abi!r}; expected one of {VALID_ABIS}")

    jni_dir = stage_dir / "jniLibs"
    jni_dir.mkdir(parents=True, exist_ok=True)

    if run_tunnel is None:
        tunnel_env = dict(os.environ if env is None else env)
        subprocess.run(
            ["bash", str(TUNNEL_SCRIPT), str(jni_dir), abi],
            cwd=ROOT,
            env=tunnel_env,
            check=True,
        )
    else:
        run_tunnel(jni_dir, abi)

    for lib_name in (VPN_ENGINE_LIB, VPN_RUNTIME_LIB):
        staged = jni_dir / abi / lib_name
        if not staged.is_file() or staged.stat().st_size == 0:
            raise ValueError(f"VPN staging missing non-empty {staged}")

    ndk = resolve_ndk_home(env) if ndk_home is None else ndk_home
    notice_src = ndk / "NOTICE.toolchain"
    if not notice_src.is_file() or notice_src.stat().st_size == 0:
        raise ValueError(f"NDK toolchain notice missing or empty: {notice_src}")

    notice_dst = stage_dir / VPN_NOTICE_ASSET
    notice_dst.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(notice_src, notice_dst)
    if not notice_dst.is_file() or notice_dst.stat().st_size == 0:
        raise ValueError(f"Failed to stage non-empty {notice_dst}")


def verify_apk_archive(
    apk: Path, abi: str, *, vpn: bool = False, expected_bundle: bytes | None = None
) -> None:
    expected_lib = f"lib/{abi}/libnsh.so"
    expected_vpn_engine = f"lib/{abi}/{VPN_ENGINE_LIB}"
    expected_vpn_runtime = f"lib/{abi}/{VPN_RUNTIME_LIB}"
    with zipfile.ZipFile(apk) as zf:
        names = set(zf.namelist())
        if expected_lib not in names or zf.getinfo(expected_lib).file_size == 0:
            raise ValueError(f"Host APK missing non-empty {expected_lib}")
        other_libs = [n for n in names if n.startswith("lib/") and n.endswith("/libnsh.so") and n != expected_lib]
        if other_libs:
            raise ValueError(f"Host APK includes unexpected libnsh.so ABIs: {other_libs}")
        for required in ("assets/nsh/bundle.nshc", "assets/nsh/app.json"):
            if required not in names or zf.getinfo(required).file_size == 0:
                raise ValueError(f"Host APK missing non-empty {required}")

        if expected_bundle is not None and zf.read("assets/nsh/bundle.nshc") != expected_bundle:
            raise ValueError("Settings bundle changed during host packaging")
        vpn_engines = sorted(n for n in names if n.startswith("lib/") and n.endswith(f"/{VPN_ENGINE_LIB}"))
        vpn_runtimes = sorted(n for n in names if n.startswith("lib/") and n.endswith(f"/{VPN_RUNTIME_LIB}"))
        if vpn:
            for required in (expected_vpn_engine, expected_vpn_runtime, VPN_NOTICE_ASSET):
                if required not in names or zf.getinfo(required).file_size == 0:
                    raise ValueError(f"VPN host APK missing non-empty {required}")
            other_engines = [n for n in vpn_engines if n != expected_vpn_engine]
            other_runtimes = [n for n in vpn_runtimes if n != expected_vpn_runtime]
            if other_engines or other_runtimes:
                raise ValueError(
                    f"VPN host APK includes unexpected VPN ABIs: {other_engines + other_runtimes}"
                )
        else:
            leaked = vpn_engines + vpn_runtimes + ([VPN_NOTICE_ASSET] if VPN_NOTICE_ASSET in names else [])
            if leaked:
                raise ValueError(f"Non-VPN host APK contains stale VPN artifacts: {leaked}")
        check_native_mode(zf.read(expected_lib), vpn)


def verify_manifest_output(badging: str, xmltree: str) -> None:
    if f"package: name='{EXPECTED_APP_ID}'" not in badging:
        raise ValueError(f"Host APK package ID is not {EXPECTED_APP_ID!r}")
    if f"launchable-activity: name='{EXPECTED_ACTIVITY}'" not in badging:
        raise ValueError(f"Host APK launcher activity is not {EXPECTED_ACTIVITY!r}")
    if FORBIDDEN_ACTIVITY in badging or FORBIDDEN_ACTIVITY in xmltree:
        raise ValueError(f"Host APK must not launch generic {FORBIDDEN_ACTIVITY!r}")
    if f'"{EXPECTED_AUTHORITY}"' not in xmltree:
        raise ValueError(f"Host APK missing isolated provider authority {EXPECTED_AUTHORITY!r}")
    if '"com.hantekllc.iptvrs.files"' in xmltree:
        raise ValueError("Host APK leaks shipping provider authority com.hantekllc.iptvrs.files")


def verify_host_apk(
    apk: Path, abi: str, *, vpn: bool = False, expected_bundle: bytes | None = None
) -> None:
    verify_apk_archive(apk, abi, vpn=vpn, expected_bundle=expected_bundle)
    aapt2 = find_build_tool("aapt2")
    apksigner = find_build_tool("apksigner")
    badging = subprocess.check_output([str(aapt2), "dump", "badging", str(apk)], text=True)
    xmltree = subprocess.check_output(
        [str(aapt2), "dump", "xmltree", str(apk), "--file", "AndroidManifest.xml"],
        text=True,
    )
    verify_manifest_output(badging, xmltree)
    subprocess.run([str(apksigner), "verify", "--verbose", str(apk)], check=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--apk", type=Path, required=True, help="Read-only generic NSH mixed APK")
    parser.add_argument("--abi", choices=VALID_ABIS, required=True, help="Target Android ABI")
    parser.add_argument(
        "--vpn",
        action="store_true",
        help="Opt-in VPN engine/runtime/notice staging (mirrors PATINA_VPN=1 in tools/sync-host.sh)",
    )
    parser.add_argument(
        "--out",
        type=Path,
        default=None,
        help="Destination path for the verified Gradle debug APK",
    )
    args = parser.parse_args()

    if git("rev-parse", "HEAD") != (ROOT / "nsh.rev").read_text(encoding="utf-8").strip() or git(
        "status", "--porcelain", "--untracked-files=no"
    ):
        raise SystemExit("Use a clean sibling nsh-patina at the revision in nsh.rev")

    use_vpn = vpn_requested(args.vpn)
    generic_apk = args.apk.resolve()
    suffix = "-vpn" if use_vpn else ""
    out_apk = (
        args.out.resolve()
        if args.out is not None
        else (ROOT / f"target/mixed-android-host/patina-mixed-{args.abi}{suffix}-debug.apk").resolve()
    )
    stage_dir = (HOSTS_ANDROID / f"app/build/nsh-mixed-{args.abi}").resolve()

    extract_generic_apk(generic_apk, args.abi, stage_dir, vpn=use_vpn)
    bundle = (stage_dir / "assets/nsh/bundle.nshc").read_bytes()

    env = dict(os.environ)
    env.setdefault("JAVA_HOME", "/usr/lib/jvm/default")
    env.setdefault("ANDROID_HOME", str(Path.home() / "Android/Sdk"))
    if use_vpn:
        stage_vpn_artifacts(args.abi, stage_dir, env=env)
    env["IPTV_MIXED_TSX_PILOT"] = "1"
    env["IPTV_MIXED_ABI"] = args.abi
    env["IPTV_MIXED_NSH_DIR"] = str(stage_dir)
    env.pop("IPTV_VALIDATION_APP_ID", None)

    subprocess.run(
        ["./gradlew", ":app:assembleDebug"],
        cwd=HOSTS_ANDROID,
        env=env,
        check=True,
    )

    built_apk = HOSTS_ANDROID / "app/build/outputs/apk/debug/app-debug.apk"
    if not built_apk.is_file():
        raise SystemExit(f"Expected Gradle debug APK at {built_apk}")

    verify_host_apk(built_apk, args.abi, vpn=use_vpn, expected_bundle=bundle)
    out_apk.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(built_apk, out_apk)
    print(f"Built and verified {out_apk}")


if __name__ == "__main__":
    main()
