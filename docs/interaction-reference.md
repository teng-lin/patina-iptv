# Default interaction reference

Use this checklist to compare a custom experience with Patina’s default screens. The [interaction contract](interaction.md) describes the underlying behavior and planned work. This reference summarizes implemented paths from source and tests. A listed gesture does not imply a physical device pass.

Start with the [20 priority journeys](priority-journeys.md). Use the [viewer task bank](viewer-journeys.md) for less common paths. Give the viewer a goal without the instructions in these tables.

## How to compare designs

1. Use the same generated catalog, guide time, playback state, viewport and input settings. Include duplicate names, missing logos and gaps in guide coverage.
2. Run each task separately with a keyboard, a TV remote, a mouse or trackpad, and touch. Record the OS, app version, design, physical device or simulator and input method.
3. Compare visible focus, stream requests, final selection and return destination. Repeat with an empty list and with data arriving late.
4. Record intentional differences. A one-click fullscreen design may skip the default preview step. A right-click must still leave playback alone.

| Journey | What to catch |
|---|---|
| Browse 30 channels | Wheel over names and programs in both directions. Cross the ninth row. Check timeline alignment and the original stream with autoplay off. |
| Step through cached logos | Hold Down, release, reverse. Look for a label replacing a previously decoded image. Try an invalid logo too. |
| Reorder a group | Open another group’s menu, move a row and discard. Check the original group, order and playback. Repeat and save, then reopen. |
| Change input | Switch from pointer to keys while a menu is open. Close it during a held key. Check that the next screen receives no unintended activation. |
| Return from Sports | Open a game and back out one level at a time. Check the return destination and look for unexpected changes in design. |

## Global navigation, focus and windows

Live TV is Patina’s home. The rail includes Search and Settings. Other entries depend on host and content. Mod means Ctrl on Linux and Windows or Command on macOS.

| Intent | Keyboard or remote | Mouse or trackpad | Touch | Expected result |
|---|---|---|---|---|
| Switch input | Press a key | Move or click | Touch the screen | Keys show focus and key hints. Pointer and touch hide them and reveal Back and Close on TVs. Hover leaves focus in place. Switching input keeps playback unchanged. |
| Open a destination | From groups, press Left, then Up or Down and OK or Enter | Click a rail icon | Tap a rail icon | Left from groups focuses Search. Back from groups focuses Live TV. |
| Search | Press `/` or Mod+F | Click Search | Tap Search | Search opens in the focused window. |
| Step back | Back, Escape or Alt+Left | Mouse Back or visible Back | Back button or system Back gesture where available | Cancel a pending channel number, then dismiss one layer per press. In the preview guide, Back clears a hint, returns to programs on air, then reaches groups and the rail. After reordering, focus follows the channel to its new row. Escape at the desktop root leaves the window open. |
| Choose an option | Up or Down, then OK. Back cancels | Click an option or the backdrop | Tap an option or the backdrop | The backdrop cancels. Closing the track chooser restores focus to its control. |
| Cancel a PIN prompt | Back | Click Cancel | Tap Cancel | Protected playback stays blocked. A key held across the prompt change cannot activate the screen underneath on release. |
| Edit search text | Type, move the caret or use Backspace | Click the field and paste | Tap the field and type | Letters, digits and Space edit text without changing channels or pausing. Editing ends when the software keyboard disappears, even with a floating Android keyboard (IME). |
| Change the desktop view | F fills the window. O toggles the guide overlay | Click Full screen on the play bar | Tap Full screen where available | Desktop shortcuts affect only the focused window. F preserves window size. Full screen on the play bar toggles system full screen. |
| Leave a desktop player window | Escape steps back | Click the window’s close button | Tap Close where available | Escape leaves compact mode first, then handles a dialog, system full screen or navigation. Closing a separate player stops only its stream. |

**Related tests** cover [rail focus](../crates/iptv-presentation/src/browse/tests.rs), [focus restoration](../crates/iptv-app/tests/app/accessibility_visibility.rs), [remote presses](../crates/iptv-app/tests/app/tv_remote_journey.rs), [keyboard dismissal](../crates/iptv-app/tests/app/keyboard_dismissal.rs) and [player windows](../crates/iptv-app/tests/app/guide_player_windows.rs).

