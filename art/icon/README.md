# App icon, banner and splash masters

Patina's mark is a vintage TV set: rounded screen, feet and rabbit-ear
antennas tipped in the Blue accent. The masters are SVG, drawn in the
default theme's colors (Dark ground `#141C21`, text `#E8EDF0`, Blue accent
`#9CCBEB`; `crates/iptv-app/src/theme.rs`):

- `glyph.svg`: the set with a lowercase "p" on screen and the power light
  in the corner, transparent, in a 100×100 box. Every app icon draws it.
- `banner.svg`: the Android TV banner (320×180): the whole wordmark on the
  set, on the Dark ground.
- `splash.svg`: the same wordmark on a transparent ground. The startup
  splash draws it as a vector (`host::splash_artwork`) centered on the
  window's color: on a TV, 28% of the screen's width (270 dp of 960);
  elsewhere 60% of a narrow screen's width and at most 360 dp wide (on
  screens over about 1540 dp, 23.4% of the width: 450 dp at 1920). It
  keeps its shape on every screen and orientation.
- `variants/`: the icon on the Blue and light grounds, for use outside
  the app.

`tools/make-icons.py` builds every icon from them (desktop, iOS, Android
adaptive and themed layers, TV banner, `play-512.png` for the Play
listing), rendering each size from the vectors with `rsvg-convert`:

    uv run --no-project --with pillow python -I tools/make-icons.py

The Android themed icon is a VectorDrawable converted from `glyph.svg`, so
keep that file to rectangles, circles, paths and groups whose transform is
`translate(...) scale(...)`.

macOS uses `crates/iptv-app/icon.png` with an 824 px tile on a 1024 px
canvas. Linux uses `icon-linux.png` with a 480 px tile on a 512 px canvas
for the hicolor icon theme's `512x512/apps` directory. The installed
Windows application uses `icon.ico` with a 1008 px tile on a 1024 px canvas,
rendered directly at seven sizes. Rebuild it with `--only windows`. NSH's
Windows development host uses the Linux PNG. Rebuild both assets with
`--only linux-windows`.

iOS packages use `crates/iptv-app/icon-ios.png`, an opaque 1024×1024 tile
with no inset or corner mask; iPadOS supplies the mask. The desktop icon's
transparent margins must not be used for iOS. Rebuild only this asset with
`--only ios`. The release preparation script selects it with
`--icon icon-ios.png`.
