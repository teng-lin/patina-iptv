# TV design rules

**Status: proposal, awaiting the owner's approval.** These rules cover Android TV with a D-pad remote. They add to
the [interaction contract](interaction.md), which decides what each action does, and to the
[kit controls](../tools/screen-sdk/kit/CONTROLS.md). Where they disagree, the interaction contract wins.
The Built-in layout is the starting point. Cinema and UHF are not offered on TV until they meet these rules.

## The viewer
Sits about 3 m away, holds a remote with a D-pad, OK and Back, and often Menu. No pointer, touch or keyboard.
Holding a key or Menu may be missing, so neither may be the only way to do something.

## Focus
1. Exactly one item is focused on every screen, from the first frame. The first key press acts; it never just "wakes" focus.
2. Focus is obvious from the sofa: a change of fill or size, not colour alone and not only a thin border.
3. Each direction has one predictable target, the nearest item that way. No diagonal jumps, no wrapping between areas.
4. Moving one way then back returns to the item you left.
5. Reopening or returning to a screen restores its last focused item. A removed item hands focus to its neighbour.
6. A clock tick, a data refresh or a logo loading never moves focus or scroll.
7. A dialog or panel takes focus, keeps it until closed, then returns it to what opened it.
8. Empty, loading and error states still have a focused way out.

## Keys
9. Up and Down move between rows. Left and Right move within a row or in time.
10. In the guide, a short Left shows earlier programmes and opens Groups only at the boundary.
11. OK chooses. Menu, or a supported long OK, opens more actions, and each action also has an ordinary route.
12. Back closes one layer, then goes to the previous place. Repeated Back reaches Live TV's start and then leaves the
    app without a loop or confirmation.
13. Every visible item can be reached with the D-pad. No swipe, hover or drag is needed.
14. No on-screen Back or Close button: the remote has Back.

## Layout
15. Design at 960 x 540 dp. Keep text and focused items at least 48 dp from the sides and 27 dp from top and bottom.
    Backgrounds and partly shown rows may run to the edge.
16. Body text is at least 14 sp. Titles that identify a channel or programme are larger; put the distinguishing words first.
17. One main task per screen. Keep nesting shallow, and the side menu reachable by a straight path.
18. Show fewer rows with readable titles rather than more rows of clipped ones. Never stretch a few rows to fill.
19. The playing channel, the focused channel and "now" are three different marks.

## How a TV change is accepted
An agent must do all of these; passing tests alone is not enough.
1. Walk the screen on a TV emulator with D-pad keys only and save a screenshot for each press.
2. Open the screenshots and describe what a viewer sees. Check every rule above that the screen touches.
3. Record a focus map: from each item, where each key goes. No lost focus, dead end or one-way move.
4. Get a second agent, told only the viewer's goal, to try it.
5. Show the owner a mockup before a layout change, and the build before release. Emulators do not settle how a real
   remote and television feel.

## Sources
- [Android TV navigation](https://developer.android.com/design/ui/tv/guides/foundations/navigation-on-tv): D-pad movement,
  reachability, Back, no on-screen Back button, straight paths.
- [Android TV layouts](https://developer.android.com/design/ui/tv/guides/styles/layouts): 960 x 540 canvas and safe area.
  That page also gives 58 x 28 dp; we use 48 x 27 as the minimum.
- [Fire TV design guidelines](https://developer.amazon.com/docs/fire-tv/design-and-user-experience-guidelines.html):
  visible focus, safe zone, 14 sp body text.

Rules 4 to 8, 18 and 19 are Patina's own; the pages above do not state them.