**Source** includes [input modes](../crates/iptv-presentation/src/input_mode.rs), [key bindings](../crates/iptv-app/src/kit/input.rs), [shortcuts](../crates/iptv-app/src/shell/input.rs), [Back](../crates/iptv-app/src/shell/back.rs), [chooser](../crates/iptv-app/src/shell/chooser.rs), [IME visibility](../crates/iptv-app/src/kit/keyboard.rs) and [player window handling](../crates/iptv-app/src/playback/player_windows.rs).

## Live TV, groups, Favorites and Search

| Intent | Keyboard or remote | Mouse or trackpad | Touch | Expected result |
|---|---|---|---|---|
| Move rows and timeline | `Up`/`Down` (wraps ends), `Left`/`Right`, `Ch±`/`Page Up`/`Page Down` (page), `Shift+←/→` (hour), `Mod+←/→` (day), `Home` (now) | Vertical wheel/swipe scrolls channels; horizontal swipe or `Shift+wheel` pans timeline; click ruler `Now` | Vertical drag (>10 pt) scrolls channels; horizontal drag pans timeline; fling glides, system cancel stops | Updates focus or time window without tuning (`guide.autoplay=false`); a drag past 10 pt cancels pending autoplay and never chooses a cell. |
| Choose channel or program | `OK`/`Enter`; `Record` on live program | Click channel, live cell, archive cell, or upcoming cell | Tap cell (under 10 pt) | Live cell previews (second choice goes full screen); archived cell replays from start; upcoming or non-archived past cell opens details. |
| Open compact actions | `Menu`, `M`, `Shift+F10`, or hold `OK` (400 ms on release-capable remotes) | Right-click channel, cell, header title, or group | Long press target | Opens compact channel, program, or group menu without tuning; `More options` opens full actions, `Back` returns to `More options`, `Menu` closes. |
| Open and navigate group drawer | `Tab`/`Shift+Tab`, `Left` past earliest programs, or hold `Left` in guide; `Up`/`Down` wraps groups | Click group; vertical wheel scrolls groups; right-click group for options | Tap group; vertical drag scrolls; tap guide beside open drawer on iPad closes it | Switches active group or opens group options; `Menu`/`M` on single-playlist `All channels` adds a playlist; `Show favorites only` filters that group. |
| Reorder channels or groups | Open **Reorder channel** or **Reorder group** from menu; `OK`/`Enter` grabs/places, `Up`/`Down` moves one row, `Left`/`Right` jumps to ends | Drag row grip handles, then click `Save` or `Cancel` | Hold and drag row grip (auto-scrolls at viewport edges, keeps diagonal drags, drops on finger-up), then `Save`/`Cancel` | Updates draft order while keeping the playing stream alive; Favorites keep one cross-playlist order, and restoring provider order ignores replaced playlists. |
| Manage Favorites | `Red` key (fires once per hold) or channel menu **Favorites**; `OK` on empty Favorites reaches **Remove missing favorites…** | Channel menu **Favorites**; click **Review** / dismiss on missing-favorites banner | Long-press menu **Favorites**; tap **Review** / **Remove missing favorites…** | Toggles favorite without retuning; missing favorites keep their slot until removed, and non-row notice banners never trap focus or zapping. |
| Open and use Search | `/` or `Mod+F` (desktop), `Search` rail or remote key; type a query, then press Enter to leave the editor. Arrows switch `Channels`/`Programs`/`Sports` tabs and results; Back leaves editing before closing when the field owns focus | Click `Search`, type query, click tabs or results, click `Clear` | Tap `Search`, type on software keyboard (dismissing blurs field), tap tabs or results | Typed keys stay in the field without firing player shortcuts; clearing cancels stale replacements; `Back` returns to the prior screen. |

Edge-case verification covers wheel recentering without leaving Keys on momentum coast, 10 pt touch-pan direction locking and `PanAnchor` hold, remote hold cancellation across surface changes, grip auto-scroll and finger-up drop coordinates, and keyboard dismissal blur in Search.

Sources: [wheel.rs](../crates/iptv-app/src/guide/grid/wheel.rs), [input.rs](../crates/iptv-app/src/kit/input.rs), [shell/input.rs](../crates/iptv-app/src/shell/input.rs), [back.rs](../crates/iptv-app/src/shell/back.rs), [search_view.rs](../crates/iptv-app/src/screens/search_view.rs), [stores/search.rs](../crates/iptv-app/src/stores/search.rs).

