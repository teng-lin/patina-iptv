#!/usr/bin/env bash
# Builds the Android libnsh.so with nsh and copies it, plus the app's NSH
# assets, into the Gradle host (hosts/android/app/build/nsh).
# Usage: tools/sync-host.sh [--release] [--no-build]
# PATINA_ANDROID_RENDERER: mixed-screens (default) or rust (explicit rollback).
# --release: arm64-v8a and armeabi-v7a (ABIS=... to choose), smallest libraries.
# ABIS also limits development builds (default x86_64,arm64-v8a).
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
source "$root/tools/ci/locked-build-env.sh"
renderer=${PATINA_ANDROID_RENDERER:-mixed-screens}
case "$renderer" in
  mixed-screens)
    app="$root/mixed/android/screens"
    runtime_dir="android-release"
    export PATINA_ANDROID_MIXED_UI=1
    export PATINA_ANDROID_MIXED_SCREENS=1
    ;;
  rust)
    app="$root/crates/iptv-app"
    runtime_dir="android-rust-release"
    unset PATINA_ANDROID_MIXED_UI PATINA_ANDROID_MIXED_SCREENS
    ;;
  *)
    echo "unsupported PATINA_ANDROID_RENDERER=$renderer (expected mixed-screens or rust)" >&2
    exit 1
    ;;
esac
stock_manifest="$root/crates/iptv-app/nsh.json"
nsh=${NSH:-$root/../nsh-patina/target/release/nsh}
out="$root/hosts/android/app/build/nsh"
export JAVA_HOME=${JAVA_HOME:-/usr/lib/jvm/default}
# The Android SDK and NDK locations, and the NDK compiler for C dependencies.
source "$root/tools/ci/android-ndk-env.sh"
# Development builds link fast; `--release` builds the smallest library
# (arm64 only: 44 MB -> 17 MB stripped with these and nsh.json "features").
abis=${ABIS:-x86_64,arm64-v8a}
if [ "${1:-}" = "--release" ]; then
  shift
  abis=${ABIS:-arm64-v8a,armeabi-v7a}
  export CARGO_PROFILE_RELEASE_LTO=fat CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1
  export CARGO_PROFILE_RELEASE_OPT_LEVEL=s
  export CARGO_PROFILE_RUNNER_LTO=fat CARGO_PROFILE_RUNNER_CODEGEN_UNITS=1
  export CARGO_PROFILE_RUNNER_OPT_LEVEL=s
fi
export CARGO_PROFILE_RELEASE_LTO=${CARGO_PROFILE_RELEASE_LTO:-thin}
export CARGO_PROFILE_RELEASE_CODEGEN_UNITS=${CARGO_PROFILE_RELEASE_CODEGEN_UNITS:-16}
export CARGO_PROFILE_RUNNER_LTO=${CARGO_PROFILE_RUNNER_LTO:-$CARGO_PROFILE_RELEASE_LTO}
export CARGO_PROFILE_RUNNER_CODEGEN_UNITS=${CARGO_PROFILE_RUNNER_CODEGEN_UNITS:-$CARGO_PROFILE_RELEASE_CODEGEN_UNITS}

if [ "${1:-}" != "--no-build" ]; then
  # Clear stale runner outputs and APKs so we never copy from an older workspace or mode.
  rm -rf "$app/.nsh/rust-describe/$runtime_dir" "$app/.nsh/rust/$runtime_dir" "$app/.nsh/out"
  # x86_64 for emulators; ARM64 and ARMv7 for TV boxes and tablets.
  (cd "$app" && "$nsh" package --target android --abi "$abis")
fi

# Pair the APK and native runner libraries from the same generated workspace.
if [ -d "$app/.nsh/rust-describe/$runtime_dir/lib" ]; then
  workspace="$app/.nsh/rust-describe"
else
  workspace="$app/.nsh/rust"
fi
lib="$workspace/$runtime_dir/lib"
[ -d "$lib" ] || { echo "no $lib: build the crate first" >&2; exit 1; }
# Newest APK nsh produced; a pattern with no match must not end the script (pipefail).
shopt -s nullglob
apks=("$app"/.nsh/out/*.apk "$workspace"/android/*.apk)
shopt -u nullglob
[ ${#apks[@]} -gt 0 ] || { echo "no APK under $app/.nsh: build the crate first" >&2; exit 1; }
# shellcheck disable=SC2012
apk=$(ls -t "${apks[@]}" | head -1)

rm -rf "$out" && mkdir -p "$out/jniLibs" "$out/assets"
# Only the ABIs this run built: an older build's would ship stale code.
for abi in ${abis//,/ }; do
  [ -f "$lib/$abi/libnsh.so" ] || { echo "no $lib/$abi/libnsh.so" >&2; exit 1; }
  cp -r "$lib/$abi" "$out/jniLibs/"
done
# Only builds opting in to the VPN package carry the engine. The user
# switch still starts off.
if [[ ${PATINA_VPN:-0} == 1 ]]; then
  IFS=, read -ra tunnel_abis <<< "$abis"
  bash "$root/tools/ci/android-tunnel.sh" "$out/jniLibs" "${tunnel_abis[@]}"
  # libc++_shared.so comes from the NDK, outside both dependency inventories.
  mkdir -p "$out/assets/notices"
  cp "$ANDROID_NDK_HOME/NOTICE.toolchain" "$out/assets/notices/NDK-toolchain.txt"
fi
# The app's NSH assets (app.json, images, translations, and bundle.nshc for mixed-screens).
(cd "$out/assets" && unzip -q -o "$apk" 'assets/nsh/*' && mv assets/nsh nsh && rmdir assets)
# Normalize and verify stock identity and renderer-specific assets before stamping.
python3 - "$renderer" "$stock_manifest" "$out/assets/nsh" <<'PY'
import json
from pathlib import Path
import sys

renderer, stock_path, nsh_dir = sys.argv[1], Path(sys.argv[2]), Path(sys.argv[3])
stock = json.loads(stock_path.read_text(encoding="utf-8"))
stock_id = stock["id"]
if stock_id != "com.hantekllc.iptvrs":
    raise SystemExit(f"unexpected stock Android id in {stock_path}: {stock_id!r}")

app_json_path = nsh_dir / "app.json"
if not app_json_path.is_file():
    raise SystemExit(f"missing staged {app_json_path}")
app_json = json.loads(app_json_path.read_text(encoding="utf-8"))

bundle = nsh_dir / "bundle.nshc"
if renderer == "mixed-screens":
    if not bundle.is_file() or bundle.stat().st_size == 0:
        raise SystemExit(f"mixed-screens staging missing non-empty {bundle}")
    app_json["id"] = stock_id
    if "schemes" in stock:
        app_json["schemes"] = stock["schemes"]
    app_json_path.write_text(
        json.dumps(app_json, separators=(",", ":")) + "\n", encoding="utf-8"
    )
elif renderer == "rust":
    if bundle.exists():
        raise SystemExit(f"rust staging unexpectedly includes {bundle}")
    if app_json.get("id") != stock_id:
        raise SystemExit(
            f"rust staging app.json id={app_json.get('id')!r}, expected {stock_id!r}"
        )
else:
    raise SystemExit(f"unsupported renderer: {renderer!r}")
PY
printf '%s\n' "$renderer" > "$out/renderer"
echo "synced ($renderer) from $(basename "$apk"):"
find "$out" -type f | sed "s#$out/##"
