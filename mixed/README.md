# TSX builds

Linux, macOS, Windows, Android and iOS release packages use embedded Screens by default. On Linux build and verify
with `PATINA_LINUX_RENDERER=rust` for a [native rollback](rollout.md#linux-package-selection).
On macOS set `PATINA_MACOS_RENDERER=rust` for both packaging and verification.
On Windows set `PATINA_WINDOWS_RENDERER=rust` for the installer and its verification to use Rust.
Plain Cargo builds keep their Rust interfaces.
The [retirement inventory](retirement-inventory.json)
tracks the native Settings consumers and the evidence required to remove them.
For input ownership, stale commands and adding a second window, see
[Composing Rust and TSX views](../docs/architecture.md#composing-rust-and-tsx-views).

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

- **Desktop** uses [`App.tsx`](App.tsx) with `mixed-ui` for Settings on primary
  and peer surfaces. [`Lab.tsx`](Lab.tsx) uses `mixed-screens` for additional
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
  The stock Android host builds embedded Screens by default using
  `tools/sync-host.sh` and the checked-in Android Screens runner lock.
  To rebuild with native Rust views, export `PATINA_ANDROID_RENDERER=rust`
  before host sync, `tools/ci/notices.sh --android` and Gradle. Use the same
  renderer for every ABI. The pilot application ID stays separate.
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
on surface 0. They supply Settings, Search, navigation and Guide chrome,
library and editor actions, Recordings actions and delete confirmation,
and the Sports hub and Agenda. Shared playback chrome includes Player
Status, Player Info header and details, VOD browse navigation and empty
states, and VOD details.
The Channel List and swipe preview share a TSX caption. Rust selects and
filters the program text before either preview receives it. Play Bar
metadata updates independently of the action row, so a title change keeps
the current buttons usable. Compact Sports keeps its native header.

The Sports schedule and Recordings library use their existing callbacks.
Bundles that implement the next-game and empty states set
`supportsSportsSchedule`. Bundles that render the playback banner and
retired schedules set `supportsRecordingSections`. Older bundles without
these capabilities retain native views. The schedule grid and recording
list stay native in both cases.

Desktop adds separate PiP window controls and wide Sports preview and rail
renderers. Mobile uses the native Guide and Channel List directly and has no
desktop peers.

The [Android wrapper](android/Screens.tsx) adds the primary Updates panel and
the Android TV exit hint where the host allows them. When double Back is
enabled on Android TV, the first Back on the rail shows the exit hint and
requests an announcement of the localized “Press Back again to exit”
prompt. The second Back within the allowed interval goes to the host. The [iOS wrapper](ios/Screens.tsx) uses the shared
entry without those Android slots. Host capabilities govern features such
as display changes and updates. The opt-in iOS build is an arm64 simulator
runner.

Rust keeps the player surface, Play Bar volume, Guide grid and timeline
ticks, virtualized content lists, sensitive PIN and credential entry, QR
and pairing flows, and nearby device selection. AirPlay and choosers with
more than 64 rows use the native chooser. Rust also owns recording deletion
and the VOD catalog behind the TSX controls.

## Screens startup and package checks

The embedded desktop Screens app, iOS Screens runner and Android Screens
bridge select the strict [`MixedRoot`](../crates/iptv-app/src/shell/mixed.rs).
At mount it checks `renderSettings` and the
[shared Screens renderers](../crates/iptv-app/screens_renderers.rs) before
normal app and library initialization. If a binding is missing, the main
window presents a localized rebuild or reinstall message with accessibility
role `Alert`. The message lists the missing props, and the startup log names
them too. This checks the initial bindings. Mounted workflows exercise the
resulting controls and their behavior when props change.

Desktop Screens [staging](../crates/iptv-app/desktop_bundle.rs) and
[package verification](desktop_artifact.py) check the shared renderer
bindings and marker literals, plus the desktop-only PiP controls and wide
Sports preview and rail. The [mobile artifact checks](mobile_library.py)
use the shared package requirements and enforce the mobile wrapper limits.
At startup, strict desktop Screens also requires `renderPipControls` and
`supportsPipSoundBadge` set to true. The wide Sports bindings remain
desktop package checks. All strict Screens hosts require both title and
action renderers for each of Guide assignment and Channel picker.
Settings-only uses the regular registry and its own entry. A permissive
headless Lab run can exercise deliberate omissions with that registry.

The [build script](../crates/iptv-app/build.rs) selects embedded UI for
packaged desktop, Android and release iOS device builds with the matching
bundle inputs. Test support and iOS simulators retain native paths.
Embedded builds omit the native general Settings view and editors.
Embedded Screens also omits duplicate picker chrome and embedded desktop
Screens omits native PiP controls. Rust still owns device dialogs, picker
data and selection, and the video surface. An unavailable Settings
renderer gets an accessible alert.

Fallback is specific to each view. Losing either Playlists renderer after
mount returns the whole overlay to Rust. VOD browse and detail, Recordings
confirmation, Player Info and wide Sports chrome have native alternatives.
Updates uses the native panel when the host offers updates and the window
has no Updates slot.

The [Linux Settings smoke](../tools/ci/mixed-settings-smoke.py) runs
the application harness with a TSX bundle, verifies that unexpected native
rendering fails the check, and exercises deliberate fallback with a
stripped bundle. A passing native test alone cannot establish TSX coverage.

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

`check-bundles.sh` exercises startup rejection on the desktop and both
mobile wrappers, optional desktop slots, native fallback and stale commands.
Use `./mixed/tablet-check.sh` for synthetic tablet rotation, draft and
keyboard behavior and `./mixed/remote-check.sh` for TV focus and Back.
`python3 mixed/check-features.py` checks the locked desktop feature graphs.
`python3 mixed/test-embedded-ui.py` checks desktop staging with the pinned CLI.
See [local qualification](qualify.md) for portable checks and host evidence.