Tests: [guide_nav.rs](../crates/iptv-app/tests/app/guide_nav.rs), [pointer.rs](../crates/iptv-app/tests/app/pointer.rs), [tablet_gestures.rs](../crates/iptv-app/tests/app/tablet_gestures.rs), [personalization_order.rs](../crates/iptv-app/tests/app/personalization_order.rs), [personalization_groups.rs](../crates/iptv-app/tests/app/personalization_groups.rs), [tv_remote_journey.rs](../crates/iptv-app/tests/app/tv_remote_journey.rs), [search_history.rs](../crates/iptv-app/tests/app/search_history.rs), [keyboard_dismissal.rs](../crates/iptv-app/tests/app/keyboard_dismissal.rs).

## Player and Sports hub

These are the default controls. **TV** means a TV remote; **keyboard** means a desktop keyboard. Hold needs a key that reports its release, so a desktop keyboard uses the listed stand-in. The full key tables are in the [interaction contract](interaction.md#remote-keys).

### Live video, full screen

| Intent | Keyboard or remote | Mouse or trackpad | Touch | Expected result |
|---|---|---|---|---|
| Show controls | TV: OK or Menu. Keyboard: Enter or M | Move or click | Tap | TV, mouse and touch: play bar. Enter: info card with actions. M: control strip |
| Change channel | Up/Down, Ch+/Ch−; keyboard also =/- | Play bar previous/next | Swipe up/down, or play bar previous/next | Banner at once; tunes after the switch delay |
| Previous channel | Right, or P | – | – | Swaps the last two channels |
| Pause or resume | Play/Pause, or Space | Play bar | Play bar | Same stream |
| Open channel list | Left; beside the video: hold Left or Shift+Left | Play bar | Play bar | Playback continues |
| Recently watched | TV: hold OK (strip), hold Right (list). Keyboard: Shift+Right | – | – | Nothing tunes until a channel is chosen |
| Program information | Info or I; again for details | Play bar | Play bar | Playback continues |
| Leave | Back or Escape | Back button | Back button or system Back | Closes panels first, then returns to where viewing began |
| Stop | Hold Back, or Stop | – | – | Playback ends; the guide opens |

### Channel list, tracks, recording and replay

| Intent | Keyboard or remote | Mouse or trackpad | Touch | Expected result |
|---|---|---|---|---|
| Choose from the list | Up/Down, OK | Wheel, click | Drag, tap | Plays full screen; the wheel never tunes |
| Channel actions | Menu, M or hold OK | Right-click or ⋯ | Long press or ⋯ | Compact menu |
| Audio or subtitles | Play bar → Subtitles and tracks | Same button | Same button | Chooser opens; the player stays open |
| Record live | Record, or play bar | Play bar | Play bar | Starts or stops, where recording is offered |
| Seek in a replay | Left/Right; Rewind/Fast-forward | Press or drag the timeline | Tap or drag the timeline | Arrow steps collect, then start after a pause or on OK |
| Return to live | Next, or N | – | – | Leaves the replay |

Live video has no rewind. Saved recordings use the replay controls, but have no live point to return to.

### Multiview

Open it from the play bar, or on a keyboard from the Enter card.

| Intent | Keyboard or remote | Mouse or trackpad | Touch | Expected result |
|---|---|---|---|---|
| Select a tile | Arrows | Click | Tap | Focus moves; sound does not |
| Tile menu | OK or Menu | Click the selected tile | Tap the selected tile | Pause, sound, channel and layout actions |
| Enlarge or reduce | Hold OK, or tile menu | Long press or tile button | Long press or tile button | No stream reopens |
| Leave | Back | Exit multiview | Exit multiview | The selected tile continues full screen |

### Sports hub

| Intent | Keyboard or remote | Mouse or trackpad | Touch | Expected result |
|---|---|---|---|---|
| Browse | Arrows | Wheel; sideways for time | Drag | Nothing tunes |
| Watch a live game | OK, then OK again | Click, then click again | Tap, then tap again | Preview, then full screen |
| Game options | Menu, M or hold OK | Right-click | Long press, or ⋯ in the narrow view | Game panel; nothing tunes |
| Return from a game | Back | Back button | Back | The hub, on that game |

An upcoming, finished or unconfirmed game opens its panel instead of playing. With scores hidden, a verified game with catch-up asks **How would you like to watch?** from ten minutes after the start.

### Edge tests

- [Touch](../crates/iptv-app/tests/app/touch_zap.rs): a second finger cancels a swipe; a replay ignores swipes.
- [Replay](../crates/iptv-app/tests/app/tv_replay.rs): OK starts a pending seek before it opens the bar; tracks arriving late update the open chooser.
- [Remote holds](../crates/iptv-app/tests/app/tv_remote_journey.rs), [mouse](../crates/iptv-app/tests/app/desktop_workflows.rs), [recording](../crates/iptv-app/tests/app/recordings.rs).
- Multiview [sound](../crates/iptv-app/tests/app/multiview_heard.rs) and [menu](../crates/iptv-app/tests/app/multiview_menu.rs).
- Sports [playback](../crates/iptv-app/tests/app/sports_playback.rs) and [return](../crates/iptv-app/tests/app/sports_back_to_hub.rs).

Source: [key map](../crates/iptv-nav/src/keymap.rs), [player keys](../crates/iptv-app/src/playback/player_keys.rs), [play bar](../crates/iptv-app/src/root/play_bar.rs), [channel list](../crates/iptv-app/src/screens/channels_view.rs), [multiview](../crates/iptv-presentation/src/multiview.rs), [Sports timeline](../crates/iptv-app/src/screens/sports_view/timeline.rs).

## Movies, Shows, Settings and playlist setup

On Patina’s default rail, Movies and Shows appear before setup and disappear with only M3U playlists enabled. OK also means Enter.

| Intent | Keyboard or remote | Mouse or trackpad | Touch | Expected result |
| --- | --- | --- | --- | --- |
| Browse a category | Up/Down, then Right into posters | Click category, scroll posters | Tap category, scroll posters | The grid shows matching titles. |
| Inspect a title | Arrows, then OK | Click poster | Tap poster | Details replace the grid at every width. Playback waits. |
| Watch a movie | OK on Play or Resume | Click Play or Resume | Tap Play or Resume | Playback opens full screen. Play from beginning restarts the movie. |
| Choose an [episode](../crates/iptv-app/src/screens/vod_view.rs) | From Play, ↓ to seasons, ←/→ to change, ↓ to episodes, ←/→ then OK | Click Season, then an episode | Tap Season, then an episode | Changing season selects its first episode. Activating an episode plays it. |
| Return from playback | Back twice | Click ‹ then Close | Tap ‹ then Close | Details retain the played episode. The list or shelf returns to the same title. |
| Change a setting | Up/Down chooses page, Right enters rows, OK acts | Click page then row | Tap page then row | Switches flip immediately. Back from rows returns to pages. |
| Edit text | Type, then OK or Back | Click Done or Cancel | Tap Done or Cancel | Done keeps valid input. Cancel discards the draft. Typing Space leaves playback alone. |
| Settings → Playlists | ←/→ then OK, or Menu for options | Click checkbox or More options | Tap checkbox or More options | The checkbox toggles visibility. More options lets you rename or refresh. |
| Remove a [playlist](../crates/iptv-presentation/src/library/playlists.rs) | OK on Delete | Click Delete | Tap Delete | Confirmation defaults to Keep it. Only confirming Delete removes the playlist. |
| Start setup on first run | OK on Add a playlist | Click Add a playlist | Tap Add a playlist | Source type defaults to Playlist link (M3U). |
| Submit the form | OK on Add playlist | Click Add playlist | Tap Add playlist | Invalid input focuses the first error. During import, Back or Cancel requests cancellation. |

**Edge tests.** In [library tests](../crates/iptv-app/tests/app/vod_library.rs), retry after replacing a playlist. Retry must never play from the replacement. In [Settings](../crates/iptv-presentation/src/settings/screen.rs), hide the [focused row](../crates/iptv-presentation/tests/it/settings.rs) and check that OK only restores focus. [Cancel an import with a typed guide URL](../crates/iptv-presentation/src/wizard.rs) and verify that only the matching result ends cancellation. A completed save still counts. Reopen a different [text editor](../mixed/test-editor-callbacks.py) and verify that callbacks from the old editor cannot submit its draft.
