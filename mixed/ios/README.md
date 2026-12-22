# TSX Settings on the iOS simulator

This opt-in builder targets Apple Silicon Macs with Xcode, the arm64 iOS
simulator SDK, the pinned Rust toolchain and the NSH sibling at `nsh.rev`.
Install the `aarch64-apple-ios-sim` target and populate the Cargo cache first.
Run from the repository root.

```sh
bash tools/fetch-mpvkit.sh
python3 mixed/ios/build_ios.py --nsh ../nsh-patina/target/release/nsh
```

The command prints a verified app path under `target/mixed-ios/`. It checks
the linked simulator platform, Settings bytecode, signature and Keychain
entitlement. The runner uses the normal Patina bundle identifier and native
credential broker. **Use a disposable simulator** to keep the pilot separate
from existing Patina data. The builder never installs or launches the app.

The pilot reuses the mobile Settings entry and registers the Rust UI and
player components. The shipping app stays on its existing startup path.
Package checks alone cannot establish touch behavior, persistence or device
compatibility.

Run `python3 mixed/ios/build_ios_test.py` for the portable artifact checks.
The separate `python3 mixed/ios/preflight_test.py` suite requires the pinned
offline dependency graph.
