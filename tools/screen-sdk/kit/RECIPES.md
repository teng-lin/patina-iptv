# Building an API 5 view

Use the [offline setup](README.md) to set `KIT`, `NSH_CLI` and the local TypeScript compiler. Start in a writable folder. Use trusted code and synthetic preview data.

```sh
python3 -B "$KIT/scaffold.py" schedule
```

## A reactive guide you can run

Replace `schedule/Plugin.tsx` with this file. Keep the generated preview and tests.

```tsx
import { Scroll, Text, View } from "nsh";
import { ChannelTile, createGuide, createGuideInput, createTheme, type Guide } from "patina-sdk";

export const api = 5;
export const views = {
  guide(frame: Guide) { return mountedGuide(() => frame); },
};

export function mountedGuide(read: () => Guide) {
  const guide = createGuide(read);
  const theme = createTheme(() => read().theme,
    () => ({ mode: "extend", tokens: { radius: 12, gap: 6 } }));
  const input = createGuideInput(read);
  const rows = Array.from({ length: 9 }, (_, i) => {
    const slot = guide.row(i);
    const label = () => [slot.playing() ? "Playing" : "", slot.channel(), slot.title()].filter(Boolean).join(" · ");
    return () => !guide.covered() && slot.visible() ? (
      <View style={{ height: theme().target + 12, flexShrink: 0 }}>
        <ChannelTile theme={theme} testID={"station-" + i}
          label={label} command={slot.select} focused={slot.keyFocused} playing={slot.playing} />
      </View>
    ) : null;
  });
  return (
    <View style={{ flex: 1, backgroundColor: theme().background, padding: theme().inset }}>
      <Text style={{ color: theme().text, fontSize: theme().titleSize, numberOfLines: 1 }}>
        {() => guide.covered() ? "" : guide.count() ? guide.time() : read().emptyMessage}
      </Text>
      <Scroll style={{ flex: 1 }} scrollable={input.scrollable()}>
        <View style={{ gap: theme().gap }} onWheel={input.wheel()}>{rows}</View>
      </Scroll>
    </View>
  );
}
```

```sh
python3 -B "$KIT/verify.py" schedule local.schedule schedule-v1
```

Verification checks the SDK pin and types, runs `App.test.tsx`, then packages the plugin. Use a new output directory for each build. Keep the printed digest separately for approval. Only the plugin and its bundled SDK code ship. Keep additional helpers in `Plugin.tsx`.

The snapshot entry supports hosts that call `views.guide` per frame. With `mountedGuide`, create selectors once and read them inside bindings. Missing view entries and a snapshot returning `null` leave rendering to the host. A slot is a position. For logos, pass a current row reader to `read().mountedLogo?.(() => read().rows[i])` when supported. The starter reuses position zero for River and Hill. Pass the original command accessor so an old press cannot select the new occupant.

## Theme, layout and actions

- `createTheme` inherits the host palette of background, text, muted and accent. Use `extend` for partial tokens and `replace` only for a complete valid Theme. An invalid replacement falls back to inheritance. Use opaque hex colors, pair `onAccent` with `accent`, size hits at least 48 points and use the resolved `motionMs` for reduced motion.
- `Button`, `Card` and `ChannelTile` fill a sized parent. Put a menu button beside the tile with `command={slot.menu}`. Children are presentation only. Missing commands disable hits. `Drawer` and `Dialog` take `theme`, `testID`, `title` and `close` accessors or values as shown by [PanelProps](patina-sdk/components.tsx). Mount only while open. The caller owns modal isolation, focus return and Back.
- Compute `layoutFor(width, height, "remote")` from the current bounds. Also supported are `"pointer"` and `"touch"`. Check `fits` and `showNext` before allocating extra columns. In horizontal containers give `TimelineRuler` and `TimelineRow` identical horizontal bounds and the same `theme`, `time={guide.time}` and `compact` accessors. Supply `row={() => read().rows[i]}` to the row. Neither timeline component dispatches actions.

## Library cards

Append this helper. Add `movies: firstCard,` to the existing `views` object to preview a single featured action on a host with movie data. Use the same pattern for `shows` and `recordings`. The generated guide preview does not supply library frames.

```tsx
import { Card, createLibrary, type Browse, type Detail, type Recordings } from "patina-sdk";

function firstCard(frame: Browse | Detail | Recordings) {
  const library = createLibrary(() => frame);
  const theme = createTheme(() => frame.theme);
  const item = library.row(0);
  if (!item.visible() || !item.select()) return null;
  return <View style={{ height: theme().target }}>
    <Card theme={theme} testID="featured" label={item.title}
      command={item.select} focused={item.focused} />
  </View>;
}
```

