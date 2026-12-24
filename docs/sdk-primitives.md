# Reuse NSH and the Patina SDK

NSH already owns reactivity, list recycling, scrolling, accessibility and
animation. Patina already owns selection, remote input, Back and playback.
The Patina SDK joins the two. For example, `createGuide` turns Patina's
frames into stable rows and `OfferButton` retires a press with the offer
behind it. Check this map before writing another helper.

It covers trusted desktop plugins that import `nsh`, `nsh/base` and
`patina-sdk`. For code to copy, use the
[recipes](../tools/screen-sdk/kit/RECIPES.md). If you have not built a plugin
yet, start with the [tutorial](plugin-development.md). NSH behavior was traced
at the commit in [nsh.rev](../nsh.rev), `24aaed6c`. Recheck it when that pin
moves.

## Find what you need

| Need | Use | Do not |
| --- | --- | --- |
| Values that change | `signal`, `computed`, `effect`, `cleanup` ([reactivity][reactivity]) | Copy a frame value in the component body. It is read once. |
| A short set of rows | `Each` with a `key` ([control flow][flow]) | Use `.map()` or an unkeyed `Each` over republished objects. Both rebuild every row. |
| Guide rows and their commands | [`createGuide`](../tools/screen-sdk/kit/patina-sdk/guide.ts) | Store a command and call it later |
| Rows that keep their views as the guide moves | [`createRetainedRows`](../tools/screen-sdk/kit/patina-sdk/rows.ts) with `rowKey` as the ID | Use `viewKey` for a press. That is what `offerKey` is for. |
| A long set of rows | [`VirtualGuide`](../tools/screen-sdk/kit/patina-sdk/virtual.tsx), or NSH's `List` with `keyExtractor` ([list][list]) | Keep row state inside the row function. The cell moves to another item. |
| Buttons, cards and channel tiles | [`Button`, `Card`, `ChannelTile`](../tools/screen-sdk/kit/patina-sdk/components.tsx) | Put a second action inside one. Place it beside the tile. |
| A press on your own drawing | [`OfferButton`](../tools/screen-sdk/kit/patina-sdk/targets.tsx) | Look the target up by row index on release |
| A programme timeline | [`TimelineRuler`, `TimelineRow`](../tools/screen-sdk/kit/patina-sdk/timeline.tsx) | Expect a press. Both only draw. |
| Colors and sizes | [`createTheme`](../tools/screen-sdk/kit/patina-sdk/theme.ts) | Hardcode a palette |
| Sizes for touch, remote and pointer | [`layoutFor`](../tools/screen-sdk/kit/patina-sdk/adaptive.ts) with `windowSize` | Assume that a platform implies a window size |
| Wheel and swipe | [`createGuideInput`, `createInputArbiter`](../tools/screen-sdk/kit/patina-sdk/input.ts) | Give one area two owners |
| Keep the focused row visible | `VirtualGuide` does it. Use `scrollToIndex` in a `List` and [`revealRow`](../tools/screen-sdk/kit/patina-sdk/adaptive.ts) in a `Scroll`. | Use `reveal` on a `List` row. NSH routes those through [the list][reveal]. |
| Several pages, parts or themes in one plugin | [`createExperiences`](../tools/screen-sdk/kit/patina-sdk/experience.ts) | Treat its capabilities as a sandbox |
| Pages in Patina's rail, beside a guide | [`channelPages`](../tools/screen-sdk/kit/patina-sdk/pages.tsx) | Keep a channel page or its commands. Read them in a binding. |
| Page history | [`createNavigation`](../tools/screen-sdk/kit/patina-sdk/navigation.ts) where the shell supplies its host | Expect Escape to pop NSH's [`NavStack`][nav]. See [Back](#back-and-dialogs). |
| Motion | `createMotion` ([animation][motion]) | Write a signal on every frame |
| Loading from an approved service | `resource` ([reactivity][resource]) and [ProviderSDK](../mixed/ProviderSDK.ts) | Show a reply after its screen has gone |

