# Screens package defaults and rollback

Linux, macOS, Windows, Android and iOS packages select the embedded Screens renderer by default. The selection
happens at build time. Plain Linux `cargo run` still starts the native app.
An embedded default does not certify a release or permit deletion of fallback code.
The rollout checker reports `hold-release` for an embedded target with missing
evidence and `hold-rust-default` for a target still configured to use Rust.

## Default presentation in embedded builds

The [Default example](../tools/screen-sdk/examples/default/README.md) uses the
same public TSX components as the built-in presentation. In production
`patina_embedded_ui` builds, Rust omits duplicate presentation code for the
missing-favorites banner, player status and information, recording and VOD
controls, Guide inspection and repair, backup review and playlist controls.
Shared lists, editors, video and command validation still run in the host.
Required bindings are checked at startup. If a required renderer disappears
later, its open surface shows the existing unavailable message.

Plain Rust hosts, optional pilots and test builds keep their rollback paths.
Linux file-key recovery requires native controls even in an embedded build.
Check Settings retirement separately before removing the remaining sources.

## Single Source of Truth

Platform rollout eligibility is evaluated directly from `mixed/retirement-inventory.json` via `mixed/rollout.py` (which delegates inventory integrity verification to `mixed/retirement.py`). Do **not** maintain a second status registry.

```sh
python3 mixed/rollout.py
python3 mixed/rollout.py --platform linux --json
python3 mixed/rollout.py --platform linux --rollback-evidence <rollback.json> --require-eligible
```

## Pilot vs. Release Host Distinction

Every platform tracks its **shipping release host** separately from any **opt-in pilot build**:

| Platform | Group | Shipping Release Host (`retirement-inventory.json`) | Opt-in Pilot Build |
|---|---|---|---|
| `linux` | desktop | `linux-default-binary` | `linux-embedded-pilot` |
| `macos` | desktop | `macos-package` | `macos-embedded-pilot` |
| `windows` | desktop | `windows-package` | `windows-embedded-pilot` |
| `android` | mobile | `android-host` | `android-tablet-pilot` |
| `ios` | mobile | `ios-host` | none |

A passing pilot build (`tsx-debug-only`, `tsx-headless-only`, or `tsx-unverified`) **never** qualifies its platform's shipping release host for a default switch.

## Per-Platform Eligibility Gate (Fail-Closed)

Unrelated platforms do **not** block a single host's staged rollout recommendation. Evaluating `--platform <name>` checks only that platform's entries and fails closed unless **all** of the following hold:

1. **Inventory integrity**: `mixed/retirement.py` passes with zero errors (markers, entry paths, and evidence files exist).
2. **Release-host evidence**: The platform's `platform-release` entry records:
   - `settings_renderer == "tsx-embedded"`
   - `compile_status == "tsx-verified"`
   - `artifact_status == "tsx-release-verified"` (release-packaged artifact verified, not debug-only)
   - `runtime_status == "tsx-device-verified"` (physical/target-host runtime verified, not headless-only)
   - `retirement_ready == true`, non-empty existing `evidence_paths`, and empty `blocking_evidence`.
3. **Intact rollback target**: `rust_renderer_files` (`view.rs`, `editors.rs`) and `rust_renderer_exports` (`pub(crate) use view::layer;`, `settings_view::layer(`) remain present in the repository so reverting to the native Rust Settings renderer is guaranteed to compile.
4. **Tested rollback evidence**: `--rollback-evidence <path>` supplies a JSON record for the exact target platform with:
   - `platform == "<name>"`
   - `tested == true`
   - `reverted_to_rust_renderer == true`
   - `isolated_package_fallback_verified == true`
   - non-empty `evidence_paths` that exist on disk.

Global deletion of `crates/iptv-app/src/screens/settings_view/{view.rs,editors.rs}` remains separately gated by `python3 mixed/retirement.py --require-ready` across **all** hosts (including test harnesses, and tooling).

## Exact Revert Procedure

If a staged release switch on any platform shows a regression (input, IME, accessibility, persistence, VPN, or packaging):

1. **Revert the platform switch commit(s)** on the release/development branch (never delete or disable the Rust Settings renderer while any platform is in staged rollout):
   ```sh
   git revert --no-edit <switch-commit-sha>
   ```
2. **Verify build wiring returns to `AppSource::Rust`**:
   - Desktop: set `PATINA_LINUX_RENDERER=rust`, `PATINA_MACOS_RENDERER=rust` or `PATINA_WINDOWS_RENDERER=rust` on the matching host for packaging and verification.
   - Android (`android`): set `PATINA_ANDROID_RENDERER=rust` for host sync, notices and Gradle. Rebuild every ABI with the same selection and verify native startup.
   - iOS (`ios`): set `PATINA_IOS_RENDERER=rust` before preparing the unsigned app and use the same selection for verification.
