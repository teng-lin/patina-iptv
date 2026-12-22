# Opt-in TSX builds

Patina’s normal desktop packages and shipping Android and iOS apps use the
Rust root. The Tizen NSH host also uses a Rust root, and the terminal app keeps
its own Rust interface. The [retirement inventory](retirement-inventory.json)
tracks the native Settings consumers and the evidence required to remove them.

## Build paths

Run from the repository root with the normal [development setup](../CONTRIBUTING.md#set-up)
and a clean sibling `nsh-patina` checkout at [`nsh.rev`](../nsh.rev). Set
`NSH_CLI` if the matching executable lives outside
`../nsh-patina/target/release/`. For the iOS command below, set `NSH_CLI` to
that executable and pass it through `--nsh`.

| Host | Settings-only | Screens |
| --- | --- | --- |
| Linux, macOS, Windows | `python3 mixed/build_desktop.py` | `python3 mixed/build_desktop.py --screens` |
| Android ARM64, Linux build host | `python3 mixed/android/build_android.py` | `python3 mixed/android/build_android.py --screens` |
| iOS simulator, Apple Silicon Mac | `python3 mixed/ios/build_ios.py --nsh "$NSH_CLI"` | Add `--screens` to the iOS command. |

Use `python` on Windows if that is how Python 3 is installed. On Linux and
macOS, `./mixed/build-desktop.sh` wraps the desktop Python builder.

- **Desktop** uses [`App.tsx`](App.tsx) with `mixed-ui` for Settings on all
  four surfaces. [`Lab.tsx`](Lab.tsx) uses `mixed-screens` for additional
  panels, with peer coverage defined by each slot. The builder type-checks
  and embeds the JS in the executable. Outputs are under
  `target/mixed-desktop` or `target/mixed-desktop-screens`. Use `--release`
  for optimized outputs in the corresponding `-release` directory. Keep
  the executable, `bundle.js` and `artifact.json` together for package
  checks. On Linux, `python3 mixed/preview-linux.py` launches the debug
  Settings-only build with the pinned mpv runtime, a private session bus and
  a disposable profile. Use generated playlists.
- **Android** uses separate manifests and bridges for
  [Settings-only](android/nsh.json) and [Screens](android/screens/nsh.json),
  with a pilot application ID. The checker uses the Linux x86-64 NDK
  toolchain to check the generated ARM64 runner and writes verified JS and
  bytecode. Building a debug host APK is a separate step using a generic NSH
  APK as input to [`build_host_apk.py`](android/build_host_apk.py).
- **iOS** builds a separate arm64 simulator runner. It uses the mobile
  Settings entry by default and the shared mobile Screens entry with
  `--screens`. Use `--bundle-only` for JS and bytecode verification without
  a native build. See the [simulator setup](ios/README.md) for MPVKit and
  the disposable simulator profile.

## UI scope and ownership

Settings-only replaces the general Settings pages and editors. Rust keeps
validation, persistence, window and session lifetimes, and native device
dialogs. TSX renders localized projections and sends typed actions. Rust
checks the owning surface, mount, revision and current target before
dispatching them.

Both mobile Screens wrappers use [`MobileScreens.tsx`](MobileScreens.tsx)
on surface 0. The shared entry covers Settings, Search and Recordings chrome,
Sports and Agenda controls, navigation and Guide chrome, library and editor
actions, and playback controls. Android additionally supplies the primary
Updates panel and the Android TV Back exit hint. The host still decides when
exit, updates, display changes and other platform features are available.
Those two slots are Android-only on mobile. Mobile uses the native Guide
and Channel List directly and has no desktop peers.

Rust keeps the player surface, Play Bar volume, the Guide grid and timeline
ticks, virtualized content lists, sensitive PIN and credential entry, QR
and pairing flows, and nearby device selection. AirPlay and choosers with
more than 64 rows use the native chooser. TSX can render chrome around
these native controls.

## Startup gate and native fallback

Embedded desktop Screens, the iOS Screens runner and the Android Screens
bridge select the strict `MixedRoot`. At mount it checks the
[nine shared typed bindings](../crates/iptv-app/screens_renderers.rs):
Backup, Guide Inspect, Missing Favorites, Guide Repair, both Playlists
renderers, Wizard, Player Status and Startup Recovery. A missing binding
produces an alert and a log naming the prop before normal app and library
initialization. This checks initial binding presence. Verifying rendered
content, later prop changes and platform features still requires runtime tests.

Settings-only and the permissive headless Lab use the regular registry.
Supported native fallbacks still apply after startup. For example, losing
either Playlists renderer after mount returns the whole overlay to Rust.
A window without an Updates slot uses the native panel when updates are
available. Keep the native Settings renderer for the Rust products. Embedded desktop and
Android builds compile out the general native Settings view and editors,
while native device dialogs remain available.

## Developer checks

From the same checkout, run the headless suite before bundle mutations:

```sh
./mixed/run.sh 1
./mixed/check-bundles.sh
```

`run.sh` builds the `mixed-pilot` fixtures, checks generated declarations,
and runs the native control, both desktop entries and both mobile wrappers
with synthetic data. The argument is the number of desktop comparison
rounds. The scripts share `target/mixed/build.jsonl` and the compiled bundles.
On Linux, set `PATINA_MPV_LIB` if the pinned mpv runtime lives outside
`target/mpv-runtime-linux/lib`. After an intentional bridge API change,
`PATINA_WRITE_TYPES=1 ./mixed/run.sh 1` regenerates `native.d.ts`.

`check-bundles.sh` exercises omissions, startup rejection and stale commands.
Use `./mixed/tablet-check.sh` for synthetic tablet rotation, draft and
keyboard behavior and `./mixed/remote-check.sh` for TV focus and Back.
`python3 mixed/check-features.py` checks the locked desktop feature graphs.
`python3 mixed/test-embedded-ui.py` checks desktop staging with the pinned CLI.
See [local qualification](qualify.md) for portable checks and host evidence.
