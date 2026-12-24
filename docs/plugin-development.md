# Build a Patina plugin with a coding agent

Suppose your family uses Movies from the sofa. You want larger titles, a clear
focus outline and an easy way to spot films you have started. You can change
that shelf in TypeScript and TSX while Patina continues to handle search,
parental checks, playback and progress.

**This is a desktop development workflow.** Packaged apps use bundled UI.
They do not install arbitrary plugins. Use a disposable OS account with
generated data and no personal credentials. A plugin runs in the same
JavaScript engine as Patina. Read its source and the compiled output before
you run it, even if your own agent wrote it.

## Pick the smallest extension that fits

| What you want | Starting point | What stays with Patina |
|---|---|---|
| Change text size, colors, guide layout or play bar shortcuts | Use Settings in the app | No code or developer build needed |
| Design a Sports view | [Sports authoring kit](https://github.com/teng-lin/patina-plugins/blob/main/AUTHORING.md) and [Linux layout launcher](../mixed/README.md#try-a-sports-layout-on-linux) | Event matching, score masking and tune decisions |
| Redraw a collection inside a page | [Beacon, API 4](../tools/screen-sdk/Plugin.tsx) | Surrounding controls and navigation |
| Replace the Live TV guide, Movies, Shows or Recordings page | [Atlas, API 5](../tools/screen-sdk/Atlas.tsx) | Video, input routing, authorization and destructive confirmation |
| Add a page to the expanded desktop rail | [Destination, API 6](../tools/screen-sdk/README.md#api-6-destination-experiment) | Page lifetime, Back and the host's available actions |
| Request data from a reviewed service | [Linux provider experiment](../tools/screen-sdk/README.md#provider-transport-experiment-on-linux) | Transport, VPN policy and credential handling |

These APIs describe different extension points. A higher number does not
automatically include lower ones. The screen launcher accepts one module
per process. Sports packages have their own catalog and launcher.

## Ask an agent to improve the existing UI

Start with a frequent task. The [viewer walkthrough](../tools/screen-sdk/kit/starter/AGENTS.md)
is copied into each scaffolded guide. Give it to the agent with a brief like this.

> I use Patina’s Built-in guide with a TV remote. I like scanning many channels
> at once. I lose my place when I look ahead during a match. Ask me one question
> at a time about the last time that happened. Show me the existing route and
> one small change using the same listings. Let me try both before you build
> the rest. Keep the stream playing and preserve Back. Tell me what you tested
> on the actual device and what you simulated.

Replace the device, task and preference with the viewer’s own. If they want
a new layout, open the local [schedule and details comparison](../tools/screen-sdk/kit/starter/guide-review.html)
in a browser to explore density. The sample uses generated channels. Verify
the real actions against [Patina’s interaction rules](interaction.md).

For a guide, try the [native design gallery](../tools/screen-sdk/kit/gallery/README.md).
The [design reference](../tools/screen-sdk/kit/DESIGN.md) covers component behavior,
palette inheritance, discoverability and a repeatable before/after review.

## First project — a Movies shelf

**1.** [Build the split desktop host once](../tools/screen-sdk/README.md#build-the-host-once).
Keep the same shell open so the paths to the app and NSH CLI stay set.
**2.** From the repository root, make a scratch copy of Beacon.

```bash
sdk=tools/screen-sdk
work=$(mktemp -d)
cp "$sdk/Plugin.tsx" "$work/Plugin.tsx"
cp mixed/{ScreenSDK,SurfaceSDK}.ts "$work/"
printf 'Edit %s/Plugin.tsx\n' "$work"
```

**3.** In that copy, replace the final `screens` export with the following.
Keep the original `api = 4` and rendering helpers. The other three
collections will use their built-in layouts.

```tsx
export const screens = {
  movies: renderShelf,
} satisfies Screens;
```

**4.** Give your agent the path printed above and a concrete acceptance test.

> Edit only the scratch Plugin.tsx. Read ScreenSDK.ts and SurfaceSDK.ts.
> Give the focused film a high-contrast outline without changing card size.
> Make titles larger. Show progress only when position and duration are
> available and duration is positive. Keep the supplied column count and
> ordering. Bind the current card's select callback to the press. Keep
> paging usable. Leave network access, storage and the Rust host alone.
> Show me the diff and explain what happens with no cards or a missing action.

**5.** Build a new package. The builder stages one TSX entry and the repository's
SDK declarations, checks the types and prints the package digest.

```bash
pin=$("$sdk/build.sh" "$work/Plugin.tsx" local.movies "$work/v1")
cat "$work/v1/manifest.json"
less "$work/v1/Plugin.js"
```

**6.** After review, launch the debug host from the same shell. Use a generated
   catalog that includes movies. A plain M3U playlist only populates Live TV.

```bash
python3 "$sdk/launch_view.py" --package "$work/v1" \
  --expect-sha256 "$pin" --trust-local -- "$app"
```

For an isolated catalog test, run the local [Xtream mock](../tools/mock-xtream.py)
in another terminal on the same machine.

```sh
python3 -I tools/mock-xtream.py --bind 127.0.0.1 --port 8090 \
  --public 127.0.0.1:8090 --hls-base http://127.0.0.1:8089
```

In the disposable profile add an Xtream playlist using
`http://127.0.0.1:8090` and the mock's username and password (both `demo`).
The panel supplies invented metadata. To play media too, start the
[synthetic HLS server](../README.md#try-it-with-synthetic-data).
Stop the mock with Ctrl+C when done.

Open Movies. Move focus across a row, change page and select a film. The
usual details screen should open. Check Shows as a control. Its shelf should
look unchanged. To iterate, quit, edit the scratch file, build into a fresh
directory such as `v2`, review the new bytes and restart with that path and
digest. Reuse the same binary and embedded bundle.

**Recovery.** Quit the process and start the built-in UI with
`python3 "$sdk/launch_view.py" --builtin -- "$app"`. This removes the
layout override for that launch. It does not undo any data changes.

## How a press becomes an action

```mermaid
sequenceDiagram
    actor Viewer
    participant View as TSX shelf
    participant Host as Patina host
    Host->>View: Current cards, focus and available commands
    Viewer->>View: Select this film
    View->>Host: Invoke this card's select callback
    alt Current target and allowed action
        Host->>Host: Apply native selection and authorization rules
        Host-->>View: Updated state or a new screen
    else Replaced, covered or unavailable
        Host-->>View: No action on the replacement
    end
```

Render from the current snapshot. A callback belongs to the control that
received it. Never save callbacks for later pages or use a row index as a
lasting identity. For work you start asynchronously, cancel it on departure
and discard late replies before changing the screen. Keep a hidden score or
programme title out of accessibility labels as well as visible text.

## Test before sharing

| Try | Expected result |
|---|---|
| No results, one card, a short last page and a long title | No invented data, hidden controls or clipped focus |
| Keyboard, mouse, narrow window and large text | Focus stays visible and a single press acts once |
| Navigate away during a pending action, then reopen | Old replies cannot act on the new screen |
| Open a protected item or a recording's delete flow | Host authorization and confirmation still run |
| Remove the override and restart | The built-in screen works with the same profile |

Run [the SDK verification suite](../tools/screen-sdk/README.md#verification)
to check the host and examples. It does **not** automatically exercise your
scratch plugin. Try your actual package in Patina. Browser or Node checks
alone cannot establish NSH QuickJS compatibility or remote behavior.

When a requested design needs a missing fact or action, describe one
interaction, the smallest extra field or command, and a refusal case.
For example, drawing another button is a layout change. Recording from a
new service needs host support for the operation, including permission,
storage and cancellation. Do not put credentials in the package, invent
a command or expose an unrestricted transport to bridge that gap.
