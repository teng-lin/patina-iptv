# Desktop window symmetry

**Wave 0 · proposed behavior and implementation audit at `5944b48b3`.** Open B
from A's play bar, play a different channel, then close A. From B the viewer
must be able to open Settings, change a preference, browse Movies, start a
movie and create C without reviving A's old browsing session. Repeat with A
and B exchanged. This is the acceptance scenario for regular desktop windows.
Compact players, multiview tiles, dialogs and background tasks have distinct
lifetimes.

## What works today

[New window](../crates/iptv-app/src/playback/player_windows.rs) starts an
independent guide without starting another stream. Preserve that behavior.
The play bar, Ctrl+N and the macOS File menu share the entry point.
[App](../crates/iptv-app/src/shell/app.rs) mounts desktop scenes as siblings.
Closing A while B plays hides A and stops A's playback. B can already be the
last **visible** window. The hidden scene still supplies services and native
surfaces. New window can currently restore that scene.

[WindowSet](../crates/iptv-app/src/stores/window.rs) has 37 main fields and
17 secondary fields. The difference of 20 is a review list, not a count of
features to duplicate. Even the shared field list includes local instances.
Keep `begin_secondary` isolation and the
[store sharing inventory](../crates/iptv-app/tests/app/architecture-data/window-sharing.tsv).
Resolve dependencies explicitly during construction. Falling through to the
parent's stores can pass a nested test and fail in sibling desktop scenes.

## Who owns each decision

| Concern | Existing dependency | Target and first acceptance check |
| --- | --- | --- |
| Window creation, focus, reopen and quit | [DesktopClose](../crates/iptv-app/src/shell/desktop.rs) tracks a particular window. The focused player and the active toast surface are tracked separately. | One app-scoped registry resolves a live window identity for each command. Closing either regular window preserves the other. Reopening a window cancels pending last-window work. |
| Navigation, input and presentation | `ready_app` and `install_secondary_window_stores` build different shells. Secondary search limits catch-up. | Compose one regular shell. Each instance owns its focus, navigation stack, guide position, search debounce, menus, prompts, Settings editor and playback controls. A search or Back in B leaves A alone. |
| Catalog and services | The runtime is shared. Event delivery and guide clock bindings start from the first UI. | Keep one runtime, catalog, index, preferences, recording scheduler and service subscriptions above the visible sessions. Closing the first session cannot stop delivery to B. |
| Native players and capacity | [Player::for_window](../crates/iptv-app/src/playback/player.rs) projects an auxiliary stream as a local main player. Windows and tiles draw from [four physical surfaces](../crates/iptv-core/src/multiview.rs), with further provider and device limits. | Retain the persistent native mounts. A window owns a session and a lease, never a hard-coded surface. A refused open leaves the other windows, reservations and sound owner unchanged. |
| VOD, recordings and Sports | [VOD](../crates/iptv-app/src/root/vod.rs) needs a main store. Departure, retry and progress paths use surface zero. [Recording playback](../crates/iptv-runtime/src/recordings.rs) has a single relay and unqualified close. [Sports](../crates/iptv-app/src/root/sports.rs) shares data but restricts the hub. | Reuse feature logic with explicit playback targets. Give each recording playback a session-specific relay before allowing concurrent playback. Keep recording jobs independent of viewers. Give each window its own Sports route, selection and prompts. |
| Sound, Cast and host operations | [Media](../crates/iptv-app/src/root/media.rs) treats surface zero specially. Cast, file pickers and refresh-rate changes can affect the whole host. | Present the same commands in each regular window. Evaluate availability from device and resource state. Keep a single arbiter for a shared device. Focus changes must not transfer sound or Cast ownership silently. |

Classify each surface-zero check before moving it. It can mean the primary
stream **within a session**, the original visible window, or a process-wide
device owner. Replacing every zero with the focused surface would let one
window's delayed operation affect another.

## Settings in every regular window

Use one [runtime settings service](../crates/iptv-runtime/src/settings.rs).
Create a separate [editor](../crates/iptv-app/src/root/settings_screen.rs)
per window. Share committed values such as theme and playlist preferences.
Keep drafts, scroll position, selected page, modal state and PIN prompts
local. A window can observe a new value while retaining an unsaved draft.
Recheck authorization at the owner when applying a protected change.

Today `apply_with_reply` publishes effective settings before background
persistence. It tracks saved revisions and conditionally rolls back a failed
write. Some hosts intentionally support session-only settings. The
[revision binding](../crates/iptv-app/src/wiring/settings.rs) is thread-local.
Binding it repeatedly for independent editors could redirect observations.
Keep the application subscription alive when its first editor closes.

A [Settings store](../crates/iptv-app/src/stores/settings_screen.rs) currently
bumps its revision in `on_external_changed`. Rebuilding a screen is a separate
operation. When a peer changes a setting, refresh untouched fields, preserve
typed text and mark a changed field as conflicted. A redraw alone cannot
decide whether a draft is still valid. Backup, sync and playlist operations
also need explicit service handles before the same Settings view can work
outside the first window.

