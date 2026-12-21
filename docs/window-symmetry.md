# Desktop window symmetry

Open B from A’s play bar, tune another channel, then close A. B can
change Settings, browse Movies, play a film and open C. C starts on its
own guide without starting a stream or bringing A back. Closing C leaves
B playing. The last regular close checks recording and quit policy.

## One regular shell

[The shell](../crates/iptv-app/src/shell/app.rs) builds each regular
window with `regular_window_stores` and renders `ui_layers`. Desktop
scenes are siblings. Each publishes a complete
[window set](../crates/iptv-app/src/stores/window.rs). During installation,
`begin_secondary` masks any inherited set. The partial fixture is test-only.
When adding a feature, decide which state belongs to the session and
record every shared dependency in the
[sharing inventory](../crates/iptv-app/tests/app/architecture-data/window-sharing.tsv).

| Concern | Ownership and checks |
| --- | --- |
| Guide and navigation | Each window owns its guide focus, search debounce, overlays, input, notifications and Settings editor. The catalog, theme, search registry and score visibility are shared. The rail follows catalog and device capabilities. |
| Playback | [Player](../crates/iptv-app/src/playback/player.rs) exposes the window’s stream as its local primary player. Native reports use the physical surface. The current binding selects the live owner and the stream token rejects stale events. |
| Live and on-demand | [The workspace](../crates/iptv-presentation/src/playback_windows.rs) retains the last guide channel during a movie or recording. That channel no longer counts as tuned. A catalog refresh cannot retune the movie. |
| Recording | [Capture](../crates/iptv-runtime/src/recordings.rs) runs at application scope. Playback relays are keyed by surface. Preparation and release check identity. Deletion must respect every active relay. |
| Device transfer | One transfer can be active. Opening it in another window closes the previous prompt. Closing the owner releases the session. |
| Native host | The original scene keeps service subscriptions and native video mounts alive when hidden. Compact mode reuses its existing surface. Cast, multiview and display-rate coordination retain host-specific restrictions. |

Classify each surface-zero check before changing it. It can identify a
window’s primary stream, the native host or a process-wide device owner.
Focus alone cannot identify which window owns a delayed completion.

## Settings in every regular window

The [runtime](../crates/iptv-runtime/src/settings.rs) owns effective and
saved settings. Bind the revision signal and language once per application.
Bind guide spans, panel timeouts and editor refreshes per window.
[Editors](../crates/iptv-app/src/stores/settings_screen.rs) keep drafts
local. When a peer changes a value, refresh untouched fields. A draft
checking the same key’s revision must preserve its text on conflict and
require an explicit retry. Different keys can commit independently.

A successful command may publish before persistence finishes. Apply a
rollback only when the failed revision is still current. A late success
cannot move the saved revision backwards. Some hosts support session-only
settings. The [Settings model](../contracts/windows/src/Settings.antt)
covers two independent keys, snapshot ordering and optimistic settlement.
Its assumptions include canonical snapshots and eventual delivery. It
does not establish host persistence, authorization or atomicity of
multi-key changes.

## Close and replacement

[Close policy](../crates/iptv-app/src/shell/desktop/lifecycle.rs) separates
ordinary close, explicit quit, compact mode, minimizing and system shutdown.
Only a matching pending ticket may complete a recorder check. Recheck live
peers before quitting. A newly opened peer cancels the pending last-window
close. The retained host may be shown for a recorder prompt.

The [Lifecycle model](../contracts/windows/src/Lifecycle.antt) checks
survivor preservation, slot reuse, release counts and pending close
cancellation. It abstracts one lease per slot. Native cleanup, decoder
limits, event routing and actual host shutdown need separate tests.

## Verification

- [Desktop workflows](../crates/iptv-app/tests/app/desktop_workflows.rs)
  cover independent editors, persisted preferences, movie playback, a
  surviving window opening another and a peer outliving its opener.
- [Player windows](../crates/iptv-app/tests/app/guide_player_windows.rs)
  cover search, timers, guide focus, compact playback and notifications.
- [Window fixtures](../crates/iptv-app/src/stores/fakes/window_tests.rs)
  exercise nested and sibling roots, construction isolation, shared
  preferences and capacity.
- [Recording tests](../crates/iptv-runtime/src/recordings/tests.rs)
  hold preparation across close and check independent relays and progress.

Run `python3 tools/ci/window-contracts.py` to check both AnTT modules and
six negative controls. Run `python3 tools/ci/check-plan.py architecture`
to check the Rust inventories. Exercise native focus, fullscreen, menu
routing, recorder prompts and OS quit on each supported desktop host.
