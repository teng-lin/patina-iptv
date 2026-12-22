# Patina desktop TSX

The desktop entry in `App.tsx` replaces the general Settings renderer on all four window surfaces. Other screens use their native implementations. The separate `Lab.tsx` entry mounts additional screen controls alongside native views. Normal Cargo launches and release packages still use the Rust root.

## Choosing a desktop build

| Command | Entry and feature | Scope |
| --- | --- | --- |
| `./mixed/build-desktop.sh` | `App.tsx` with `mixed-ui` | Settings only |
| `./mixed/build-desktop.sh --screens` | `Lab.tsx` with `mixed-screens` | Settings, Search and Recordings controls on four surfaces, plus Sports, Updates and library controls |
| `./mixed/run.sh 1` | Both entries with `mixed-pilot` | Headless tests and generated type checks with fixture support |

Use `--release` with either desktop build command for the optimized profile.
The screen builder writes to `target/mixed-desktop-screens` or
`target/mixed-desktop-screens-release`. Each desktop entry has a distinct
marker checked before Cargo embeds the bundle. Package checks verify the
profile and the hashes of the staged files. Keep the matching manifest and
bundle beside the executable.

Rust still owns the Search input and results, recording jobs and deletion
confirmation, video playback, the Guide grid and the virtualized channel list.
An action captured before a panel closes or its target changes must be
rejected. Tests exercise window reuse, covered controls and a second copy of
a Save command arriving after a conflict with another window.

Run `python3 mixed/check-features.py` with the locked offline dependencies
available. Run `python3 mixed/test-check-features.py` and
`python3 mixed/test-embedded-ui.py` for graph and bundle regression cases.
The latter uses the pinned NSH CLI. Run `./mixed/check-bundles.sh` after
the headless suite for deliberate bundle substitutions.

## Waves 33–35 · Platform coverage and retirement

Run `python3 mixed/retirement.py` to check the host inventory and list remaining blockers. Use `--require-ready` before deleting either native Settings renderer file. It currently exits with an error by design. The inventory checks source markers and recorded evidence. Reviewers still need to verify the actual release packages and device results when changing a status.

Run `./mixed/tablet-check.sh` to exercise rotation, draft retention, keyboard attachment and stale actions. Run `./mixed/remote-check.sh` to compare native and TSX focus, scrolling, selection and Back behavior. Both use synthetic input and broken bundles to check that regressions are detected. Neither requires a connected device.

The opt-in Android tablet entry uses a single surface and the shared TSX Settings editor. With the Android SDK, pinned NDK and Rust ARM64 target installed, run `python3 mixed/android/build_android.py` and `python3 mixed/android/build_android_test.py`. These verify the generated runner and renderer dependencies. For the opt-in ARM64 debug host, use the generic NSH APK as input to the Gradle build. The host launches TvActivity for storage, media and credential integration. Enable VPN in both phases to include the Settings VPN tab and stage its runtime libraries.

```sh
PATINA_ANDROID_MIXED_UI=1 PATINA_VPN=1 nsh package mixed/android/App.tsx --target android --abi arm64-v8a -o target/mixed-input
PATINA_VPN=1 python3 mixed/android/build_host_apk.py --apk target/mixed-input/Patina.apk --abi arm64-v8a --out target/Patina-mixed-debug.apk
```

Omit both PATINA_VPN assignments for the standard pilot. The pilot uses a separate application ID. Verify touch, keyboard and persistence on the tablet and focus and Back on TV for each candidate.

The opt-in mobile multi-screen entry uses `mixed/MobileScreens.tsx` from
the Android and iOS wrappers on primary surface 0. Alongside Search, Settings,
Recordings, and Sports including Agenda controls, it renders the navigation rail, menus and program
description, Guide details, ruler label and empty state, missing-favorites
banner, Favorites and Organization controls, ordinary chooser rows,
non-sensitive Device Sync status, and playback controls (Play Bar, Player Info
actions, Multiview menu, Game Check, notices, picture-mode prompts, VOD browse and detail
controls, and Cast/Parental chrome around native PIN entry). The native player,
Guide grid and timeline ticks, media controls requiring native views, capability
checks, and editor lists still own their interactions.

