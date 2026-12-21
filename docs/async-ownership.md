# Ownership across asynchronous work

A new window can share a runtime, reuse a player surface and open the
same catalog entry as a window that just closed. Each of those resources
can outlive the action that acquired it. Before changing a workflow,
identify who can accept the result, who can release the resource and
which reply a caller still needs after cancellation.

## Playback

A session selects an airing. A native source token selects one publication
within that session. On a retry the session may still match while the token
has changed. [The player](../crates/iptv-app/src/playback/player.rs)
captures the archive selection when opening a channel. The mpv worker
carries the requesting token in its position reply. Android reads the
current media item's token. [The event receiver](../crates/iptv-app/src/root/player.rs)
checks the token again because another source can start after emission.

[Playback](../contracts/ownership/src/Playback.antt) shows how an old
position can advance a new stream. Its strict policy assumes all
stream-specific callbacks have tokens. Rust still accepts untagged
events from compatible hosts. The strict theorem applies only where
producers preserve that identity. Device-level commands like volume
have a different lifetime.

### Multiview admission

A free surface at preflight is a candidate. Two prepared requests can
observe the same slot. The Playback model shows both committing when the
second request trusts its earlier observation. Rechecking availability
allows at most one commit per free slot, assuming current session and target
checks. The model covers two requests and one slot without removal.

- The Live TV picker waits on closing capacity with a cancellation token.
  Replacing the grid, canceling the picker or starting another pick retires
  that token. After waiting, resolve the captured channel against the
  accepting runtime’s schedule before applying the pick.
- A Sports choice rechecks the main session, exact airing, source authority
  and selected secondary surface after preparation. The runtime settles
  the reservation before mounting. The coordinator only publishes a grid
  if placement still yields that surface. A pending picker blocks this add.
- The Rust checks exercise the picker, a reserved window surface, a
  competing add, and cancellation on grid replacement. Runtime grants,
  layout and audio are outside the one-slot model.

## Recording playback

[Recording](../contracts/ownership/src/Recording.antt) represents one
recording, two surfaces and a prepared relay. Dropping the preparation
guard early permits deletion before activation. Closing the old source
on a surface must preserve its pending replacement. Closing the entire
surface invalidates pending work too.

[The registry](../crates/iptv-runtime/src/recordings.rs) serializes
preparation and deletion through the media operation guard. Activation
checks the surface ticket, services and authorization. A background
recording host can outlive a UI. The detached UI must lose authority
before it can change a successor's generation or close its relay.
The owner model assumes that detachment is visible at admission. It
doesn't model file IO, authorization or native recorder shutdown.

## Import publication

Two windows can independently wait for one runtime import slot.
Replacing A with B silently drops A's final callback. If A is waiting
to learn whether cancellation beat a durable commit, A can never exit
that state. [Publication](../contracts/ownership/src/Publication.antt)
retains the replacement policy as a counterexample. Use `stepBusy` for
the single-slot wizard.

[Runtime admission](../crates/iptv-runtime/src/operations.rs) gives B a
fresh ID, reports Busy and leaves A intact. Immediate cancellation
releases the slot. When the wizard needs the commit result, it ignores
progress and keeps the matching terminal callback. Disposing the owner
releases its slot. A subsequent attempt can proceed with a new ID.
The UI and runtime jointly implement this rule. Suppressing a callback
cannot undo data already committed to storage.

## Settings persistence

[Persistence](../contracts/ownership/src/Persistence.antt) extends
[the editor model](../contracts/windows/src/Settings.antt) to delayed
writes. If version 2 reaches disk first, version 1 must fail before
writing. If version 2 fails first and version 1 then succeeds, the live
value must follow the saved value unless another edit is pending.

[SportsPreference](../crates/iptv-runtime/src/settings.rs) serializes
the version check and publication under one lock. The model assumes
one outcome per admitted write and a stable association between value
and version. It covers the shared Sports choice. It makes no guarantee
about crash recovery or merging unrelated settings from separate roots.

## Catalog refresh

A playlist deleted and re-created with identical settings can reuse its
numeric ID. [Catalog](../contracts/ownership/src/Catalog.antt) demonstrates
that even the original operation ID cannot identify the new playlist.
[Publication capture](../crates/iptv-runtime/src/imports.rs) takes the
source incarnation before the wait. Check it at the writer before applying
success, recording a failure or discarding guide data. An import ID
answers which UI operation is waiting. The incarnation answers which
persisted source may change. The model assumes fresh incarnations.

## Root stores

[RootStore](../contracts/ownership/src/RootStore.antt) distinguishes
looking up a store from a descendant view and asking for a particular
window's stores. In a nested root before installation an ambient lookup
can find the parent. [WindowSet](../crates/iptv-app/src/stores/window.rs)
checks the requested owner and liveness for explicit lookups. During
construction it masks inherited stores. Keep shared handles explicit in
[the sharing inventory](../crates/iptv-app/tests/app/architecture-data/window-sharing.tsv).
The model covers lookup isolation, not every dependency in the view tree.

## Operation pilots

The [operation audit](coupling-audit/README.md) connects the Cast controls,
Sports answers and Chrome facts models to their callers and Rust examples.
It distinguishes proposed policy from behavior observed in the app.

| Operation | Where the decision lives | What callers can rely on |
| --- | --- | --- |
| Edit a startup failure | `shell::startup_view::edit_failure` | Four recovery actions edit only an existing failure. The private helper reads without subscribing and publishes once. Only the installation path can create a failure. |
| Enable recording | `root::recordings::record_control_enabled` | The panel asks one question. Playback supplies live facts. A busy job blocks the action and an active job can still be stopped when a new recording cannot start. |
| Leave fullscreen | `root::chrome::return_to_browse_from_fullscreen` | Search, organization and shell share the untracked mode check. Organization cleanup runs only when leaving fullscreen and before the mode changes. |
| Reconcile the playing channel | `playback::player::reconcile_playing_channel` | A schedule change resolves the channel by identity. A dropped row carries different multiview rules from a current row. An unchanged row needs no publication. |
| Confirm or undo a Sports answer | `root::sports_watch` | The window keeps a weak reference to the accepting runtime. Answers and expiry use its schedule. A late undo after disposal does nothing. Two live windows sharing one runtime still share its answers. |
| Route pause | `wiring::cast_playback::CastPlayback` and `stores::cast` | The button and transport share the pause target. During connection the store can both retain intent and allow a local pause. Secondary windows keep local control. |

The scanner still sees a read and a command together in `edit_failure` and
`reconcile_playing_channel`. Each pair now has one implementation. Check who
owns the sequence before trying to remove a reported pair.

AnTT checks the modeled Chrome transitions, Sports isolation and Cast routing.
The stricter Cast policy remains an experiment. Rust tests exercise the actual
owners, including disposal and callback ordering. The proofs do not establish
that every caller uses those operations or that an external receiver executed
a command.

## Checking a change

Run `python3 tools/ci/ownership-contracts.py` to check all nine models
and each independently weakened policy. The checker requires a semantic
rejection at the named theorem. A syntax error cannot satisfy a negative
control. The faster `--inventory-only` mode checks the names of claims and
[Rust examples](../tools/ci/ownership-contracts.py). Rust CI executes the
examples separately.

When changing a boundary, replay the stale event against the replacement
and verify that the current event still succeeds. Check teardown and
retry too. AnTT checks the transition rules. Rust tests establish
examples of correspondence. Neither establishes that every native
event is delivered, or that counters can never wrap.
