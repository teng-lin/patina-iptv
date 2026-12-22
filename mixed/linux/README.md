# Opt-in Linux Packaging Check (Mixed Screens Pilot)

Local-only verification for staging, archiving, extracting, and launching the
opt-in embedded Screens Linux binary (`target/mixed-desktop-screens/patina`)
without modifying `tools/ci/package-linux.sh` or default shipping packages.
Standalone Settings-only (`mixed/App.tsx`) mode is retired; `--screens` remains
accepted for CLI compatibility.

## Usage

```sh
NSH_CLI="$HOME/src/nsh-patina/target/release/nsh" \
PATINA_MPV_LIB="$HOME/src/patina-iptv/target/mpv-runtime-linux/lib" \
python3 mixed/linux/package_check.py --binary target/mixed-desktop-screens/patina
```

## Opt-in screen release artifact

Build the desktop Screens release artifact with the desktop builder:

```sh
python3 mixed/build_desktop.py --profile release --screens
```

Verify that release artifact explicitly (`--screens` is accepted for
compatibility):

```sh
NSH_CLI="$HOME/src/nsh-patina/target/release/nsh" \
PATINA_MPV_LIB="$HOME/src/patina-iptv/target/mpv-runtime-linux/lib" \
python3 mixed/linux/package_check.py --profile release --screens \
  --binary target/mixed-desktop-screens-release/patina \
  --work-dir target/mixed-linux-screens-release-check --skip-launch
```

Screen verification compiles `mixed/Lab.tsx` and requires the builder's sibling
`artifact.json` containing `profile: release`, a nonzero Cargo optimization
level, disabled debug assertions, `entry: mixed/Lab.tsx`, and both `mixed-ui`
and `mixed-screens`, with `mixed-pilot` and `test-support` excluded. The
manifest binds the exact executable and compiled bundle through their SHA-256
digests. Each release invocation with `--work-dir` creates a fresh run
directory and reports `VERIFIED_PROFILE=release`, `VERIFIED_ENTRY=mixed/Lab.tsx`
and `ARCHIVE_PATH`. The archive is named
`Patina-mixed-screens-release-linux-x86_64.tar.gz`. The same pinned-runtime,
ELF, extraction and isolated startup checks apply. Omit `--skip-launch` to run
the isolated startup check. Interactive screen behavior, focus and accessibility
require their own runtime verification. `--profile release` requires an explicit
`--binary`.

Run negative-control unit tests:

```sh
python3 -m unittest mixed/linux/package_check_test.py mixed/linux/rollback_check_test.py
```

## Opt-in TSX -> Native Launch Smoke Check

```sh
NSH_CLI="$HOME/src/nsh-patina/target/release/nsh" \
PATINA_MPV_LIB="$HOME/src/patina-iptv/target/mpv-runtime-linux/lib" \
python3 mixed/linux/rollback_check.py --screens \
  --mixed-binary target/mixed-desktop-screens-release/patina \
  --native-binary <native-patina-binary>
```

Packages both binaries into separate relocatable tarballs, extracts both into
fresh roots, and launches Screens TSX first then native Rust second against one
shared disposable synthetic profile (admissible seeded `settings.json`, private
`Xvfb`, private `dbus-run-session`, disposable `gnome-keyring-daemon`). The
checker compiles `mixed/Lab.tsx`, verifies the release `artifact.json` metadata
and binary/bundle SHA-256 digests against a private snapshot, and verifies that
`--native-binary` embeds neither TSX variant (`tsx-root-mixed-ui-v1` nor
`tsx-root-mixed-screens-v1`). `--screens` is accepted for CLI compatibility.
This smoke check verifies only startup/store-open logs and post-launch artifact
presence.

**Not verified by this smoke check**: playlist import, forward or native
renderer settings edits, persisted settings readback, post-edit native restart,
or decrypted SQLite store/migration continuity. Passing `--smoke-report-out
<path>` writes a smoke-only JSON summary with `tested: false` and unverified
continuity flags that `mixed/rollout.py --rollback-evidence` rejects; this
script never emits positive rollout evidence.

## What it verifies

- **Packaging / installation**: Mirrors `tools/ci/package-linux.sh`'s
  `/opt/patina` + `/usr/bin/patina` + desktop entry + icon layout into a
  `.tar.gz` archive, validates the `.desktop` file (`desktop-file-validate`),
  extracts into a fresh directory, and verifies `libmpv.so.2` resolves to the
  packaged runtime (`opt/patina/lib/libmpv.so.2`), never `/usr/lib/libmpv.so.2`.
- **Launch**: Starts the extracted `usr/bin/patina` under a private `Xvfb`
  display, private `dbus-run-session`, disposable `gnome-keyring-daemon`, and
  disposable `HOME` (no personal desktop, no host keyring, no network).
- **Not covered here**: `fpm` (`deb`/`rpm`/`pacman`) and `linuxdeploy`
  AppImage bundling (require CI tools not installed globally), live assistive
  technology (AT-SPI/Orca), and real IME composition.

## Opt-in packaged Settings interaction (Linux)

Use a previously built Screens optimized release artifact and its existing
package archive. Keep the sibling builder manifest and bundle with the binary.
The checker copies and verifies the input bytes, requires the extracted binary
to match the builder exactly, and rechecks the pinned packaged mpv dependency.

```sh
python3 mixed/linux/interaction_check.py --screens \
  --binary target/mixed-desktop-screens-release/patina \
  --archive target/mixed-linux-screens-release-check/release-XXXX/Patina-mixed-screens-release-linux-x86_64.tar.gz
```

