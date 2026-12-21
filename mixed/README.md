# Patina mixed desktop pilot

Local experiment on the tree merged in #1343 (8030341d4). This is a headless test entry. No release launcher, packaging or platform defaults change.

## Run

Use the normal Patina development setup, with the pinned sibling nsh-patina checkout and its release nsh CLI. On Linux provide the pinned Patina mpv library directory if it lives outside this worktree.

```sh
export PATINA_MPV_LIB="$HOME/src/patina-iptv/target/mpv-runtime-linux/lib"
./mixed/run.sh 6
./mixed/check-bundles.sh
cargo test --locked -p iptv-app --features mixed-pilot --test app -- architecture::
```

The script rebuilds the TSX bundle, finds the test executable from Cargo and alternates which mode runs first. Each sample gets a fresh isolated home and a generated 40-channel catalog. Raw logs go under target/pilot-results. Both modes link the same debug binary, use a controlled clock and omit the minimize harness. The control enters the Rust App directly. The mixed mode loads JS source from disk and registers the UI set. Playback observations come from the headless host.

## Wave 20

The Rust and TSX Settings screens share a mounted Model for page and row reads, refresh, close, tab changes and row activation. The store retains policy. Native editor rendering still uses the existing editor methods. The model currently depends on NSH reactive primitives and lives inside the app.

The main window and first peer each have a TSX slot. Additional peers, missing Settings slots, phone setup and QR scanning use Rust. A surface number alone cannot identify an opening. The session gets a unique mount identifier. Each projection has a revision and Rust retains the actions referenced by the numbered controls. Its equality includes the private playlist incarnation, even when displayed text stays identical. The transport rejects callbacks for inactive owners, other sessions, stale revisions and unknown actions.

- The registry generates native.d.ts. After deliberate API changes, run `PATINA_WRITE_TYPES=1 ./mixed/run.sh 1` and review the generated diff. Normal runs compare it byte for byte and run the NSH type checker.
- check-bundles.sh changes layout, disconnects the main switch, removes the peer slot and injects stale actions into the real two-window workflow. Only the disconnected switch should fail, at the disk assertion. Run `cargo test --locked -p iptv-app --features mixed-pilot --lib stores::settings_screen` for the replaced-playlist case and native Settings tests.
- The architecture test checks Rust tokens in the mixed transport. The native host wires the Channel List directly. The Settings transport imports the model. This check cannot prove the absence of indirect dependencies or validate TypeScript behavior.
- The pilot removes five Settings type references from the bridge and adds six in the model and projection. Net growth is one tracked reference. There is no demonstrated reduction in total structural coupling.

## Wave 21

The main and first peer Settings slots use shared TSX page and editor layouts. Rust provides localized labels, choices and enabled state. VPN linking and the blocked banner use the same command registry. Pairing by phone and QR scanning stay native. Rust owns validation, persistence, window creation and playback.

The two-window workflow checks independent navigation and saved preferences. A separate workflow edits transparency, changes another setting from a peer, and checks the committed value on disk. This covers a numeric draft. Free-text IME interaction, VPN pointer routing and accessibility with real assistive technology still need device testing.

## Wave 22

All four features share a Rust session implementation. The feature model supplies a projection and resolves allowed actions. Rust checks the live window, mount and current revision before dispatch. Late cleanup can clear only its own binding. Work already started by a command still needs the feature's own completion and cancellation checks.

| Surface | TSX pilot | Rust responsibility |
|---|---|---|
| Settings | Pages, rows, editors and selected VPN controls | Validation, drafts, persistence and native fallbacks |
| Search | Main window Clear button | Query replacement, cancellation, history and results |
| Recordings | Main and first peer header, actions and delete confirmation | Native list, job identity, background updates and deletion |
| Sports | Main hub groups, events and score control | Score privacy, selection and navigation |

Run the commands above to test the generated types, four focused workflows, and the two repeated desktop scenarios. For model and lifecycle coverage also run `cargo test --locked -p iptv-app --features mixed-pilot --lib`. The model tests cover stale actions after a job change, delete confirmation and a late window cleanup. The app test caught an additional problem when Back left recording actions visible. The projection now issues row actions only while the native action menu is open.

### Decision

Keep the pilot opt-in. It demonstrates reuse of window lifetimes and typed commands across screens. Compared with 8030341d4, the checked-in inventory gains 15 store/root references and five screen references while both renderers coexist. These are source references, not a count of cycles. There is no evidence yet of a net structural reduction.

Three alternating rounds on Linux produced 12 successful isolated samples. Median peak RSS rose from 199.86 to 206.83 MiB in the Channel List scenario and from 208.60 to 213.99 MiB in Settings. Median time to a visible switch was 152.82 ms in Rust and 142.75 ms in mixed mode with overlapping ranges. These small debug samples cannot predict device performance.

Before expanding, take one Settings page through a packaged launcher, verify keyboard, remote, touch, theme and accessibility parity, then measure the code and dependencies left after removing duplicate rendering. Keep high-volume surfaces such as Channel List native. The current pilot requires a native Channel List slot, assumes a fixed set of windows and does not establish full screen parity.

## Foundation observations

The component accepting NSH slots must also place them. Nesting the Rust App component under MixedRoot delivered both props and projected 18 Settings rows, yet neither slot rendered. Sharing the Rust app_content body between the two roots fixed both cases. Rust owns real window creation and the existing player tree. The native list test requires a native host ancestor, scrolls through new rows, opens row and group menus and verifies stable player identity and open count.

## Original foundation measurements before Wave 20

All 24 isolated runs passed. Medians over six rounds for each scenario and mode, in wall-clock milliseconds except peak process RSS. The two Guide measurements are from separate scenarios. They start before engine configuration and end when the first channel appears. Settings includes navigation through the rail to a visible switch. List and wheel end at observable content changes. RSS comes from Linux wait4 for the test process including the isolated child high-water mark.

| Measurement | Rust | Mixed |
|---|---:|---:|
| Guide in list scenario | 248.51 | 250.91 |
| Open Channel List | 50.16 | 52.78 |
| Wheel to changed rows | 12.50 | 12.95 |
| List scenario peak MiB | 196.66 | 203.46 |
| Guide in Settings scenario | 249.00 | 256.26 |
| Open Settings | 153.51 | 148.84 |
| Settings scenario peak MiB | 205.18 | 211.18 |

Peak RSS increased consistently by 6–7 MiB. Timing ranges overlap. The sample cannot establish a speedup or quantify production rendering, GPU work, input-to-display latency, release build size or television performance. The CLI reported 4–13 ms to rebuild this small TSX bundle, excluding startup and test execution. One incremental rebuild of the Rust test binary took 33 seconds. Developer iteration is the strongest reason to continue this experiment.
