#!/usr/bin/env bash
# Run only in an ephemeral Ubuntu runner/container: installs the generated DEB.
set -euo pipefail
cd "$(dirname "$0")/../.."
: "${VERSION:?}"
prefix="$PWD/dist/Patina-$VERSION-linux-x86_64"
dpkg-deb --info "$prefix.deb"
rpm --query --package --requires "$prefix.rpm"
tar --zstd -tf "$prefix.pkg.tar.zst" > target/pacman-contents.txt
tar --zstd -xOf "$prefix.pkg.tar.zst" .PKGINFO
if [ "$(id -u)" -eq 0 ]; then
  apt-get install -y "$prefix.deb"
else
  sudo apt-get install -y "$prefix.deb"
fi
python3 tools/ci/check-notices.py /opt/patina
xvfb-run -a dbus-run-session -- python3 tools/ci/smoke-desktop.py /usr/bin/patina
chmod +x "$prefix.AppImage"
APPIMAGE_EXTRACT_AND_RUN=1 xvfb-run -a dbus-run-session -- python3 tools/ci/smoke-desktop.py "$prefix.AppImage"
# Prebuilt images (linux-smoke-images.py) already hold every dependency, so the
# containers run without a network and no distribution mirror is contacted.
smoke() {
  local image
  image="$(python3 tools/ci/linux-smoke-images.py prepare "$1")"
  shift
  docker run --rm --init --network=none -v "$PWD/dist:/packages:ro" \
    -v "$PWD/tools/ci/smoke-desktop.py:/smoke-desktop.py:ro" "$image" "$@"
}
smoke appimage "/packages/Patina-$VERSION-linux-x86_64.AppImage"
smoke rpm
smoke pacman
