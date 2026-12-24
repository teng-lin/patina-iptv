# Android input replay

Records how the Guide and the player's channel list answer a TV remote and
touch, and compares two recordings. Use it before and after replacing a row
renderer. It needs an emulator you created, an x86_64 validation APK built with
the development playlist ([build steps](../ci/android-smoke.sh)) and the
synthetic mock server. It refuses a serial that is not an emulator or whose AVD
name is not the one given.

Generate the playlist with a fixed clock and one stream address per channel, so
the server log names the channel that was tuned:

```sh
python3 -I tools/make-iptv-fixtures.py --channels 60 --groups 4 --host 10.0.2.2:8336 \
  --now 1798210800 --days-back 1 --days-ahead 1
awk '/^http/ { $0 = $0 "?c=" ++n } 1' fixtures/hls/iptv/playlist.m3u > playlist.tmp
mv playlist.tmp fixtures/hls/iptv/playlist.m3u
python3 tools/mock-server.py --loop 8336 fixtures/hls > server.log 2>&1 &
```

Build the APK with `IPTV_RS_DEV_PLAYLIST=http://10.0.2.2:8336/iptv/playlist.m3u`,
start the AVD (its name must start with `w336`), then:

```sh
cd tools/android-input-replay
device="--avd w336tv --serial emulator-5636 --server-log ../../server.log"
python3 replay.py setup $device --apk app-debug.apk
python3 replay.py run $device --out before
python3 compare.py --tunes before
python3 compare.py before after   # exit 1 on any difference
```

- One device at a time per server: every tune is read from the shared log.
- Failing control: `--fault 'STEP=key DPAD_UP'` sends another input for one step;
  `compare.py` must then report it.
- `--no-ids` and `--no-geometry` compare behavior only, for a renderer whose test
  IDs or metrics differ on purpose.
- `compare.py --tunes` fails `touch-pan` on f01c0da50 on purpose: there a sideways
  pan tunes, or opens the menu once it outlasts a long press. That is a defect to
  fix, not a baseline to keep.
- On a busy host a screen read can outlast the touch play bar; `touch-list-over-video`
  then fails on "Channel list". Record it again on a quieter machine.
- `scenarios.py` holds the steps. A TV runs the remote scenarios, other devices
  the touch ones. An emulator run is not physical-device verification.
