# Agent rules for Patina IPTV

See [docs/README.md](docs/README.md) for the full documentation map.

## Core Rules

- **Synthetic data only.** Fixtures, tests, docs, screenshots, and commit text
  must use generated playlists/EPG and local mock servers. Never commit real
  provider URLs, names, channel lists, or credentials. Real-provider testing
  reads credentials at runtime from outside the repo and leaves no trace in
  logs, screenshots, or files.
- **Original design only.** Never copy files, code, artwork, icons, fonts,
  layouts, or wording from third-party APKs. `crates/iptv-app/src/theme.rs`
  holds Patina's original palette; preserve its independent design.
- **Changelog is user-facing only.** `CHANGELOG.md` records only user-facing
  changes and fixes. Refactors, tests, CI, tooling, and documentation get no
  entry.

## Architecture & Platform Invariants

- **Portable domain and presentation.** `iptv-core`, `iptv-presentation`, and
  other portable crates must not depend on NSH or platform APIs, must not
  block, and must build for `wasm32-unknown-unknown`.
- **State ownership.** The runtime owns content and operations. Feature
  holders in `iptv-presentation` track focus by content identity. Views render
  state and send actions.
- **NSH pin.** Use upstream NSH (`longbridge/nsh`) at `../nsh-patina` and the
  exact revision in `nsh.rev`. Patina consumes TV input through `vendor/nsh-tv`
  and NSH's public keyboard API.
- **Video layer.** Keep one persistent player surface under the UI; modes
  change layout only. Never hide, detach, or re-parent the player view (on
  Android that destroys its video surface). Multiview adds one `tv.player` per
  extra tile while open (`crates/iptv-app/src/playback/video.rs`). Every
  `tv.player` is mounted in the main window; desktop player windows display
  their surface through `tv.pip` (`crates/iptv-player-mpv/src/mpv/pip.rs`)
  without a second player or stream. Desktop PiP makes the window compact and
  moves no video view.
- **Desktop libmpv runtime (Linux).** Never launch `iptv-app` on Linux against
  system `/usr/lib/libmpv.so.2` (it lacks `patina-relay-guard-v1` and refuses
  streams). Fetch the pinned runtime first:
  `python3 tools/mpv-runtime-unix/runtime.py fetch --platform linux --destination target/mpv-runtime-linux`
  and run with `LD_LIBRARY_PATH="$PWD/target/mpv-runtime-linux/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"`.

## Testing & Stability

- **Read [docs/test-stability.md](docs/test-stability.md) whenever writing,
  modifying, or debugging tests.** Key non-negotiables:
  - Wait on non-UI state (fakes, store, native host) with `Headless::wait_outside`,
    not `wait_until(..., |_| ...)`.
  - Start new tests with `Headless::start_controlled(config)` so app time moves
    only when the test asks (`run_for`, `run_until`, `fast_forward`). Waits
    (`wait_for`, `wait_until`, `wait_outside`) hold a controlled clock still and
    wait in real time; never advance a manual clock while waiting on async
    workers.
  - Wait on the exact post-transition control/state (never an already-mounted
    control, container, or fixed `.idle(300ms)`).
  - Verify `IPTV_TEST_BOUNDARY_DELAY_MS`-reproducible flake fixes fail-before
    and pass-after. Never mask races with retries, `#[ignore]`, or blind
    timeout bumps (`#496`).
- **Minimize test executables.** Add integration scenarios as modules in an
  existing harness (`tests/it/` or `tests/app/`) rather than new top-level
  `tests/*.rs` targets (budget enforced by `tools/ci/test-check-plan.py`). Use
  child processes of the same executable for fresh process state.

## Pull Requests & Verification

- **Draft pull requests.** Open PRs as drafts (`gh pr create --draft`) while
  iterating, and mark ready (`gh pr ready`) once complete. Ready runs reuse
  lanes that passed on the same commit in draft (`helpers` always reruns), so
  mark ready either with the final push or at an unchanged commit. Draft runs
  intentionally fail their aggregate gate listing deferred lanes.
- **Pre-PR checks** (run from repo root before opening a PR or marking ready):
  - `python3 tools/ci/check-plan.py format`
  - `cargo clippy --locked --workspace --all-targets --features iptv-runtime/test-support,iptv-app/test-support -- -D warnings`
  - `RUSTDOCFLAGS="-D warnings" cargo doc --locked --workspace --no-deps`
  - `cargo test --locked -p iptv-core -p iptv-presentation` and
    `cargo check --locked -p iptv-core -p iptv-presentation --target wasm32-unknown-unknown`
  - `cargo test --locked -p iptv-app --features test-support --test app -- architecture:: catalog_lint::`
    (re-run after any `crates/iptv-app/src/` or `tests/app/` edit to verify
    the ratchets and records)
- **Look at view changes.** When a change alters how a screen looks, take
  its picture before and after (on Linux; the tool needs `sway`) and look at
  both before calling it done:
  `tools/ui-shot.py render STATE` for a page with a page state,
  `tools/ui-shot.py app NAME STEP...` for the guide, the player and the play
  bar. Name the states or steps in the PR description. A PR that adds or
  reshapes a page adds its state. See
  [See a view change](docs/development.md#see-a-view-change).
- **Scoped extra checks:**
  - `tools/` or `.github/` changes: `bash tools/ci/lint.sh` and matching
    `python3 tools/ci/test-*.py`.
  - `hosts/tizen-nsh` or dependency changes:
    `cargo clippy --locked --manifest-path hosts/tizen-nsh/Cargo.toml --target wasm32-unknown-unknown -- -D warnings`.
  - `nsh.rev` or `hosts/android/` changes:
    `./gradlew :app:testDebugUnitTest :app:lintDebug` in `hosts/android/`, plus
    an Android emulator/device check per [docs/testing.md](docs/testing.md).
  - `tools/check.sh` runs the complete local plan.
