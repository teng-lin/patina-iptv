#!/usr/bin/env bash
# Build a compressed (UDZO) disk image from a folder: create-macos-dmg.sh <folder> <image> [volume name]
#
# Why `hdiutil create` failed "Resource busy" (#1244) is not proven. `-srcfolder`
# and `-fs` make create attach, format, mount or eject the image inside one command,
# where a failure names no holder and can leave the image attached. One hypothesis
# fits Dec 18's state (new image attached, nothing mounted, detach busy too): a
# process held the image's device. A reader of the partition during a create
# with -fs reproduces that state; who held it in CI is unknown.
# So create here only writes a blank image, and each attach, format and release is
# a step of its own: the partition is attached unmounted and formatted with
# newfs_apfs, the volume is copied into on a -nobrowse private mount, and
# verify-macos-dmg.py releases the image after each. On a failure,
# verify-macos-dmg.py --holders names what holds the image, its volumes and its
# devices before anything is released. Nothing retries. CREATE_DMG_STAGE, if set,
# is the empty directory to stage in, so a caller can inspect what is left.
set -euo pipefail
[ $# -ge 2 ] || { sed -n 2p "$0" >&2; exit 2; }
source=$(cd "$1" && pwd)
image=$(cd "$(dirname "$2")" && pwd)/$(basename "$2")
volume=${3:-Patina}
cd "$(dirname "$0")/../.."
stage=${CREATE_DMG_STAGE:-$(mktemp -d "${TMPDIR:-/tmp}/patina-dmg.XXXXXX")}
staging="$stage/staging.dmg"
mount="$stage/mount"
# 0: nothing attached; 1: may be attached; 2: being released, or the release failed (never run twice).
attached=0
release() { attached=2; python3 tools/ci/verify-macos-dmg.py --detach "$staging" && attached=0; }
cleanup() {
  local status=$?
  if [ "$status" != 0 ]; then
    python3 tools/ci/verify-macos-dmg.py --holders "$staging" >&2 || true
  fi
  if [ "$attached" = 1 ]; then
    release || true
  fi
  if [ "$attached" != 0 ]; then
    # Removing the stage now would recurse into a volume that may still be mounted.
    echo "left $stage in place: its image is still attached" >&2
    exit 1
  fi
  rm -rf "$stage"
  exit "$status"
}
trap cleanup EXIT
# Room for the files, APFS metadata and the copy's slack; UDZO compresses the free space away.
size_kb=$(du -sk "$source" | cut -f1)
# Without -fs, create writes the partition map and attaches nothing.
attached=1
hdiutil create -quiet -size "$((size_kb + size_kb / 5 + 32768))k" -layout GPTSPUD \
  -partitionType Apple_APFS -type UDIF "$staging"
release
attached=1
partition=$(hdiutil attach -nomount -noverify -noautoopen "$staging" | awk '$2 == "Apple_APFS" { print $1 }')
[[ "$partition" =~ ^/dev/disk[0-9]+s[0-9]+$ ]] || { echo "no single APFS partition attached: '$partition'" >&2; exit 1; }
newfs_apfs -v "$volume" "$partition"
release
mkdir "$mount"
attached=1
hdiutil attach -quiet "$staging" -nobrowse -noautoopen -noverify -owners on -mountpoint "$mount"
ditto "$source" "$mount"
release
rm -f "$image"
hdiutil convert -quiet "$staging" -format UDZO -o "$image"
echo "created: $image"
