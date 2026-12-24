# Verify and package an API 5 guide

See [native CSS and Default components](STYLING.md) for styling and reuse.
See [standalone Default](../examples/default/README.md) for the experimental API 7 desktop plugin.

To make a guide with one command, run `python3 my_guide.py` here. It downloads
the pinned tools for Linux or macOS, checks their SHA-256 against
[`toolchain.json`](toolchain.json), asks four questions, shows each design in
your browser with made-up channels and builds the one you choose. It needs only
Python 3.10+ and Bash. No Rust, NSH checkout or environment variables. Run
`python3 my_guide.py --help` for editing, packaging and trying a guide in a
development build.

Read the [viewer walkthrough for coding agents](starter/AGENTS.md) before designing a guide. The scaffold copies it into each new project.

Try the [Patina design system](DESIGN.md). Run `python3 -B design.py components` here for the offline reference. After setting up the preview tools, run `python3 -B design.py preview --interactive` to try the [component gallery](gallery/README.md).

Use Python 3.10+, Bash, the NSH CLI built from `24aaed6cad66d4456cbaae5145694dd9c1aafae0` and the matching TypeScript 7.0.2 compiler. Use only trusted project files and tools. The preview runs project code.

See the [component recipes](RECIPES.md) and [guide playground](playground/README.md) after verifying the starter.

After `python3 my_guide.py tools`, the commands below find both tools without
the two exports. To use your own copies, set these paths once in your shell.
Both tools must already be available locally. Omit `NSH_TSC` if NSH already cached the compiler for your platform. The helper looks under `NSH_CACHE`, then the usual NSH cache for Linux or macOS. A missing compiler stops verification before NSH runs.

```sh
export KIT="/absolute/path/to/kit"
export NSH_CLI="/absolute/path/to/nsh"
export NSH_TSC="/absolute/path/to/package/lib/tsc"
python3 -B "$KIT/verify.py"
```

The last command checks the bundled SDK pin, type checks the starter, runs its headless tests, builds the split plugin and compares the result with `starter.pin`. It discards the temporary package. No Patina checkout, launcher or running service is required.

## Interview a viewer and build their chosen guide

From a writable directory, start with a new session directory name. Python alone can
run the interview and generate the browser comparison. Native previews and
builds require the pinned tools above.

```sh
python3 -B "$KIT/design.py" interview my-study
```

An agent can [ask one question at a time](starter/AGENTS.md) and supply known
answers with `--priority compare|read`, `--input remote|keyboard|mouse|touch`,
`--density compact|large` and `--accent system|mint|amber`. Omit any flag to be
asked. Use synthetic listings. The session stores only these choices and the SDK
pin, plus the generated files.

Open the printed `review.html` links. Schedule leaves more room for rows.
Details adds the focused programme and next start above the list when space
allows. Priority recommends which to try first. Remote increases text size,
touch enlarges action targets, and density changes row size. Patina can adjust
colors for contrast. The browser simulates OK and Back. Preview the actual
candidate code on generated data before deciding.

```sh
python3 -B "$KIT/design.py" preview my-study/schedule.tsx --interactive
python3 -B "$KIT/design.py" preview my-study/details.tsx --interactive
```

After the viewer chooses, pass `--choose schedule` or `--choose details`
explicitly. Use a unique local ID and a new output directory.

```sh
python3 -B "$KIT/design.py" build my-study --choose details --id local.my-guide --output my-guide
```

The command checks the review files against the current template, copies the
chosen TSX and stylesheet into `project/`, type checks, runs project tests, packs
and checks the API 5 manifest. Keep `view/` and its digest in `pin` together.
`selection.json` records the chosen design and the source, stylesheet and package hashes. A failure leaves
the session for another attempt. Use a new session if the design changes.

For a custom layout beyond these two designs, edit the resulting project and
rerun `verify.py` into a new directory. Approval of a design does not install
it, publish it or grant permission to access a provider. Test playback, input
and return paths separately on the target host.

## Create a guide

From a writable folder, run the following commands. Choose unused project and package paths.

```sh
python3 -B "$KIT/scaffold.py" my-guide
python3 -B "$KIT/verify.py" my-guide local.my-guide my-view
```

Edit `my-guide/Plugin.tsx` and repeat the second command with a fresh output path. The verifier stages `Plugin.tsx` with its optional compiled `styles.css`, `App.tsx`, `App.test.tsx` and the project's pinned `patina-sdk` copy with the kit's standard preview configuration. Generated files stay in temporary storage. Keep helper components in `Plugin.tsx`. The API 5 module must export literal `api = 5` and a `views` object. Preserve the snapshot entry point when adding a mounted renderer.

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
