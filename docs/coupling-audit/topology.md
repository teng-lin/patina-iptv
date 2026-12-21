# Which changes break a cycle?

**Try window sound handoff first.** It has four calls across a boundary,
a natural home in existing media wiring and a falsifiable prediction.
For reducing repeated policy edits, investigate Live TV and Sports tune
admission separately. Those two goals have different measures of success.

## What the six operations changed

The [operation pilots](../async-ownership.md#operation-pilots) put repeated
decisions behind shared operations. From Wave 3 to Wave 6 the scanner found
48 fewer candidate pairs of calls. A candidate is a review prompt. Several
pairs can come from one function. We cannot infer 48 eliminated workflows.

| Wave and commit | Candidate pairs | Root path calls | Directed links | Reciprocal pairs | Largest strongly connected component | Reachable pairs |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 3 · `6b39d8852` | 280 | 658 | 175 | 37 | 25 | 731 |
| 4 · `821c48edf` | 244 | 654 | 175 | 37 | 25 | 731 |
| 5 · `609283750` | 242 | 649 | 176 | 37 | 25 | 731 |
| 6 · `fd2113345` | 232 | 649 | 176 | 37 | 25 | 731 |

Rows call columns in the dependency matrix. A link exists while even one
call remains. A component groups modules that can reach one another along
directed paths. We count ordered pairs of different modules with such a path.
Of 30 participating root modules, 25 are in one component and five are
singletons. Only nine of 176 individual link deletions reduce reachability.
Even deleting **both** Sports ↔ Sports Watch links leaves all 731 pairs
reachable. Guide, Menu, Play Bar and Sports Tune each supply an alternate
two-step path out. Panels replaces Guide on the way back.

The only new root link was Sports Watch → Shared in Wave 5. A second view,
resolved operation crossings, gained Player → Sports. It went from 403 to
404 links among 75 endpoints, with a largest component of 36 throughout.
It counts distinct report rows including arguments and closures. Exclude
self-links and unresolved endpoints (21 unresolved rows at Wave 6). Inspect
`crossing-owner-evidence.tsv` before treating inferred owners as definitive.

### Why the older count was 26

The original token report also finds 176 links at Wave 6 but 26 modules
in the largest component and 757 reachable pairs. It counts 35 lateral
calls in files ending in `_tests.rs`. Two links to Window Wiring come from
test code in `live_tune.rs` and `sports_watch/tune_orders_tests.rs`.
Following module declarations and resolving paths recovers Guide → Live
Tune and Multiview → Live Tune, including `super::live_tune::tune_scoped`.

Neither view captures every dependency. The syntax pass counts path calls
including constructors, follows local aliases and the subject of
`matches!`, and skips recognized test items. It does not type-check method
receivers, resolve all reexports, expand arbitrary macros, follow custom
module paths or evaluate every platform configuration. It omits isolated
modules. Use the same scanner on both revisions. Read callbacks manually.
For example, [window wiring](../../crates/iptv-app/src/root/window_wiring.rs)
installs Sports handlers for tune outcomes. Modeling that feedback as
Live Tune → Window Wiring alone restores a component of 26.

## Which changes actually travel together?

History stops at `31cd5c1db` before the campaign. Each cell gives joint
changes followed by touches of the first and second member. The two module
samples overlap, so their counts cannot be added.

| Sample | Retained commits | Live Tune / Sports Tune | Sports / Sports Watch |
| --- | ---: | ---: | ---: |
| Last 300 first-parent commits, modules | 168 | 11 (20, 17) | 8 (20, 16) |
| Last 1,000 first-parent commits, modules | 501 | 12 (29, 20) | 10 (27, 19) |
| All non-merge commits, exact root files | 3,813 | 31 (99, 62) | 33 (79, 88) |
| At most 10 paths in the repository | 3,142 | 16 (59, 42) | 11 (39, 49) |
| At most 5 paths in the repository | 2,565 | 10 (34, 34) | 4 (19, 35) |

The module sample keeps changes to 1–20 app source Rust paths, excluding
test and fake paths by convention. It folds submodules under their root.
The exact-file sample uses the whole reachable non-merge history with
rename detection off. Git's default per-path history simplification gives
31 for both pairs. It drops two joint Sports changes, `a65c07f35` (17 paths)
and `5fbd2f993` (13 paths), from the intersection. Neither affects the
small-change comparison. File limits reduce bulk-edit noise but also exclude
real behavior changes such as score masking.

Read the diffs before choosing an owner. Shared admission in `707e9a135`,
Cast refusal in `8b3a5847a` and `d4e7c4020`, and capacity notices in
`9e3a8a579` concern the same decision across entry points. Sports and
Sports Watch share score privacy (`1816c119e`) and also moved together in
feature additions (`bf1ff871e`). Small samples and overlapping windows
make this evidence for prioritization, with no causal or cost estimate.

## Simulate the replacement dependencies

Each row starts from Wave 6. The last two columns compare only the original
30 modules. New owners count toward total links and component size.
The [scenario definitions](../../tools/ci/coupling-study.py) list every edit.

| Hypothesis | Links | Largest component | Original modules in largest original group | Original pairs lost / gained |
| --- | ---: | ---: | ---: | ---: |
| Baseline | 176 | 25 | 25 | 0 / 0 |
| Delete both Sports ↔ Watch links | 174 | 25 | 25 | 0 / 0 |
| Extract shared game context for three Sports dependencies | 176 | 25 | 25 | 0 / 0 |
| Both tune paths depend on a new admission owner | 177 | 25 | 25 | 0 / 0 |
| Route Sports Tune through a Live Tune adapter | 177 | 26 | 25 | 0 / 0 |
| Move sound handoff to existing Media | 175 | 24 | 24 | 27 / 0 |
| Add a Player Windows → Media callback to that move | 176 | 25 | 25 | 0 / 0 |
| Create a separate sound owner | 179 | 25 | 24 | 27 / 0 |
| Also call that owner back from Player Windows | 180 | 26 | 25 | 0 / 0 |
| Include tune feedback via Window Wiring | 177 | 26 | 26 | 0 / 26 |

All 27 lost paths start at Player Windows. This predicts a narrower
dependency surface for that module. It says nothing about runtime speed,
defect rate or how often other modules must change.

## Who owns each decision?

| State and authority | Dependency to keep | Dependency to challenge |
| --- | --- | --- |
| PlayerWindowsStore owns sessions and who is heard | Window commands and sound history keyed by player identity | Looking up tile liveness and fallback from inside window commands |
| MultiviewStore owns tile IDs, layout, picks and rollback | Query the current grid when resolving a surface or restoring sound | Mirroring the grid in a new sound owner or retaining a stale ID |
| Player streams own active tokens and sources. PlayerStore projects playback state | Stop the matching session and publish the result | Treating surface reuse as proof of identity |
| TuneStore owns tickets, selection, staged work and parked playback. Runtime owns viewing revisions | Conditional reserve, commit, release and restoration | Repeating Cast and capacity rules at entry points |
| Sports Tune owns pending inspections and prompts | Verify the airing, account and PIN, cancel superseded work | Reaching into hub state to decide generic playback admission |
| Sports Watch owns pending choices, replay and overlay state. Sports owns listings and hub navigation | Ask the owner for score visibility and the verified listing | Broad store access for narrow facts, including 21 Watch → Sports store calls |

### 1. Pilot sound handoff

[Player Windows](../../crates/iptv-app/src/root/player_windows.rs) calls
Multiview for `tile_id_on`, `fallback_tile_untracked`, `has_tile_untracked`
and `session`. These are its only outgoing root calls. Multiview already
uses five window sound and playback queries or commands.
[Media](../../crates/iptv-app/src/root/media.rs) already calls both modules.

Move surface resolution and the Close/Stop handoff into a small operation
under Media. Let the operation read the current tile facts and pass them
to window state. Keep one sound history. Make bypassing handoff with a raw
Close/Stop impossible or guard the call sites. Leave other commands local.
Avoid a callback into Media from Player Windows.

* Keep reactive resolution in window → tile → main-on-zero order. Preserve
  untracked command reads and hand sound back before applying Close/Stop.
* Trace the three lookups in `wiring/listen.rs` and one in
  `playback/multiview.rs`, Close in `playback/player_windows.rs` and Stop
  in `playback/player.rs`. Listen already uses Media. The three playback
  files could gain direct Media dependencies outside the root matrix.
  Check those crossings and the existing Media → playback hooks for cycles.
* Exercise a stopped window, a closed window returning sound to its tile,
  a removed or replaced tile, a reused surface, a muted detour and absent
  stores. Start with [window store tests](../../crates/iptv-app/src/stores/player_windows.rs)
  and [heard-player scenarios](../../crates/iptv-app/tests/app/multiview_heard.rs).
  Reject a move that changes ordering, duplicates ownership or hides the
  same dependency behind a callback.

### 2. Pilot shared tune admission

Sports Tune → Live Tune has 12 path calls. Seven read the epoch. Moving
only reserve and commit leaves the link intact. Keep exact-airing evidence
in Sports. Let a shared operation check identity, capacity and Cast policy
and return a typed outcome. Let the caller present the appropriate notice.
Measure success by changing a refusal rule once and exercising both paths.
Keep Live TV picker replacement distinct from a verified Sports add.

Use [Playback](../../contracts/ownership/src/Playback.antt) for the existing
single-slot revalidation result. The next proof obligation concerns late
release. Stage request A on surface zero and park session S. Replace A with
B, transferring S and issuing a new revision. Cancel A late. Releasing by
surface alone could clear B or restore S too early. This is a hypothetical
mutation. [Sports Tune](../../crates/iptv-app/src/root/sports_tune.rs)
already calls `release_viewing_revision`.

Prove that a stale release is inert, that only the current revision can
restore S and that replacement preserves a single owner. Replay the same
trace against Rust with a controlled completion order, including a normal
cancel and a deliberately unkeyed release. Pair it with the existing
`row45_abandon_unstarted_resumes_parked_session_for_unpublished_verified_choice`
test. This study adds no proof of implementation correspondence.

### 3. Defer the broad Sports split

First test a score-privacy change across windows and replay, a dynamic
decoder limit across picker and verified add, and a non-primary window
request with an independent account. Record which owners must change.
Extract a fact only when its writer and invalidation rules are known.
A shared context that forwards all reads would keep the same reachability.

## Reproduce and review

From a full clone with Python 3.12+, Git and the Rust toolchain, use a new
output directory. The command scans archived commits without switching branches.

```sh
python3 tools/ci/coupling-study.py target/topology
python3 tools/ci/coupling-study.py target/topology --reuse --compare HEAD
```

Open `target/topology/index.html` locally. Select a cell for call counts,
symbols and the effect of removing the link. The other views show legacy
tokens, resolved crossings and joint changes. Each revision has weighted
TSVs and its source reports. Use `graphs.tsv` and `delta.tsv` to compare
the candidate with Wave 6. Components, single-link cuts, scenarios and the
interactive views stay pinned to the study. Inspect `joint-commits.tsv`
for the history behind each pair. Start fresh after changing scanner logic.

For each future PR, state the decision and writer, predict lost and added
paths including callbacks, then compare the result with the prediction.
Record the changed callers and the test or proof that would catch a broken
lifecycle. Keep graph counts advisory. A leaf dependency may be essential.

This combines [information hiding](https://doi.org/10.1145/361598.361623),
[design structure matrices](https://dash.harvard.edu/entities/publication/73120379-47f9-6bd4-e053-0100007fdf3b)
and [mining joint changes](https://doi.org/10.1109/ICSE.2004.1317478).

## Testing the predictions

Both pilots started from `829b7e6c6`. The table gives directed links,
largest SCC and reachable pairs in that order. Each row uses the same
scanners. The combined row is a local merge of the two pilot heads.

| Revision | Root calls | Operation crossings |
| --- | --- | --- |
| Base | 176 / 25 / 731 | 404 / 36 / 2,513 |
| Sound handoff · `4d4f73488` | 175 / 24 / 704 | 404 / 36 / 2,513 |
| Admission · `4fd86cbc5` | 176 / 25 / 731 | 404 / 36 / 2,513 |
| Both pilots | 175 / 24 / 704 | 404 / 36 / 2,513 |

**Sound handoff.** All 27 lost root paths started at Player Windows.
Across operation boundaries, Player Windows → Multiview disappeared and
Playback → Media appeared. Media already calls Playback through the audible
and stop hooks. Neither the set of reachable crossing pairs nor the largest
crossing component changed. The improvement is local to root wiring.

**Admission.** Live TV and Sports share an entry decision. Forcing refusal
in that decision broke both entry paths. Sports still needs Live Tune for
epoch and staged work. The evidence supports policy reuse. Neither graph
shows a structural reduction.

### Next experiments

These are independent deletion simulations against the sound pilot. They
estimate the most the specified cuts alone could save. Before editing,
add the proposed replacement links to each simulation and trace the real
callers. The options overlap and their savings cannot be added.

| Question | Remove for the simulation | Largest SCC | Reachable pairs lost |
| --- | --- | ---: | ---: |
| Can Favorites use the list from the opening action? | Crossings from Favorites Editor to Guide | 36 → 35 | 44 |
| Can the session owner supply the playback facts used by secondary windows? | Crossings from Player Windows to Player and Playback | 36 → 35 | 46 |
| Can one input operation own touch cleanup? | Root calls from Chrome to Player and Guide | 24 → 21 | 76 |

* **Favorites.** Preserve the selected row and active list order. Test an
  editor opened from another list, a changed catalog and a second window.
  Reject passing a stale list or rebuilding it on every open to save a link.
* **Window playback.** Trace stream key, picture-in-picture state and pause
  state to their writers. Keep reactive updates scoped to session identity.
  Reject a mirror of player state or a callback that recreates the cycle.
* **Touch cleanup.** Follow `chrome::touched` through exit deadline, external
  playback, zap, browse activity, guide selection and last input mode. Keep
  the PIN overlay exception. Moving both commands to a helper that Chrome
  calls back would invalidate the estimate.

### Sports privacy as a policy experiment

On the sound pilot graph, deleting both Sports ↔ Sports Watch root links
leaves the root SCC at 24 and reachability at 704. Removing the one
resolved Sports → Sports Watch crossing leaves the crossing SCC at 36 and
reachability at 2,513. Expect zero reachability savings from these cuts.

The presentation layer already has a [window privacy decision](../../crates/iptv-presentation/src/sports/score_privacy.rs).
Try changing one replay rule in that owner. Aim for one predicate edit,
zero consumer edits and four passing checks covering main live, main replay,
a player window while the main window replays, and a tile. Deliberately
break replay protection and confirm that a real consumer detects it.
If the baseline already meets the goal, record that evidence before
proposing another abstraction.
