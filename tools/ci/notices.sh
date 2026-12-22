#!/usr/bin/env bash
# Generate notices and an inventory from the locked dependency graph.
set -euo pipefail
cd "$(dirname "$0")/../.."
mkdir -p target/notices/nsh-tv
feature_args=()
audit_args=()
runner_root=crates/iptv-app/.nsh
runner_lock=tools/ci/package.Cargo.lock
case ${1:-} in
  '') ;;
  --android)
    case ${PATINA_ANDROID_RENDERER-mixed-screens} in
      mixed-screens)
        runner_root=mixed/android/screens/.nsh
        runner_lock=tools/ci/android-screens.Cargo.lock
        feature_args+=(--features iptv-app/mixed-screens)
        audit_args+=(--android-mixed-screens)
        ;;
      rust) ;;
      *) echo "Invalid PATINA_ANDROID_RENDERER" >&2; exit 1 ;;
    esac
    ;;
  --linux-mixed-screens)
    feature_args+=(--features iptv-app/mixed-screens)
    audit_args+=(--linux-mixed-screens)
    ;;
  --macos-mixed-screens)
    feature_args+=(--features iptv-app/mixed-screens)
    audit_args+=(--macos-mixed-screens)
    ;;
  *) echo "Unknown notices profile: $1" >&2; exit 1 ;;
esac
# Bash 3.2 treats an empty array as unset with nounset.
cargo about generate --fail --locked --config about.toml tools/ci/notices.hbs ${feature_args[@]+"${feature_args[@]}"} > target/notices/THIRD-PARTY.html
cargo metadata --locked --format-version 1 ${feature_args[@]+"${feature_args[@]}"} | python3 tools/ci/component-inventory.py Cargo.lock > target/notices/components.json
cp LICENSE crates/iptv-app/fonts/OFL.txt crates/iptv-cast/NOTICE-pyatv.md target/notices/
cp vendor/nsh-tv/LICENSE vendor/nsh-tv/README.md target/notices/nsh-tv/
cp vendor/meow-dns/LICENSE target/notices/meow-dns-MIT.txt
python3 tools/ci/crypto-native-notices.py target/notices/native-crypto
# Candidate builds move the native shard before generating notices.
# Keep its NDK attribution with the inventory through the release merge.
for stage in target/android-native hosts/android/app/build/nsh; do
  if [[ -s "$stage/assets/notices/NDK-toolchain.txt" ]]; then
    cp "$stage/assets/notices/NDK-toolchain.txt" target/notices/
    break
  fi
done
runner_workspace=""
if [ -f "$runner_root/rust-describe/Cargo.toml" ]; then
  runner_workspace="$runner_root/rust-describe"
elif [ -f "$runner_root/rust/Cargo.toml" ]; then
  runner_workspace="$runner_root/rust"
elif [[ ${1:-} == --android ]]; then
  echo "Missing generated Android runner under $runner_root" >&2
  exit 1
fi
if [ -n "$runner_workspace" ]; then
  bash tools/ci/audit-runners.sh "$runner_workspace" ${audit_args[@]+"${audit_args[@]}"}
  cargo about generate --fail --locked --config about.toml --manifest-path "$runner_workspace/Cargo.toml" tools/ci/notices.hbs > target/notices/NSH-RUNNERS.html
  cargo metadata --locked --manifest-path "$runner_workspace/Cargo.toml" --format-version 1 | python3 tools/ci/component-inventory.py "$runner_lock" > target/notices/runner-components.json
fi