**Never page the guide from a list's edges.** `rowsUp` and `rowsDown` move the
viewer's selection, and NSH reports the end of a list as soon as less than one
more screen remains. Nine rows usually qualify when the page opens. To walk a
lineup longer than nine rows, use `createGuideWindow` with a `GuideMoveButton`
for each move ([recipe](../tools/screen-sdk/kit/RECIPES.md#past-the-ninth-row)).

## Lifetimes

**A component body runs once.** Bindings, `computed` and `effect` run again
when a signal they read changes. An effect created in an event handler or
timer has no owner and is never disposed, so create it in a component.
Pair every timer and listener with `cleanup`.

**A Patina frame is replaced, never edited.** Each frame brings new row
objects and new commands. Keep two identities apart.

- **What is drawn.** `rowKey` identifies a guide row while it stays among
  the supplied rows. It is absent when the host cannot tell rows apart, so fall
  back to the position. Channel labels can repeat.
- **What a press does.** Key press targets by the command itself. Never use
  `rowKey` to choose a command or a logo.

For a logo that survives new frames, call `mountedLogo` with a reader for the
current row. A row's own `logo()` belongs to one frame.

**Only the guide stays mounted.** Export [`mountedGuide`](../mixed/ViewSDK.ts)
beside `views.guide`, and NSH updates the bindings that changed. Movies, Shows
and Recordings have no mounted entry point. Their renderer runs again for each
changed frame, so local signals, scroll position and running motion start over.
`createLibrary` does not change that. Its caller has to supply a stable reader.

**A page in a navigation stack stays mounted while it is in the stack.** Lower
pages keep their signals. Popping a page runs its `cleanup`.

## Input and focus

Patina and NSH each have a focus. Draw Patina's from the frame's `focused`
fields. It decides what the remote's OK does. NSH's keyboard focus is
separate, and a guide rarely needs it.

| Action | What happens in Patina |
| --- | --- |
| `ref.focus()` on a pressable view | On desktop, Enter and Space now press that view instead of Patina's selection. `focusable={false}` keeps a view out of the tab order. |
| `keymap.bind` | The newest binding wins, so a plugin can take Escape, arrows or OK from Patina. **Do not bind keys that Patina uses.** |
| `captureKeys` | It does not override an active desktop key binding. |
| `onWheel` | A listener inside a `Scroll` takes the wheel from it. One on or around the `Scroll` only observes. The pinned Android and iOS hosts have no wheel source. |
| `inputModality()` | Reports the last input as keyboard or pointer. It does not say who owns focus. |

`createGuideInput` follows these rules. Put its `wheel()` on the view inside
the `Scroll` and its `scrollable()` on the `Scroll`. It moves Patina's
selection on desktop and leaves phones and tablets to native scrolling. When
the frame offers `wheelRows`, one call moves up to nine rows.

While a rail destination is open, Patina releases its desktop navigation
keys, so Tab and Enter reach the page. Back stays with Patina. The rules are
in [shell input](../crates/iptv-app/src/shell/input.rs) and
[NSH's key matching][keymap].

On Android the window root captures the remote's keys before a plugin's
focused view can use them. The Back key is never captured.

## Back and dialogs

Patina binds Escape on the desktop. That changes how the NSH components
behave inside a plugin.

| Component | Escape in a plain NSH app | Escape while the host binds it |
| --- | --- | --- |
| `NavStack` | Pops the page | The host's Back runs. The page stays. |
| `Dialog` from [`nsh/base`][base] | Closes | The host's Back runs. The dialog stays. |
| `Overlay` without `onCancel` | Ignored | The host's Back runs |
| `Overlay` with `onCancel` | Calls `onCancel` | Calls `onCancel`. The host never sees the key. |

A stack or dialog therefore needs the host to tell it about Back. What you get
depends on the entry point.

- **A rail destination (API 6)** has working history. Call the frame's
  [`open(id)`](../mixed/DestinationSDK.ts) to show another installed
  destination above this one, and Back returns. Spread `focusable(key)` on a
  control to give it the keyboard focus again on return.
- **A channel page (API 5)** works the same way. `channelPages` turns an
  experience into `channelDestinations`. The view stays mounted for the whole
  visit, also below another page. Channels and commands leave it meanwhile.
- **A guide (API 5)** receives no navigation host, so `createNavigation` has
  nothing to connect to. Use the frame's commands. `pageRoute` opens TV Guide
  or leaves it.
- **A shell** supplies `createNavigation` with a host, as
  [Destinations](../mixed/Destinations.tsx) does. Covering the page closes its
  whole history.

`Dialog` and `Drawer` from `patina-sdk` are only labelled panels with a close
button. They do not trap focus, block what is behind them or handle Back.

Omit `onCancel` on an overlay that Patina should close. Android uses a
[different order][android-back]. A dialog goes first, then Patina's Back
listener, then the stack. See [Patina's Back routing](../crates/iptv-app/src/shell/back.rs).

## Theme, text and motion

A frame supplies four colors in [`Palette`](../mixed/ScreenSDK.ts), which are
`accent`, `background`, `text` and `muted`. `createTheme` derives the rest,
including surfaces, borders, a danger color, spacing, text sizes and a target
size.

| Mode | Result |
| --- | --- |
| `inherit` (default) | Follows the palette and ignores your tokens |
| `extend` | Your tokens over the palette. Colors that would be hard to read are adjusted. |
| `replace` | Your complete theme. If any token is missing, invalid or hard to read, the whole theme falls back to `inherit`. |

- Use opaque `#RGB` or `#RRGGBB` colors.
- Create the theme once per mount and call it inside bindings. A palette
  change then does not remount the page.
- **The viewer's accent does not reach API 5 and 6 frames yet.** The
  [slot](../mixed/ScreenSlot.tsx) accepts a live palette, but the
  [bundled shell](../mixed/Lab.tsx) does not pass one. Those frames carry
  Patina's default colors. API 4 guide frames carry the viewer's accent.
- **Do not call `setTheme`.** It [replaces the theme][settheme] for the
  whole app, including Patina's bundled screens.
- NSH's `token()` reads the NSH theme. It does not contain Patina's palette.
- Text follows the system font scale. Neither `layoutFor` nor `createTheme`
  takes one, so leave room for larger text in fixed-height rows.
- `createMotion` honors reduced motion. Transitions, animated values and
  keyframes [play as written][reduced]. Time those with the theme's
  `motionMs`, which becomes 0 under reduced motion. It is also 0 until you
  set it.

## Services

A plugin acts through the commands it is given. A missing command means the
action is unavailable. Patina stamps each frame with a
[surface, mount and version](../crates/iptv-app/src/shell/mixed/session.rs)
and refuses a command from an older one. `pageRoute` is the exception. It
stays valid while rows change, until the route itself changes. It is also
present when it can do nothing, so use `switchPage` to decide whether to draw
the button as enabled.

### Ask for the catalog

A mounted guide can browse channels, movies, shows and recordings without
moving the viewer's page. Two things must agree.

1. The plugin names what it uses.

   ```tsx
   export const catalogServices = ["channels", "tune", "media", "resume"];
   ```

2. The person starting Patina passes `--share-catalog` to
   [`launch_view.py`](../tools/screen-sdk/launch_view.py). It works only in a
   desktop debug build, and not together with provider access.

| Name | Gives |
| --- | --- |
| `channels` | `services.channels()`, with groups first, then the channels of one group |
| `tune`, `preview`, `record` | Those commands on a channel, where the host allows them. Each also needs `channels`. |
| `media` | `services.media()`, with movies, shows and recordings |
| `resume` | Play from the saved place, on movies and recordings only. Needs `media`. |

Read `read().services` inside a binding every time. It is absent without a
grant, in every window but the main one, and while Patina covers the guide or
its group columns are open. When it returns, it is a new object and the old
commands stay dead. The types are in [ServiceSDK](../mixed/ServiceSDK.ts) and
the grant is in [GuideServices](../mixed/GuideServices.ts).

### What is available

| Service | Available now | Limit |
| --- | --- | --- |
| Live TV | The guide frame | [Nine rows](../crates/iptv-app/src/guide/header/model/lineup.rs) around the selection |
| Channels | [Catalog service](../crates/iptv-app/src/shell/services/catalog.rs) | 24 entries a page. No search, logos or channel IDs. Hidden and locked channels are left out. |
| Movies, shows, recordings | [Media service](../crates/iptv-app/src/shell/services/media_catalog.rs) | Movies and shows load 80 at a time, up to 800 each. No search or artwork. Locked titles are left out. Shows cannot be played from it. Recordings require a channel in the current guide from the same source. |
| Playback | [`tune`, `preview`, `record`, `resume`](../crates/iptv-app/src/shell/services/playback_service.rs) | Checked again when pressed. No playback of a URL. |
| Network and audio | The [provider experiment](../tools/screen-sdk/README.md#provider-transport-experiment-on-linux) | Linux debug builds, one approved origin |
| `Storage` | Available [without a grant][storage] | Shared with Patina's own UI. Prefix your keys. |
| Links, clipboard, file picker, notifications | [Not granted](../crates/iptv-app/src/main.rs) | Calls fail with `ERR_ACCESS_DENIED` |

Grants limit the APIs, not the code. A plugin still shares one JavaScript
engine with Patina's UI. The capabilities in `createExperiences` only keep
honest modules to what they declared.

## Live reload

`nsh run` and `nsh dev` [replace changed modules][hmr] in a development
bundle. Top-level signals and navigation stacks keep their state. That works
for a preview app run with the NSH CLI, not for a plugin inside Patina.

Inside Patina, `Plugin.js` is a chunk of a release bundle. NSH evaluates a
chunk once and [ignores a second copy with the same name][chunks]. Patina's
[reloader](../mixed/PluginReload.ts) therefore loads each new build under a new
name.

The pinned Linux backend needs a chunk loader. The [development host builder](../tools/screen-sdk/dev/README.md)
applies it to a private copy of NSH. Use `launch_view.py --dev-reload` and
submit each reviewed build with [`reload_view.py`](../tools/screen-sdk/reload_view.py).
The launcher keeps catalog sharing and live reload in separate sessions.

- Only API 5 packages can be replaced. The plugin loses its own state.
- A build that fails to start or to draw gives way to the view before it.
  An error in a press handler does not.
- Timers and effects made at the top level of an old build keep running, and
  old modules stay in memory. After 64 builds, restart.

## Performance

- Keep rows shallow and read each field in its own binding.
- Mounted rows depend on the viewport. In a headless probe, two 200-point
  lists of 10,000 rows each created 16 cells. A jump to row 9,000 created
  no more.
- `VirtualGuide` reads rows on demand, but it needs a source. The guide frame
  has nine rows, or enough for the window with `guideRows: "fill"`, and the
  catalog 24 a page. `createGuideWindow` walks the guide
  one explicit move at a time.
- Compare `app.workCounts()` in a headless test, or run
  [`nsh test --trace`][trace]. Operation and mount counts are repeatable.
- Headless time is not frame time. Use the
  [performance journeys](testing.md#reproducible-performance-journeys) and a
  real device before claiming that something is smooth.

## What headless tests cannot settle

The Escape, focus and list results above come from the pinned CLI's headless
Linux mode. They do not cover GTK, AppKit or Win32. The headless Android mode
did not apply `captureKeys`, so test remote keys on a device. Follow
[test stability](test-stability.md) for the tests themselves.

[reactivity]: https://github.com/longbridge/nsh/blob/24aaed6cad66d4456cbaae5145694dd9c1aafae0/website/docs/reactivity.md#what-runs-and-when
[resource]: https://github.com/longbridge/nsh/blob/24aaed6cad66d4456cbaae5145694dd9c1aafae0/website/docs/reactivity.md#resource
[flow]: https://github.com/longbridge/nsh/blob/24aaed6cad66d4456cbaae5145694dd9c1aafae0/website/elements/control-flow.md#choosing-a-key
[list]: https://github.com/longbridge/nsh/blob/24aaed6cad66d4456cbaae5145694dd9c1aafae0/website/docs/lists.md#how-recycling-works
[reveal]: https://github.com/longbridge/nsh/blob/24aaed6cad66d4456cbaae5145694dd9c1aafae0/website/docs/scrolling.md#revealing-a-view
[nav]: https://github.com/longbridge/nsh/blob/24aaed6cad66d4456cbaae5145694dd9c1aafae0/website/docs/navigation.md#the-stacks-state
[android-back]: https://github.com/longbridge/nsh/blob/24aaed6cad66d4456cbaae5145694dd9c1aafae0/website/docs/navigation.md#the-android-back-button
[base]: https://github.com/longbridge/nsh/blob/24aaed6cad66d4456cbaae5145694dd9c1aafae0/website/modules/nsh-base.md#nshbase
[motion]: https://github.com/longbridge/nsh/blob/24aaed6cad66d4456cbaae5145694dd9c1aafae0/website/docs/animation.md#motion
[reduced]: https://github.com/longbridge/nsh/blob/24aaed6cad66d4456cbaae5145694dd9c1aafae0/website/docs/animation.md#reduced-motion
[settheme]: https://github.com/longbridge/nsh/blob/24aaed6cad66d4456cbaae5145694dd9c1aafae0/website/modules/nsh.md#settheme
[keymap]: https://github.com/longbridge/nsh/blob/24aaed6cad66d4456cbaae5145694dd9c1aafae0/crates/nsh-core/src/keymap.rs
[storage]: https://github.com/longbridge/nsh/blob/24aaed6cad66d4456cbaae5145694dd9c1aafae0/website/docs/sandbox-and-capabilities.md#storage
[hmr]: https://github.com/longbridge/nsh/blob/24aaed6cad66d4456cbaae5145694dd9c1aafae0/website/docs/dev-server-and-debugging.md#hot-module-replacement
[chunks]: https://github.com/longbridge/nsh/blob/24aaed6cad66d4456cbaae5145694dd9c1aafae0/crates/nsh-js/src/chunks.rs
[trace]: https://github.com/longbridge/nsh/blob/24aaed6cad66d4456cbaae5145694dd9c1aafae0/website/docs/testing-and-trace.md#tracing-with---trace
