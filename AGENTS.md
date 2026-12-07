# Agent rules for Patina IPTV

- **Review the whole change.** Scope the diff against its base, trace the normal
  entry points and callers, and check behavior through startup, use, failure,
  retry, and shutdown as applicable. Review product behavior, UX, accessibility,
  localization, data integrity, backward compatibility, platform and dependency
  changes, test coverage, and CI and release impact. Use focused tests to verify
  findings where practical. Apply Rust review and Rust best-practices as
  supplemental checks for Rust code.
- **Synthetic data only.** Fixtures, tests, docs, screenshots and commit text
  use generated playlists/EPG and local mock servers. Never commit real
  provider URLs, names, channel lists or credentials. Real-provider testing
  reads credentials at runtime from outside the repo and leaves no trace in
  logs, screenshots or files.
- **Behavior, not artwork.** The UX reference is `~/src/tivimate/docs`. Never
  copy files, code, artwork, icons, fonts, layouts or wording from the
  reference APK. `crates/iptv-app/src/theme.rs` holds the original Patina palette;
  preserve its independent design.
- **Domain and presentation stay portable.** `iptv-core`, `iptv-presentation` and the other portable crates must not
  depend on NSH or platform APIs, must not block, and must build for
  `wasm32-unknown-unknown`.
- **State ownership.** The runtime owns content and operations. Feature
  holders in `iptv-presentation` track focus by content identity. Views
  render state and send actions.
- **NSH pin.** Use upstream NSH (`longbridge/nsh`) at
  `../nsh-patina` and the exact revision in `nsh.rev`. Patina consumes TV input through
  `vendor/nsh-tv` and NSH's public keyboard API.
- **Minimize test executables.** Each test target costs a separate link. Add
  integration scenarios as modules in an existing harness (`tests/it/` or
  `tests/app/`), rather than new top-level `tests/*.rs` targets. Prefer one
  integration executable per crate; allow at most two when allocator or native
  display isolation requires it. Use child processes of the same executable for
  fresh process state. Keep private unit tests in their owning crate and disable
  empty binary test harnesses. CI checks examples with Clippy's `--all-targets`,
  runs ordinary tests with `--tests`, and runs doctests separately. Run strict
  timing gates alone through the shared CI plan, reusing the same harness. The
  target budget is enforced by `tools/ci/test-check-plan.py`.
- **Draft pull requests.** Open pull requests as drafts while pushing fixups
  (`gh pr create --draft`). Mark them ready (`gh pr ready`) once the change is
  complete. The ready run can skip the lanes the draft run at that same commit
  already passed (`helpers` always runs again), so there are two cheap ways to
  mark ready: together with the final push, which gives one complete run, or
  later at an unchanged commit, which reuses what that commit's draft run
  passed. Pushing a new commit and marking ready minutes later wastes the draft
  runs of the earlier commits. A draft run always fails its gate on purpose,
  listing the lanes it deferred.
- **Video layer.** One persistent player surface under the UI; modes change
  layout only. Never hide, detach or re-parent the player view: on Android
  hiding or detaching it destroys its video surface.
  Multiview adds one
  `tv.player` per further tile while it is open (`video.rs`). Every
  `tv.player` is mounted in the main window; a desktop player window shows
  its surface's player through its `tv.pip` view without a second player
  or stream (`mpv/pip.rs`). Desktop picture in picture makes the window
  itself compact; it moves no video view.
- **Desktop libmpv runtime.** Never launch `iptv-app` on Linux against the
  system `/usr/lib/libmpv.so.2` — it lacks the `patina-relay-guard-v1` IO
  guard and refuses to play streams. Fetch the pinned runtime first
  (`python3 tools/mpv-runtime-unix/runtime.py fetch --platform linux --destination target/mpv-runtime-linux`)
  and run with `LD_LIBRARY_PATH="$PWD/target/mpv-runtime-linux/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"`.
- **Changelog is user-facing only.** `CHANGELOG.md` records only user-facing
  changes and fixes. Refactors, tests, CI, tooling and documentation get no
  entry.
- **Test stability.** In `crates/iptv-app/tests/app/`, wait on non-UI state
  (fakes, store, native host) with `Headless::wait_outside` rather than
  `wait_until(..., |_| ...)`, and prefer fixed-clock waits over
  `wait_outside_advancing` (advance known timers explicitly). Never wait on
  text or controls already mounted before the action—wait for the previous
  state/spinner to leave or for a unique post-transition identity or count.
  For any flake fix reproducible by `IPTV_TEST_BOUNDARY_DELAY_MS`, verify
  fail-before and pass-after under the same delay. No retries, `#[ignore]`,
  or blind timeout bumps to mask races (`#496`).
- **Check before finishing:** `cargo test -p iptv-core -p iptv-presentation`, the wasm
  builds of both crates, `cargo build -p iptv-app`, and for Android changes a run on
  `tab36` and/or `tv36`.
- **Check before opening a pull request or marking it ready.** These cheap checks
  catch most failures CI reports for the change itself; each one otherwise fails
  in several lanes at once. Run all of them, from the repository root:
  - `python3 tools/ci/check-plan.py format`
  - `cargo clippy --locked --workspace --all-targets --features iptv-runtime/test-support,iptv-app/test-support -- -D warnings`
  - `RUSTDOCFLAGS="-D warnings" cargo doc --locked --workspace --no-deps`
  - `cargo test --locked -p iptv-app --features test-support --test app -- architecture:: catalog_lint::`
    (the source-scanning ratchets: UI parameter counts, shell statics,
    user-visible text outside the catalog, and `app-size.tsv` baselines —
    re-run after any `crates/iptv-app/src/` edit before pushing)

  When the change touches `tools/` or `.github/`, also run `bash tools/ci/lint.sh`
  and the matching `python3 tools/ci/test-*.py` helper tests. When it touches
  `hosts/tizen-nsh` or a dependency, also run
  `cargo clippy --locked --manifest-path hosts/tizen-nsh/Cargo.toml --target wasm32-unknown-unknown -- -D warnings`.
  When it touches `nsh.rev` or `hosts/android/`, also run local Gradle unit
  tests and lint (`./gradlew :app:testDebugUnitTest :app:lintDebug` in
  `hosts/android/`).
  Before committing any fix or multi-match edit, inspect `git diff` whenever an
  edit makes more than one replacement (and prefer unique surrounding context),
  and verify upstream/dependency constants directly rather than assuming on
  first-pass CI fixes.
  Clippy here sees only this host's `cfg(target_os)` code, so a change to
  another platform's code still needs that platform's CI lane. `tools/check.sh`
  runs the complete plan.