The Android and iOS hosts handle exit when in-app Back is exhausted. The
Yes/No Leave chooser is registered by the Tizen host. Desktop peer windows and
quit dialogs are outside the mobile entry. AirPlay and choosers longer than 64
rows use the native chooser, and Device Sync retains native scanning, QR and
pairing screens, and nearby device selection.

Android selects the isolated `mixed-screens` bridge (without `mixed-pilot` or
`test-support`) through `mixed/android/screens/nsh.json`:

```sh
python3 mixed/android/build_android.py --screens
```

Keep `python3 mixed/android/build_android.py` (without `--screens`) for the Settings-only `mixed-ui` Android build (`mixed/android/App.tsx`).

The pinned Tizen runner constructs a Rust root and has no JavaScript host. Compiling the Rust bridge for WebAssembly only verifies the transport. The opt-in macOS packaging smoke test in `mixed/macos/package.py` bundles runtime libraries. Distribution signing and interactive checks remain separate.

## Waves 29–31 · Replacement gate

Build from a clean sibling NSH checkout matching `nsh.rev`. Set `NSH_CLI` to its matching executable if it lives outside the default path. The build performs a type check, embeds the bundle, verifies Cargo dependencies, and checks the copied executable contains the requested bytes before replacing the previous local executable. It never runs the application.

| Host | Command | Scope |
|---|---|---|
| Linux | `./mixed/build-desktop.sh` | Local preview with the pinned mpv runtime |
| macOS | `python3 mixed/build_desktop.py` | Apple Silicon build and headless workflows verified, distribution pending |
| Windows | `python mixed/build_desktop.py` | Requires the Windows SDK and MSVC build tools, unqualified |

The builder selects the host desktop launcher. Use a dedicated Cargo target directory if running concurrent builds. The application still needs its runtime libraries. No installer, updater or signing configuration changes are included.

### Ownership and verification

- `screens/settings_view/model/contract.rs` projects Settings state. `SettingsBridge` scopes input to a surface, mount and revision. Hardware OK asks the mounted editor to submit its draft. Enter and IME submissions skip pointer notification. The application still owns validation and persistence.
- Leaving a page invalidates pending VPN prompts even if the viewer returns before the reply. The ownership contract in `contracts/ownership/src/SettingsEditorVpn.antt` models stale commands and delayed replies. Rust tests and the broken bundles check the corresponding entry points.
- `python3 mixed/parity.py` verifies the source inventory of 12 pages, 10 form and dialog entries and four slots. `parity-matrix.json` records the workflows and coverage gaps. The inventory cannot establish runtime parity on its own.
- For a longer run, use `PATINA_SETTINGS_STRESS=1 ./mixed/run.sh 2`. One app process opens and closes Settings 100 times. Each opening cancels one edit, checks the previous selection, saves a different accent and waits for the persisted value. The numeric argument selects comparison rounds independently.
- Run `./mixed/check-bundles.sh` after the suite. Its negative controls must fail for the expected reason, including both hardware confirmation tests with the submit handler disconnected.

The embedded desktop excludes `view.rs` and `editors.rs`. Keep them while Android, Tizen and the default packages depend on the Rust root. QR scanning and phone handoff still use the device dialogs. Hardware assistive technology, physical IME composition and live network services require separate validation. A compile check of a native host provides no TSX runtime evidence.

## Desktop preview on Linux

Use the pinned sibling NSH checkout, its release CLI, the normal Patina desktop build dependencies, Python 3, D-Bus, gdbus and gnome-keyring. Set the player runtime directory if it lives outside this worktree.

```sh
export PATINA_MPV_LIB="$HOME/src/patina-iptv/target/mpv-runtime-linux/lib"
./mixed/build-desktop.sh
./mixed/preview-linux.py
```