For the first independent preference keys, use this proposed protocol.

1. Send the logical target, key, expected key revision, value and origin
   session to the runtime. Validate against current state. A playlist key
   includes the playlist identity. Never save an old whole-window snapshot.
2. Serialize decisions. Different keys compose. Reject a stale same-key
   edit, show the current value and preserve the draft for explicit retry.
   Group fields with cross-field constraints into one validated change.
3. Distinguish preview, durable commit and session-only success. A failed
   save cannot advance the durable snapshot. A late failure cannot undo a
   later success. Route errors to the originating live editor or a surviving
   notification destination. Closing an editor does not cancel persistence.
4. Publish versioned snapshots. Ignore older deliveries. A new window reads
   the current snapshot immediately. Every live window converges after it
   receives the latest committed revision.

The [Settings proof](../contracts/windows/src/Settings.antt) models the
serialized **committed** state of two independent keys. Per-key conflicts
are a proposal. The Rust optimistic UI, coalesced file writes, parental
policy and multi-key changes need separate correspondence tests. The model
assumes one canonical snapshot per revision and eventual delivery. It does
not establish either assumption for the runtime.

## Close and replacement

Keep a stable application host. The pinned NSH macOS backend distinguishes
the standalone host from peer window scenes. Closing the host can terminate
the event loop. Preserve the [native video constraints](../AGENTS.md) and
keep `tv.player` mounts in their designated host. A visible session can
retire while that host survives. Do not reparent a player or duplicate the
runtime to make a new window. If detaching visible presentation would
violate a host invariant, keep the host alive and separate session identity
first.

Give each regular window a fresh identity independent of its reusable slot.
Retire that identity before teardown. Cancel its pending input and tune,
release only its leases once, and ignore late completions. Preserve the
other sessions. The last regular close invokes the existing recording
and quit policy once. Distinguish user close, app quit, system shutdown,
minimize and macOS Hide. A pending recorder check must revalidate that this
is still the last window. Keep compact-player close semantics separate.

The [Lifecycle proof](../contracts/windows/src/Lifecycle.antt) swaps two
window roles over arbitrary finite event sequences. It checks survivor
preservation, generation matching and release counts per occupancy. The
slot-only counterexample is a hypothetical regression. The model abstracts
a single lease per slot. Native cleanup, global decoder limits, within-window
tune supersession, focus policy and actual shutdown remain Rust and host
obligations.

## Delivery order and evidence

1. **Extract close and reopen policy first.** Feed a pure decision function
   explicit facts about regular sessions, compact mode, close intent and
   pending recording checks. Keep native calls and existing prompts in the
   shell. Replay both close orders, repeated close, reopening during a held
   recorder check and a late reply to a reused slot. Preserve the existing
   hide behavior in this extraction.
2. **Separate app lifetime from visible presentation.** Move service
   subscriptions and command routing above window sessions. Verify that
   closing A leaves exactly one active B and no live A input handlers.
   New window from B must allocate a fresh session. A retained native host
   must carry no retired draft or callback.
3. **Prove reuse with Settings.** Open independent editors in A and B.
   Hold persistence, change distinct keys, reverse delivery, conflict on
   one key, then fail a save after closing its editor. Verify both the
   surviving editor and a restart. Include parental denial and session-only
   storage. Only then extend the same shell to Movies, shows, Sports and
   recording playback.
4. **Validate hosts and score the changes.** On Linux and macOS exercise
   focus, menu commands, last close with a recording, fullscreen, reopen
   and OS quit. On macOS route the shared application menu to the focused
   live session and test Cmd+W separately from Cmd+Q. Verify Windows separately. For each change record the
   [architecture scorecard](architecture.md#five-principles). Count callers
   coordinating close, creation-order branches and duplicated feature
   implementations. Wave 0 makes no claim of a reduction.

Existing tests that constrain the migration:

| Baseline | What it establishes | Still required |
| --- | --- | --- |
| [Desktop workflows](../crates/iptv-app/tests/app/desktop_workflows.rs) | Main close, last-window quit, recording prompts, focus and sound | Run each scenario with the surviving role reversed and Settings available. |
| [Guide player windows](../crates/iptv-app/tests/app/guide_player_windows.rs) | Independent search, late timers after replacement and close during preparation | Observe lease release and a fresh replacement accepting only its own reply. |
| [Window stores](../crates/iptv-app/src/stores/fakes/window_tests.rs) | Construction isolation, local overlays and capacity | Exercise actual sibling roots and check every newly shared handle. |
| [Settings failures](../crates/iptv-app/tests/app/interface_languages.rs) and [playlist saves](../crates/iptv-app/tests/app/combined_playlists.rs) | Failure feedback and overlapping saves in the current app | Hold and release writes across two live editors. Check committed revision and disk content. |

Run `python3 tools/ci/window-contracts.py` for the pinned AnTT check and
three negative controls. The CI inventory checks that the models and
required claims remain present. The proof runner makes no claim about
unmodeled Rust paths.
