# Design a guide someone can use from the couch

Start with Patina’s Built-in guide. Find one task the viewer wants to do better. Compare the familiar version with one small change before proposing a new layout. Keep Built-in if it works better.

For a new design, use the interview below. For a specific request, skip questions the viewer has already answered and reproduce the problem first.

If the kit is available, use its local design reference. Run `python3 -B "$KIT/design.py" components` and look up the relevant control with `component ChannelTile` or another listed name. Read `patterns` for the input and exit checks. Show the [comparison](guide-review.html) before coding. With the pinned preview tools, run `python3 -B "$KIT/design.py" preview --interactive` for the native gallery. Use `preview Plugin.tsx --interactive` from the project directory for your own guide. Only run trusted code.

## 1. Interview one decision at a time

Read the brief and existing answers first. Start with the first unanswered question below. Ask **one question per turn**, explain the tradeoff in plain language, and offer a recommendation. Adapt the next question to the answer. Usually three answers are enough.

1. **“Think about the last time you opened live TV. What were you trying to do, and where did you get stuck?”** If they say “make it cleaner”, ask what they would remove first or what they could not find.
2. **“Which device do you reach for most, and how do you control it?”** A remote across a room favors larger type and predictable focus. A tablet needs a drag that starts on a card to scroll on the first try. Choose the primary device.
3. **“While the game keeps playing, would you rather compare six channels at once or read more about the highlighted programme?”** Recommend a compact schedule for comparison or a detail panel for browsing. Use their actual example.
4. **“You moved down two rows. What should OK do, and where should Back take you?”** Walk through interruptions, including an open menu. Check the host's actual commands before promising tune, preview or details.
5. If answers conflict, show the cost. “Keeping the preview this large leaves room for three rows. Would you shrink it or show fewer channels?” Resolve only choices that change the design.

Stop asking when you can summarize the task, input, expected outcome and exit in one sentence. If the viewer asks for an immediate draft, use explicit, reversible assumptions. Never ask them to choose an SDK primitive. Do not ask for a provider password or use a personal profile for a mockup.

### Generate the alternatives and wait for a choice

For an installable guide, translate the viewer’s own words into the four
choices below. Ask only about missing decisions, one per turn. Use the
viewer's last example to explain each tradeoff.

- Is comparing channels or reading one listing more important? Use
  `--priority compare` or `--priority read`.
- Which control do they actually use? Set `--input remote`, `keyboard`,
  `touch` or `mouse`.
- Would they give up a row for larger text? Use `--density compact` or `large`.
- Keep the app colors by default with `--accent system`. Offer `mint` or
  `amber` if they want a different highlight.

Run `python3 -B "$KIT/design.py" interview my-study` with those flags.
Keep free-form notes and private data out of the command. For a quick
unsaved comparison only, `design.py personalize` still works.

Show both printed links or walk through the two generated native previews.
Ask the viewer to find what follows doubles on Field 2 while North plays.
Observe the first wrong turn. Ask which design to keep and why. The browser
simulates playback. Confirm the layout with the printed native preview
command when possible. If neither works, revise the brief and try again.
A recommendation or first-opened link is never a selection.

Once the viewer chooses, run the printed build command with LAYOUT replaced
by `schedule` or `details`. Hand over the project, view and pin. Verify the
actual host controls in section 3. Report any missing device checks.
A preview choice gives no permission to install or apply a guide. For an approved gallery trial,
use a disposable profile, note the active guide and verify the route back to
Built-in before switching. Apply saves a choice. Restore the previous guide
after comparison and confirm **Active**. If the viewer wants to keep Built-in,
stop there.

## 2. Learn what already works

Use a disposable profile and generated listings. Walk the same route on the viewer’s primary input. Check whether an existing setting solves the problem. If you only have the SDK, use a viewer-supplied example with private details removed or mark the baseline as unverified. The starter and playground simulate only part of Patina.

Record three things before drawing anything.

