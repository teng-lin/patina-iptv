# iOS device packages

The stock device build embeds MobileScreens. To roll back to native views,
export `PATINA_IOS_RENDERER=rust` before running `tools/ci/prepare-ios.sh`.
The simulator pilot below remains separate from device qualification.

# TSX pilots on the iOS simulator

This opt-in builder targets Apple Silicon Macs with Xcode, the arm64 iOS
simulator SDK, the pinned Rust toolchain and the NSH sibling at `nsh.rev`.
Install the `aarch64-apple-ios-sim` target and populate the Cargo cache first.
Run from the repository root.

```sh
bash tools/fetch-mpvkit.sh
python3 mixed/ios/build_ios.py --nsh ../nsh-patina/target/release/nsh
```

The command prints a verified app path under `target/mixed-ios/`. It checks
the native Cargo dev profile, linked simulator platform, bytecode, signature and Keychain
entitlement. The runner uses the normal Patina bundle identifier and native
credential broker. **Use a disposable simulator** to keep the pilot separate
from existing Patina data. The builder never installs or launches the app.

The default pilot reuses the mobile Settings entry. Pass `--screens` to
build the shared `MobileScreens.tsx` entry for the library, editors, playback
controls, and Settings on surface 0. Movies and Shows use the shared browse
heading and empty-state renderer. The iPad Sports hub uses the shared Agenda
controls in portrait when Sports is enabled. Both modes register the existing
Rust UI and player components. Native capability checks govern playback and
warning availability, and sensitive inputs retain their native bodies. The
shipping app stays on its existing startup path. Package
checks alone cannot establish touch behavior, persistence or device compatibility.

Use `--bundle-only` with either mode to compile and verify TSX without MPVKit,
Xcode or a native build. For an offline graph check, use
`python3 mixed/ios/preflight.py --features mixed-ui,nsh-platform-ios/js` for
Settings and `python3 mixed/ios/preflight.py --screens` for MobileScreens.

Run `python3 mixed/ios/build_ios_test.py` for the portable artifact checks.
The separate `python3 mixed/ios/preflight_test.py` suite requires the pinned
offline dependency graph.
