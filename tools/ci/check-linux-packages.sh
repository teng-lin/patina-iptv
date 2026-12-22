#!/usr/bin/env bash
# Run only in an ephemeral Ubuntu runner/container: installs the generated DEB.
set -euo pipefail
cd "$(dirname "$0")/../.."
: "${VERSION:?}"
prefix="$PWD/dist/Patina-$VERSION-linux-x86_64"
renderer=${PATINA_LINUX_RENDERER-mixed-screens}
evidence="$PWD/target/linux/release-host"
python3 tools/ci/linux-release-host.py validate "$renderer"
# Inspect the actual artifacts before installing or launching any package.
# Match the extracted executables against the staged, post-RPATH binaries.
scratch=$(mktemp -d "$PWD/target/linux-check.XXXXXX")
trap 'rm -rf "$scratch"' EXIT
for format in deb rpm pacman; do
  mkdir -p "$scratch/$format"
  case "$format" in
    deb) dpkg-deb -x "$prefix.deb" "$scratch/$format" ;;
    rpm) bsdtar -xf "$prefix.rpm" -C "$scratch/$format" ;;
    pacman) tar --zstd -xf "$prefix.pkg.tar.zst" -C "$scratch/$format" ;;
  esac
  python3 tools/ci/linux-release-host.py verify "$renderer" "$scratch/$format/opt/patina" "$evidence" \
    --reference "$PWD/target/linux-root/opt/patina" --package-format "$format"
  rm -rf "${scratch:?}/$format"
done
mkdir -p "$scratch/appimage"
chmod +x "$prefix.AppImage"
(cd "$scratch/appimage" && env -u APPIMAGE_EXTRACT_AND_RUN "$prefix.AppImage" --appimage-extract > /dev/null)
python3 tools/ci/linux-release-host.py verify "$renderer" "$scratch/appimage/squashfs-root/usr/bin" "$evidence" \
  --reference "$PWD/target/Patina.AppDir/usr/bin" --package-format appimage
rm -rf "$scratch"
trap - EXIT
dpkg-deb --info "$prefix.deb"
rpm --query --package --requires "$prefix.rpm"
tar --zstd -tf "$prefix.pkg.tar.zst" > target/pacman-contents.txt
tar --zstd -xOf "$prefix.pkg.tar.zst" .PKGINFO
if [ "$(id -u)" -eq 0 ]; then
  apt-get install --reinstall -y "$prefix.deb"
else
  sudo apt-get install --reinstall -y "$prefix.deb"
fi
python3 tools/ci/linux-release-host.py verify "$renderer" /opt/patina "$evidence" \
  --reference "$PWD/target/linux-root/opt/patina" --package-format deb
icon=com.hantekllc.iptvrs
grep -Fxq "Icon=$icon" "/usr/share/applications/$icon.desktop"
python3 - "/usr/share/icons/hicolor/256x256/apps/$icon.png" <<'PY'
import struct, sys
from pathlib import Path

path = sys.argv[1]
data = Path(path).read_bytes()
assert data[:8] == b"\x89PNG\r\n\x1a\n" and data[12:16] == b"IHDR", f"not a PNG: {path}"
size = struct.unpack(">II", data[16:24])
assert size == (256, 256), f"unexpected icon size: {size}"
PY
PATINA_VPN="${PATINA_VPN:-1}" python3 tools/ci/check-notices.py /opt/patina
if [[ ${PATINA_VPN:-1} == 1 ]]; then
  rpm_contents=$(rpm -qlp "$prefix.rpm")
  grep -Fxq /opt/patina/libiptv_tunnel.so <<< "$rpm_contents"
  grep -Fxq opt/patina/libiptv_tunnel.so target/pacman-contents.txt
  python3 - /opt/patina/libiptv_tunnel.so target/Patina.AppDir/usr/bin/libiptv_tunnel.so <<'PY'
import sys
from pathlib import Path

for raw in sys.argv[1:]:
    path = Path(raw)
    data = path.read_bytes()
    assert len(data) > 4 and data[:4] == b"\x7fELF", f"not a valid ELF shared library: {path}"
PY
fi
xvfb-run -a dbus-run-session -- python3 tools/ci/smoke-desktop.py /usr/bin/patina
APPIMAGE_EXTRACT_AND_RUN=1 xvfb-run -a dbus-run-session -- python3 tools/ci/smoke-desktop.py "$prefix.AppImage"
# Prebuilt on ghcr.io for these exact inputs, so neither the images nor the
# package installs in them download from a distribution mirror; an image that
# is not published yet is built here (tools/ci/smoke-images.py).
python3 tools/ci/smoke-images.py prepare appimage rpm pacman
docker run --rm --init -v "$PWD/dist:/packages:ro" patina-appimage-smoke \
  "/packages/Patina-$VERSION-linux-x86_64.AppImage"
for format in rpm pacman; do
  docker run --rm --init -v "$PWD/dist:/packages:ro" "patina-$format-smoke"
done
