# Local mixed qualification

From the repository root, run the portable qualification suite and its runner
tests:

```sh
python3 mixed/qualify.py
python3 mixed/qualify.py --json
python3 mixed/qualify_test.py -v
```

The runner executes the registered Python fixture suites and live parity,
retirement, rollout and Windows contract checks. It also checks the iOS
preflight and macOS package command syntax. Missing, failing, empty or
unlisted suites fail qualification. Host recommendations and retirement
eligibility come from the [inventory](retirement-inventory.json) through
[retirement](retirement.py) and [rollout](rollout.py). Use
`python3 mixed/retirement.py --require-ready` as the deletion gate for the
native Settings renderer.

## Evidence by check

| Check | Evidence |
| --- | --- |
| `mixed/qualify.py` | Portable fixtures, source contracts and rollout policy. Host gates report `unrun` or `unsupported-on-host`. |
| [Headless workflows](README.md#developer-checks) | Mounted Rust and TSX controls and synthetic input. The bundle checks exercise the shared startup rejection, the `mixed-pilot` Lab harness with its regular registry, and desktop-only fallback cases. |
| [Host build paths](README.md#build-paths) | Runner and payload evidence for the selected entry. Desktop packaging also guards PiP and wide Sports chrome. Mobile packaging uses the shared renderer checks and wrapper-specific exclusions. |
| Physical and release checks | Install and launch the actual package, then verify screen-reader announcements, keyboard and IME, touch or remote input, rotation, persistence, and applicable live services such as VPN. Use signing and upgrade or rollback evidence for release qualification. |

The startup screen exposes an accessibility `Alert`. The headless
startup probe checks the rebuild message, missing names and early stop.
Android TV’s exit hint requests an announcement through the native
accessibility API. Verify spoken output, physical focus behavior and
assistive technology interaction on the intended host.

The runner’s iOS `unsupported-on-host` row is a limit of that qualifier.
The [iOS simulator builder](ios/README.md) and `--bundle-only` verify
simulator and bundle artifacts. Use `python3 mixed/ios/preflight.py --screens`
and `python3 mixed/ios/preflight_test.py` for locked dependency graph checks.
The Android bundle and generated ARM64 runner checks give build evidence.
Physical Android tablet and TV runs, and signed iOS/iPadOS device runs,
are separate gates.

Use the [Linux package and rollback checks](linux/README.md),
[macOS packager](macos/package.py) and [Windows preflight](windows/preflight.py)
for package evidence. The [rollout guide](rollout.md) describes the evidence
needed to change a release default.

## Windows Screens installer check

The [Windows package check workflow](../.github/workflows/windows-package-check.yml)
accepts `ui_mode=mixed-screens` and one to five synthetic smoke repetitions.
Use a published candidate ref that contains the workflow inputs:

```sh
gh workflow run windows-package-check.yml --ref "$candidate_ref" -f ui_mode=mixed-screens -f repetitions=1
```

Verify the commit in the run and the `Windows installer renderer: mixed-screens`
log. The job uses the pinned Windows NSH CLI and MSVC feature graph, stages the
optimized artifact with Inno, and checks the installed executable against
the manifest before launching it with a fresh synthetic profile.
The installer is under `target/windows-screens-qualification/installer`.
Collect the `windows-screens-stage-*` and `windows-close-evidence-*` artifacts
for manifest, staging and installed startup/close evidence. Keep installation
upgrade and rollback, interactive accessibility and signing evidence separate.
The workflow defaults to `native`.
