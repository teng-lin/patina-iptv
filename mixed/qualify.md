# Wave 40 Local Mixed Qualification Runner

`mixed/qualify.py` provides a single, lightweight, repeatable command to verify all existing platform script tests and inventory/rollout policy checks on a local candidate without device access and without replacing `mixed/run.sh`.

```sh
python3 mixed/qualify.py
python3 mixed/qualify.py --json
python3 mixed/qualify_test.py -v
```

## Design Principles

- **No second status registry**: Host release/pilot status and switch eligibility are read directly from `mixed/retirement-inventory.json` via `mixed/rollout.py` and `mixed/retirement.py`.
- **Fail closed on missing or silent tests**: Fails if any expected `*_test.py` script is missing, exits non-zero, executes `0` tests, or if a new `mixed/**/*_test.py` is added without being wired into `mixed/qualify.py`.
- **Does not replace `mixed/run.sh`**: Headless NSH/Cargo integration tests (`mixed/run.sh`, `mixed/check-bundles.sh`, `mixed/tablet-check.sh`, `mixed/remote-check.sh`) remain separate commands.

## Tested Local Fixtures vs. Unrun / Unsupported Actual Host Gates

Passing `python3 mixed/qualify.py` proves only that the portable unit fixtures, static contracts, and policy gates are intact. It **never** reports an unrun or unsupported actual host gate as passed:

| Platform | Tested Locally by `mixed/qualify.py` | Actual Host Gate Status (Not Run Here) |
|---|---|---|
| `linux` | `parity_test.py`, `retirement_test.py`, `rollout_test.py`, `build_desktop_test.py`, `linux/package_check_test.py`, `linux/rollback_check_test.py`, `parity.py`, `retirement.py`, `rollout.py` | `unrun` (release-signed package, physical IME, assistive technology, live VPN, and `mixed/run.sh` headless suite) |
| `macos` | `parity_test.py`, `retirement_test.py`, `rollout_test.py`, `build_desktop_test.py`, `macos/package_test.py`, `macos/package.py --help` | `unsupported-on-host` on non-macOS (`unrun` on macOS: signed/notarized `.app`, VoiceOver, IME, multi-window runtime) |
| `windows` | `parity_test.py`, `retirement_test.py`, `rollout_test.py`, `build_desktop_test.py`, `windows/preflight_test.py`, `windows/preflight.py contracts` | `unsupported-on-host` on non-Windows (`unrun` on Windows: native startup/WM_CLOSE, DLL load probe, Inno install/rollback, IME, Narrator/NVDA) |
| `android` | `retirement_test.py`, `rollout_test.py`, `android/build_android_test.py`, `android/build_host_apk_test.py`, `android/vpn_check_test.py`, `retirement.py`, `rollout.py` | `unsupported-on-host` (no device access: physical tablet APK launch, touch/IME/rotation runtime, shipping release packaging) |
| `ios` | `retirement_test.py`, `rollout_test.py`, `retirement.py`, `rollout.py` | `unsupported-on-host` (iOS/iPadOS TSX embedding unsupported; requires native Rust Settings renderer) |

Run `python3 mixed/ios/preflight_test.py` separately with a clean pinned NSH sibling and a populated Cargo cache. It checks the locked normal dependency graph for both device and simulator. The portable runner checks the iOS CLI only. A passing graph check leaves actual startup and device behavior unverified.


## Windows mixed-screens installer qualification

Dispatch **Windows package check** on the candidate revision with `ui_mode=mixed-screens` and
`repetitions=1` (up to 5). The existing Windows 2025 job has a two-hour limit and
a separate installer-screens cache. It fetches the checksum-pinned NSH CLI,
checks the locked Windows normal feature graph, builds the optimized desktop
screens executable, and passes that artifact to the real Inno staging recipe.
For a branch carrying this change while the default branch still exposes only
the repetitions input, use explicit CLI inputs and select the published branch
(or tag) that contains the new workflow version:

```sh
gh workflow run windows-package-check.yml --ref <candidate-branch> -f ui_mode=mixed-screens -f repetitions=1
```

The workflow must already exist on the default branch, as it does here. Check
that the selected run's commit matches the candidate and its build step logs
`Windows installer renderer: mixed-screens`. An interactive default-branch
form may omit the new input. If dispatch is rejected, no Windows proof has
been collected.

The installer is isolated under `target/windows-screens-qualification/installer`.
The default `native` mode and the release selection remain unchanged.

The stage evidence includes the builder manifest, positive preflight, and
native-inspection negative control. The installed smoke compares the executable
hash to the manifest, verifies the existing DLL, icon, package, close and uninstall
contracts and waits for startup phases in a fresh synthetic profile. Collect
the `windows-screens-stage-*` and `windows-close-evidence-*` artifacts.
The negative control rejects the mixed executable under native inspection;
an actual native rollback/upgrade installation, interactive screen behavior,
physical IME, Narrator/NVDA, signing and publishing require separate evidence.
The opt-in workflow does not change retirement eligibility.
