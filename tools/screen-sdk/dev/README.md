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

## Try the guide gallery on Linux

With the prerequisites above, build the Linux debug host from the Patina
root. The helper embeds the current desktop shell and the [gallery catalog](gallery.json).

```bash
unset PATINA_COMPILED_UI
host=$(python3 tools/screen-sdk/dev/build.py)
```

Start the host directly in a separate synthetic profile with the pinned mpv
runtime. The gallery cannot run alongside a local view, hot reload or
`provider-lab`.

```bash
(
  unset PATINA_LOCAL_VIEW PATINA_DEV_RELOAD_DIR PATINA_SHARE_CATALOG
  PATINA_GUIDE_GALLERY=1 "$host"
)
```

In the main desktop window, open **Settings** and click **Plugins** in the
header. Choose **Cinema** or **UHF**, click **Download & apply** or **Apply**,
then close Settings. Other packages stay in the pinned archive but cannot
be loaded or restored from cache. A hidden saved choice starts in Built-in.
Choose **Built-in** to restore Patina. The button appears only after the
host loads the gallery index using `/usr/bin/python3`.

Plugins run with app access. Enable catalog sharing only if you trust every
plugin you may activate in this session. A cache miss requires internet
access to fetch the pinned archive. The host verifies the download and
caches the plugin. On the next gallery launch, a saved choice is restored
only if its cached code still matches the embedded catalog. Restore never
downloads code. **Remove** clears that guide’s current and previous cache
entries offline. Removing the active guide switches back to **Built-in**.

**Update** appears when the cache contains a verified previous version and
the current version is missing or invalid. It uses the same pinned package
checks as installation. The host publishes the new file by atomic rename
and keeps the previous file. A failed fetch, verification or rename leaves
the previous version in use.

The `rollback-<id>` request returns to that previous file offline by removing
the current one, and the choice survives a restart. It needs both files to be
cached and verified, so a first install has nothing to roll back to.

To offer an update, review the previous API 5 guide again and set
`previousSha256` on its catalog entry to its old JS digest when changing
`sha256` and the package and artifact pins. Omit that field to revoke trust
in the earlier build. The host ignores unlisted files and accepts no package
URL from the UI. The optional `version` and `previousVersion` fields are
labels for Settings. Only digests decide what can run.

### Check a published release

`CATALOG` in [gallery.py](gallery.py) pins one published `guides.json` by exact
tag, size and SHA-256. It is `None` until a maintainer has verified the public
assets. Then package downloads try that release first, and the `check` request
confirms on demand that the release publishes exactly the embedded Cinema and
UHF pins. The index never contacts the network, and a failed check leaves
installed guides usable.

The check cannot announce a guide newer than the app's pins. A new guide needs
an app build that pins it. To pin a release, review its provenance, copy both
entries verbatim into `gallery.json`, add the previous fields and set `CATALOG`
in the same change.

This development snapshot pins [the merged gallery build](https://github.com/teng-lin/patina-plugins/actions/runs/51495918708).
The anonymous download mirror serves the complete 159 KB artifact. The host
checks the exact artifact digest before reading the selected ZIP and verifying
its manifest and JS. New downloads require a new pin once the artifact expires.
Changing guides does not unload already evaluated JS from the engine.
Use only reviewed packages.

For offline checks, set NSH_CLI and NSH_TSC to absolute paths and run

```bash
python3 -B tools/screen-sdk/dev/test_gallery.py
bash tools/screen-sdk/dev/gallery-tests/check.sh
```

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