The preview command verifies the pinned player runtime and starts a private session bus, disposable Secret Service and temporary home. Use generated playlists only. The profile and all changes are discarded on exit. Launch through the preview script. Starting the executable directly would use the normal desktop profile and library search path. This preview uses your display and the app's normal network stack.

The build script type-checks the TSX and embeds its generated JavaScript in `target/mixed-desktop/patina`. Rerun the build script after changes. The JS file is unnecessary at runtime. The executable still needs the Linux desktop libraries and pinned mpv. The default build uses the debug profile. Run `./mixed/build-desktop.sh --release` for an optimized pilot in `target/mixed-desktop-release/patina`. Each output directory includes an `artifact.json` with the Cargo profile and executable and bundle hashes. Neither build changes the shipping installer or updater. The script builds with `mixed-ui` and verifies that the selected artifact excludes `test-support`. The explicit Linux build supplies `PATINA_COMPILED_UI` and sets `patina_embedded_ui` for both the library and the binary. Run the desktop build separately from Cargo test builds sharing its target directory. The script checks the compiler inputs and rejects a copied executable missing the requested bundle. The headless feature `mixed-pilot` adds the declaration generator and test fixtures.

## Headless checks

Use the normal Patina development setup, with the pinned sibling nsh-patina checkout and its release nsh CLI. On Linux provide the pinned Patina mpv library directory if it lives outside this worktree.

```sh
export PATINA_MPV_LIB="$HOME/src/patina-iptv/target/mpv-runtime-linux/lib"
./mixed/run.sh 6
./mixed/check-bundles.sh
cargo test --locked -p iptv-app --features mixed-pilot --test app -- architecture::
```

The script rebuilds the TSX bundle, finds the test executable from Cargo and alternates which mode runs first. Each sample gets a fresh isolated home and a generated 40-channel catalog. Raw logs go under target/pilot-results. Both modes link the same debug binary, use a controlled clock and omit the minimize harness. The control enters the Rust App directly. Mixed mode loads JS source from disk and registers the UI set. The desktop and lab suites have separate workflow lists. Playback observations come from the headless host.

## Waves 26–28 · Earlier desktop scope

The embedded Linux build uses TSX for Settings pages and general editors on all four window surfaces. Rust still owns policy, validation, persistence, window lifetimes, the Guide grid, Channel List and native dialogs including QR and phone setup. The desktop build checks that Rust compiled the device dialogs and omitted the general Settings renderer and editors. The native control and release builds still use those files.

- Each Settings slot is required by the desktop TSX type. A surface can be reused by a new session. Rust validates commands against the current mount and revision, and the VPN picker checks the opening and flow again when the delayed reply arrives. Returning from a native phone dialog creates a fresh binding.
- Text and VPN link drafts belong to their mounted inputs. Submitting sends the complete draft. Focused Enter and Done are the intended text submission paths. Hardware OK after focus leaves the input still needs coverage because Rust may have an older value.
- Run `./mixed/run.sh 2` for 18 shared scenarios, 32 mixed scenarios including those shared cases, and two alternating comparison rounds. Run `./mixed/check-bundles.sh` for omitted slots, stale commands, broken focus and reveal behavior, and missing playlist right-click. VPN import and phone handoff tests use synthetic fixtures. Physical IMEs, assistive technology and live VPN connections remain unverified.

The Settings source inventory increased from 20 store/root references at Wave 25 to 26. Filtering the new inventory to files in the embedded compiler inputs leaves 15. This file-level filter cannot measure runtime dependencies or prove a reduction in cycles. The pilot still pays maintenance costs for two renderers.

## Wave 20

The Rust and TSX Settings screens share a mounted Model for page and row reads, refresh, close, tab changes and row activation. The store retains policy. Native editor rendering still uses the existing editor methods. The model currently depends on NSH reactive primitives and lives inside the app.

