# TSX builds

See [signed UI updates](ui-updates.md) for opt-in next-launch delivery and bundled guides.

For local desktop customization, start with the [first plugin](../docs/plugin-development.md)
or the [SDK reference](../tools/screen-sdk/README.md). Sports layouts use a
[separate launcher](#try-a-sports-layout-on-linux).

## Select a package bundle

Package builds default to `mixed-screens`, which builds the current TSX.
For rollback, rebuild the same host with the independently pinned
`previous-tsx` bundle. Set the matching variable before packaging and keep
it set through verification.

| Target | Rollback selection |
| --- | --- |
| Linux | `PATINA_LINUX_RENDERER=previous-tsx` |
| macOS | `PATINA_MACOS_RENDERER=previous-tsx` |
| Windows | `PATINA_WINDOWS_RENDERER=previous-tsx` |
| Android | `PATINA_ANDROID_RENDERER=previous-tsx` |
| iOS device | `PATINA_IOS_RENDERER=previous-tsx` |

The [restore helper](../tools/ci/verified_ui.py) checks the manifest pin,
NSH revision and payload digests. Desktop uses JavaScript. Android and iOS
also require the matching bytecode. If verification fails, stop and check
the snapshot and `nsh.rev`. There is no automatic switch to Rust. To return
to current Screens, unset the variable and rebuild.

For a [desktop preview](../docs/development.md#see-a-view-change), select
the bundle with `--renderer`. Plain Cargo builds keep their Rust interfaces.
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

| Host | Screens build |
| --- | --- |
| Linux, macOS, Windows | `python3 mixed/build_desktop.py` |
| Android ARM64, Linux build host | `python3 mixed/android/build_android.py` |
| iOS simulator, Apple Silicon Mac | `python3 mixed/ios/build_ios.py --nsh "$NSH_CLI"` |

Use `python` on Windows if that is how Python 3 is installed. On Linux and
macOS, `./mixed/build-desktop.sh` wraps the desktop Python builder.

- **Desktop** uses [`Lab.tsx`](Lab.tsx) with `mixed-screens` (sharing
  [`Settings.tsx`](Settings.tsx) for Settings pages and editors), with peer
  coverage defined by each slot. The builder type-checks and embeds the JS in
  the executable. Outputs
  are under `target/mixed-desktop-screens`; use `--release` for optimized
  outputs in `target/mixed-desktop-screens-release`. Keep the executable,
  `bundle.js` and `artifact.json` together for package checks. On Linux,
  `python3 mixed/preview-linux.py` launches the debug Screens build with the
  pinned mpv runtime, a private session bus and a disposable profile. Use
  generated playlists.
- **Android** uses the [Screens](android/screens/nsh.json) manifest and bridge
  with a pilot application ID. The checker uses the Linux x86-64 NDK
  toolchain to check the generated ARM64 runner and writes verified JS and
  bytecode. Building a debug host APK is a separate step using a generic NSH
  APK as input to [`build_host_apk.py`](android/build_host_apk.py).
  The stock Android host builds embedded Screens by default using
  `tools/sync-host.sh` and the checked-in Android Screens runner lock.
  For rollback, export `PATINA_ANDROID_RENDERER=previous-tsx` before
  host sync, `tools/ci/notices.sh --android` and Gradle. Use the same
  renderer for every ABI. The pilot application ID stays separate.
- **iOS** builds a separate arm64 simulator runner using the shared mobile
  Screens entry. Use
  `--bundle-only` for JS and bytecode verification without a native build. See
  the [simulator setup](ios/README.md) for MPVKit and the disposable simulator
  profile.

## UI scope and ownership

Every Screens bundle links [Default](../tools/screen-sdk/examples/default/Plugin.tsx)
through [Presentation.ts](Presentation.ts) before the first draw. The
[SDK sync tool](../tools/screen-sdk/default_ui.py) generates the local
module and checks its components against the public SDK. Keep the separate
`Plugin.tsx` split point for trusted local packages. Gallery guides can
replace individual surfaces and return to the same Default instance.

Every desktop and Android Screens bundle, including releases, contains the
reviewed [Cinema and UHF guides](guides/README.md). **Settings → General → Layout**
switches between them and Built-in, by touch, keyboard or remote. The
startup presentation stays Default. A guide's code runs only once it is
chosen or restored. If it cannot load or draw, Built-in stays. A guide that
twice starts without drawing is paused until the viewer chooses it again.
On macOS, `python3 mixed/macos/guide_check.py <Patina.app> <new log dir>`
checks a locally built release package this way in a disposable profile.

Shared [`Settings.tsx`](Settings.tsx) renders the general Settings pages and
editors inside the Screens hosts. Rust keeps validation, persistence, window
and session lifetimes, and native device dialogs. TSX renders localized
projections and sends typed actions. Rust checks the owning surface, mount,
revision and current target before dispatching them.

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
The `mixed-pilot` headless Lab harness can exercise deliberate omissions with
the regular registry.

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
and runs the native control, the desktop `Lab.tsx` entry and both mobile
wrappers with synthetic data. The argument is the number of desktop comparison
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

## Try a Sports layout on Linux

Matchday is built in. To try a separate Sports layout, use a debug desktop
build with one replaceable chunk. Follow the build setup above, including
the pinned NSH CLI and the mpv runtime. From the repository root, with a
reviewed [patina-plugins](https://github.com/teng-lin/patina-plugins)
checkout next to this repository, run

```sh
./mixed/run.sh --split-desktop
PATINA_COMPILED_UI="$PWD/target/mixed/split-desktop/bundle.js" \
  cargo build --locked -p iptv-app --features mixed-screens --bin iptv-app
python3 ../patina-plugins/tools/gallery.py fetch ./layouts
python3 tools/sports-layouts/launch.py --app "${CARGO_TARGET_DIR:-target}/debug/iptv-app" \
  --catalog ../patina-plugins/catalog/index.json --packages ./layouts \
  --choice ./sports-choice.txt --trust-local-code
```

Use a writable location for the choice file. Choose a layout under
Settings → Sports, quit, and rerun the launcher with the same paths.
Without the trust flag only Classic and embedded Matchday are available.
A missing or rejected selection opens Classic and preserves the saved key.
Remove the choice file to return to the first-launch default.

**Only run code and catalogs you trust.** The launcher checks each package
against the supplied catalog and snapshots the selected bytes for this run.
Those checks cannot establish who wrote the catalog. The chunk runs inside
the app's JS engine and has no independent security boundary. This path is
for local development. Release builds omit the external chunk loader.

Run the launcher tests with
`python3 -B -m unittest discover -s tools/sports-layouts -v`.
