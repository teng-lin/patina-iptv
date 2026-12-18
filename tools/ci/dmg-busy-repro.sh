#!/usr/bin/env bash
# THROWAWAY (lane V): repeat the macOS packaging job's DMG sequence and count
# `hdiutil create` failures. Usage: dmg-busy-repro.sh <iterations> [gap-seconds]
# Each iteration: create A, verify+attach A (verify-macos-dmg.py --attach),
# detach A (--detach), then create B at once, as the prepare and signing passes do.
set -uo pipefail
cd "$(dirname "$0")/../.."
iterations=${1:-20}
gap=${2:-0}
work=$(mktemp -d "${TMPDIR:-/tmp}/dmg-busy.XXXXXX")
trap 'for d in $(hdiutil info | awk "/image-path.*dmg-busy/{p=1} p && /^\/dev\/disk[0-9]+\t/{print \$1; p=0}"); do hdiutil detach -force "$d" >/dev/null 2>&1; done; rm -rf "$work"' EXIT
src="$work/src"
mkdir -p "$src/Patina.app/Contents/MacOS"
# Incompressible, about the size of the real app (~110 MB), in a few files.
for i in 1 2 3 4; do head -c 28000000 /dev/urandom > "$src/Patina.app/Contents/MacOS/blob$i"; done
ln -s /Applications "$src/Applications"
fail=0
# The device entries an attached image owns (backing disk, partitions, synthesized APFS disk).
image_devices() { hdiutil info -plist | python3 -c 'import plistlib,sys,os
p=os.path.realpath(sys.argv[1])
for i in plistlib.loads(sys.stdin.buffer.read())["images"]:
    if os.path.realpath(i.get("image-path",""))==p:
        print(" ".join(e["dev-entry"] for e in i["system-entities"] if "dev-entry" in e))' "$1"; }
present() { for d in $1; do [ -e "$d" ] && printf '%s ' "$d"; done; }
for n in $(seq 1 "$iterations"); do
  a="$work/prepare-$n.dmg"; b="$work/dist-$n.dmg"; mount="$work/mnt-$n"
  mkdir -p "$mount"
  hdiutil create -quiet -volname Patina -srcfolder "$src" -ov -format UDZO "$a" || { echo "iter $n: create A failed"; fail=$((fail+1)); continue; }
  python3 tools/ci/verify-macos-dmg.py --attach "$mount" "$a" >/dev/null || { echo "iter $n: attach A failed"; fail=$((fail+1)); continue; }
  before=$(image_devices "$a")
  python3 tools/ci/verify-macos-dmg.py --detach "$a" >/dev/null || { echo "iter $n: detach A failed"; fail=$((fail+1)); continue; }
  after=$(present "$before")
  [ "$gap" != 0 ] && sleep "$gap"
  t0=$(python3 -c 'import time;print(time.time())')
  out=$(hdiutil create -volname Patina -srcfolder "$src" -ov -format UDZO "$b" 2>&1); rc=$?
  t1=$(python3 -c 'import time;print(time.time())')
  if [ $rc -ne 0 ]; then
    fail=$((fail+1))
    echo "iter $n: create B FAILED rc=$rc after $(python3 -c "print(round($t1-$t0,2))") s: $(echo "$out" | tail -1)"
    echo "  A was attached as: $before"
    echo "  A's device nodes still present when B's create started: ${after:-none}"
    hdiutil info | grep -E 'image-path|process ID|^/dev/' | sed 's/^/  /'
  else
    echo "iter $n: ok (create B $(python3 -c "print(round($t1-$t0,2))") s; A was $before; still present after detach: ${after:-none})"
  fi
  python3 tools/ci/verify-macos-dmg.py --detach "$b" >/dev/null 2>&1
  rm -f "$a" "$b"; rmdir "$mount" 2>/dev/null
done
echo "dmg-busy-repro: create B failed $fail/$iterations (gap ${gap}s) on $(sw_vers -productVersion)"
exit 0
