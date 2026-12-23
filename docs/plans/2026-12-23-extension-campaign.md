# Patina’s 100-wave extension campaign

*Engineering review, 23 December 2026 · [development snapshot](https://github.com/teng-lin/patina-iptv/tree/606d9f80b)*

A viewer should be able to ask a coding agent for a different way to browse
films without also asking it to implement a player. We tested that idea by
giving independent authors the same desktop host and TypeScript contracts.
When a design required a Rust edit, we recorded what was missing. The most
useful findings concerned focus, action lifetime and which facts the host
could safely expose.

This review covers the extension experiments through P100. The earlier
[74-wave migration](2026-12-22-tsx-campaign-assessment.md) established the
packaged TSX defaults. The two series have overlapping wave numbers.
For current instructions see the [plugin tutorial](../plugin-development.md)
and [SDK reference](../../tools/screen-sdk/README.md).

## What is available

| Audience | What they can do | Boundary |
| --- | --- | --- |
| Viewer | Use bundled screens, personalize controls and enable Matchday | The packaged player does not install external plugins |
| Trusted desktop developer | Change a collection, replace a page or add a rail destination in a debug build | One reviewed module per launch. The JavaScript realm is shared |
| Linux developer | Try an approved provider through the host transport or load a Sports layout | Separate setup and explicit trust |
| Maintainer | Extend capabilities and qualify independent implementations | The host retains authorization, resource ownership, network policy and cleanup |

Experiments also included community music adapters, guide correction and
rearrangeable Home blocks. Resolving a track URL in a fixture does not
establish that a service supports native playback, sign-in or recording.
A headless Home prototype still needs a real remote and TV test.

## The most useful architectural test

Freeze the executable, embedded bundle and SDK. Give another author a
different design and a concrete task. For example, show the same films in
a compact shelf and a large-text shelf. Require that either layout opens
the correct details page, respects a PIN and leaves other screens usable.
Repeat with a selected item disappearing while an action is pending.

```mermaid
flowchart TD
    A[Describe one viewer journey] --> B{Existing facts and actions sufficient?}
    B -->|Yes| C[Build a TSX package against the same host]
    B -->|No| D[Name the missing fact or operation]
    D --> E{Does the host already own it?}
    E -->|Yes| F[Expose a bounded fact or checked command]
    E -->|No| G[Design ownership, refusal and cleanup in the host]
    G --> F
    F --> H[Freeze the revised contract and try two designs]
    H --> C
    C --> I[Check focus, stale input, authorization and rollback]
```

A designer can make an existing Play action more prominent. A new recording
source also needs a decision about what can be recorded, who owns the stream
and how to stop it when the source disappears. A wider callback alone
cannot answer those questions.

## What the eight coupling questions revealed

The [original assessment](2026-12-22-structural-coupling-cost.md#eight-questions-for-the-next-change)
asked how much a specific change costs. These observations describe the
trials. We have no estimate of average engineering time.

| Question | Evidence and decision |
| --- | --- |
| How expensive is a change? | Changing Tune refusal precedence touched three production files in the app and one in the small reference. Live TV still had an earlier decision even after admission was shared. Trace the first refusal as well as the common path. |
| How much context is required? | An author can redraw a Movies shelf from one frame. Fixing a Cast return required understanding both the failed switch and the later PIN reply. Document who owns the continuation. |
| Can either side change independently? | The same binary rendered multiple layouts within the supported geometry. New focus rules or missing actions still needed host work. Record every host edit. |
| Who owns the truth? | Playback intent can change during a wait. Preserve the selected target and distinguish it from a newer Play or Pause request. |
| Can behavior be tested independently? | A guard model passed while an overlay consumed Back before the guard saw it. Keep a real app journey alongside the model. |
| Can contributors work in parallel? | Separate TSX packages let authors iterate without sharing a Rust build. Integration still depended on a common SDK revision, fixtures and command semantics. |
| How easily can a feature be removed? | Removing the PIN prompt left authorization requirements in force. The host must refuse protected actions when approval is unavailable. |
| When does decoupling pay? | Keep a change that removes a decision from callers or prevents an observed fault. Reject a smaller graph if callers acquire manual synchronization duties. |

## A smaller graph can conceal the same work

In the [Back experiment](2026-12-23-back-ownership-experiment.md), a policy
table reduced physical reset sites from three to one. Ten of eleven sites
still had to report events. A small helper matched the larger design on
the reset and instrumentation exercises. We kept the focused
[Back fix](https://github.com/teng-lin/patina-iptv/pull/1421). The decisive
journey held Back on one page, replaced it by touch, then delivered both
key release and platform Back. A fresh press still had to work.

The [lifecycle experiment](https://github.com/teng-lin/patina-iptv/pull/1423)
compared `830756865` with `c55d4e4fa`. Both snapshots had the same graph.
The counts cover only that comparison.

| Scope | Links | Reciprocal pairs | Largest strongly connected component | Reachable pairs |
| --- | ---: | ---: | ---: | ---: |
| Root calls, both revisions | 168 | 28 | 21 | 628 |
| Operation crossings, both revisions | 421 | 78 | 36 | 2,621 |

The scanner excluded 20 unresolved crossing rows on each side. No new
unregistered workflow appeared. Yet tests caught held keys acting on
the underlying guide and a failed Cast switch losing a later Play request.
These failures depended on order and ownership.

We withheld one proposed fix. Releasing a pending Cast grant by channel
could revoke a newer activation or a peer's valid playback. Safe cleanup
must identify the activation and establish who currently owns it. See
[async ownership](../async-ownership.md) and the
[architecture scorecard](../architecture.md#refactoring-scorecard).

## Evidence to keep

- **Models and real paths.** AnTT checked 23 declarations in the final
  ownership exercise. Three deliberate mutations failed. Replay the same
  traces through the app, including overlays and platform callbacks.
- **Deterministic waits.** The held Cast load used an unregistered wait.
  Parking the task in the work ledger let the test issue Play during the
  switch without increasing a timeout. See [test stability](../test-stability.md).
- **Runtime parity.** In one eight-fault trial Node missed four faults that
  mattered in NSH. Exercise the actual QuickJS package too. Neither check
  establishes focus or readability on a television.
- **CI routing.** [The planner change](https://github.com/teng-lin/patina-iptv/pull/1422)
  scoped 16 helper tests and restored build coverage for embedded update
  keys. Replaying 100 past PRs removed mixed qualification from three
  documentation changes and saved zero Rust builds in that sample.

For the next extension, record time to first working screen, host files
changed, decisions still duplicated and regressions caught by a second
implementation. The milestone is a new author building a useful layout
against an unchanged host with a demonstrated way back.