3. **Verify inventory and native renderer integrity**:
   ```sh
   python3 mixed/retirement.py
   python3 mixed/rollout.py --platform <name>
   ```
   Confirm `rust_renderer_files` and `rust_renderer_exports` are intact and `mixed/retirement.py` reports zero errors.

## Isolated Package Fallback Checks (Required Before Any Switch)

Before recommending a staged switch on a platform, run and record an isolated rollback test using **synthetic data only** (no user profiles, real credentials, or live provider URLs):

1. **Isolated profile setup**: Create a fresh disposable data directory/home (`HOME` / `XDG_DATA_HOME` / `XDG_CONFIG_HOME` on Linux/macOS, temp profile dir on Windows, or disposable test application ID on Android).
2. **Forward check (candidate package)**: Launch the candidate release package in the isolated profile, import a synthetic playlist, open Settings, modify and save a persistent setting (e.g. `appearance.accent` and `appearance.ui_transparency`), and close cleanly.
3. **Rollback check (reverted Rust package against the same isolated profile)**:
   - Install/launch the reverted native Rust package pointing at that **same** disposable profile.
   - Verify startup succeeds cleanly with zero migration or deserialization errors.
   - Open Settings and verify the previously saved settings (`appearance.accent`, `appearance.ui_transparency`) read back accurately on the native Rust renderer.
   - Change a setting on the native Rust renderer, restart the reverted package, and verify persistence in `settings.json`.
4. **Discard the disposable profile** and record the command log / verification artifact path in the platform's rollback evidence JSON passed to `python3 mixed/rollout.py --platform <name> --rollback-evidence <path> --require-eligible`.

> **Launch smoke checks are not rollback evidence**: Two-phase launch smoke scripts (such as `mixed/linux/rollback_check.py`) that only start and terminate both binaries without driving playlist import, forward/native settings edits, persisted readback, and post-edit restart must **never** emit positive rollback evidence (`tested: true` / `reverted_to_rust_renderer: true` / `isolated_package_fallback_verified: true`) or cite source script paths as run evidence. Keep unexecuted checks explicitly unverified until the full steps above are run and recorded.

## Linux package selection

The unsigned candidate workflow, the reusable package checks and the local
package scripts select `mixed-screens` by default. For a native rollback,
clear the manual Package checks workflow's `linux_screens` checkbox or set
`PATINA_LINUX_RENDERER=rust` for both local scripts. Empty and unknown values
are errors. The manual check does not publish a release.

NSH produces the native runner and package metadata. The builder creates the
`iptv-app` release executable with `mixed/Lab.tsx` embedded, validates its Cargo
metadata and exact payload, and substitutes it in the NSH-generated staging tree
before the real DEB, RPM, Arch and AppImage packaging steps. The packaged binary
uses the current package identity, asset directory, standalone limits and login
item options. Only the full Screens bundle (`mixed/Lab.tsx`) is accepted for this build.

In an isolated Linux packaging checkout/environment with the release tooling,
pinned Rust/NSH and runtime prerequisites already installed, set `VERSION` as
for the ordinary release package, `NSH` to the pinned CLI, and a private absolute
`CARGO_TARGET_DIR`. Then run:

```sh
unset PATINA_LINUX_RENDERER
bash tools/ci/package-linux.sh
# Run in an ephemeral Ubuntu runner/container: installs the generated DEB.
bash tools/ci/check-linux-packages.sh
```

The candidate uses the same package ID and version mapping as the native build,
so qualify only in an isolated profile and package environment. Copy the candidate
packages and `target/linux/release-host/artifact.json` and `bundle.js` to an
independent evidence directory before rebuilding another renderer in the same
checkout. The package marker and exact embedded payload are checked in staging,
then each extracted package and the installed DEB must match the corresponding
staged executable after RPATH changes. The DEB check requests reinstall so a
same-version native rollback replaces the candidate rather than keeping it. Notices and the dependency audit include
the additional production `mixed-screens` feature graph.

To produce the native rollback packages, unset `PATINA_COMPILED_UI`,
`PATINA_LINUX_RELEASE_HOST` and `PATINA_ANDROID_MIXED_UI`, set
`PATINA_LINUX_RENDERER=rust`, and rerun the same package and check scripts. Native
staging rejects an embedded profile or external UI bytecode. Run the isolated forward and reverse
persistence checks above before release. Extraction and startup alone cannot
establish that a native build can read data saved by the TSX build.
