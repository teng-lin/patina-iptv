# Patina collection layouts · experimental API 4

Change the collection area of Movies, Shows, Recordings or Live TV in a local debug build. You can provide one layout or combine several in one module. Omitted collections keep their built-in views. The [Beacon example](Plugin.tsx) implements all four. Use it as the starting point for a coding agent.

**Only run code you trust.** The package runs inside Patina with access to the JavaScript engine. The digest pins the reviewed bytes. It does not grant isolation, restrict native module imports at runtime, or authenticate an author. Use generated data while developing. This experiment supports local desktop development. There is no installed-store, mobile distribution or release-mode loading path.

## Build the host once

Use the NSH checkout pinned in `nsh.rev`, the [desktop setup](../../mixed/README.md) and Patina's pinned mpv runtime. Run from the repository root. Set NSH_CLI to an absolute path.

```bash
export NSH_CLI="$PWD/../nsh-patina/target/release/nsh"
./mixed/run.sh --split-desktop
export PATINA_COMPILED_UI="$PWD/target/mixed/split-desktop/bundle.js"
cargo build --locked -p iptv-app --features mixed-screens --bin iptv-app
app="${CARGO_TARGET_DIR:-target}/debug/iptv-app"
# Linux, after fetching the pinned runtime
export LD_LIBRARY_PATH="$PWD/target/mpv-runtime-linux/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
```

## Build and run a layout

Copy the example outside the repository. Keep the two SDK files alongside it for editor support. The builder uses the repository's current declarations. It stages a single source file, type checks it with NSH and packages its split output.

```bash
sdk=tools/screen-sdk
work=$(mktemp -d)
cp "$sdk/Plugin.tsx" mixed/{ScreenSDK,SurfaceSDK}.ts "$work/"
pin=$("$sdk/build.sh" "$work/Plugin.tsx" local.beacon "$work/v1")
# Inspect Plugin.js and keep the approved digest separately.
python3 "$sdk/launch_view.py" --package "$work/v1" \
  --expect-sha256 "$pin" --trust-local -- "$app"
```

After editing Plugin.tsx, build into a new directory such as `$work/v2` and approve the new digest. Restart the app to switch. The launcher keeps the checked copy alive for the foreground process. An existing destination is refused. Exit 125 indicates a refusal before launch unless the child itself returned 125.

For rollback, close the app and run the following command. Saved app data persists.

```bash
python3 "$sdk/launch_view.py" --builtin -- "$app"
```

## Write a view

Use named exports and a literal screens object. Import NSH components and SDK types only. For instance, to replace Movies alone, keep Beacon's renderShelf helper and export the following object.

```tsx
export const api = 4;
export const screens = { movies: renderShelf } satisfies Screens;
```

Each callback receives one [immutable snapshot](../../mixed/ScreenSDK.ts). Never keep commands between frames, index into an earlier snapshot, or invoke actions during render. A missing callback means the operation is unavailable. Rust validates the current surface, mount, version and command. Null or a synchronous throw withdraws that collection for the current session. Asynchronous failures and broken layouts may require restarting with the built-in view.

| Key | Available content and commands | Host responsibilities |
| --- | --- | --- |
| movies, shows | Up to six loaded cards. Use the supplied two or three columns, highlight focus, and call select or the optional page commands. | Search, categories, provider loading, native keys, detail, episode selection and authorization |
| recordings | Up to 24 authorized rows. Use select to activate or options to open the row menu. Use status and reported capture size. | Confirmation, policy, playback and return, list focus and empty state |
| guide | Focused channel and up to three nearby rows on each side. Show the cursor time and per-channel successor when available. State can be title, gap, loading or hidden. | The mounted grid drives remote navigation and tune. Pointer movement or a press restores that grid. A subsequent navigation key can return to the lineup. |

Treat offsets as zero based. Loaded card count can grow. Never infer a recorded duration from a planned interval or use a hidden title as a prompt to reconstruct scores. Avoid taking over device keys. Make controls accessible, show visible focus, and ensure focused content stays in view. Beacon's English copy is for demonstration.

## Verification

Run `python3 -B tools/screen-sdk/test_launch_view.py` for launcher checks. Run the following from the repository root to build and replay the example against the headless Patina app, then repeat with built-in views.

```bash
tools/screen-sdk/test.sh
```

To reuse an existing build, pass the mixed-pilot app test executable and the split desktop bundle as the two arguments. The script verifies the requested tests exist, supplies the opt-in environment and checks Beacon's controls. The older API 3 summary slots and Sports API 1 and 2 are separate contracts. One process loads one external module at a time.
