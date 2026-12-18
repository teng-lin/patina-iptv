#!/usr/bin/env bash
# THROWAWAY (lane V): repeat the macOS packaging job's DMG sequence and count
# `hdiutil create` failures. Usage: dmg-busy-repro.sh <iterations> [gap-seconds]
# Each iteration: create A, verify+attach A (verify-macos-dmg.py --attach),
# detach A (--detach), then create B at once, as the prepare and signing passes do.
# DMG_LAUNCH=1: launch an ad hoc signed program from A through smoke-desktop.py, as CI does.
# DMG_LOAD=<n>: run n busy loops during the iterations. dmg-busy-repro.sh debug: one -debug create.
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
printf 'int main(void){for(;;){}}\n' > "$work/spin.c"
cc -O0 -o "$src/Patina.app/Contents/MacOS/Patina" "$work/spin.c" && codesign --force -s - "$src/Patina.app/Contents/MacOS/Patina"
if [ "$iterations" = debug ]; then
  hdiutil create -debug -verbose -volname Patina -srcfolder "$src" -ov -format UDZO "$work/debug.dmg" 2>&1 \
    | grep -iE 'attach|detach|eject|unmount|mounted|/dev/disk|busy|convert|DIHLDiskImageC|returning [1-9]|error' | grep -v 'frameworkCallback\|_check\|XML' | cut -c1-220 | head -400
  exit 0
fi
pids=()
for i in $(seq 1 "${DMG_LOAD:-0}"); do sh -c 'while :; do :; done' & pids+=($!); done
trap 'kill "${pids[@]}" 2>/dev/null; for d in $(hdiutil info | awk "/image-path.*dmg-busy/{p=1} p && /^\/dev\/disk[0-9]+\t/{print \$1; p=0}"); do hdiutil detach -force "$d" >/dev/null 2>&1; done; rm -rf "$work"' EXIT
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
  if [ "${DMG_LAUNCH:-0}" = 1 ]; then
    python3 tools/ci/smoke-desktop.py "$mount/Patina.app/Contents/MacOS/Patina" >/dev/null || echo "iter $n: smoke failed"
  fi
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
    left=$(image_devices "$b")
    [ -n "$left" ] && echo "iter $n: B still registered after a successful create: $left"
    echo "iter $n: ok (create B $(python3 -c "print(round($t1-$t0,2))") s; A was $before; still present after detach: ${after:-none})"
  fi
  python3 tools/ci/verify-macos-dmg.py --detach "$b" >/dev/null 2>&1
  rm -f "$a" "$b"; rmdir "$mount" 2>/dev/null
done
echo "dmg-busy-repro: create B failed $fail/$iterations (gap ${gap}s, launch ${DMG_LAUNCH:-0}, load ${DMG_LOAD:-0}) on $(sw_vers -productVersion)"
exit 0
