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
controls, Guide inspection and repair, backup review, playlist controls and the
Add playlist wizard's Welcome and Source type pages. The wizard's form, progress
and result pages keep their Rust copies because `renderSetupSteps` is optional.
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
3. The previous TSX bundle passes the manifest, NSH revision and payload checks for the platform.
4. The rollback record identifies the exact bundle, successful package test and same-profile restart. Supply the record with `--rollback-evidence`.

## Build the previous UI

Use the same host revision and package identity for both builds. Set the matching variable for every build, verification and signing step. The default is `mixed-screens`. Use `previous-tsx` to embed the archived UI. A failed restore stops the build.

| Platform | Variable | Payload |
|---|---|---|
| Linux | `PATINA_LINUX_RENDERER` | Desktop JavaScript |
| macOS | `PATINA_MACOS_RENDERER` | Desktop JavaScript |
| Windows | `PATINA_WINDOWS_RENDERER` | Desktop JavaScript |
| Android | `PATINA_ANDROID_RENDERER` | Android bytecode for every ABI |
| iOS | `PATINA_IOS_RENDERER` | iOS bytecode with matching JavaScript evidence |

For example, on an isolated Linux packaging runner with the normal release prerequisites, first build and check the current packages. Save the artifacts, including the release-host evidence, outside the build directory. Then repeat in a clean stage.

```sh
export PATINA_LINUX_RENDERER=previous-tsx
bash tools/ci/package-linux.sh
bash tools/ci/check-linux-packages.sh
```

The package checks install software. Use disposable runners. For a manual Linux package check, clear `linux_screens`. Select `previous_tsx` for a fresh manual build. This disables reuse of current candidates and cannot be combined with a tag promotion or validation run ID. A rehearsal cannot establish production signing or device readiness.

## Maintain the snapshot

The [manifest](../tools/ci/previous-tsx/manifest.json) records the source revision, NSH revision and uncompressed digests. The project pins the manifest digest in [verified_ui.py](../tools/ci/verified_ui.py). The current pin is the last `develop/0.3.0` revision before the Default views were added, so it contains none of them. Restore into an empty stage to inspect the exact bytes offline.

```sh
python3 tools/ci/verified_ui.py restore linux target/rollback/linux/bundle.js
python3 tools/ci/verified_ui.py restore ios target/rollback/ios/bundle.js
```

Mobile restores also write the original sibling `bundle.nshc`. Never compile the archived JavaScript again. When rotating the pin, build from a previously verified revision with the matching NSH toolchain. Use the desktop Lab entry, Android Screens entry and staged iOS release builder. Verify the outputs against the current host, including bridge contracts, before compressing each file with XZ. Review the source revision, all five payload hashes and the new manifest pin together. Repeat qualification after any pin or runtime change.

## Qualify both packages

1. Use a disposable profile and synthetic playlist. Install the current package, import the playlist, change an appearance setting and restart. Confirm the saved value in Settings.
2. Install the previous UI package over the same profile. Confirm the playlist, settings, encrypted store and migration state. Change the setting again, restart and verify the new value. Check keyboard, remote, touch, accessibility and VPN behavior where supported.
3. Record package identities, payload hashes, executable hashes, input steps and results. Keep run logs separate from source code. A launch smoke test alone cannot establish persistence.
4. Supply a JSON object with `platform`, `renderer` set to `previous-tsx`, `js_sha256` and, on mobile, `nshc_sha256`. Include repository-relative run files in `evidence_paths`. Set `tested`, `same_profile_restart_verified` and `isolated_package_fallback_verified` to true only after the corresponding checks pass.
5. Run the platform eligibility gate above. Check `python3 mixed/retirement.py --require-ready` separately before deleting native Settings code. Plain developer builds and direct test fixtures still exercise it.

### Check local macOS packages

Build each renderer with `tools/package-macos.sh` and `tools/ci/package-macos.sh`
from the same revision. Keep each DMG and its `target/package/release-host`
directory. Then run the check in a logged-in session. The screen may be locked.

```sh
python3 mixed/macos/rollback_check.py \
  --current-dmg "$CURRENT/Patina.dmg" --current-evidence "$CURRENT/release-host" \
  --previous-dmg "$PREVIOUS/Patina.dmg" --previous-evidence "$PREVIOUS/release-host" \
  --output target/macos-rollback
```

It verifies both embedded bundles, imports a synthetic playlist, edits and
restarts the current UI, installs the previous UI over the same profile, edits
and restarts it, then recovers to the current UI. The home, preferences and
keychain are disposable. Both ad hoc packages may read the preset synthetic key,
so the run cannot show keychain access across signed updates. Its report always
fails the rollout gate.