- **Keep.** Name two things the viewer relies on. In Built-in, aligned channel names and time columns help people scan, and the header can show the full title when a narrow cell truncates it. Preserve those benefits even if the styling changes.
- **Observe.** Write down the first unexpected action and what happened. “Left moved the schedule earlier when I wanted Groups” is useful evidence. “The sidebar is confusing” still needs a concrete example.
- **Predict.** State the smallest change and how to tell if it helps. “A visible Groups affordance should let the viewer reach Favorites on the first attempt without moving the schedule.” Check that this action is offered and reachable on the current input.

### Worked example for a remote

Give the viewer this task without naming the controls. “Keep the news playing. Find what follows the match on another channel, then return to the news.”

| Moment | Preserve | Try only if the viewer hesitates |
| --- | --- | --- |
| They first enter the guide | Current group, playing station and visible focus | Identify the playing station with text or an icon separate from the focus highlight. |
| They scan into the future | Row alignment, full focused title and playback | Show the date and start time beside the focused title when looking ahead. |
| They want to return | Host Back behavior and previous place | Make the offered Now action easier to find when away from the current time. Returning to the current time and returning to the playing station are different operations. |

Choose **one** row for the first experiment. Treat the suggestions as hypotheses. Keep the viewer’s preferred density, palette and terminology unless one of them caused the problem.

## 3. Show the choice before investing in code

For an existing guide, show A as the unchanged experience and B as the proposed change. For a new design, try the [interactive comparison](guide-review.html) or make two sketches for the actual brief. The HTML sample compares two simulated layouts. Neither represents the Built-in guide. Its OK button opens details only in the simulation. In Patina’s preview layout a live selection can start a preview, and choosing the playing channel again can enter full screen. Use the same channel order, time, long title, missing logo and schedule gap in both. Change one consequential decision, such as how much space the focused programme gets. Label simulated actions. Include the smallest requested viewport.

Show **playing A, browsing B** in both. Keep the playing indicator on A when focus moves. Make the selection obvious by shape or text as well as color. Show what happens after the first Down, after opening a menu, and after Back. A static mockup needs separate frames for these states.

Hand the viewer the controls without coaching. Ask one task question, such as “Can you find what follows the match and return without changing channels?” Observe the first wrong turn. Then ask which version helped and why. Revise it once and show the same task again. If nobody can review, record that assumption and keep the prototype reversible. Never describe an agent's own inspection as viewer approval.

## 4. Make one journey feel right

- **First glance.** At the intended viewing distance, identify the playing channel, focused channel, current programme and next programme. Put the distinguishing words first. Two feeds named “Sports HD” need a visible difference. Preserve channel numbers or recognizable text when logos are missing.
- **First action.** The first tap or Down works once, even during a refresh. Pick one dominant action. A toolbar, selected filter, focused row and primary button all using the same bright fill compete for attention. Let the host theme set the accent. Check light and dark.
- **Movement.** Keep the header still while browsing rows. Give each gesture one scroll owner. Preserve the offset through a clock or logo update. Reveal focus when keyboard navigation resumes. Label “Next channels” separately from “Later” and the “Up next” column. Remove duplicate page controls when one reachable control suffices.
- **Recovery.** Back closes the topmost layer, then returns to the previous surface with focus restored. Confirm a route to Live TV and Settings and a way back to Built-in. A user who cannot find the exit is blocked even if a hidden shortcut works.
- **Discoverability.** After enabling a feature, tell the viewer exactly where it appeared. For example, “Open News in the sidebar.” Verify that destination beside every supported guide. Explain when content comes from the current group.

### Choose controls by input

Read `python3 -B "$KIT/design.py" controls` before choosing interactions.
Run the relevant walkthrough for each supported input. Record the exact
action, visible response and next focus target. Use separate evidence for
desktop keyboard and mouse. A click cannot prove that Enter works.

| Primary input | Familiar starting point | First interruption to test |
| --- | --- | --- |
| Desktop keyboard | Arrows, Enter, Home, Tab for Groups, Escape | Open a menu and return to the row |
| Desktop mouse or trackpad | Click, right-click, vertical channels, sideways time | Wheel then Down before settling |
| Phone or tablet touch | Tap, hold, swipe, visible controls | Drag from a card and release at a boundary |
| TV remote | D-pad, OK, one layer per Back | First Down and return from Groups |

