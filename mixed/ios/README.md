# iOS device packages

The stock device build embeds the current MobileScreens bundle by default.
For rollback, export `PATINA_IOS_RENDERER=previous-tsx` before running
`tools/ci/prepare-ios.sh`. Keep that selection for verification of the
device app containing the pinned JavaScript and bytecode.
The simulator pilot below remains separate from device qualification.

# MobileScreens on the iOS simulator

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

The simulator pilot uses the shared `MobileScreens.tsx` entry and the strict
Screens registry, like the embedded device build. It includes the library,
editors, playback controls and Settings on surface 0. Native capability checks
govern feature availability, and sensitive inputs retain their native bodies.
The simulator uses the compiled bytecode as an app resource. Device packaging
embeds it in the release runner. Package checks alone cannot establish touch
behavior, persistence or device compatibility.

Set `PATINA_IOS_RENDERER=previous-tsx` to package the pinned rollback bundle
with the same runner and identity. The builder restores the archived pair
without compiling it and rejects a package that differs from the pin.
`nsh/patina-renderer.json` in the app records the renderer and both digests.

Use `--bundle-only` to compile and verify TSX without MPVKit, Xcode or a
native build. Run `python3 mixed/ios/preflight.py` for the offline simulator
feature check, or add `--target aarch64-apple-ios` for the device graph.

Run `python3 mixed/ios/build_ios_test.py` for the portable artifact checks.
The separate `python3 mixed/ios/preflight_test.py` suite requires the pinned
offline dependency graph.
