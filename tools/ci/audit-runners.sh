#!/usr/bin/env bash
# Audit exactly the Rust graphs that the package scripts ship: the four native
# runners NSH generates, and the Windows executable.
# The generated workspace also includes JS/web/Windows development hosts;
# auditing its virtual manifest would incorrectly enable those hosts' features.
set -euo pipefail
cd "$(dirname "$0")/../.."
python3 tools/ci/check-package-lock.py
deny_checks=(check)
if [ "${IPTV_DENY_ADVISORIES:-true}" = false ]; then
  deny_checks=(check bans licenses sources)
fi
runner_workspace=${1:-}
if [ -z "$runner_workspace" ]; then
  if [ -f crates/iptv-app/.nsh/rust-describe/Cargo.toml ]; then
    runner_workspace="crates/iptv-app/.nsh/rust-describe"
  else
    runner_workspace="crates/iptv-app/.nsh/rust"
  fi
fi
if [[ ${2:-} == --android-mixed-screens ]]; then
  # Screens uses the JS runner instead of the generated rust-android crate.
  cmp tools/ci/android-screens.Cargo.lock "$runner_workspace/Cargo.lock"
  for triple in aarch64-linux-android armv7-linux-androideabi; do
    cargo deny --locked --exclude-dev --manifest-path "$runner_workspace/android/Cargo.toml" \
      --no-default-features --features js,svg --target "$triple" --config deny.toml "${deny_checks[@]}"
  done
else
  for pair in linux:x86_64-unknown-linux-gnu macos:aarch64-apple-darwin android:aarch64-linux-android ios:aarch64-apple-ios; do
    platform=${pair%%:*}
    triple=${pair#*:}
    cargo deny --locked --exclude-dev --manifest-path "$runner_workspace/rust-$platform/Cargo.toml" \
      --target "$triple" --config deny.toml "${deny_checks[@]}"
  done
fi
# The loadable engine uses Cargo.lock directly. It never appears in the
# generated runner graph, even for a package that ships both libraries.
for triple in x86_64-unknown-linux-gnu aarch64-linux-android armv7-linux-androideabi x86_64-linux-android aarch64-apple-darwin x86_64-pc-windows-msvc; do
  cargo deny --locked --exclude-dev --manifest-path crates/iptv-tunnel/Cargo.toml \
    --target "$triple" --config deny.toml "${deny_checks[@]}"
done
# Windows has no generated runner: tools/build-windows.ps1 ships the app crate's
# own executable, built from the source Cargo.lock. Audit that graph for its target.
cargo deny --locked --exclude-dev --manifest-path crates/iptv-app/Cargo.toml \
  --target x86_64-pc-windows-msvc --config deny.toml "${deny_checks[@]}"

# The Linux embedded release candidate links the actual app binary with the
# explicit production feature graph, in addition to the generated native runner
# used to prepare its package metadata and notices.
if [[ ${2:-} == --linux-mixed-screens ]]; then
  cargo deny --locked --exclude-dev --manifest-path crates/iptv-app/Cargo.toml \
    --features mixed-screens --target x86_64-unknown-linux-gnu --config deny.toml "${deny_checks[@]}"
elif [[ ${2:-} == --macos-mixed-screens ]]; then
  cargo deny --locked --exclude-dev --manifest-path crates/iptv-app/Cargo.toml \
    --features mixed-screens --target aarch64-apple-darwin --config deny.toml "${deny_checks[@]}"
fi
