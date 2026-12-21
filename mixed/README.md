# Patina mixed desktop pilot

Local experiment on bd17dd113 (2f5599aa3 + 97e68abad). This is a headless test entry. No release launcher, packaging or platform defaults change.

## Run

Use the normal Patina development setup, with the pinned sibling nsh-patina checkout and its release nsh CLI. On Linux provide the pinned Patina mpv library directory if it lives outside this worktree.

```sh
export PATINA_MPV_LIB="$HOME/src/patina-iptv/target/mpv-runtime-linux/lib"
./mixed/run.sh 6
./mixed/check-bundles.sh
cargo test --locked -p iptv-app --features mixed-pilot --test app -- architecture::
```

The script rebuilds the TSX bundle, finds the test executable from Cargo and alternates which mode runs first. Each sample gets a fresh isolated home and a generated 40-channel catalog. Raw logs go under target/pilot-results. Both modes link the same debug binary, use a controlled clock and omit the minimize harness. The control enters the Rust App directly. The mixed mode loads JS source from disk and registers the UI set. Playback observations come from the headless host.

## What the experiment establishes

- The component accepting the NSH slots must also place them. Nesting the Rust App component under MixedRoot delivered both props and projected 18 Settings rows, yet neither slot rendered. Sharing the Rust app_content body between the two roots fixed both cases. Rust owns real window creation and the existing player tree.
- TSX chooses NativeChannelList. Rust owns the store, virtual list and input handling. No channel rows cross the JS bridge. Tests require a native host ancestor, scroll through new rows, open row and group menus and verify stable player identity and open count.
- A Rust secondary window saves a preference, the TSX main editor reads it and switches it back, and the test checks settings.json, the live secondary switch and the reopened main editor. Disabling the TSX handler in a scratch bundle failed at the disk assertion. Changing sidebar width and spacing in a separate bundle passed both workflows without recompiling Rust.
- The primary editor exposes a versioned view and commands. Secondary windows and VPN overlays keep their Rust UI. Only the tested preference flow has demonstrated parity. Text draft retention, focus, keyboard and remote navigation, accessibility, localizations, stale callbacks, lifecycle-heavy editors and multiple simultaneous TSX editors still need work.

## Architecture decision

Keep the native list. Before migrating another screen, extract one Settings view model and typed actions usable by both renderers. Move refresh and projection ownership there, then remove duplicated Rust rendering incrementally. The pilot adds six direct store references and two screen references in mixed.rs. The scanner cannot account for TypeScript consumers. A single global primary binding and string commands are pilot constraints. Require per-window ownership and explicit stale-action tests before expanding to peers.

## Linux measurements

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
