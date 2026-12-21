# Opt-in Linux Packaging Check (Mixed Settings Pilot)

Local-only verification for staging, archiving, extracting, and launching the
opt-in embedded Settings Linux binary (`target/mixed-desktop/patina`) without
modifying `tools/ci/package-linux.sh` or default shipping packages.

## Usage

```sh
NSH_CLI="$HOME/src/nsh-patina/target/release/nsh" \
PATINA_MPV_LIB="$HOME/src/patina-iptv/target/mpv-runtime-linux/lib" \
python3 mixed/linux/package_check.py --binary target/mixed-desktop/patina
```

Run negative-control unit tests:

```sh
python3 -m unittest mixed/linux/package_check_test.py mixed/linux/rollback_check_test.py
```

## Opt-in TSX -> Native Launch Smoke Check

```sh
NSH_CLI="$HOME/src/nsh-patina/target/release/nsh" \
PATINA_MPV_LIB="$HOME/src/patina-iptv/target/mpv-runtime-linux/lib" \
python3 mixed/linux/rollback_check.py \
  --mixed-binary target/mixed-desktop/patina \
  --native-binary target/debug/iptv-app
```

Packages both binaries into separate relocatable tarballs, extracts both into
fresh roots, and launches TSX first then native Rust second against one shared
disposable synthetic profile (admissible seeded `settings.json`, private `Xvfb`,
private `dbus-run-session`, disposable `gnome-keyring-daemon`). It checks only
startup/store-open logs and post-launch artifact presence.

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
