#!/usr/bin/env bash
# THROWAWAY (lane V2): the new create flow on a real Mac.
set -u
work=$(mktemp -d "${TMPDIR:-/tmp}/dmg-probe2.XXXXXX")
detach_all() { for d in $(hdiutil info | awk '/image-path.*dmg-probe2/{p=1} p && /^\/dev\/disk[0-9]+\t/{print $1; p=0}'); do hdiutil detach -force "$d" >/dev/null 2>&1; done; }
trap 'detach_all; rm -rf "$work"' EXIT
mkdir -p "$work/src/Patina.app/Contents"; head -c 3000000 /dev/urandom > "$work/src/Patina.app/Contents/generated"; ln -s /Applications "$work/src/Applications"
echo "== A. helper tests"; python3 tools/ci/test-macos-dmg.py 2>&1 | tail -3
echo "== B. one build, then verify + attach read-only"
bash tools/ci/create-macos-dmg.sh "$work/src" "$work/out.dmg" Patina; echo "create rc=$?"
mkdir "$work/m"; python3 tools/ci/verify-macos-dmg.py --attach "$work/m" "$work/out.dmg" | tail -1
diskutil info "$work/m" | grep -E 'Volume Name|File System Personality' ; cmp "$work/src/Patina.app/Contents/generated" "$work/m/Patina.app/Contents/generated" && echo "content ok"; readlink "$work/m/Applications"
python3 tools/ci/verify-macos-dmg.py --detach "$work/out.dmg"; echo "detach rc=$?"; mount | grep -c dmg-probe2
echo "== C. 20 builds in a row"
ok=0; for i in $(seq 1 20); do bash tools/ci/create-macos-dmg.sh "$work/src" "$work/out.dmg" Patina >/dev/null 2>"$work/loop.err" && ok=$((ok+1)) || { echo "  run $i failed:"; tail -5 "$work/loop.err"; }; done; echo "  $ok/20 ok; still attached: $(hdiutil info | grep -c dmg-probe2)"
echo "== D. a reader holds the partition after the format attach"
mkdir "$work/stage"
( for _ in $(seq 1 4000); do
    d=$(hdiutil info | awk -v s="$work/stage/staging.dmg" '$0 ~ "image-path" && index($0, s){p=1} p && /^\/dev\/disk[0-9]+s1\t/{print $1; exit}')
    if [ -n "$d" ]; then exec 3<"$d" && { echo "  holder pid $BASHPID opened $d" >&2; sleep 20; exit 0; }; fi
    sleep 0.005
  done; echo "  holder never saw the partition" >&2 ) &
holder=$!
CREATE_DMG_STAGE="$work/stage" bash tools/ci/create-macos-dmg.sh "$work/src" "$work/held.dmg" Patina > "$work/held.out" 2>&1; echo "  create rc=$?"
sed 's/^/  | /' "$work/held.out" | head -40
wait $holder
echo "  after the holder exits, attached: $(hdiutil info | grep -c 'dmg-probe2.*stage')"
echo "== done"
