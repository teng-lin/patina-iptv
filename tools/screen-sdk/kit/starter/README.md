# Local guide

Start with the [viewer walkthrough](AGENTS.md). Record the first confusing interaction and fix it before packaging.
Set `KIT` to the unpacked kit directory and configure the offline tools as described in its README. From this project directory, run one command with a new output path.

```sh
python3 -B "$KIT/verify.py" . local.guide.starter ../my-view
```

Edit `Plugin.tsx`. Keep helpers in that file. Preview data belongs in `App.tsx` and assertions in `App.test.tsx`. Keep the local SDK unchanged. NSH line limits belong in the text style, for example `<Text style={{ numberOfLines: 1 }}>Guide</Text>`.

- `views.guide` renders one API 5 snapshot. `mountedGuide` uses the same presentation with a live reader.
- The host supplies up to nine positions and owns playback, policy and navigation. A position may switch channels. Pass `slot.select` directly to `OfferButton` so it retires the previous target when the offer changes.
- Verification prints the package digest on success. Keep it outside the package for the host.
