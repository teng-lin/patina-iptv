# Shared live inputs

Part of the [Architecture](../architecture.md).

Patina can watch and record a direct MPEG-TS stream or an unencrypted
MPEG-TS HLS **media playlist** through one incoming owner. Provider requests
come from one ingestor; HLS manifest reloads and segments are fetched sequentially,
without a second playback/capture downloader.

Adaptive/master HLS playlists retain native variant selection. Encrypted HLS,
fMP4, DASH and external audio/subtitle renditions retain native playback through
an owned HTTP passthrough relay. The relay preserves all variant choices and
request policy; it does not make these transports shareable with capture.
Recording uses its existing independent transport when a separate connection
is permitted. A preparation probe closes and acknowledges upstream retirement
before native fallback opens. HTTP VOD and catch-up playback use the same owned
passthrough lifetime, so a later live probe cannot overlap their retired owner.

Non-HTTP native transports retain their original player path. While handing off
from such an unowned provider transport, Patina avoids speculative shared-input
probing and publishes the independent path after ordinary admission. A saved
local recording is not a provider transport and does not suppress a live probe.

```mermaid
flowchart LR
  P[Provider] --> R[Policy and header relay]
  R --> I[Owned TS or media-HLS ingestor]
  I --> B[Bounded TS buffer]
  B --> L[Private loopback TS endpoint]
  L --> N[Existing native relay and persistent player]
  B --> C[Capture reader and private recording spool]
```

## Ownership and admission

Portable `iptv-core::live` values define source incarnation/channel identity and
count unique incoming connection IDs. Runtime admission additionally checks the
source configuration, final resolved URL and headers, and complete transport
trust policy. Numeric source IDs, matching channel text, or matching addresses
alone grant no sharing authority. Imported schedules retain an opaque,
nonserializable source incarnation/configuration snapshot. Resolution binds the
original channel before portal I/O. Preparation compares that origin after the
surface gate and again before publication; edits reject stale results instead
of rebinding credentials or account budgets. Selection searches all ready
owners using the complete resolved URL, headers and trust policy.
Viewing and capture use the same
local-offset clock helper. Naturally rotating live URL templates, refreshed
links, changed authentication/format context or changed trust policy may no
longer match an existing input; those cases require the permitted independent
fallback rather than weakening URL/header equality.

The runtime registers an incoming ID with its original account lease before
starting provider I/O. Pending preparation, playback and capture references use
that same ID. Registered owners remain budgeted through cancellation and
acknowledged upstream closure, even if a surface switches to another account,
a recording finishes, a claim fails, or its UI disappears. A closing owner cannot
acquire new consumers. Replacement may plan to retire its sole old viewer owner;
actual replacement I/O waits for that retirement. Rejected selections do not
cancel or revise an already admitted preparation.

A recording retains its own reader and incoming lease. Stopping playback or
zapping releases only viewing ownership. Returning to a still-recorded channel
can reuse that incoming owner. Other channels and unsupported transports require
their own permitted connections. Streams with unknown account association, M3U
ones included, conservatively share a budget while they own a connection. An
idle M3U playlist does not lower a known account's allowance merely by being
stored in the library.

Android/background-capable hosts run preparation and ingestion on the recording
host executor. UI-engine teardown cannot destroy that executor or its capture.
Suspended native players retain an incoming owner only while a capture needs it;
retained suspended owners remain counted. A native resume whose old local
capability retired uses the normal playback retry path.

## Bounded media behavior

