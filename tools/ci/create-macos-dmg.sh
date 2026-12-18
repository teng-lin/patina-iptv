#!/usr/bin/env bash
# Build a compressed (UDZO) disk image from a folder: create-macos-dmg.sh <folder> <image> [volume name]
#
# `hdiutil create -srcfolder` attaches its new image, mounts the volume browsable
# at /Volumes/<name>, copies into it and ejects it again, all inside one command.
# A browsable volume is offered to Finder, Spotlight and LaunchServices; when
# one of them still holds it, the eject inside create fails with "create failed -
# Resource busy" and leaves the image attached, with no holder named (#1244).
# Here the copy volume is attached with -nobrowse at a private mount point, and
# verify-macos-dmg.py releases it: it detaches by image path, waits a bounded
# time for the device to go and names the holder if it does not. Nothing retries.
set -euo pipefail
[ $# -ge 2 ] || { sed -n 2p "$0" >&2; exit 2; }
source=$(cd "$1" && pwd)
image=$(cd "$(dirname "$2")" && pwd)/$(basename "$2")
volume=${3:-Patina}
cd "$(dirname "$0")/../.."
stage=$(mktemp -d "${TMPDIR:-/tmp}/patina-dmg.XXXXXX")
staging="$stage/staging.dmg"
mount="$stage/mount"
# 0: nothing attached; 1: attached; 2: being released, or the release failed (never run twice).
attached=0
release() { python3 tools/ci/verify-macos-dmg.py --detach "$staging" && attached=0; }
cleanup() {
  local status=$?
  if [ "$attached" = 1 ]; then
    attached=2
    release || true
  fi
  if [ "$attached" != 0 ]; then
    # Removing the stage now would recurse into the still-mounted volume.
    echo "left $stage in place: its image is still attached" >&2
    exit 1
  fi
  rm -rf "$stage"
  exit "$status"
}
trap cleanup EXIT
# Room for the files, APFS metadata and the copy's slack; UDZO compresses the free space away.
size_kb=$(du -sk "$source" | cut -f1)
hdiutil create -quiet -size "$((size_kb + size_kb / 5 + 32768))k" -fs APFS -volname "$volume" \
  -layout GPTSPUD -type UDIF "$staging"
# Like -srcfolder's create, a blank create can return with its image still registered.
release
mkdir "$mount"
attached=1
hdiutil attach -quiet "$staging" -nobrowse -noautoopen -noverify -owners on -mountpoint "$mount"
ditto "$source" "$mount"
attached=2
release
rm -f "$image"
hdiutil convert -quiet "$staging" -format UDZO -o "$image"
echo "created: $image"
