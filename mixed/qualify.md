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
| `mixed/qualify.py` | Portable script fixtures, source contracts and policy. Host release and device gates are reported separately as `unrun` or `unsupported-on-host`. |
| [Headless workflows](README.md#developer-checks) | Mounted Rust and TSX controls, simulated tablet and TV input, stale action rejection, and missing-renderer controls. |
| [Host build paths](README.md#build-paths) | Artifact and runner checks for the selected entry. Use `python3 mixed/ios/preflight.py --screens` for the locked iOS feature graph and `python3 mixed/ios/preflight_test.py` for graph tests with a populated Cargo cache. The [opt-in iOS simulator runner](ios/README.md) has its own artifact checks. |
| Host and device checks | Startup and installation on the intended host, physical touch and remote input, IME, assistive technology, and live services such as VPN. |

The runner’s iOS `unsupported-on-host` row describes device qualification
in this command. The separate simulator and `--bundle-only` build paths
cover their stated checks. Use the host-specific [Linux package and rollback
checks](linux/README.md), [macOS packager](macos/package.py), and
[Windows preflight](windows/preflight.py) for package evidence. See the
[rollout guide](rollout.md) for the evidence needed to change a release default.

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