The main window and first peer each have a TSX slot. Additional peers, missing Settings slots, phone setup and QR scanning use Rust. A surface number alone cannot identify an opening. The session gets a unique mount identifier. Each projection has a revision and Rust retains the actions referenced by the numbered controls. Its equality includes the private playlist incarnation, even when displayed text stays identical. The transport rejects callbacks for inactive owners, other sessions, stale revisions and unknown actions.

- The registry generates native.d.ts. After deliberate API changes, run `PATINA_WRITE_TYPES=1 ./mixed/run.sh 1` and review the generated diff. Normal runs compare it byte for byte and run the NSH type checker.
- check-bundles.sh changes layout, disconnects the main switch, removes the peer slot and injects stale actions into the real two-window workflow. Only the disconnected switch should fail, at the disk assertion. Run `cargo test --locked -p iptv-app --features mixed-pilot --lib stores::settings_screen` for the replaced-playlist case and native Settings tests.
- The architecture test checks Rust tokens in the mixed transport. The Rust shell supplies native rendering functions for the Channel List and Guide grid. The Settings transport imports the model. This check cannot prove the absence of indirect dependencies or validate TypeScript behavior.
- The pilot removes five Settings type references from the bridge and adds six in the model and projection. Net growth is one tracked reference. There is no demonstrated reduction in total structural coupling.

## Wave 21

The main and first peer Settings slots use shared TSX page and editor layouts. Rust provides localized labels, choices and enabled state. VPN linking and the blocked banner use the same command registry. Pairing by phone and QR scanning stay native. Rust owns validation, persistence, window creation and playback.

The two-window workflow checks independent navigation and saved preferences. A separate workflow edits transparency, changes another setting from a peer, and checks the committed value on disk. This covers a numeric draft. Free-text IME interaction, VPN pointer routing and accessibility with real assistive technology still need device testing.

## Library controls in the desktop Screens build

The `Lab.tsx` entry mounts each panel in its owning window. A missing slot uses the native view. Secondary windows retain native controls for features that currently provide only a primary slot.

| Screen | TSX controls | Windows |
| --- | --- | --- |
| Setup | Welcome and playlist type selection | Primary |
| Backup | Restore review and actions | Primary |
| Playlists | Header and action sheets | Primary |
| Guide Inspect | Status, summary and navigation | All four |
| Guide Sources | Header, actions and confirmation sheets | All four |
| Guide Repair | Preview and verification summaries, repair actions | Primary |

Rust keeps the virtualized lists, credential fields, authorization and worker lifecycle. A panel can send an action only for its active projection. Covering a panel or replacing its underlying data must invalidate actions that no longer apply. For example, a repair preview can become stale even when its visible summary still looks the same.

## Wave 22 baseline

All four features share a Rust session implementation. The feature model supplies a projection and resolves allowed actions. Rust checks the live window, mount and current revision before dispatch. Late cleanup can clear only its own binding. Work already started by a command still needs the feature's own completion and cancellation checks.

| Surface | TSX pilot | Rust responsibility |
|---|---|---|
| Settings | Pages, rows, editors and selected VPN controls | Validation, drafts, persistence and native fallbacks |
| Search | Main window Clear button | Query replacement, cancellation, history and results |
| Recordings | Main and first peer header, actions and delete confirmation | Native list, job identity, background updates and deletion |
| Sports | Main hub groups, events and score control | Score privacy, selection and navigation |

The runner checks generated types and focused workflows before the two repeated desktop scenarios. For model and lifecycle coverage also run `cargo test --locked -p iptv-app --features mixed-pilot --lib`. The model tests cover stale actions after a job change, delete confirmation and a late window cleanup. The app test caught an additional problem when Back left recording actions visible. The projection now issues row actions only while the native action menu is open.

### Decision

Keep the pilot opt-in. It demonstrates reuse of window lifetimes and typed commands across screens. Compared with 8030341d4, the checked-in inventory gains 15 store/root references and five screen references while both renderers coexist. These are source references, not a count of cycles. There is no evidence yet of a net structural reduction.

