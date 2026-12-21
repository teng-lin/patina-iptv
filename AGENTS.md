# Agent rules for Patina IPTV

[Architecture](docs/architecture.md) · [Documentation map](docs/README.md) · [Contributing](CONTRIBUTING.md)

## Core Rules

- Use generated playlists, EPG and local mocks in tests, fixtures, docs,
  screenshots and commits. Never commit real provider names, URLs, channel
  lists or credentials. Load real-provider credentials from outside the repo
  at runtime. Leave no trace in logs, screenshots or files.
- Preserve Patina’s original design and palette in `crates/iptv-app/src/theme.rs`.
  Never copy files, code, assets, fonts, layouts or wording from third-party APKs.
- Edit `CHANGELOG.md` only in a [release-prep PR](docs/release.md#release-notes)
  on `release/v<version>`. Put the user-facing sentence in the PR’s **Release
  note** section. Use `none` for refactors, tests, CI, tooling and docs.

## Architecture & Platform Invariants

- Runtime owns content and operations. Presentation tracks focus by content
  identity. Views render state and send actions. [Review workflow changes](docs/architecture.md#five-principles)
  for shared decisions, caller obligations and identity across waits.
- Keep `iptv-core`, `iptv-presentation` and other portable crates nonblocking,
  free of NSH and platform APIs, and buildable for `wasm32-unknown-unknown`.
- Use `longbridge/nsh` at `../nsh-patina` pinned to `nsh.rev`. Route TV input
  through `vendor/nsh-tv` and NSH’s public keyboard API.
- Keep one persistent player surface under the UI. Change layout only.
  Never hide, detach or reparent the player view. Mount all `tv.player` views
  in the main window, adding one per extra tile while multiview is open.
  Desktop player windows reuse surfaces via `tv.pip` without another player
  or stream. Desktop PiP resizes the window without moving video views.
- On Linux, never run `iptv-app` with system `/usr/lib/libmpv.so.2`. Fetch
  the pinned runtime and set the library path before launching.

  ```sh
  python3 tools/mpv-runtime-unix/runtime.py fetch --platform linux --destination target/mpv-runtime-linux
  export LD_LIBRARY_PATH="$PWD/target/mpv-runtime-linux/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
  ```

## Testing & Stability

1. **Answer the [five test questions](docs/test-stability.md#five-questions-before-writing-or-editing-a-test)
   and match the [tier (L1-L3)](docs/test-stability.md#verification-tiers-l1-l3).**
   Read the [stability guide](docs/test-stability.md) and reuse the
   [test helper catalog](docs/test-helper-catalog.md) before writing,
   changing or debugging tests. Review every PR against all
   [recurring flake categories](docs/test-stability.md#recurring-flake-categories)
   and check related tests, fixtures and shared helpers beyond the diff.
   Reserve L3 contracts and proofs for shared protocols or recurring flake
   categories, not ordinary L1/L2 tests.
2. **Control time and wait for evidence.** Start new headless tests with
   `Headless::start_controlled(config)`. Seed relevant time boundaries. Wait
   for the exact post-transition control or state. Use `Headless::wait_outside` for
   workers, stores, fakes and hosts. Never advance app time to wait for them.
   Automated stability checks catch structural anti-patterns and keep
   exception lists shrink-only, but cannot verify semantic freshness or
   owner-level completion on their own.
3. **Investigate and prove flake fixes.** Reproduce the failure before and
   verify the fix after under matching conditions. For
   [boundary delays](docs/test-stability.md#boundary-delay-testing),
   match `IPTV_TEST_BOUNDARY_DELAY_MS`, operation and seed when used. Confirm
   a completed positive delay for the intended operation in the delayed run.
   Run a normal control.
   For a false pass, show that the test rejects a deliberately broken result.
   Never mask races with sleeps,
   retries, `#[ignore]` or blind timeout increases.
4. **Report the review in the PR and handoff.** List applicable category IDs,
   files checked, evidence and gaps. Group inapplicable categories by reason.
   Separate suspected risks from reproduced failures. For each flake fix,
   name the category and include before/after evidence in the PR body.
   Add any new category to the guide in the same PR.

Add scenarios as modules in existing `tests/it/` or `tests/app/` harnesses.
Avoid new top-level `tests/*.rs` executables.
Use child processes of the same executable for fresh process state.

## Pull Requests & Verification

Open drafts with `gh pr create --draft`. Run the [quick checks](CONTRIBUTING.md#check-before-you-send-a-change)
from the repo root before opening and before marking Ready. Use `gh pr ready`
at the final push or on the unchanged head. Draft validation defers some
jobs. Verify executed checks and full Ready CI.

| Changed scope | Additional checks |
|---|---|
| `crates/iptv-app/src/` or `crates/iptv-app/tests/app/` | Run `python3 tools/ci/check-plan.py architecture` for the [runtime shell boundary, app architecture and catalog checks](docs/architecture.md#verification-before-review), including for test-support changes. |
| Visible UI | [Capture and inspect before and after](docs/development.md#see-a-view-change) on Linux with Sway. Name states or steps in the PR. Add a state for each new or reshaped page. |
| `tools/` or `.github/` | Run `bash tools/ci/lint.sh` and matching `python3 tools/ci/test-*.py`. |
| `hosts/tizen-nsh/` or dependencies | Run `cargo clippy --locked --manifest-path hosts/tizen-nsh/Cargo.toml --target wasm32-unknown-unknown -- -D warnings`. |
| `nsh.rev` or `hosts/android/` | Run `./gradlew :app:testDebugUnitTest :app:lintDebug` in `hosts/android/` and [check an Android emulator or device](docs/testing.md). |

Use `tools/ui-shot.py render STATE` for pages and `tools/ui-shot.py app NAME STEP...`
for Guide, player and play bar. Run `tools/check.sh` for the complete local plan.