The ingestor aligns output to complete 188-byte TS packets. Its shared rewind
buffer is bounded to 4 MiB; one HLS segment uses the existing recorder's 32 MiB
validation limit. A segment's packets reach consumers as they arrive, so the
input is ready, and the player opens, with its first segment's first packets
rather than after that whole segment. A shared input opened for viewing starts
two segments before a live playlist's newest one, as FFmpeg's own HLS reader
does, so the player holds about two segments of media and a late provider
segment drains that reserve instead of interrupting the picture; a recording
of its own starts at the newest segment. Playlist reloads follow RFC 8216: one
target duration after a load that brought new segments, half of one after a
load that did not, both measured from when the previous load began. The segment's body is always read to its end into
a queue bounded by that limit, so consumers that pause cannot leave the
provider's response open until its read timeout. Consequently a segment that
fails validation partway (lost sync, a torn final packet, over the limit, a
dropped connection) may already have delivered some of its earlier whole packets
to every consumer, shared captures included, before the input ends; packets
still queued when it fails are dropped. A capture that owns its connection
still writes whole segments only. When a stream's first segment fails that way
after the player opened its first packets, the failure is recorded before the
player sees the input end, keyed by source, source incarnation and channel (not
the provider URL, whose token may change on every resolve). One segment over
the limit, or two that failed their checks (a single torn final packet may be a
connection cut short), send the stream to its provider's own transport for
30 minutes from the failure: the player's retry plays it that way, as a stream
refused before its first packets does at once. A first segment that validates
clears the stream's earlier strikes, and network failures never count; a changed source
incarnation or configuration forgets its streams, and at most 256 are kept,
the oldest forgotten first.

The most advanced consumer governs read-ahead: ingestion pauses once its unread
window reaches 2 MiB. Advancing capture continues while playback
is paused, and advancing playback continues when a capture stalls. If every
consumer stalls, ingestion pauses. A consumer behind the retained window receives
an explicit gap; bytes are never silently skipped. Live provider pacing is preserved. Synthetic
finite inputs used for native validation are throttled at their upstream server.

A player connection waiting for media receives an MPEG-TS null packet (PID
0x1FFF) every 5 seconds, so the native relay's and the player's 15-second read
timeouts never mistake a late provider segment for a dead connection; the
ingestor's own stall allowance (one target duration plus 30 seconds) decides
when a provider has stopped. When a provider request fails or ends after a live
input's first segment (or a progressive TS stream's first packets) passed its
checks, the ingestor retries for up to 30 seconds after its last media, while
players play what they hold. A late live HLS failure can still recover within
the publication allowance in effect when the last media arrived, with up to
30 seconds of retries after the first failed request. If the playlist names
the next segment in time, the segment can still use its fetch budget within
the consecutive failure deadline. Live HLS resumes about once a second at the
next segment. It skips a cut-short segment if its whole packets already went
to readers. A progressive TS stream reopens immediately after a sustained
response or about once a second otherwise, discarding any torn trailing packet. A first segment that fails or an HLS
playlist marked complete still ends the input at once.

A late capture starts at the current cursor, with at most 512 KiB of exact TS
pre-roll from the most recently received PAT start. That interval is used only
when its PAT arrived within two seconds of attachment; it can contain a short
pre-attachment program interval. It preserves packet ordering and section
continuations. A multi-section PAT/PMT may finish only as live input continues;
Patina does not synthesize tables or claim readiness from a PAT alone. If no
bounded recent interval exists, the reader continues at the live edge and receives
subsequent program tables naturally.

Starting or stopping capture never changes the player's source, load token,
view placement or native surface. Capture uses the existing secure spool writer
and recording finalization path. Synchronous writes cannot race finalization
when capture is canceled. A shared stream ending or skipping before its stop
or deadline finalizes retained complete packets as Partial (or Failed with no
media). It does not silently switch to an independent capture that would consume
the viewer's only connection; playback can retry a fresh shared input.

## Synthetic verification

The transport tests cover authenticated generated TS/HLS request and active
connection counters, capture ownership after playback drop, capture stop,
bounded lag, paused-playback capture progress, reader lifetime, preparation
cancellation, unsupported-probe retirement, and bounded current PAT intervals.

Runtime tests cover immediate replacement peak connection count, distinct-account
pending cancellation, source reincarnation, auth-context mismatch, capture stop,
shared failure followed by fresh playback, suspended sharing, UI executor teardown,
and native master-playlist fallback with independent capture admission. Native
validation must additionally exercise the unchanged Apple, Android and desktop
player adapters and their persistent surfaces. Only generated local media and
isolated application data are used.