Three alternating rounds on Linux produced 12 successful isolated samples. Median peak RSS rose from 199.86 to 206.83 MiB in the Channel List scenario and from 208.60 to 213.99 MiB in Settings. Median time to a visible switch was 152.82 ms in Rust and 142.75 ms in mixed mode with overlapping ranges. These small debug samples cannot predict device performance.

## Wave 23

### Appearance

A color picker must distinguish the saved color from the option under keyboard focus. The original bundle dropped swatches and the focus index. The new projection carries both, along with the live panel colors, accent, text scale and input hint. The two-window test moves focus without selecting, dismisses via the backdrop, reopens, saves Amber, checks a 15% increase in rendered title size and inspects the Black panel background in both open windows. A separate test exercises a numeric draft across a peer save.

### Renderer removal experiment

Appearance is a group of sections in the Settings catalog. All pages share the Rust row list and editors. No Rust rendering function belongs exclusively to Appearance.

In a disposable copy at d0c837369, we removed the native screen body and its header, page list, row list, row rendering and footer. We also removed the editors module and put a failure at the native screen entry. The resulting 2,200 deleted lines include tests, other pages and VPN editors. This is an experiment to identify callers, not a measure of savings from migrating Appearance.

| Configuration | Observation |
|---|---|
| Main and peer TSX slots present | Appearance, draft persistence and independent preferences all passed |
| Peer slot omitted | Opening Settings required the removed renderer |
| Rust control with no JS bundle | Opening Settings required the removed renderer |

The retained branch keeps the shared native renderer. Additional windows, phone pairing, QR scanning and standalone native builds still use it. The Wave 23 build had no packaged launcher. A future retirement decision needs coverage of every supported window and the remaining native-only editors plus device, remote and accessibility validation.

### Native surfaces and coupling

The Guide grid and Channel List stay in Rust. The main TSX root supplies placement slots. Rust creates each native surface using its own window state. If either slot is absent at mount, the shell renders the native surface directly. The slot content uses a different reactive owner, so providing the factory solely in the window's parent context failed. Each primary host registers a factory and checks its identity during cleanup. Other windows render their surfaces directly.

The Guide test navigates with keys, scrolls, opens a context menu, tunes, and checks the player identity and open count. The alternate bundle omits both slots to exercise fallback. The transport guard now covers all mixed modules with no store exception. Against 042dc6961 this removes one tracked store reference and one screen reference, both for Channel List. Settings removed zero references. Neither inventory measures runtime dependencies or establishes a reduction in cycles.

### Validation and decision

The runner executes ten mixed workflows and then alternates two desktop scenarios in both modes. Four existing Appearance scenarios passed unchanged against the TSX root, including checks for actual program widths, the current-time marker, switching guide layouts with the same player, and keeping channel focus while hiding categories. Seven focused cases also passed in three rounds with three test threads. These short runs do not establish stability under sustained load.

Three rounds of the final Linux debug build gave the following medians.

| Measurement | Rust | Mixed |
|---|---:|---:|
| Settings open, ms | 128.28 | 125.91 |
| Settings peak RSS, MiB | 208.25 | 213.62 |
| Channel List open, ms | 42.87 | 44.47 |
| Channel List peak RSS, MiB | 200.13 | 206.50 |

Timing ranges overlap. Relative to Wave 22, the combined Appearance and native-surface changes added a net 74 Rust source lines and six handwritten TypeScript lines, plus 11 generated declaration lines. These counts exclude test files, scripts and inventories. The strongest benefit is a clearer rendering boundary. A page-by-page rollout still carries the maintenance cost of two renderers. Use the entire Settings surface as the unit for deciding when the native renderer can be retired.

## Wave 24

The embedded Linux build ran under private Xvfb and Sway displays. In a disposable profile it imported 24 synthetic channels from a loopback M3U, opened the native Guide and changed the accent to Amber in TSX Settings. A second process in that same test profile reopened the saved selection. This restart check used a single disposable profile for both processes. Two separate invocations of the preview script intentionally start fresh.

