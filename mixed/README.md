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

The main window and first peer each have a TSX slot. Additional peers, missing Settings slots and VPN overlays use Rust. A surface number alone cannot identify an opening. The session gets a unique mount identifier. Each projection has a revision and Rust retains the actions referenced by the numbered controls. Its equality includes the private playlist incarnation, even when displayed text stays identical. The transport rejects callbacks for inactive owners, other sessions, stale revisions and unknown actions.

- The registry generates native.d.ts. After deliberate API changes, run `PATINA_WRITE_TYPES=1 ./mixed/run.sh 1` and review the generated diff. Normal runs compare it byte for byte and run the NSH type checker.
- check-bundles.sh changes layout, disconnects the main switch, removes the peer slot and injects stale actions into the real two-window workflow. Only the disconnected switch should fail, at the disk assertion. Run `cargo test --locked -p iptv-app --features mixed-pilot --lib stores::settings_screen` for the replaced-playlist case and native Settings tests.
- The architecture test checks Rust tokens in the mixed transport. The native host wires the Channel List directly. The Settings transport imports the model. This check cannot prove the absence of indirect dependencies or validate TypeScript behavior.
- The pilot removes five Settings type references from the bridge and adds six in the model and projection. Net growth is one tracked reference. There is no demonstrated reduction in total structural coupling.

Before expanding, test drafts across peer refresh, editor replacement and interrupted saves. Resolve keyboard and remote focus, accessibility, localization, realistic layouts and larger lists. Avoid mirroring TV channel rows in JS.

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
