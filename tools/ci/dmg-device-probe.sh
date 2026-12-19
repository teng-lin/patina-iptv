#!/usr/bin/env bash
# THROWAWAY (lane V2): device-level facts about hdiutil on this Mac.
set -u
work=$(mktemp -d "${TMPDIR:-/tmp}/dmg-probe.XXXXXX")
cleanup() { for d in $(hdiutil info | awk '/image-path.*dmg-probe/{p=1} p && /^\/dev\/disk[0-9]+\t/{print $1; p=0}'); do hdiutil detach -force "$d" >/dev/null 2>&1; done; rm -rf "$work"; }
trap cleanup EXIT
devs_of() { hdiutil info -plist | python3 -c 'import plistlib,sys,os
p=os.path.realpath(sys.argv[1])
for i in plistlib.loads(sys.stdin.buffer.read())["images"]:
    if os.path.realpath(i.get("image-path",""))==p:
        print(" ".join(e["dev-entry"]+("@"+e["mount-point"] if e.get("mount-point") else "") for e in i["system-entities"] if "dev-entry" in e))' "$1"; }

echo "== 1. blank create without -fs: does it attach internally?"
hdiutil create -debug -size 50m -layout GPTSPUD -partitionType Apple_APFS -type UDIF "$work/nofs.dmg" 2>&1 | grep -E 'attachBeforeFormat|ejectAfterFormat|newfs|_attachOutKernel' | sed 's/^[^]]*] //' | head -5
echo "rc=${PIPESTATUS[0]}; registered after create: [$(devs_of "$work/nofs.dmg")]"

echo "== 2. attach -nomount, our own newfs_apfs, then: auto-mounted?"
hdiutil attach -nomount -noverify -noautoopen "$work/nofs.dmg" | sed 's/^/  /'
d=$(devs_of "$work/nofs.dmg" | awk '{print $1}'); ls -l "$d" "${d}s1" | sed 's/^/  perms: /'
newfs_apfs -v Patina "${d}s1" 2>&1 | tail -2 | sed 's/^/  newfs: /'
sleep 3
echo "  entities 3 s after newfs: [$(devs_of "$work/nofs.dmg")]"
mount | grep -i 'Patina' | sed 's/^/  mount: /'
diskutil list "$d" 2>&1 | sed 's/^/  /' | head -12
vol=$(diskutil list 2>/dev/null | awk '/APFS Volume Patina/{print $NF}' | tail -1)
echo "  volume node: $vol"
mkdir -p "$work/mnt"
diskutil mount -mountOptions nobrowse -mountPoint "$work/mnt" "$vol" 2>&1 | sed 's/^/  diskutil mount: /'
mount | grep "$work/mnt" | sed 's/^/  mounted: /'
python3 tools/ci/verify-macos-dmg.py --detach "$work/nofs.dmg" 2>&1 | tail -3 | sed 's/^/  release: /'; echo "  release rc=$?"

echo "== 3. holder on the raw device during a blank create -fs APFS"
( for _ in $(seq 1 2000); do
    d=$(devs_of "$work/held.dmg" 2>/dev/null | awk '{print $1}')
    if [ -n "$d" ] && [ -e "${d}s1" ]; then exec 3<"${d}s1" && { echo "  holder: opened ${d}s1" >&2; sleep 15; exit 0; }; fi
    sleep 0.005
  done; echo "  holder: never saw the device" >&2 ) &
holder=$!
hdiutil create -size 50m -fs APFS -volname Patina -layout GPTSPUD -type UDIF "$work/held.dmg" > "$work/out" 2>&1; echo "  create rc=$?: $(tail -1 "$work/out")"
echo "  registered: [$(devs_of "$work/held.dmg")]; file exists: $([ -e "$work/held.dmg" ] && echo yes || echo no)"
for d in $(devs_of "$work/held.dmg" | tr ' ' '\n' | sed 's/@.*//'); do lsof -nP "$d"* 2>/dev/null | sed 's/^/  lsof: /'; done
kill $holder 2>/dev/null; wait $holder 2>/dev/null
echo "== done"
