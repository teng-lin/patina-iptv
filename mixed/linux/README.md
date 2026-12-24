# Verify a Linux Screens package

Linux packages use embedded Screens by default. These checks stage and
launch a local build of `mixed/Lab.tsx` without changing shipping artifacts.
For a rollback build, set `PATINA_LINUX_RENDERER=previous-tsx` for both
`tools/ci/package-linux.sh` and `tools/ci/check-linux-packages.sh`.
See [package bundle selection](../README.md#select-a-package-bundle).

## Usage

```sh
NSH_CLI="$HOME/src/nsh-patina/target/release/nsh" \
PATINA_MPV_LIB="$HOME/src/patina-iptv/target/mpv-runtime-linux/lib" \
python3 mixed/linux/package_check.py --binary target/mixed-desktop-screens/patina
```

## Opt-in screen release artifact

Build the desktop Screens release artifact with the desktop builder:

```sh
python3 mixed/build_desktop.py --profile release
```

Verify that release artifact explicitly:

```sh
NSH_CLI="$HOME/src/nsh-patina/target/release/nsh" \
PATINA_MPV_LIB="$HOME/src/patina-iptv/target/mpv-runtime-linux/lib" \
python3 mixed/linux/package_check.py --profile release \
  --binary target/mixed-desktop-screens-release/patina \
  --work-dir target/mixed-linux-screens-release-check --skip-launch
```

Screen verification compiles `mixed/Lab.tsx` and requires the builder's sibling
`artifact.json` containing `profile: release`, a nonzero Cargo optimization
level, disabled debug assertions, `entry: mixed/Lab.tsx`, and
`mixed-screens`, with `mixed-pilot` and `test-support` excluded. The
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

## Launch the current and previous TSX bundles

Keep the current release binary with its `artifact.json` and `bundle.js`.
Set `PREVIOUS_BINARY` to the separate Linux executable from the rollback
build. It must embed the verified previous JavaScript and exclude the
current bundle. Identical bundles cannot demonstrate rollback.

```sh
NSH_CLI="$HOME/src/nsh-patina/target/release/nsh" \
PATINA_MPV_LIB="$HOME/src/patina-iptv/target/mpv-runtime-linux/lib" \
python3 mixed/linux/rollback_check.py \
  --mixed-binary target/mixed-desktop-screens-release/patina \
  --previous-binary "$PREVIOUS_BINARY"
```

The checker verifies the current build against `mixed/Lab.tsx` and its
release manifest, then checks the rollback executable against the Linux
pin. It packages and extracts the two binaries separately and launches
them in order against one disposable synthetic profile. Check
`PREVIOUS_BUNDLE_SHA256` and `PHASE2_PREVIOUS_TSX_LOG` for the second run.

This smoke check covers startup, store opening and artifact presence.
The optional `--smoke-report-out` report leaves `tested` and continuity
flags false. Playlist import, Settings edits, readback after restart and
store migration need separate evidence.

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
python3 mixed/linux/interaction_check.py \
  --binary target/mixed-desktop-screens-release/patina \
  --archive target/mixed-linux-screens-release-check/release-XXXX/Patina-mixed-screens-release-linux-x86_64.tar.gz
```

This local check requires bubblewrap with user/network/PID namespace support,
Xvfb, X11 and XTest libraries, system Python with PyGObject and AT-SPI 2, D-Bus,
gnome-keyring and Mesa's software EGL implementation. The AT-SPI launcher is
expected in `/usr/lib` or `/usr/libexec`. Unsupported or missing prerequisites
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

Use `ar` from binutils and the isolated desktop tools above. Choose a
current Screens DEB and a `previous-tsx` DEB with distinct embedded bundles.
Each must include `patina-renderer.json` identifying the mode, executable
and bundle digest. Supply the local paths and independently verified SHA-256
digests of both packages.

```sh
python3 mixed/linux/interaction_check.py \
  --mixed-deb "$SCREENS_DEB" --mixed-deb-sha256 "$SCREENS_SHA256" \
  --previous-deb "$PREVIOUS_DEB" --previous-deb-sha256 "$PREVIOUS_SHA256"
```

The checker verifies each package before extracting it. It checks package
metadata, the updater stamp, renderer markers and the running executable.
It uses the original launchers with a shared synthetic home on a private
Xvfb display. No package is installed on the host.

Check that the previous bundle reads the value the current bundle saved,
then retains its own change after restart. The current bundle must then read
that change and save another. Physical input and signed update discovery
need separate checks.

#### Install both packages in a container

The command above runs extracted files. To let `dpkg` switch the packages,
build the runtime image once and add `--install-image`. This needs Docker
and works on hosts without the isolated desktop tools.

```sh
docker build -t patina-rollback-check - < mixed/linux/Dockerfile.rollback
python3 mixed/linux/interaction_check.py --install-image patina-rollback-check \
  --mixed-deb "$SCREENS_DEB" --mixed-deb-sha256 "$SCREENS_SHA256" \
  --previous-deb "$PREVIOUS_DEB" --previous-deb-sha256 "$PREVIOUS_SHA256"
```

If your user ID is not 1000, pass `--build-arg UID=$(id -u)` to the build.
The container has no network and is removed on exit. The image holds the
dependencies the package declares, so a missing declaration fails the
installation. Each switch runs `dpkg --install`, `dpkg --verify` and a check
of the installed executable. After each launch the driver decrypts the closed
catalog and requires the same migrations, playlist and channel as before.
The `INSTALLED` and `STORE` lines record these checks. This is a headless
run of unsigned packages. It is not `mixed/rollout.py` rollback evidence.

### Edit and restart with the previous bundle

For a staged archive, add `--rollback` to build a second `mixed-screens`
release executable with the pinned Linux JavaScript. This requires Cargo,
the release build inputs and the same pinned mpv library. Both this route
and the DEB check verify the rollback bundle against the Linux pin.

```sh
python3 mixed/linux/interaction_check.py --rollback \
  --binary target/mixed-desktop-screens-release/patina \
  --archive "$ARCHIVE_PATH"
```

The current build cancels a draft, saves 70% transparency and reads it
again after restart. The previous bundle must open the same editor at 70%,
save 75% and show 75% again in a fresh process. The current build then
recovers: it opens at 75%, saves 80% and shows 80% after another restart.
Each Settings launch must retain the amber accent. Check
`PREVIOUS_BUNDLE_SHA256`, `PREVIOUS_EDIT_VALUE=75`,
`PREVIOUS_RESTART_EDITOR_VALUE=75`, `RECOVERED_EDIT_VALUE=80`,
`RECOVERED_RESTART_EDITOR_VALUE=80` and seven successful `CLEAN_EXIT` lines
in order.

The driver checks the window owner and running executable against the
verified binary via `/proc/<pid>/exe`. It requests a normal window close
and checks process status and persisted values after shutdown. A forced
stop only cleans up a failed run.

The check uses private package layouts. It does not install over a user's
application or change the rollout recommendation. Verify the exact shipping
package and its rollback separately before switching a platform default.

## Checking an installer transition

Run the package manager in a disposable Ubuntu guest with the application
dependencies installed. Use the installed launcher at `/usr/bin/patina` for
each step. Keep the guest's home directory across the entire sequence.

1. Start with an older DEB, upgrade to the current Screens candidate, then
   install a higher-version DEB built with `previous-tsx`. Downgrade through
   the same packages in reverse.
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
