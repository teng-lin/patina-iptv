# Wave 38 Staged Rollout and Rollback Policy

> Conditional on Wave 37 (`mixed/retirement.py` and `mixed/retirement-inventory.json`).
> **Current status**: **No platform is switched.** All shipping defaults remain on the native Rust Settings renderer (`AppSource::Rust` + `crates/iptv-app/src/screens/settings_view/{view.rs,editors.rs}`).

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

Global deletion of `crates/iptv-app/src/screens/settings_view/{view.rs,editors.rs}` remains separately gated by `python3 mixed/retirement.py --require-ready` across **all** hosts (including `tizen-nsh-wasm-host`, `tui-host`, test harnesses, and tooling).

## Exact Revert Procedure

If a staged release switch on any platform shows a regression (input, IME, accessibility, persistence, VPN, or packaging):

1. **Revert the platform switch commit(s)** on the release/development branch (never delete or disable the Rust Settings renderer while any platform is in staged rollout):
   ```sh
   git revert --no-edit <switch-commit-sha>
   ```
2. **Verify build wiring returns to `AppSource::Rust`**:
   - Desktop (`linux` / `macos` / `windows`): ensure release packaging (`tools/package-macos.sh`, `tools/package-windows.ps1`, `.github/workflows/release.yml`, `.github/workflows/unsigned-candidate.yml`) builds **without** `--features mixed-ui` and **without** `PATINA_COMPILED_UI`.
   - Android (`android`): ensure shipping Android builds (`hosts/android/`, `.github/workflows/android.yml`) build **without** `PATINA_ANDROID_MIXED_UI=1` and launch the Rust root.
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

## Linux release-host qualification candidate (opt-in build)

The Linux release and reusable package checks select `PATINA_LINUX_RENDERER=rust`.
The manual Package checks workflow also defaults to Rust. Set its
`linux_screens` input to true to qualify the embedded host on Linux.
This does not publish or sign a release.
The actual installer script `tools/ci/package-linux.sh` also defaults to `rust`
when that variable is unset. NSH still produces the native runner and its package
metadata. The local qualification selector `mixed-screens` builds the production
`iptv-app` release executable with `mixed/Lab.tsx` embedded, validates its Cargo
metadata and exact payload, and substitutes it in the NSH-generated staging tree
before the real DEB, RPM, Arch and AppImage packaging steps. The packaged binary
uses the current package identity, asset directory, standalone limits and login
item options. No Settings-only pilot artifact is accepted for this build.

In an isolated Linux packaging checkout/environment with the release tooling,
pinned Rust/NSH and runtime prerequisites already installed, set `VERSION` as
for the ordinary release package, `NSH` to the pinned CLI, and a private absolute
`CARGO_TARGET_DIR`. Then run:

```sh
export PATINA_LINUX_RENDERER=mixed-screens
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
staging rejects an embedded profile or external UI bytecode. The build selector
is not a user setting or a runtime switch. The full isolated forward/reverse
persistence workflow described above remains mandatory; package extraction and
smoke checks alone do not establish rollback or release-host eligibility. The
retirement inventory and rollout policy remain unchanged by this candidate path.
