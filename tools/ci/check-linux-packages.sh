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
icon=com.hantekllc.iptvrs
grep -Fxq "Icon=$icon" "/usr/share/applications/$icon.desktop"
python3 - "crates/iptv-app/icon-linux.png" "/usr/share/icons/hicolor/512x512/apps/$icon.png" <<'PY'
import struct, sys
from pathlib import Path

def ihdr(path: str) -> tuple[int, int]:
    data = Path(path).read_bytes()
    assert data[:8] == b"\x89PNG\r\n\x1a\n" and data[12:16] == b"IHDR", f"not a PNG: {path}"
    return struct.unpack(">II", data[16:24])

src, dst = sys.argv[1], sys.argv[2]
assert ihdr(src) == (512, 512) and ihdr(dst) == (512, 512), (ihdr(src), ihdr(dst))
try:
    from PIL import Image
except ImportError:
    pass
else:
    assert Image.open(src).convert("RGBA").tobytes() == Image.open(dst).convert("RGBA").tobytes(), "icon pixels differ"
PY
python3 tools/ci/check-notices.py /opt/patina
xvfb-run -a dbus-run-session -- python3 tools/ci/smoke-desktop.py /usr/bin/patina
chmod +x "$prefix.AppImage"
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
