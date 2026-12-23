# Patina screen layouts · experimental API 5

Replace the visible Live TV guide, Movies, Shows or Recordings pages in a local desktop debug build. Start with [Atlas](Atlas.tsx) for whole pages or [Beacon](Plugin.tsx) for API 4 collection areas. Omit any view to use its built-in renderer.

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

Copy the example outside the repository. Keep the three SDK files alongside it for editor support. The builder uses the repository's current declarations. It stages a single source file, type checks it with NSH and packages its split output.

```bash
sdk=tools/screen-sdk
work=$(mktemp -d)
cp "$sdk/Atlas.tsx" "$work/Plugin.tsx"
cp mixed/{ViewSDK,ScreenSDK,SurfaceSDK}.ts "$work/"
pin=$("$sdk/build.sh" "$work/Plugin.tsx" local.atlas "$work/v1")
# Inspect Plugin.js and keep the approved digest separately.
python3 "$sdk/launch_view.py" --package "$work/v1" \
  --expect-sha256 "$pin" --trust-local -- "$app"
```

After editing Plugin.tsx, build into a new directory such as `$work/v2` and approve the new digest. Restart the app to switch. The launcher keeps the checked copy alive for the foreground process. An existing destination is refused. Exit 125 indicates a refusal before launch unless the child itself returned 125.

For rollback, close the app and run the following command. Saved app data persists.

```bash
python3 "$sdk/launch_view.py" --builtin -- "$app"
```

## Write a full view

Keep Atlas’s renderMedia function and its helpers to replace Movies alone.

```tsx
export const api = 5;
export const views = { movies: renderMedia } satisfies Views;
```

The [view types](../../mixed/ViewSDK.ts) describe each snapshot. Render synchronously. Bind the commands from that snapshot to controls. An absent command means the operation is unavailable. Never replay a command after navigating. Returning null or throwing during rendering withdraws that view for the session. Restore it by restarting with a repaired package.

| View | What the author draws | What the host retains |
| --- | --- | --- |
| guide | Preview surround, channel rows, programme and time navigation, empty states | Keep the preview rectangle transparent and reserve columnsWidth for the native drawer. The grid stays mounted for keys and scroll state. |
| movies, shows | Category header, tools, pages, details, seasons and episodes | The host owns text entry, authorization, playback and focus. Follow native focus and distinguish episode selection from playback. |
| recordings | Library, empty state, actions, status and storage disclosure | The host rechecks permissions, handles playback and draws the destructive confirmation. |

Use only the displayed facts. A missing programme title can be intentional. Keep controls reachable by pointer and keep the focused entry visible during keyboard navigation. Atlas uses English demonstration labels.

## Collection-only alternative (API 4)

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

To reuse an existing build, pass the mixed-pilot app test executable and the split desktop bundle as the two arguments. The script verifies the requested tests exist, supplies the opt-in environment and checks Atlas, withdrawal, Beacon and built-in controls. The older API 3 summary slots and Sports API 1 and 2 are separate contracts. One process loads one external module at a time.

## API 6 destination experiment

A trusted desktop package can add up to four button rows to the expanded rail. Export the literal number `api = 6` and an object named `destinations`. Each entry has a unique lowercase ID, title, catalog and render callback. The [destination interface](../../mixed/DestinationSDK.ts) describes the render snapshot. The host owns the back button, favorites filter and external link handoff.

```tsx
import { Text } from "nsh";
import type { Destination } from "./DestinationSDK";
export const api = 6;
export const destinations = {
  library: {
    id: "library",
    title: "My library",
    items: [],
    render: f => <Text style={{ color: f.theme.text }}>{f.title}</Text>,
  },
} satisfies Record<string, Destination>;
```

For a catalog item supply a stable ID, title, subtitle and HTTPS URL. The host opens links externally on activation. No credential belongs in a URL or package. API 6 only handles static catalog snapshots and existing guide actions. A destination with `source: "lineup"` requires a module export called `lineup` implementing the API 5 guide renderer. It replaces the guide and receives the bounded current lineup. Use it only for a design that intentionally supplies its own guide. Local bookmarks for guide rows use the channel label and are temporary. Duplicate labels can collide. The rail extensions have no native keyboard index. Test keyboard and remote behavior separately before deployment.