A shell with a live reader can pass it directly to `createLibrary`. Return the same immutable frame until the offer changes. `row(i)` follows cards, episodes or recordings. Bind `play`, `options`, `nextPage` and `retry` only where offered. Handle `loading()`, `error()` and `emptyMessage()` separately when taking over the full screen.

## A virtual list instead of nine tiles

Append this helper to the first example. To try it, rename the original `mountedGuide` declaration to `tileGuide` and replace `function listGuide` with `export function mountedGuide`. In `App.test.tsx`, change both `station-0` selectors to `virtual-row-select`. The fixture has one row per guide.

```tsx
import { VirtualGuide, virtualSourceFromGuide } from "patina-sdk";

function listGuide(read: () => Guide) {
  const source = virtualSourceFromGuide(read);
  const input = createGuideInput(read);
  return <View style={{ flex: 1 }}>
    {() => read().covered ? null : !source().length
      ? <Text>{read().emptyMessage}</Text>
      : <VirtualGuide source={source} rowHeight={60} rowGap={4}
          scrollable={input.scrollable} onRowWheel={input.wheel} />}
  </View>;
}
```

The adapter exposes only rows supplied by the host. For a large catalog supply a `VirtualGuideSource` with `length`, lazy `at(index)`, `focusIndex` and `covered`. Give each row a unique stable key scoped to this catalog. Keep height plus gap fixed. `onVisibleRangeChange` reports inclusive bounds. Edge callbacks can request pages from the owner. A custom `renderRow` draws inside the existing select button.

### Past the ninth row

The host sends nine positions around the viewer's row (with `guideRows: "fill"`, enough to reach the bottom of the window) and slides them as that row moves. Append this helper to the virtual list above and use it in place of `listGuide`.

```tsx
import { createGuideWindow, GuideMoveButton, type GuideMove } from "patina-sdk";

function longGuide(read: () => Guide) {
  const page = createGuideWindow(read);
  const input = createGuideInput(read);
  const move = (name: GuideMove, label: string) => <View style={{ width: 96, height: 44 }}>
    <GuideMoveButton window={page} move={name} label={() => label} testID={name}><Text>{label}</Text></GuideMoveButton>
  </View>;
  return <View style={{ flex: 1 }}>
    <View style={{ flexDirection: "row" }}>
      {move("pageUp", "Page up")}{move("rowUp", "Up")}{move("rowDown", "Down")}{move("pageDown", "Page down")}
    </View>
    {() => read().covered ? null : !page.source().length
      ? <Text>{read().emptyMessage}</Text>
      : <VirtualGuide source={page.source} rowHeight={60} rowGap={4}
          scrollable={input.scrollable} onRowWheel={input.wheel} />}
  </View>;
}
```

Each press moves the viewer's real selection by one row or nine and tunes nothing. A button is disabled when its move is unavailable. Do not infer the end from the row count or the focused index. The focused row is centered after every move.

For a manually retained slice, `createRetainedRows(read, { id, offer })` separates outer `viewKey` from inner `offerKey`. Use an opaque host identity when available. Omit `offer` unless the token changes with every command change. Never use a visual key as authorization. Retire actions under cover.

## Gestures

Give wheel input one owner. The first example listens on the inner rows view. Phones and tablets default to native scrolling. Use `createGuideInput(read, () => "guide")` to request guide commands explicitly. Call `input.cancel()` on interruptions.

For a separate swipe area, append this helper and place `{swipeLater(read)}` above the Scroll. Keep the ordinary buttons available for keyboard and assistive input.

```tsx
import { createInputArbiter } from "patina-sdk";

function swipeLater(read: () => Guide) {
  const available = () => !read().covered && !read().columnsOpen;
  const arbiter = createInputArbiter(available);
  const offer = () => available() ? read().later : undefined;
  return <Each of={[offer()]} key={command => command}>
    {() => {
      const pan = arbiter.pan(offer);
      return <View style={{ height: 48 }} panActivation={{ direction: "left" }}
        onPanStart={pan.enabled() ? pan.onPanStart : undefined}
        onPanEnd={pan.enabled() ? pan.onPanEnd : undefined} />;
    }}
  </Each>;
}
```

Use one arbiter per region. Call `arbiter.cancel()` on interruptions. During a pan, `arbiter.focus(ref)` discards focus requests. Request focus again after the gesture if needed.

## Compose destinations in a shell

This optional helper requires a shell that supplies a navigation host. A guide plugin alone receives no native navigation ticket. Append the helper in the same file when the shell owns that integration.

