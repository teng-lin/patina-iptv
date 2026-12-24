# Patina screen and provider SDK

Start with the [plugin development guide](../../docs/plugin-development.md)
for a first project. This reference covers **experimental desktop APIs**.

| Goal | Literal exports | Contract |
| --- | --- | --- |
| Add a summary to a supported surface | `api = 3`, `render` | [Surface](../../mixed/SurfaceSDK.ts) |
| Replace a collection | `api = 4`, `screens` | [Screens](../../mixed/ScreenSDK.ts) |
| Draw a full page | `api = 5`, `views` | [Views](../../mixed/ViewSDK.ts) |
| Add a rail destination | `api = 6`, `destinations` | [Destination](../../mixed/DestinationSDK.ts) |
| Replace Default presentation at startup | `api = 7`, `presentation` | [Standalone Default](examples/default/README.md) |
| Request data or preview audio in a Linux development build | [Provider transport](#provider-transport-experiment-on-linux) used inside a package | [ProviderSDK](../../mixed/ProviderSDK.ts) and [ProviderQueue](../../mixed/ProviderQueue.ts) |

Export exactly one of these five entry points. The launcher checks the compiled
module and the manifest. Sports uses [its own layout package](../../mixed/README.md#try-a-sports-layout-on-linux).
Use the types from the same host revision you build.

Replace the visible Live TV guide, Movies, Shows or Recordings pages in a local desktop debug build. Start with [Atlas](Atlas.tsx) for whole pages or [Beacon](Plugin.tsx) for API 4 collection areas. Omit any view to use its built-in renderer.

**Only run code you trust.** The package runs inside Patina with access to the JavaScript engine. The digest pins the reviewed bytes. It does not grant isolation, restrict native module imports at runtime, or authenticate an author. Use generated data while developing. This experiment supports local desktop development. API 7 supports a private local install on Linux. The bundled [Default experience](examples/default/README.md) ships with the Screens UI on desktop and mobile. External API 7 loading remains a desktop development feature.

## Offline guide authoring

The [API 5 authoring kit](kit/README.md) contains pinned SDK types, a synthetic
starter, scaffolding, headless checks and packaging. It uses an explicitly
resolved local TypeScript compiler and the matching NSH CLI. The
[Dial example](examples/dial/Plugin.tsx) demonstrates a synthetic guide.

An API 5 package may export `mountedGuide(read)` alongside `views.guide`.
The optional mounted renderer keeps its owner across frame updates. Read
the current guide in reactive expressions and take actions from its current
frame. The host retires old offers on frame replacement, registration changes
and disposal. If the mounted renderer declines or fails during its initial
draw, the host uses the snapshot renderer. Keep the snapshot entry point
available for hosts that support only API 5 snapshots.

### Compose and test

Start with the [recipes](kit/RECIPES.md) and [preview a guide](kit/playground/README.md) on generated data.
[News](examples/news/Plugin.tsx) inherits the shell palette and uses channel artwork and a time ruler.
[Composed](examples/composed/Plugin.tsx) places a news strip on Home and offers a separate page.
The host supplies groups. The example does not classify stations.

For independent browsing, declare the required services and launch a reviewed local desktop debug package with `--share-catalog`.
See the [capability table](../../docs/sdk-primitives.md#ask-for-the-catalog).
Keep the normal Guide usable when the host withholds a grant.
For a live edit, use the [Linux development host](dev/README.md) and a separate session without catalog sharing.
Run [viewer journeys](journeys/README.md) to check the design against the stock app.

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

Copy the example outside the repository. Copy the types used by your entry point for editor support. The builder uses the repository's current declarations. It stages a single source file, type checks it with NSH and packages its split output.

```bash
sdk=tools/screen-sdk
work=$(mktemp -d)
cp "$sdk/Atlas.tsx" "$work/Plugin.tsx"
cp mixed/{ViewSDK,ScreenSDK,SurfaceSDK,DestinationSDK,ProviderSDK,ProviderQueue}.ts "$work/"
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

To reuse an existing build, pass the mixed-pilot app test executable and the split desktop bundle as the two arguments. The script verifies the requested tests exist, supplies the opt-in environment and checks Atlas, withdrawal, Beacon, built-in controls and all 51 Default renderers on both the local and bundled paths. The [CI runner](ci.py) also verifies provider relay behavior. These examples do not certify third-party packages.

## API 6 destination experiment

A trusted desktop package can add up to four button rows to the expanded rail. Export the literal number `api = 6` and an object named `destinations`. Each entry has a unique lowercase ID, title, catalog and render callback. The [destination interface](../../mixed/DestinationSDK.ts) describes the render snapshot. The host owns the back button and favorites filter. Locally loaded packages have restricted NSH grants, including no external URL opening.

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

For a catalog item supply a stable ID, title, subtitle and HTTPS URL. In a local package, an external link attempt is refused. Prefer a provider operation when the host supplies one. No credential belongs in a URL or package. API 6 only handles static catalog snapshots and existing guide actions. A destination with `source: "lineup"` requires a module export called `lineup` implementing the API 5 guide renderer. It replaces the guide and receives the bounded current lineup. Use it only for a design that intentionally supplies its own guide. Local bookmarks for guide rows use the channel label and are temporary. Duplicate labels can collide. The rail extensions have no native keyboard index. Test keyboard and remote behavior separately before deployment.

## Provider transport experiment on Linux

Build the debug host above with `--features provider-lab` in place of `--features mixed-screens`. This enables the VPN control and NSH HTTP transport. Use the pinned runtime and the reviewed-package launcher. The built-in bundle and an unconfigured provider get no NSH network grant in this build.

Choose a single canonical HTTPS origin on the host. Omit the trailing slash, user information, path, query and fragment. The loopback HTTP exception is for a synthetic fixture on the same machine. Do not authorize an external forwarding service. Its own connections would be outside Patina's VPN policy.

```sh
PATINA_PROVIDER_ORIGIN=https://media.invalid \
  python3 tools/screen-sdk/launch_view.py --package "$work/v1" \
  --expect-sha256 "$pin" --trust-local -- "$app"
```

Keep provider-specific mappings in TypeScript. Import [ProviderSDK.ts](../../mixed/ProviderSDK.ts) alongside the screen SDK in your single-file plugin. Use relative paths from the approved origin.

```ts
import { providerFetch, providerMedia, providerAudio } from "./ProviderSDK";

async function search(text: string, signal: AbortSignal) {
  const response = await providerFetch(
    "/search?q=" + encodeURIComponent(text), { signal },
  );
  if (!response.ok) throw new Error("Provider unavailable");
  return response.json();
}

const artwork = providerMedia("/art/cover.png");
// On explicit user activation, pass the result to NSH AudioPlayer.
function preview(signal: AbortSignal) {
  return providerAudio("/audio/preview.wav", signal);
}
```

The host grants NSH access to one random local relay path for the process. The relay uses Patina's network client for GET requests, images and audio. Both the NSH grant and the relay refuse all other HTTP methods. Anonymous requests are GET only within the selected origin. It refuses redirects, non-HTTP resources, stale routes and unavailable protection. The launcher removes proxy settings from the child process and uses the local GIO file system when an origin is configured. This prevents the desktop audio service from independently requesting a relay URL. The Linux file picker and other GIO services in this debug process may consequently have fewer remote-file options. Set `json: true` to request a JSON response. The host discards client-supplied cookies and authorization. The SDK exposes no request body or POST option. The response limit is 128 MiB and the upstream deadline is 120 seconds. Use only disposable test accounts and generated media.

For short audio, use `providerAudio`. The host prepares one preview of up to 16 MiB in a private launcher directory under `/dev/shm`. Supported response types are WAV, MP3, FLAC and Ogg audio. The returned asset expires on replacement or launcher teardown. Abruptly killing the launcher may leave files until cleanup. Only use generated previews. Long-running playback requires a separate player integration.

Cancel outstanding calls and dispose audio when leaving a screen. Discard results for earlier searches or a retired screen. Handle refusal and unavailable status in the UI. Never fall back to an external browser, a direct URL or a helper process. Treat relay URLs as ephemeral and never persist or log them. All code in a loaded bundle shares one grant. The local debug experiment still requires trusted code.

### Private library experiments on Linux

An optional `--credential-file` names a private regular file owned by the current user (mode 0600, no symlink). Provide JSON with exactly `id`, `sha256`, `origin`, `header`, `value` and `routes`. The first three must match the approved build and exact canonical origin. The header can be Authorization or X-Name-Token with a single alphanumeric name. `routes` is mandatory for credentialed requests and contains 1–64 unique exact GET paths and optional queries, each at most 2048 ASCII bytes. Use a single leading slash, no repeated slashes, path escapes, dot segments or wildcard matching. A nonempty query may additionally contain `=&,+:` and valid `%HH` escapes. For example, `["/library/items?limit=10", "/audio/preview.wav"]` approves only those two exact requests. The native relay checks the raw route before URL parsing and rejects normalization or query changes. The staged credential is limited to 8192 bytes and consumed before executing view code. Invalid or missing approval closes the relay. The host does not return credentials to TSX. A trusted server could reflect a header into its response. The input remains on disk. Only use test values.

Run one independently reviewed plugin per process. Revoke access by stopping the process and relaunch with a new approval to change accounts, routes or permissions. The plugin can retain previously delivered data. This is a trusted-only shared JavaScript realm with no sandbox or per-plugin isolation. Exact GET approval does not guarantee that the upstream operation is harmless.

For a private server, also pass `--allow-lan-origin` with the same HTTPS origin and a literal RFC 1918 IPv4 address. Certificate verification and the app route still apply. This grants no additional server or DNS name. Certificate trust and actual LAN service interoperability need separate verification. Built-in rollback clears the provider overrides. Other desktop platforms refuse to launch this provider experiment.

For a sequence of short previews, import `ProviderQueue` from `./ProviderQueue`. Pass a list of relative paths and an event listener. Call `start(index)` on activation and `dispose()` on departure. The queue can pause, resume and seek within a downloaded preview in seconds. The next item downloads after the last item ends. Buffered audio may keep playing offline. The queue does not own Patina's TV player, media session or system audio focus.
