"""Measure isolated clash-rs APK size and run the synthetic probe on Android."""

import argparse
import fcntl
import os
from pathlib import Path
import platform
import subprocess
import sys
import tempfile
import uuid
import zipfile


ROOT = Path(__file__).resolve().parent
OUT = ROOT / "target" / "android"
TARGETS = {
    "arm64-v8a": "aarch64-linux-android",
    "armeabi-v7a": "armv7-linux-androideabi",
    "x86_64": "x86_64-linux-android",
}
LIBRARY = "libpatina_clash.so"
MANIFEST = """<manifest xmlns:android="http://schemas.android.com/apk/res/android"
    package="dev.patina.clashprobe">
    <uses-sdk android:minSdkVersion="26" android:targetSdkVersion="36" />
    <application android:hasCode="false" android:extractNativeLibs="false" />
</manifest>
"""


def build(sdk, abi, *args):
    target = TARGETS[abi]
    host = {"Darwin": "darwin-x86_64", "Linux": "linux-x86_64"}[platform.system()]
    ndk = sdk / "ndk/30.0.16248370"
    tools = ndk / "toolchains/llvm/prebuilt" / host / "bin"
    compiler = tools / (target.replace("armv7-", "armv7a-") + "26-clang")
    suffix = target.replace("-", "_")
    env = {
        **os.environ,
        "ANDROID_NDK_HOME": str(ndk),
        "RUSTC_BOOTSTRAP": "clash_lib",
        "CC_" + suffix: str(compiler),
        "CXX_" + suffix: str(compiler) + "++",
        "AR_" + suffix: str(tools / "llvm-ar"),
        "RANLIB_" + suffix: str(tools / "llvm-ranlib"),
        f"CARGO_TARGET_{suffix.upper()}_LINKER": str(compiler),
    }
    subprocess.run(
        ["rustup", "run", "1.99.1", "cargo", "build", "--locked", "--release",
         "--target-dir", OUT, "--target", target, "--no-default-features", *args],
        check=True, cwd=ROOT, env=env,
    )
    release = OUT / target / "release"
    if "--lib" in args:
        exports = subprocess.check_output(
            [tools / "llvm-nm", "-D", "--defined-only", "-j", release / LIBRARY], text=True,
        )
        if "patina_clash_probe" not in exports.splitlines():
            raise ValueError("missing patina_clash_probe entry point")
    return release


def package(sdk, work, libraries):
    """Create unsigned APKs with the same manifest and uncompressed native code."""
    tools = sdk / "build-tools/36.0.0"
    manifest = work / "AndroidManifest.xml"
    manifest.write_text(MANIFEST)
    raw = work / "raw.apk"
    subprocess.run(
        [tools / "aapt2", "link", "-I", sdk / "platforms/android-36/android.jar",
         "--manifest", manifest, "-o", raw],
        check=True,
    )
    with zipfile.ZipFile(raw, "a") as archive:
        for abi, lib in libraries.items():
            entry = zipfile.ZipInfo(f"lib/{abi}/{LIBRARY}")
            archive.writestr(entry, lib.read_bytes(), compress_type=zipfile.ZIP_STORED)
    apk = work / "aligned.apk"
    subprocess.run([tools / "zipalign", "-f", "-P", "16", "4", raw, apk], check=True)
    subprocess.run([tools / "zipalign", "-c", "-P", "16", "4", apk], check=True)
    return apk.stat().st_size


def size(sdk, abis, work):
    sizes = {}
    for flags in [[], ["--features", "engine"]]:
        libs = {}
        for abi in abis:
            release = build(sdk, abi, "--lib", *flags)
            libs[abi] = release / LIBRARY
            sizes.setdefault(abi, []).append(package(sdk, work, {abi: libs[abi]}))
        if len(abis) > 1:
            sizes.setdefault("combined", []).append(package(sdk, work, libs))
    print("Unsigned standalone APK bytes: ABI baseline engine delta")
    for name, (baseline, engine) in sizes.items():
        if engine <= baseline:
            raise ValueError(f"{name}: engine linkage did not increase APK size")
        print(name, baseline, engine, engine - baseline)


def run(sdk, serial):
    def adb(*args, timeout=30, stream=False):
        result = subprocess.run(
            [sdk / "platform-tools/adb", "-s", serial, *args], check=True,
            stdout=None if stream else subprocess.PIPE, text=True, timeout=timeout,
        )
        if not stream:
            return result.stdout.strip()

    abi = adb("shell", "getprop", "ro.product.cpu.abi")
    api = int(adb("shell", "getprop", "ro.build.version.sdk"))
    if abi not in TARGETS or api < 26:
        raise ValueError(f"unsupported device: {abi} API {api}")
    emulated = serial.startswith("emulator-") or adb("shell", "getprop", "ro.kernel.qemu") == "1"
    kind = "emulator" if emulated else "device"
    print(f"Running on {kind} {abi} API {api}", flush=True)
    probe = build(sdk, abi, "--features", "probe", "--bin", "probe") / "probe"
    directory = "/data/local/tmp/patina-clash-" + uuid.uuid4().hex
    succeeded = False
    cleanup = True
    try:
        # A timeout or interruption can arrive after the device created the
        # directory. Only an explicit mkdir failure rules out ownership.
        try:
            adb("shell", "mkdir", "-m", "700", directory)
        except subprocess.CalledProcessError as error:
            cleanup = error.returncode < 0  # local adb killed by a signal
            raise
        adb("push", probe, directory + "/probe", timeout=90)
        # Give the probe its own terminal so disconnecting adb can hang up
        # this foreground job. The on-device deadline also covers link loss.
        adb(
            "shell", "-tt", f"cd {directory} && chmod 700 probe && "
            "exec env TMPDIR=$PWD timeout -s KILL 180 ./probe", timeout=200, stream=True,
        )
        succeeded = True
    finally:
        try:
            if cleanup:
                adb("shell", "rm", "-rf", directory)
        except (OSError, subprocess.SubprocessError) as error:
            if succeeded:
                raise
            print(f"cleanup failed for {directory}: {error}", file=sys.stderr)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    compare = commands.add_parser("size", help="compare engine-only builds with a stub")
    compare.add_argument("abis", nargs="*", help="default: " + " ".join(TARGETS))
    commands.add_parser("run", help="run the local test peer and client").add_argument(
        "--serial", required=True, help="explicit adb serial",
    )
    args = parser.parse_args()
    if not os.environ.get("ANDROID_HOME"):
        parser.error("set ANDROID_HOME to the Android SDK directory")
    sdk = Path(os.environ["ANDROID_HOME"]).resolve()
    if args.command == "size":
        abis = args.abis or list(TARGETS)
        if len(set(abis)) != len(abis) or set(abis) - TARGETS.keys():
            parser.error("choose unique ABIs from " + ", ".join(TARGETS))
    # Cargo releases its lock before packaging. Both commands reuse the
    # same target paths, so protect the outputs through their last read.
    OUT.mkdir(parents=True, exist_ok=True)
    with (OUT / ".measurement.lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        if args.command == "run":
            return run(sdk, args.serial)
        with tempfile.TemporaryDirectory(dir=OUT) as work:
            size(sdk, abis, Path(work))


if __name__ == "__main__":
    main()
