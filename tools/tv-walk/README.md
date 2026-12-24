# See the TV interface and walk it with a remote

For an agent (or a person) changing anything a TV viewer sees. The tool runs
Patina on an Android TV emulator, presses the remote's keys, and makes pictures
small enough to open with an image reader, with a red box around the focus.

## How to use it: look

1. Make the sheets (below).
2. **Open every sheet** and write down what a viewer sees: where the focus is,
   whether it is obvious from a sofa, what is cut off, what moved that should
   not have, what the screen says while it loads.
3. Compare that with the problems the tool lists. Open the picture of a problem
   before you report it. The tool can be wrong.

A run without problems is not a pass. The tool finds a lost focus; it cannot see
an ugly, crowded or confusing screen. Say in your report which sheets you opened
and what you saw.

## Set-up

Emulator only: the tool refuses a serial that is not `emulator-*`, an AVD whose
name does not start with `tvwalk`, and a device that is not an Android TV
emulator. Use a private adb server, so that real devices are not even listed:

```sh
export ANDROID_HOME=$HOME/Android/Sdk ANDROID_ADB_SERVER_PORT=5392
export ADB_MDNS=0 ADB_MDNS_AUTO_CONNECT=0
export ANDROID_AVD_HOME=$PWD/target/tv-walk/avd && mkdir -p "$ANDROID_AVD_HOME"
export PATH=$ANDROID_HOME/platform-tools:$ANDROID_HOME/emulator:$ANDROID_HOME/cmdline-tools/latest/bin:$PATH
echo no | avdmanager create avd -n tvwalk -d tv_1080p -k 'system-images;android-36;android-tv;x86_64'
emulator -avd tvwalk -port 5692 -no-window -no-audio -no-snapshot -gpu swiftshader &

python3 -m venv target/tv-walk/venv && target/tv-walk/venv/bin/pip install pillow
tools/make-hls-fixtures.sh --android-smoke
python3 -I tools/make-iptv-fixtures.py --channels 60 --groups 4 --now 1798210800 --days-back 1 --days-ahead 1
python3 tools/mock-server.py --loop 8089 fixtures/hls > server.log 2>&1 &
```

The APK is an x86_64 validation build with the development playlist
([build steps](../ci/android-smoke.sh)). CI builds the same one: the
`android-smoke-input` artifact of a pull request's run. The tool also needs a
JDK and Android build-tools for its on-device agent.

```sh
walk="target/tv-walk/venv/bin/python tools/tv-walk/walk.py"
$walk setup --apk app-debug.apk
```

`setup` imports the synthetic playlist through the app, turns the Sports hub on
and keeps a copy of that profile. Every walk starts from the copy with the
device clock at the same time. The Sports hub downloads the public league
schedule when the emulator has internet access: keep its pictures out of
commits and pull requests.

## Press keys and look

```sh
$walk press --out look Left Down Down OK       # from a fresh start
$walk press --out look2 --continue Back Back   # from where the app is now
```

Keys: `Up Down Left Right OK Back Menu`. Each prints where the focus went and
saves a picture; `sheet-01.jpg` shows up to nine. Use this on the path you
changed, before and after.

## Walk a screen

```sh
$walk walk --out runs --minutes 6 settings guide
```

Screens: `home` (what opens at launch: side menu, groups, first rows),
`side-menu`, `guide`, `guide-menu`, `sports`, `settings`. From each item it tries
the four arrows, OK and Back. After an arrow that moved, it presses the opposite
one at once; after OK, it presses Back. Each screen's directory has:

| File | What |
|---|---|
| `problems-*.jpg` | the picture behind each problem |
| `steps-*.jpg` | every press in order |
| `index.html` | problems, the focus graph as a table, all sheets |
| `walk.json` | all of it for a program |

Long lists are sampled and a walk has a time limit. `index.html` names what was
not tried. "Not reached" is reported only by a walk that tried everything.

| Problem | Meaning |
|---|---|
| focus not visible | no item is drawn in a focus style: lost, or drawn in a style the tool does not know |
| two items look focused | the same highlight on more than one item |
| weak highlight | under 3:1 contrast with what is around it (WCAG 1.4.11) |
| focused item cut off / outside the safe area | runs off the screen / within 5% of an edge (Android TV asks for 48 x 27 dp) |
| does not reverse | an arrow, then its opposite, ends on another item |
| dead end | no arrow leaves the item |
| Back skips a level / lands elsewhere / needs several presses | OK, then Back, does not return to the item in one press; one more is allowed for the keyboard |
| OK shows nothing | the picture did not change |
| not reached | a control on the screen that no key moved the focus to |
| focus not in the tree / no label / wrong bounds in the tree | what a screen reader is told differs from what is drawn |
| unsettled / key not heard | the evidence for this step is weak: look at it, press again |

## Where the focus comes from

Android's own focus does not help: it stays on one full-screen view
(`remote-input-root`), because Patina moves its focus itself. `uiautomator` and
`dumpsys` therefore show the same focused node on every screen. The tree's
`selected` flag is not enough either: several items carry it at once, and the
side menu's focused item has none.

So the tool takes the focus from the picture: the item filled with one of the
colours in `sight.STYLES` (`FOCUSED_CELL` of `theme.rs`, and the Sports hub's
blue). The tree gives that item its name and bounds. A new focus style needs a
line in `STYLES`; until then its screens report "focus not visible". The walk
was made for the Built-in layout.

"Settled" means the app logged the key, then for 0.4 s neither the picture nor
Android's change events moved, and the picture was still the same after the tree
was read. A region that keeps changing for two seconds counts as video and is
ignored; while a video fills the screen, a change of the controls over it can be
missed. If this takes over 12 s, the step is marked unsettled.

`python3 tools/ci/test-tv-walk.py` checks every judgement against a faulty and a
sound example, without an emulator. An emulator run is not a check on a real TV.
