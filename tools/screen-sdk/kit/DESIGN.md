# Patina design system

Give the viewer a task before showing controls. In the [native gallery](gallery/README.md),
try “Keep Cedar playing, find what follows Workshop, then pin that channel.”
If someone presses a station to see its schedule and changes playback, revisit the
interaction before adjusting colors.

Start with [the interview and mockup](starter/AGENTS.md) and [input conventions](CONTROLS.md). Use the kit directory
for these commands. Reference lookup works offline with Python alone. Preview
runs trusted TSX using the [pinned NSH tools](README.md).

```sh
python3 -B design.py components
python3 -B design.py component ChannelTile
python3 -B design.py controls desktop
python3 -B design.py controls mobile
python3 -B design.py controls tv
python3 -B design.py tokens
python3 -B design.py themes
python3 -B design.py patterns
python3 -B design.py preview
python3 -B design.py preview --interactive
python3 -B design.py preview starter/Plugin.tsx
python3 -B design.py audit --example > review.json
python3 -B design.py audit review.json
```

The example starts incomplete. Store generated test evidence beside the report.
The audit checks declarations and file presence. Read the evidence yourself.
A playground result cannot establish what a remote, touch screen, screen reader
or stream actually did. Keep personal listings and credentials out of reports.

## Tokens

Read the current theme inside bindings. Sizes are logical points.

| Role | Fields | Rule |
| --- | --- | --- |
| Canvas | background, surface, border | Keep a stable station column across focus changes. |
| Type | text, muted, bodySize, titleSize | Leave the full title available when a cell clips. |
| Emphasis | accent, onAccent, danger | Pair the accent fill with its own ink. Label destructive actions. |
| Input | hover, pressed, focusRing | A remote user must see focus without a pointer. |
| Playback | playing, selected, live, nowIndicator | Use ▶ for playback, ✓ for an independent choice, LIVE for schedule status. The timeline cursor follows the browsed time. |
| Geometry | radius, gap, inset, target | Reserve target space before adding secondary controls. |
| Motion | motionMs | Honor reduced motion. Never use animation completion to grant a press. |

The five state colors are optional on hand-built legacy themes. Use createTheme
to resolve them. Check the same row on light, dark, hover and pressed surfaces.

## Themes

Inherit the viewer palette by default. Create this reader once inside mountedGuide.

```tsx
const theme = createTheme(() => read().theme);
```

For a larger remote layout keep the host colors and change only sizing.

```tsx
const theme = createTheme(() => read().theme, () => ({
  mode: "extend", tokens: { target: 56, bodySize: 20, titleSize: 28, gap: 12 },
}));
```

Use replace only with a complete, validated palette and geometry. Invalid
replacements fall back to inheritance. Switch Theme during the same journey.
The focused row, playback marker and available actions should stay put.

## Patterns

- **Find a group.** Show the destination beside its action. On a remote, show a hold hint only when that binding works. A passive hint must never consume Back. Confirm a short Left still browses earlier listings.
- **Look ahead.** Pair TimelineRuler with TimelineRow. Show a clear route to Now. Cross midnight and return without opening a second stream. Keep today's clock off a different day's date.
- **Browse a shelf.** Use Card with separate Options. Keep scroll offsets across clock refresh. The first drag must move the shelf, and the next deliberate key must reveal its target.
- **Take control.** Bind createGuideInput(read) once per mounted schedule. Put scrollable on Scroll and onWheel on the inner rows. Retire fractional distance on ownership changes. Try wheel → Down, wheel → Back, then a fresh wheel step. Check again after motion settles.
- **Leave and return.** Let the host close the topmost panel. Return focus to the owner. Test a held press across a cover and a same-name channel replacement. Only a fresh press may act.

See [tested recipes](RECIPES.md) for paging, libraries, gestures, services and composition.

## ChannelTile

Separate what is playing from where the viewer is looking.

```tsx
<ChannelTile theme={theme} testID="station" command={slot.select}
  label={() => [slot.playing() ? "Playing" : "", slot.channel(), slot.title()].filter(Boolean).join(", ")}
  focused={slot.keyFocused} playing={slot.playing} />
```

Localize the label. Pass selected only for a distinct choice such as a pin.
Each supplied marker reserves bodySize + gap, even when off. Move focus to B
while A plays and C is pinned. A keeps ▶, B gets the ring and C keeps ✓.

## OfferButton

Keep the accessible hit tied to the current command.

Place in a sized parent. Supply testID, label and the command getter directly.
Use command={slot.select}, never a stable wrapper that looks up a replacement
on release. Children are decorative. Use a sibling for Options. Press, replace
the listing, release, then try a fresh press. Only the last press may act.

## Button

Present a single action with a visible name.

Pass theme, testID, label and command. A missing offer disables the action.
Use the host label for Now. Its disappearance should leave focus on the guide.

## Card

Show richer information with a single activation target.

Supply the Button props. Custom children fill the slot. Describe programme and
action in the label. Try a blank programme with Options unavailable and verify
that no unrelated action fires.

## Drawer

Expose navigation without losing the underlying place.

Pass theme, testID, title and close getters, plus a localized closeLabel.
Mount while open. The host must isolate underlying actions and restore focus.
Check Back, then reopen and try Close.

## Dialog

Ask for a decision and preserve a safe way out.

Use Drawer props. Put initial focus on the reversible choice. Confirm that
Back cancels, closes only this layer and leaves the playing stream alone.

## TimelineRuler

Align time marks with the programme rows.

Pass theme, time and compact getters. Match TimelineRow's width and inset.
Verify the same half-hour boundary in compact and wide layouts across midnight.

## TimelineRow

Display current and next programmes without an extra hit.

