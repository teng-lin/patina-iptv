# Guide endurance

Repeats guide navigation, plugin swaps, rollback and playback recovery on one
engine, then judges memory and work. Offline, with generated channels.

```bash
export NSH_CLI=/absolute/path/to/nsh NSH_TSC=/absolute/path/to/tsc
python3 -B run.py --packages DIR --out NEW_DIR                 # about 10 s
python3 -B run.py --packages DIR --out NEW_DIR --cycles 1000   # soak, minutes
python3 -B run.py --packages DIR --out NEW_DIR --controls      # every fault
python3 -B test_run.py                                         # limits, no NSH
```

`DIR` holds `cinema/Plugin.js` and `uhf/Plugin.js`. Both must match the digests
in [gallery.json](../gallery.json). Needs Linux and `unshare`. Each run gets a
private HOME and a network namespace with no route out. `--out` keeps
`result.json`, `samples.jsonl`, `check.log` and `nsh.log`. With `--controls`, both
clean scenarios must pass before the fault runs start.

Exit 0 means every check and limit held. Exit 1 means one did not, or a control
was not rejected as expected. Exit 2 means the run could not be judged, for
example with missing samples, another package build or a timeout.

## One cycle

1. Walk 12 rows down and back up. The guide must show each channel.
2. Swap to the other guide through the gallery. A command held from the old
   guide must do nothing.
3. Choose a guide that throws, one with the wrong API and one that fails to
   load. The working guide must stay or return.
4. Press a row. It must tune exactly once.
5. Stall or drop playback, swap guides meanwhile, then recover. A stall keeps
   its connection. A drop opens exactly one more, after Retry. Held retry and
   resume commands must do nothing, and the player must never remount.

A second scenario spends the whole hot reload budget of one engine.

| Limit | Under 200 cycles | From 200 cycles |
| --- | --- | --- |
| Resident memory growth after warm-up | 64 KiB per cycle | 8 KiB per cycle |
| Retired guide mounts still reachable | 12 | 12 |
| View operations of the same walk, end against start | 1.02 | 1.02 |

## Memory per key and per swap

`nsh test` keeps every view command, which hides a small leak. `memory.rs` drives
the same staged app through the Rust headless API and clears that record.

```bash
python3 -B memory.py --driver BIN --packages DIR --out NEW_DIR             # about a minute
python3 -B memory.py --driver BIN --packages DIR --out NEW_DIR --controls  # about three
python3 -B test_memory.py                                                  # judge only
```

Build `BIN` from `memory.rs` with `rustc --edition=2024`. Pass `--extern` for
`nsh_core`, `nsh_engine`, `nsh_testing` and `libc`, and `-L dependency=` for their
dependencies, all from one build of the NSH in `nsh.rev`. Needs glibc.

NSH's style caches fill and empty about 5 MB apart, so each window keeps only its
lowest reading. The judge skips the warm-up windows, then compares the floors of the first
and last half of the rest. Exit codes are those of `run.py`.

| Limit | Per key | Per swap |
| --- | --- | --- |
| Rust memory | 64 B | 6 KiB |
| Other `malloc` memory, mostly JavaScript | 400 B | 4 KiB |

The controls keep the command record, leak 1 KiB per down key and retain every
guide mount. A leak below these limits is not seen.

## What is real

Real sources are the gallery, slots, full guide view, hot reloader, playback
leases, retry card and the two pinned packages. The runner points native module
lookups in staged copies at `fixture/desktop.ts`.

Native state, key routing, the chunk loader and the player are synthetic. This
cannot find leaks in native views, mpv, GTK or image caches, or prove that a real stream
reconnects. Modules load once per engine here, so it does not measure the memory
of evaluating new builds. Memory covers the whole test process. Timing is not
judged.