```tsx
import { createExperiences, defineExperience, createNavigation,
  type NavigationHost, type OfferedDestination } from "patina-sdk";

function scheduleShell(read: () => Guide, host: NavigationHost<OfferedDestination>) {
  type Services = { guide: () => Guide };
  const nav = createNavigation<OfferedDestination>({
    scope: () => host.scope(), ticket: () => host.ticket(),
    open: () => host.open(), close: id => host.close(id),
    allowed: route => route.live() && host.allowed(route),
  });
  const shell = createExperiences<Services>({
    capabilities: ["guide"], grants: () => read().covered ? {} : { guide: read },
    open: route => nav.open(route),
  });
  const { destination, experience } = defineExperience<Services>();
  const result = shell.register(experience({
    schema: 1, id: "schedule", title: "Schedule", capabilities: ["guide"],
    destinations: [destination({
      id: "now", title: "Now", needs: ["guide"],
      render: ctx => <Text>{() => ctx.use("guide")?.().time ?? ""}</Text>,
    })],
  }));
  if (!result.ok) throw new Error(result.issues[0].message);
  return { shell, nav, registration: result.value };
}
```

Create this once per window. Offer `command={() => shell.destination("now")?.open}` to a button. Draw `nav.pages()` keyed by page object, call `page.route.render()` per mount and hide lower pages. Use `page.push(route)`, `page.replace(route)` and `page.back()` on the active page. Spread `page.focusable(contentKey)` on the focusable control to restore focus.

For the existing host rail, use the offered `read().navigation` entries and their `run` commands. The host owns modal priority and native Back. Its reactive `scope()` changes on replacement and becomes undefined on cover. `open()` must return a fresh ticket reflected immediately by `ticket()`. `close(ticket)` releases only that ticket. Losing the scope clears history. `needs` withdraws a part when a grant disappears. `wants` is optional. Use `registration.unregister()` to retire the experience. The registry composes code already in the approved bundle.

## Add pages to Patina's rail

`channelPages` needs no shell of your own. Patina supplies the rail row, page history, native Back and focus return. The host shares the catalog with a page only after its owner allowed it, so draw without channels too. Append this to an API 5 guide and pass your guide's own colors as `palette` to match it. Without `palette` the pages follow the host's colors.

```tsx
import { Card, channelPages, defineExperience, type PageServices } from "patina-sdk";

const pages = defineExperience<PageServices>();
export const channelDestinations = channelPages(theme => pages.experience({
  schema: 1, id: "desk", title: "Desk", capabilities: ["channels"],
  destinations: [pages.destination({
    id: "desk", title: "Desk", wants: ["channels"],
    render: ctx => {
      const first = () => ctx.use("channels")?.()?.rows[0];
      return <View style={{ height: 96, margin: theme().inset }}>
        <Card theme={theme} testID="first" label={() => first()?.channel ?? "Choose a group"}
          command={() => first()?.tune} />
      </View>;
    },
  })],
  components: [pages.component({
    id: "band", slot: "band",
    render: () => <View style={{ height: 4, backgroundColor: theme().accent }} />,
  })],
}), { tune: true, header: "band" });
```

`header` names the slot drawn above every page. A package can add at most four pages. An experience that breaks a rule throws while the package loads, so the previous package stays.

## Optional host services

For the local debug desktop host, export `const catalogServices = ["channels", "preview"]` from the mounted API 5 guide module. Run the launcher with `--share-catalog` alongside `--package`, `--trust-local` and the approved digest. Sharing is off by default. The host refuses provider access and live reload in this mode. Grant only the services the package uses. A package shares the app’s JavaScript engine, so review its code before granting access.

A guide may receive [services](patina-sdk/ServiceSDK.ts). Append this helper and place `{firstPreview(read)}` above the Scroll. With the starter's unprivileged frame it renders nothing.

```tsx
import { Button } from "patina-sdk";

function firstPreview(read: () => Guide) {
  const theme = createTheme(() => read().theme);
  const row = () => read().covered ? undefined : read().services?.channels()?.rows[0];
  return () => row()?.preview ? (
    <View style={{ height: theme().target }}>
      <Button theme={theme} testID="preview" label={() => "Preview " + row()?.channel}
        command={() => row()?.preview} />
    </View>
  ) : null;
}
```

In a synthetic frame, create the command once, for example `const preview = () => result.set("Previewing " + name)`, and return that function in the row. Creating a fresh closure on each accessor read retires the hit before dispatch. Replace the function when the offer changes.

Re-read the grant inside bindings. Remove stale content when the accessor returns undefined. Channel groups offer `open`. Rows may independently offer `tune`, `preview` and `record`. The media page exposes movies, shows and recordings with optional actions such as `resume`. Keep host commands separate. Never invent playback URLs or substitute tune for preview.

## Test the transition

Run the same verification command with a fresh destination. The starter checks snapshot selection, the new command at a reused position, cover, empty state and restoration. Scope selectors under `id:live` or `id:legacy`. Assert the selected content after each press. As a negative control, temporarily change the expected Hill result to River. Verification must fail before it publishes a package. Restore the assertion before packaging.
