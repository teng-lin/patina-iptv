# Patina input conventions

Use the input in the viewer's hand. A tablet can switch to keys. A desktop
can switch from keys to pointer. Follow the active binding and the host's
offered commands. These are Built-in defaults. A custom guide cannot assume
that a binding, gesture or programme action is available.

The row under inspection, the playing station and an explicit choice are
independent. Use slot.focused() for details, slot.keyFocused() for the guide
key ring, slot.playing() for playback and selected only for a separate choice.
Keep actual accessibility focus visible. A moving highlight must never call
select. Test with automatic previews disabled first, then with the viewer's
settings. Leave the host in charge of playback, menu priority and dismissal.

## Keyboard

Desktop. Navigate with arrows. Up and Down move between channels and wrap.
Left and Right browse time. Shift plus Left or Right moves one hour. Ctrl
(Command on Mac) plus Left or Right moves a day. Home returns to Now.
Tab or Shift+Tab toggles Groups in the Built-in guide. Preserve normal Tab
order inside forms. Enter activates once. M or Shift+F10 opens the focused
item's menu. Escape dismisses the top layer first. Keep text editing keys
inside the active editor.

Try playing A, Down to B, Shift+Right, Home, then open and dismiss B's menu.
B must remain visible and A must keep playing. Check that a held key released
after a dialog closes does not activate the item underneath.

## Mouse

Desktop and trackpad. Hover previews an affordance without changing playback
or taking keyboard focus. A single click acts on the item under the pointer.
Right-click opens that item's menu. Provide a visible way to reach options.
Keep a labeled way back to Groups and a visible way to close panels.

The vertical wheel scrolls channels. A horizontal gesture or Shift+wheel
moves through programme time. Give each axis one owner. The surrounding
page stays still when the channel list consumes a step. Avoid converting
raw distance into repeated invocations of one command.

Try one horizontal notch followed immediately by Down. Wait for motion to
settle. Check row B, its time and the playing stream. A fresh notch must
work. Repeat with Back and with a drag that gets cancelled.

## Touch

Phones and tablets. Show tappable destinations, Now and Options without
hover. Start with 48-point targets, leave room for safe areas, and give
adjacent actions separate hit areas. A tap activates once. A hold opens
options where offered. Provide a visible alternative to every hold.

Drag vertically through channels or horizontally through programme time.
Built-in locks to the dominant axis after 10 points. Use native recognition
rather than reimplementing that threshold in a plugin. Once a drag wins,
release must never become a tap, a menu or a tune, even at an edge.
Use the host's explicit page actions when a window ends. Respect system
edge gestures and screen readers. Full-screen swipe-to-zap is a separate
viewer preference and does not belong in the grid.

Try the first swipe on a card, a diagonal drag and a hold across a refresh.
Rotate or resize with the last row focused. Check that a clock tick preserves
the scroll position and the next directional key reveals its target.

## Remote

TV. Make every action reachable by D-pad with visible focus, including the
first press after entering a screen. Up and Down move through channels.
Short Left browses earlier programmes before opening Groups at the boundary.
Show Hold Left for Groups only when the host supports that hold and binding.
Right browses later. OK chooses. Menu or supported long OK opens actions.
Preserve an ordinary route when the remote lacks Menu or hold events.

Choosing a live station can start preview. Choosing the playing live station
again returns to full screen. Upcoming programmes open details in Built-in.
Back dismisses one layer. Return to the original control where it still
exists. Never capture global Back in a plugin.

Start with history available. Ask a viewer to find Groups without explaining
the controls. Check the first attempt, then verify short Left still browses.
Open a menu, press Back once, and keep pressing Back to reach navigation.
Check for a stuck overlay, a swallowed first Down, or a surprise tune.