The original TSX ref callback could ask to reveal a row before layout. Saving an accent produced two such warnings under Sway. The updated code waits for layout and drops the reference after scrolling. The desktop test checks that keyboard navigation leaves the last choice fully visible. The bundle checks deliberately remove the reveal call and require that assertion to fail. Recordings also reuses the native action, status and error translations.

The renderer remains opt-in. Desktop validation covers the selected interactions with generated data. It does not cover physical devices, live playback, complete Settings parity, native-only editors or a packaged release.

## Wave 25

The desktop pilot can navigate all 12 Settings pages when the host offers them. One desktop test scopes each tab and its selected state to the TSX root. It uses a disposable test VPN host with no profile, opens link entry and cancels without importing or connecting. The usual host may hide VPN. The same test changes search history under Other and checks the saved setting on disk.

| Pages | Additional evidence |
|---|---|
| General, Appearance | Main and peer preferences, persisted values, keyboard focus, choice and number editors |
| Playlists, TV guide data | Generated playlists, shared guide sources, wizard cancellation and protected mutations |
| Playback, Keyboard or Remote, Advanced | Play bar customization, keyboard attachment, remote keys and replay step sizes |
| Parental control | Setup, PIN change and protected operations with the native PIN pad |
| Sports | Settings toggles and rail changes with the native hub in the alternate bundle |
| About | Browser failure and manual update behavior |

At Wave 25 the suite ran 17 shared scenarios with the Rust root and then as part of 28 mixed scenarios, followed by two desktop comparisons. These counts include native work behind TSX actions. A mixed root alone cannot establish which controls rendered. The explicit TSX selectors and the mutations in `./mixed/check-bundles.sh` provide additional evidence.

The tab list stays mounted across revisions. Each tab uses the page key for identity and resolves its current action on press. Inserting Keyboard can renumber actions. Using the action number as a key loses the screen reader's place on Parental control. The negative control reproduces this in the headless accessibility tree. Rows still capture the revision that rendered them.

Keep the native fallbacks. The partial TSX Sports hub fails the full fixture-status scenario after the Settings switch succeeds. The alternate bundle removes only the hub slot to exercise that workflow. Native overlays, QR and phone setup, actual VPN connections, physical assistive technology and every combination of offers remain outside this parity check.

## Foundation observations

The component accepting NSH slots must also place them. Nesting the Rust App component under MixedRoot delivered both props and projected 18 Settings rows, yet neither slot rendered. Sharing the Rust app_content body between the two roots fixed both cases. Rust owns real window creation and the existing player tree. The native list test requires a native host ancestor, scrolls through new rows, opens row and group menus and verifies stable player identity and open count.

## Original foundation measurements before Wave 20

All 24 isolated runs passed. Medians over six rounds for each scenario and mode, in wall-clock milliseconds except peak process RSS. The two Guide measurements are from separate scenarios. They start before engine configuration and end when the first channel appears. Settings includes navigation through the rail to a visible switch. List and wheel end at observable content changes. RSS comes from Linux wait4 for the test process including the isolated child high-water mark.

| Measurement | Rust | Mixed |
|---|---:|---:|
| Guide in list scenario | 248.51 | 250.91 |
| Open Channel List | 50.16 | 52.78 |
| Wheel to changed rows | 12.50 | 12.95 |
| List scenario peak MiB | 196.66 | 203.46 |
| Guide in Settings scenario | 249.00 | 256.26 |
| Open Settings | 153.51 | 148.84 |
| Settings scenario peak MiB | 205.18 | 211.18 |

Peak RSS increased consistently by 6–7 MiB. Timing ranges overlap. The sample cannot establish a speedup or quantify production rendering, GPU work, input-to-display latency, release build size or television performance. The CLI reported 4–13 ms to rebuild this small TSX bundle, excluding startup and test execution. One incremental rebuild of the Rust test binary took 33 seconds. Developer iteration is the strongest reason to continue this experiment.