Supply the ruler props with row={() => read().rows[index]}. Provide the
station action separately. Check a missing listing, a gap and a long title.

## VirtualGuide

Mount a bounded part of a large list.

Use source and rowHeight. For a nine-row host use virtualSourceFromGuide.
Reserve edge callbacks for explicit data sources. Opening a short page should
never advance the guide. Verify a jump to the last item and back to the first.

## GuideMoveButton

Move by an offered row or page.

Supply window from createGuideWindow, move, label and testID. Use rowUp,
rowDown, pageUp or pageDown. Provide visible children. Check both ends,
including where keyboard focus goes when a command becomes unavailable.

## DefaultGuideHeader

Keep the preview and channel information visible while browsing. Use the host's current action for Now.

## DefaultGuideRuler

Use the same time window as the grid. Draw the live marker independently of the focused programme.

## DefaultGuideEmpty

Explain the empty state and preserve the offered recovery action.

## DefaultMediaBrowse

Keep the host's list order and restore the focused item after closing details.

## DefaultMediaDetail

Render the current title and available actions. Opening details must leave playback unchanged.

## DefaultMenu

Preserve long press, context actions and keyboard activation. Bind each row to its original action.

## DefaultDescription

Keep Close reachable when the description scrolls. Back returns to the previous selection.

## DefaultPlayBar

Use the transport actions supplied for the playing stream. Preserve disabled controls and accessible labels.

## DefaultPlayBarHeader

Show the playing title and next programme independently of Guide focus.

## DefaultRailItem

Distinguish the current destination from keyboard focus and preserve the destination label.

## DefaultRecordings

Keep delete confirmation separate from row activation. Preserve pending and failed states.

## DefaultSearchTitle

Display the current search context and retain the host's close action.

## DefaultSearchHint

Keep the host's input guidance visible when the query is empty.

## DefaultSearchHistoryHeading

Use the localized history heading above recent queries.

## DefaultSearchControls

Keep Clear distinct from Close. Changing tabs must retire actions for earlier results.

## DefaultSearchResultsChrome

Keep result headings and status synchronized with the active query.

## DefaultSearchRow

Draw one result or recent search from the resolved colors, sizes and corner radius in its props.
The host already chose the badge color and focus fill for the window that owns the row. Don't
recompute either from the accent. The native row keeps the press, focus and spoken label, so add
no controls here.

## DefaultSportsBody

Preserve the host's loading, empty and failed states as fixtures change.

## DefaultSportsPreview

Present the supplied preview while keeping the active stream independent of focus.

## DefaultSportsRail

Retain the supplied item identity when activating a league or tab.

## DefaultSports

Pass the original projected item to the offered callback. Only the host can authorize playback.

## DefaultConfirmation

Keep cancel and confirm distinct. Preserve disabled buttons, the focused row and its reveal callbacks.

## DefaultGameCheck

Show only offered choices for the current game. A later candidate has its own callbacks.

## DefaultInfo

Display channel, title and badges above playback. Keep rates and next programme in the footer.

## DefaultMissing

Explain missing favorites. Offer Review and Dismiss only while the host supplies the actions.

## DefaultMultiviewControls

Use the supplied tile controls and labels. Leave the video surfaces in their host positions.

## DefaultMultiviewMenu

Distinguish the selected tile from keyboard focus. Forward presses using the row's own callback.

## DefaultPip

Keep Back, Close and sound controls in the supplied order and preserve the audio badge.

## DefaultPlayerPanels

Preserve dimmed actions that can explain a limit when pressed.

## DefaultRecovery

Preserve scroll reveal, the focused recovery action and disabled states during recovery.

## DefaultStatus

Keep the status text and retry control over the existing player. Display the diagnostic detail slot as supplied.

## DefaultToast

Show a passive, non-interactive notice for the lifetime chosen by the host.

## DefaultLibrary

Keep the scroll position across updates and reveal the focused action when keyboard navigation resumes.

## DefaultPlaylistsHeader

Show only the supplied labels and preserve the host's detail slot for private provider information.

## DefaultPlaylistsModal

Keep masked fields in the supplied slot. Respect disabled actions and the current confirmation selection.

## DefaultPickerTitle

Use the offered title and guide assignment instructions above the existing list.

## DefaultPickerActions

Bind each action to its own callback and leave focus in the picker until the host closes it.

## DefaultInspect

Keep the inspected time range, loading status and navigation actions synchronized.

## DefaultActionToast

Keep the action label and focus state supplied by the host. Invoke the offered callback when pressed.

## DefaultChannelPreview

Show the supplied channel, programme and time. Keep the swipe presentation tied to the current preview.

## DefaultChooser

Distinguish keyboard focus from checked state. Forward each enabled row to its own callback.

## DefaultCustomGroups

Keep the group summary and the focused row visible. Use the supplied layout and press callbacks.

## DefaultFavoritesHeader

Show the supplied title and hint alongside the host's toolbar actions.

## DefaultFavoritesMenu

Keep the message and supplied confirmation buttons together. Forward actions through the host's buttons.

## DefaultGuideSourcesHeader

Keep the source hint and status notice visible with the labeled Close action.

## DefaultGuideSourcesModal

Use the supplied modal kind and focused action. Keep confirmation and destructive actions distinct.

## DefaultOrganizationHeader

Show the scope and visibility summary. Use the host's Close affordance when offered.

## DefaultOrganizationControls

Render the supplied organization buttons together and preserve their focus behavior.

## DefaultRemoteEditor

Keep the current binding rows and pending confirmation distinct. Use the host's callbacks for both.

## DefaultSpotlight

Render the supplied Sports content and optional expanded rail. Leave the underlying player mounted.
