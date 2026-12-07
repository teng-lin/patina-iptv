#!/usr/bin/env bash
# Measures how the app's video reaches the screen on an Android device while
# it plays (synthetic streams only: the cadence fixtures of docs/testing.md,
# "Cadence fixtures"). Start the playback first, then:
#
#   tools/perf-android-cadence.sh SERIAL [--seconds N] [--package ID] [--out DIR] [--json PATH]
#
# An explicit device serial is required. The app defaults to the validation
# build (com.hantekllc.iptvrs.validation). For N seconds (default 60) it polls
# `dumpsys SurfaceFlinger --latency` for the app's video layer (its
# SurfaceView's BLAST layer; the first one made, surface 0's, when
# multiview shows several) without a break, and keeps the app's codec and
# PatinaVideo log lines. Then tools/performance/android-cadence.py reports:
# the display mode at the start and the end, frames queued to the layer per
# second (from the surface frame numbers the codec's drop warnings name, else
# presented plus dropped), frames presented per second and the gaps between
# them in refreshes
# (only where the polls covered the run, with that coverage), the codec's
# "no present fence" warnings (frames the compositor dropped) and the pacing
# build's PatinaVideo counters. The raw evidence stays in DIR (default a new
# directory under target/cadence) and can be read again:
#
#   python3 tools/performance/android-cadence.py DIR
#
# It changes nothing on the device: no keys, no settings, no logcat clearing.
set -uo pipefail
export PATH="${ANDROID_HOME:-$HOME/Android/Sdk}/platform-tools:$PATH"
root=$(cd "$(dirname "$0")/.." && pwd)
serial=${1:-}
if [ -z "$serial" ] || [[ "$serial" == --* ]]; then
  echo "An explicit device serial is required" >&2
  exit 2
fi
shift
seconds=60
pkg=com.hantekllc.iptvrs.validation
out=
json=
while [ "$#" -gt 0 ]; do
  if [[ "$1" == --* ]] && { [ "$#" -lt 2 ] || [[ "$2" == --* ]]; }; then
    echo "$1 needs a value" >&2
    exit 2
  fi
  case "$1" in
    --seconds) seconds=${2:-}; shift 2 ;;
    --package) pkg=${2:-}; shift 2 ;;
    --out) out=${2:-}; shift 2 ;;
    --json) json=${2:-}; shift 2 ;;
    *) echo "usage: $0 SERIAL [--seconds N] [--package ID] [--out DIR] [--json PATH]" >&2; exit 2 ;;
  esac
done
[[ "$seconds" =~ ^[1-9][0-9]*$ ]] || { echo "--seconds needs a whole number of seconds" >&2; exit 2; }
[[ "$pkg" =~ ^[A-Za-z0-9_.]+$ ]] || { echo "not a package id: $pkg" >&2; exit 2; }
out=${out:-$root/target/cadence/$(date +%Y%m%d-%H%M%S)}
mkdir -p "$out"
adb=(adb -s "$serial")

pid=$("${adb[@]}" shell pidof -s "$pkg" | tr -d '\r')
[ -n "$pid" ] || { echo "$pkg is not running on $serial" >&2; exit 2; }
# The app's video layers, oldest (lowest id) first. Android 15 and later
# list each as `RequestedLayerState{<name> parentId=...}`. Some devices
# prefix the window hash and include a display suffix such as `@0`.
layers=$("${adb[@]}" shell dumpsys SurfaceFlinger --list | tr -d '\r' |
  sed -E 's/^RequestedLayerState\{(.*) parentId=.*$/\1/' |
  grep -E "^([0-9a-f]+ )?SurfaceView\\[${pkg//./\\.}/.*\\](@[0-9]+)?\\(BLAST\\)#[0-9]+$" |
  awk -F'#' '{ print $NF "\t" $0 }' | sort -n | cut -f2-)
layer=$(printf '%s\n' "$layers" | head -n 1)
[ -n "$layer" ] || { echo "no video layer (SurfaceView BLAST) of $pkg on screen" >&2; exit 2; }
case "$layer" in *"'"*) echo "unexpected layer name: $layer" >&2; exit 2 ;; esac

"${adb[@]}" shell dumpsys display > "$out/display-start.txt"
start=$("${adb[@]}" shell date +%s%N | tr -d '\r')
# The app's codec and pacing lines from now on (logcat keeps running).
"${adb[@]}" logcat -v epoch -T 1 --pid="$pid" -s CCodecBufferChannel:V PatinaVideo:V > "$out/logcat.txt" 2>&1 &
logcat=$!
trap 'kill "$logcat" 2>/dev/null' EXIT
# One shell on the device polls without a break: each poll holds the last
# 128 frames, far more than the half second between polls at 60 Hz.
# Log lines mark where the polling starts and ends, read back on the
# monotonic clock SurfaceFlinger's times use; a last poll after the end
# mark sees the frames up to it.
mark="cadence-$$-$start"
"${adb[@]}" shell "log -t PatinaCadence '$mark start'; end=\$((\$(date +%s) + $seconds)); while [ \$(date +%s) -lt \$end ]; do
  echo \"@ \$(date +%s%N)\"; dumpsys SurfaceFlinger --latency '$layer'; sleep 0.5; done; log -t PatinaCadence '$mark end'
  echo \"@ \$(date +%s%N)\"; dumpsys SurfaceFlinger --latency '$layer'" |
  tr -d '\r' > "$out/latency.txt"
"${adb[@]}" logcat -d -v monotonic -s PatinaCadence:I | tr -d '\r' | grep -F "$mark" > "$out/window.txt"
end=$("${adb[@]}" shell date +%s%N | tr -d '\r')
"${adb[@]}" shell dumpsys display > "$out/display-end.txt"
kill "$logcat" 2>/dev/null
wait "$logcat" 2>/dev/null
printf 'package=%s\npid=%s\nlayer=%s\nlayers=%s\nstart=%s\nend=%s\n' "$pkg" "$pid" "$layer" \
  "$(printf '%s\n' "$layers" | grep -c .)" "$start" "$end" > "$out/run.txt"
echo "raw evidence: $out"
python3 "$root/tools/performance/android-cadence.py" "$out" ${json:+--json "$json"}
