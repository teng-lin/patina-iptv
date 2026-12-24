# Build a local reload host on Linux

Use a trusted Patina worktree containing the reload changes. Its sibling
`../nsh-patina` must be a Git checkout at the exact commit in `nsh.rev`.
Use Python 3.12+, Git, the pinned Rust toolchain, cached locked dependencies
and the Linux build dependencies described in [desktop setup](../../../mixed/README.md).
Prepare the pinned NSH CLI and mpv runtime locally before working offline.

From the Patina root, inspect the inputs without running NSH or Cargo.

```bash
stage=$(python3 tools/screen-sdk/dev/build.py --stage-only)
ls "$stage/app" "$stage/nsh-patina"
```

Each invocation creates a fresh private directory under the system temporary
directory. Set `TMPDIR` outside both repositories on a filesystem with room
for a full debug build and executable files. The helper copies current tracked
files and nonignored untracked files, including local edits. Deleted files,
ignored build products and Git metadata stay out. Symlinks and special files
in Patina are refused. Finish edits before staging. NSH comes from a Git
archive of the checked commit, independent of any local edits. Only the NSH
copy receives [the Linux chunk loader](nsh-linux-chunk-loader.patch).

For the build, run the following with a prepopulated local toolchain and caches.

```bash
export NSH_CLI="$PWD/../nsh-patina/target/release/nsh"
host=$(python3 tools/screen-sdk/dev/build.py)
printf '%s\n' "$host"
```

By default the helper split-builds the copied `mixed/Lab.tsx` with NSH.
Alternatively set `PATINA_COMPILED_UI` to an already verified matching split
desktop bundle.js that includes reload support. The helper copies it and
checks the Plugin.js import. It sets `PATINA_COMPILED_UI` to the staged JS
and uses a fresh private Cargo target directory. The build runs from the
Patina copy with Cargo networking disabled.

```bash
PATINA_DEV_RELOAD_HOST=1 cargo build --locked -p iptv-app --features mixed-screens --bin iptv-app
```

The helper never starts the binary. Use the [SDK launcher](../README.md)
with a pinned Linux mpv runtime, a separate synthetic profile, and
`--dev-reload` only for trusted API 5 development. Approve each digest
separately. Keep the private directory while using the host. Remove only
the printed workspace when finished. Failed stages are cleaned automatically.

## When the main engine stops

Each Linux engine that uses the development loader owns a token in its
mount sink. Queued imports and worker threads hold weak references. When
the sink drops, pending imports stop at their next poll (normally within
250 ms). Shutdown does not join the loader. A file read already in progress
can finish, and the loader discards a result if it sees the engine has gone.

Only one live engine can use a reload session at a time. If the host replaces
the engine using the same loader, the new engine starts at import 1 with
the startup digest. It can pick up the latest approved record still in the
directory. Closing the session directory also ends pending imports.
Replacing a view inside the same engine does not stop that engine's timers.
