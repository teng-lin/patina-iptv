#!/usr/bin/env bash
# Build and fetch all iOS inputs before the workflow exposes signing secrets.
set -euo pipefail
for name in IOS_CERTIFICATE IOS_CERTIFICATE_PASSWORD IOS_PROFILE IOS_SIGN_IDENTITY; do
  if [ -n "${!name:-}" ]; then
    echo "Signing inputs must not be present during iOS preparation" >&2
    exit 1
  fi
done
# Shipping iOS defaults to the embedded MobileScreens device host; set
# PATINA_IOS_RENDERER=rust for the explicit native Rust rollback path.
renderer=${PATINA_IOS_RENDERER-mixed-screens}
python3 tools/ci/ios-release-host.py validate "$renderer" --nsh "${NSH:-}"
rustup target add aarch64-apple-ios
bash tools/fetch-mpvkit.sh
root=$PWD
source "$root/tools/ci/locked-build-env.sh"
# The generated native package does not fetch all Screens dependencies.
# Warm the exact locked graph for the offline preflight and release runner.
if [ "$renderer" = mixed-screens ]; then
  cargo tree --locked -p iptv-app --features mixed-screens,nsh-platform-ios/js --target aarch64-apple-ios --edges normal,features >/dev/null
fi
(cd crates/iptv-app && "$NSH" package . --target ios --icon icon-ios.png -o "$root/target/ios")
evidence="$root/target/ios-release-host"
python3 tools/ci/ios-release-host.py prepare "$renderer" target/ios/Patina.app "$evidence" "$NSH" \
  --mpvkit "$root/target/mpvkit"
bash tools/ci/notices.sh
python3 tools/ci/ios-release-host.py notices "$renderer" target/notices
python3 tools/ci/mpvkit-notices.py
cp -R target/notices target/ios/Patina.app/notices
python3 tools/ci/check-notices.py target/ios/Patina.app mpvkit/components.json
verify_args=(target/ios/Patina.app --mode "$renderer")
if [ "$renderer" = mixed-screens ]; then
  verify_args+=(--evidence "$evidence")
fi
python3 tools/ci/ios-release-host.py verify "${verify_args[@]}"
