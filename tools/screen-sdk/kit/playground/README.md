# Guide playground

From the kit directory, use the pinned local NSH runtime and offline TypeScript
compiler described in the [kit setup](../README.md). Set `NSH_CLI`, `NSH_RUNTIME`
and `NSH_TSC` to their local paths.

```sh
python3 -B playground/launch.py starter/Plugin.tsx
python3 -B playground/launch.py path/to/Plugin.tsx --interactive
```

For Linux interactive mode, the pinned CLI expects `$NSH_RUNTIME/linux/nsh-linux-host`. With a local release build, use a temporary runtime directory with a `linux` symlink to the build's `target/release` directory. The headless check needs only the CLI and compiler.

Replace `--interactive` with `--browser` to open the guide in a web browser. This
needs the tools from `my_guide.py tools`, but no desktop libraries. It listens only
on this computer, shows each edit you save and stops when you press Enter.

Both commands check the SDK digest, type-check the entry and run the headless
scenarios. The second also opens the NSH development host after the tests pass.
Use only trusted, self-contained API 5 guides with `views.guide`. If present,
`mountedGuide` receives a reactive reader. Otherwise the playground calls
`views.guide` with each snapshot. Returning null leaves the preview blank.

- **Data** cycles through 24 generated channels, an empty lineup, 12 channels
  with schedule gaps and disabled selections, and 10,000 channels with varied
  programme lengths. Only the nine host slots around focus are projected.
- **First**, **Up**, **Down** and **Last** move focus. Step through a synthetic
  day in 30-minute increments from 18:00. Select a channel in the plugin to
  simulate tuning. **Cover** withdraws offers until pressed again.
- **Size** cycles the preview through 640×360, 390×600 and 1280×720. Scroll
  to see larger previews. **Theme** switches the supplied palette. Fixed
  colours in a plugin stay fixed.

The launcher copies the entry into a temporary project. Relaunch after edits.
The host supplies synthetic frames only and starts no player. The temporary
project does not sandbox plugin code. Use the kit verifier for packaging.
