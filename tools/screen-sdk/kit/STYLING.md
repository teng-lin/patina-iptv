# Styling Patina guides

For a new guide, run the [interview](README.md#interview-a-viewer-and-build-their-chosen-guide).
Both layouts share a `styles.css`. Preview them with `design.py preview`.
After choosing a layout, edit the copy in the generated project and rerun
`verify.py` with a fresh output directory.

## A native card

Place this import on the **first line** of `Plugin.tsx`. Use a named style on
a native element. The compiler checks property access, including misspellings.

```tsx
import styles from "./styles.css";
import { View } from "nsh";

function Card() {
  return <View style={styles.card} />;
}
```

Put `styles.css` beside the entry.

```css
.card {
  width: 176px;
  height: 44px;
  background-color: #C8DDEB;
}
```

For interactive cards, let the theme supply colors, text scale and focus
feedback. For example, use `style={{ ...styles.card, backgroundColor: theme().surface }}`.
Keep selection and playback independent. NSH also supports built-in utilities
such as `class="flex-row items-center"` directly in TSX.

## Supported CSS

The kit compiles this subset into native style objects in a temporary
directory before preview, type checking, testing and packaging. The runtime
loads the compiled plugin with no stylesheet fetch or CSS parser.
The pinned NSH CLI alone cannot bundle stylesheet imports. A side-effect
import and HTML-style class matching do not work. Use the kit commands above.

- One rule per simple class. Names are case sensitive. Use bracket notation
  for hyphenated names. Rules do not cascade. No selectors beyond a single
  class, media queries, URLs, variables, or at-rules.
- Nonnegative px or zero for width, height, min/max dimensions, gap,
  border-radius, border-width, font-size, padding, margin and their four
  individual padding or margin sides. One value per property. A px maps to
  one NSH layout unit.
- Six or eight digit hex for color, background-color and border-color.
- Zero or one for flex-grow and flex-shrink. Opacity accepts 0, 1 or a
  decimal between them written with a leading zero.
- Use row or column for flex-direction. Align items with center, stretch,
  flex-start or flex-end. Justify content with center, flex-start, flex-end,
  space-between or space-around. Use hidden or visible for overflow and
  left, center or right for text-align.

Use one local regular file up to 64 KiB. Unknown declarations, duplicate
rules and duplicate properties fail the build. The design review checks the
stylesheet along with the TSX and mockup. The chosen stylesheet digest is
recorded in `selection.json`.

## Default components

The app and kit share the components exported by [DefaultUI](patina-sdk/DefaultUI.ts).
Import them by name from `patina-sdk`. See the [rail fixture](../tests/default-rail/App.tsx)
for a working example. The components cover Guide header, ruler and empty
state, Search, media browse and detail, recording banner, playback controls,
menus, Settings rows, Sports and navigation tabs.
They also include [player panels](../tests/default-player-panels/App.tsx),
[pickers](../tests/default-picker/App.tsx), confirmations, library panels,
Guide inspection, playlist dialogs, multiview and picture-in-picture controls.
The [bundled Default plugin](../examples/default/README.md) supplies
the full presentation table, including Guide sources, Favorites, choosers,
remote editing, organization controls and actionable notifications.

The host supplies data and binds actions. An API 5 guide still receives only
its offered guide capabilities. Reusing a component does not grant access to
another surface. Patina keeps its native timeline grid, player, sensitive
editors and command validation.

For maintainers, edit the public components in `kit/patina-sdk` and the
static Settings rules in `tools/screen-sdk/DefaultSettings.css`. From the
repository root regenerate Settings styles and the standalone platform copies.

```sh
python3 -B tools/screen-sdk/default_ui.py --sync
cd tools/screen-sdk
python3 -B kit/module_digest.py digest kit/patina-sdk >kit/sdk.pin
python3 -B test_components.py
python3 -B kit/check_examples.py
```

The component runner checks exact source parity before building any fixture.

## Native ownership

Follow NSH's hybrid example in `examples/rust-exports`. Put screen composition,
spacing and interaction feedback in TSX. Give native components typed values
and callbacks for high-frequency work. Keep playback, permissions and
validation in Rust. Use theme accessors for the active viewer's choices.

Patina uses Rust's `theme.rs` for eight shared colors, resting opacity and
row radius. The same module supplies three Settings panel dimensions. The sync
command reads those declarations and updates the public SDK. A declaration
it cannot resolve stops the sync. The contrast-adjusted secondary text colors
remain specific to TSX.

For fixed JSX styles in Default, the generator updates the literal after a
`/* token:listText */` or `/* css:heading */` comment. This keeps static
properties out of the reactive update path. The CSS rules for Settings
are scoped to its TSX presentation. Rust uses NSH's typed styling API.