This local check requires bubblewrap with user/network/PID namespace support,
Xvfb, X11 and XTest libraries, system Python with PyGObject and AT-SPI 2, D-Bus,
gnome-keyring and Mesa's software EGL implementation. The AT-SPI launcher is
expected at `/usr/lib/at-spi-bus-launcher`. Unsupported or missing prerequisites
fail the check. It runs inside a private offline sandbox with a fresh profile,
private display and buses, and no access to the host's home or desktop sockets.
Only use locally built, trusted archives.

It imports one synthetic local playlist, restarts on the populated guide, and
uses accessible names plus XTest clicks to open Settings / Appearance / Video
showing through screens. It verifies the draft and Cancel leave 65% on disk,
Keep writes 70%, and a fresh app process opens the row and editor with 70%.
Successful output includes `PERSISTED_VALUE=70` and
`RESTART_EDITOR_VALUE=70`. It uses no Cargo build or live provider and produces
no rollout or rollback evidence. Temporary files are removed on exit.

Run the focused argument/artifact checks with
`python3 -m unittest mixed/linux/interaction_check_test.py`.

### Check saved preferences across two DEB packages

Use `ar` from binutils and the isolated desktop tools above. Supply an independently
verified SHA-256 digest for each complete package. These examples use the
[opt-in Screens candidate](https://github.com/teng-lin/patina-iptv/actions/runs/50960502307)
and the published native beta.5 and beta.7 packages.

```sh
# Screens beta.6 -> published native beta.5
python3 mixed/linux/interaction_check.py \
  --mixed-deb /path/to/Patina-0.2.5-beta.6-linux-x86_64.deb \
  --mixed-deb-sha256 a7bab6ff1c3b3bc3723509168416a598a7c51e5613a7144b33a85cc5c76a232b \
  --native-deb /path/to/Patina-0.2.5-beta.5-linux-x86_64.deb \
  --native-deb-sha256 498facd5d2e1bba9009858c60d6b6fe73ebc68e348e7494df5c8a43b2336d6c6

# Screens beta.6 -> published native beta.7
python3 mixed/linux/interaction_check.py \
  --mixed-deb /path/to/Patina-0.2.5-beta.6-linux-x86_64.deb \
  --mixed-deb-sha256 a7bab6ff1c3b3bc3723509168416a598a7c51e5613a7144b33a85cc5c76a232b \
  --native-deb /path/to/Patina-0.2.5-beta.7-linux-x86_64.deb \
  --native-deb-sha256 475f87db3dd9e8290d05013705572cb1e9751a38f60e8a9376f92f92e0b58b7a
```

The checker verifies each package before extracting it. It checks package
metadata, the updater stamp, renderer markers and the running executable.
It uses the original launchers with a shared synthetic home on a private
Xvfb display. No package is installed on the host.

In both runs, the Screens app saved 70% and reopened with that value. The
native app read 70%, saved 75% and reopened at 75%. All five launches per
pair exited cleanly. This covers the extracted payloads. Installer behavior,
physical input, and signed update discovery need separate checks.

### Edit and restart after reverting to native Settings

`--screens` is accepted for CLI compatibility (staged archives always verify
`mixed-screens`). Add `--rollback` to build the native release binary from this
checkout, package it with the same pinned mpv library, and exercise both
renderers in one private profile. This mode requires Cargo and the native build
inputs.

```sh
python3 mixed/linux/interaction_check.py --screens --rollback \
  --binary target/mixed-desktop-screens-release/patina \
  --archive "$ARCHIVE_PATH"
```

Each launch imports or finds the synthetic channel. The mixed build cancels
a draft, saves 70% transparency and reads it again after a restart. The
native build must open the same editor at 70%, save 75% and show 75% again
in a fresh process. Every Settings launch must retain the amber accent.
Each launch must match the verified executable and SHA-256 via
`/proc/<pid>/exe`. The native build uses a dedicated locked
`patina-rollback` directory under the Cargo target directory. The driver
checks the X window owner, requests a normal window close and checks the process status
and persisted values after shutdown. A forced stop only cleans up a failed
run. Look for `NATIVE_EDIT_VALUE=75`, `NATIVE_RESTART_EDITOR_VALUE=75` and
five successful `CLEAN_EXIT` lines in order.

The check uses private package layouts. It does not install over a user's
application or change the rollout recommendation. Verify the exact shipping
package and its rollback separately before switching a platform default.

## Checking an installer transition

Run the package manager in a disposable Ubuntu guest with the application
dependencies installed. Use the installed launcher at `/usr/bin/patina` for
each step. Keep the guest's home directory across the entire sequence.

1. Install the previous native DEB, upgrade to the Screens DEB, then upgrade
   to a newer native DEB. Downgrade through the same packages in reverse.
2. After each `dpkg -i`, check the installed version and status with
   `dpkg-query`, verify the package with `dpkg -V patina`, and compare the
   installed executable's SHA-256 to the payload of the expected DEB.
3. Check that `/opt/patina/patina-package` reads `deb`. The updater uses this
   value to choose the next package. A directory reused to build several
   formats cannot establish the installed format.
4. Launch each version and confirm it opens a window. Separately verify input
   and saved preferences across the transition before switching defaults.

The 2026-12-22 check used the published native beta.5 and beta.7 packages
around the [unsigned Screens beta.6 candidate](https://github.com/teng-lin/patina-iptv/actions/runs/50960502307).
Each of the five installs in an offline Ubuntu 24.04 container passed the
package checks and opened a 1280×720 window under Xvfb. The installed Screens
executable had SHA-256
`e70ade13acf31070f330f367fd2bbc625bfa59926a840772db9f03b9f2dc2cd2`.
This covers explicit package installation and launch. In-app update
discovery, signature validation, saved preferences across all five installs,
and physical display and input still require separate evidence.
