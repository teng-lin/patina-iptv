#!/usr/bin/env bash
# Build a compressed (UDZO) disk image from a folder: create-macos-dmg.sh <folder> <image> [volume name]
#
# Building a DMG via `hdiutil create -srcfolder` or attaching a writable staging
# image (`hdiutil attach` + `newfs_apfs` + `ditto` + `detach`) races with macOS
# `diskimages-helper` and background daemons, failing with "Resource busy" (#1244).
# `hdiutil makehybrid -hfs` builds the HFS+ filesystem image entirely in userspace
# without attaching or mounting any disk image, and `hdiutil convert -format UDZO`
# compresses that staging image into the final read-only DMG, also without mounting.
# CREATE_DMG_STAGE, if set, is the empty directory to stage in, so a caller can
# inspect what is left on failure.
set -euo pipefail
[ $# -ge 2 ] || { sed -n 2p "$0" >&2; exit 2; }
source=$(cd "$1" && pwd)
image=$(cd "$(dirname "$2")" && pwd)/$(basename "$2")
volume=${3:-Patina}
cd "$(dirname "$0")/../.."
stage=${CREATE_DMG_STAGE:-$(mktemp -d "${TMPDIR:-/tmp}/patina-dmg.XXXXXX")}
staging="$stage/staging.cdr"
cleanup() {
  local status=$?
  if [ "$status" != 0 ] && [ -n "${CREATE_DMG_STAGE:-}" ]; then
    exit "$status"
  fi
  rm -rf "$stage"
  exit "$status"
}
trap cleanup EXIT
hdiutil makehybrid -quiet -hfs -hfs-volume-name "$volume" -o "$staging" "$source"
rm -f "$image"
hdiutil convert -quiet "$staging" -format UDZO -o "$image"
echo "created: $image"
