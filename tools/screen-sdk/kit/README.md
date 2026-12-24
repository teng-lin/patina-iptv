# Verify and package an API 5 guide

Read the [viewer walkthrough for coding agents](starter/AGENTS.md) before designing a guide. The scaffold copies it into each new project.

Try the [Patina design system](DESIGN.md). Run `python3 -B design.py components` here for the offline reference. After setting up the preview tools, run `python3 -B design.py preview --interactive` to try the [component gallery](gallery/README.md).

Use Python 3.10+, Bash, the NSH CLI built from `24aaed6cad66d4456cbaae5145694dd9c1aafae0` and the matching TypeScript 7.0.2 compiler. Use only trusted project files and tools. The preview runs project code.

See the [component recipes](RECIPES.md) and [guide playground](playground/README.md) after verifying the starter.

Set these paths once in your shell. Both tools must already be available locally. Omit `NSH_TSC` if NSH already cached the compiler for your platform. The helper looks under `NSH_CACHE`, then the usual NSH cache for Linux or macOS. A missing compiler stops verification before NSH runs.

```sh
export KIT="/absolute/path/to/kit"
export NSH_CLI="/absolute/path/to/nsh"
export NSH_TSC="/absolute/path/to/package/lib/tsc"
python3 -B "$KIT/verify.py"
```

The last command checks the bundled SDK pin, type checks the starter, runs its headless tests, builds the split plugin and compares the result with `starter.pin`. It discards the temporary package. No Patina checkout, launcher or running service is required.

## Create a guide

From a writable folder, run the following commands. Choose unused project and package paths.

```sh
python3 -B "$KIT/scaffold.py" my-guide
python3 -B "$KIT/verify.py" my-guide local.my-guide my-view
```

Edit `my-guide/Plugin.tsx` and repeat the second command with a fresh output path. The verifier stages only `Plugin.tsx`, `App.tsx`, `App.test.tsx` and the project's pinned `patina-sdk` copy with the kit's standard preview configuration. Generated files stay in temporary storage. Keep helper components in `Plugin.tsx`. The API 5 module must export literal `api = 5` and a `views` object. Preserve the snapshot entry point when adding a mounted renderer.

Success prints one SHA-256 digest to stdout. Keep that digest separately for the host. Diagnostics go to stderr. The output folder contains `Plugin.js` and `manifest.json`. The sibling `my-view.nsh.sources.json` records module inputs. The verifier refuses existing outputs. A matching digest identifies the bytes and does not certify the code.

The default `--template starter` creates a station list. Choose `--template timeline` for a compact one-hour schedule with a time ruler. Each station tile owns selection. The programme cells display the host’s current and next listings when timing offsets are available. The synthetic starter frame supplies an untimed title so you can also check the fallback.

```sh
python3 -B "$KIT/scaffold.py" my-schedule --template timeline --verify
python3 -B "$KIT/verify.py" my-schedule local.my-schedule my-schedule-view
```

The first command type checks and tests the new project with the configured offline tools. The second verifies and packages it.

## Resolve common failures

- For TS2322 about `TextProps`, write `<Text style={{ numberOfLines: 1 }}>Title</Text>`. Merge the setting into any existing style.
- For an SDK pin error, restore the project's entire `patina-sdk` directory from this kit. Keep `sdk.pin` unchanged.
- For missing modules, remove imports of extra project files. Import SDK helpers from `patina-sdk`.
- For an empty suite, add at least one headless test to `App.test.tsx`. Use generated preview data and check the result of each action.

The lower-level `bash "$KIT/pack.sh" ENTRY MODULE_DIR ID NEW_OUTPUT` remains available for existing callers. It omits preview tests. To exercise the kit's own controls, run `python3 -B -m unittest discover -s "$KIT"`.