Ask what the viewer expects when switching inputs. Keep the playing marker
when the key ring disappears. Repeat the test with remapped keys where
available. Record unsupported actions rather than inventing gestures.

## 5. Preserve the interaction when wiring the SDK

Keep the API 5 snapshot entry when using a mounted guide. Follow the kit's RECIPES.md. Use the real host's offered actions and labels. The presence of a select callback alone does not prove what OK does. Leave global Back and Escape to the host. Keep keyboard simulations in App.tsx.

Cinema and UHF taught us to retain visual rows while replacing interactive targets. Pass the current offer getter to OfferButton. Never dispatch the latest occupant of a slot from an old press. Hold on A, refresh the frame to B, then release. Neither action should fire. A new press on B must work once. Repeat with the drawer open, a disabled channel and a long press. Covered controls must also be unavailable to assistive technology.

A frame can contain only nine rows. Check the ninth-to-tenth transition, the final channel and the first reverse step. Never page just because a short list mounted. Use explicit host offers. Test the first horizontal swipe on Home and the first vertical swipe in Guide. Test wheel over names and programmes, including small deltas. Measure motion as well as handler time. Pixel scrolling and moving a channel selection are different tasks.

## 6. Review the rendered result and report evidence

From the project directory, with KIT and local tools set as in the kit README, run the following on trusted source with a fresh output path.

```sh
python3 -B "$KIT/playground/launch.py" Plugin.tsx --interactive
python3 -B "$KIT/verify.py" . local.my-guide ../review-view
```

Use the project's real ID. If the development host is unavailable, omit --interactive and record that visual inspection remains open. Playground controls simulate changes. They cannot prove remote delivery, real playback or host Back.

| Try this | What to observe |
| --- | --- |
| Open Guide from Home once | A guide-only marker appears and Home disappears. Cinema's Later button existed on both pages. |
| Browse eight channels while watching | The stream stays on A. Check again after at least 600 ms and after Back. |
| Hold Down, reverse, open and close Options | One visible focus, no jump, no activation behind the menu. |
| Swipe, wait for a refresh, use a key | Offset survives the refresh. The focused row becomes fully visible on navigation. |
| Try 640×360, 390×600 and a TV-sized layout | No clipped focus, hidden close button, unreadable next title or unreachable last row. |
| Remove data, duplicate names, deny an action | Empty state has a way out. No invented schedule, hidden title or stale action. |
| Restore listings on a short screen with the second station focused | Check the focused station by identity and confirm the recovery action disappears. The first row may be outside the viewport. |

## 7. Decide whether to keep the change

Give an independent reviewer the same task, inputs and two unlabeled recordings. Withhold your preferred design. Ask them to identify the focused item, predict OK, find the exit and point to the first frame where the result differs from their prediction. An agent can flag a risk. Only the viewer can tell you whether the change suits them.

Use this handoff for each iteration. Write “untested” wherever evidence is missing.

| Evidence | Built-in or previous version | Candidate |
| --- | --- | --- |
| Device, input, viewport and starting state | | |
| Completed unaided and returned to the intended place | | |
| First hesitation, wrong turn or request for help | | |
| Button presses or gestures, including corrections | | |
| Focus after Back and any unexpected playback change | | |
| Screenshot or clip and viewer’s own words | | |

For a machine-readable handoff, run `python3 -B "$KIT/design.py" audit --example` and save the output as a new review.json. Record the actual evidence, then run `python3 -B "$KIT/design.py" audit review.json`. Mark manual and untested checks honestly. A baseline failure is worth reporting even if the audit stays open. Read the files and ask the viewer for their verdict. The command checks report structure and evidence paths only.

Keep the change when the viewer’s task improves and the familiar routes still work. A faster route that unexpectedly tunes, loses focus or traps the viewer fails. If results are mixed, show the tradeoff and let the viewer choose. If the viewer prefers the original, restore it and keep the regression test. Record the decision, the remaining uncertainty and the package digest separately.
