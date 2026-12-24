# Default, the bundled Patina experience

[Plugin.tsx](Plugin.tsx) is the entry point for both the built-in experience
and the installable reference plugin. It uses only the public SDK. Desktop
and mobile Screens builds link it into the main bundle so first launch,
offline use and returning to **Built-in** need no download or local trust flag.

The host starts with an immutable snapshot of the complete API 7 renderer
table. Gallery guides such as Cinema and UHF replace their own surfaces.
The rest of the interface continues to use Default. Returning to Built-in
clears those overrides while keeping the player mounted.

## Maintaining the bundled experience

Edit this entry or the [public components](../../kit/patina-sdk/DefaultUI.ts).
Run the [style and SDK checks](../../kit/STYLING.md#default-components).
The sync command generates `mixed/BundledDefault.ts` with the public SDK
import resolved to the staged component barrel. The component sources
must match byte for byte. Changes to the SDK pin also change the OTA
compatibility ID, so build the matching host before testing an update.

## Trying a replacement locally

Use a split desktop debug build from this revision.
The Linux installer stores one private package. Launching the installed
copy is explicit each time. It does not change the Gallery or select a
plugin for the next normal launch.

Use a development profile with synthetic data. Review the code first.
The plugin runs with the app's access. Its SHA-256 identifies a specific
build and gives no guarantee about who wrote it. API 7 excludes provider
transport, catalog sharing and development reload.

## Build

Run from the repository root. Follow the [desktop setup](../../README.md)
to build the split host and set the shell variable `app`. Set up the
[pinned NSH tools](../../kit/README.md). Use the following commands in Bash.

```sh
set -eu
sdk=tools/screen-sdk
example="$sdk/examples/default"
work=$(mktemp -d)
mkdir "$work/project"
cp "$example"/*.tsx "$work/project/"
cp -R "$sdk/kit/patina-sdk" "$work/project/"
pin=$(cat "$example/default.pin")
actual=$(python3 -B "$sdk/kit/verify.py" "$work/project" local.default "$work/package")
test "$actual" = "$pin"
```

For an existing package, extract just `manifest.json` and `Plugin.js` into
`$work/package` and use the independently reviewed pin. Keep the optional
source record outside the package.

## Install and run on Linux

Choose an unused private root. The installer refuses to overwrite an existing
installation. Keep the receipt beside the active directory.

```sh
root="$HOME/.patina-default-lab"
manage() {
  python3 -B "$sdk/default_install.py" "$@" --root "$root" --expect-sha256 "$pin" --trust-local
}
manage install --package "$work/package"
manage inspect
python3 -B "$sdk/launch_view.py" --package "$root/active" --expect-sha256 "$pin" --trust-local -- "$app"
```

Quit the process before switching. To return to the built-in presentation
and then remove the local copy, run the following commands.

```sh
python3 -B "$sdk/launch_view.py" --builtin -- "$app"
manage remove
```

## Customize and verify

[Plugin.tsx](Plugin.tsx) supplies all 52 functions in `DefaultPresentation`.
To change one, replace its value in the table and retain its props and
action bindings. Review the resulting source and approve a new digest for
your own build. The host accepts one complete renderer table per engine.
An invalid table logs a warning and leaves the built-in presentation in
place. Rebuild and approve a new digest when upgrading from the earlier
22-, 39-, 44- or 51-role tables. A valid package can still fail during a draw. Restart
with `--builtin` to recover.

The plugin renders the Guide header, ruler and empty state, rail, menus,
search, Sports, media, recording banner, playback controls and Settings rows.
The same table now covers player panels, status, programme information,
game checks, missing favorites, confirmations, recovery, multiview,
picture-in-picture controls, toasts, library panels, playlist headers and
dialogs, Guide inspection, channel previews, choosers, Favorites,
custom groups, organization controls, Guide source dialogs, the remote
editor, Spotlight layout and actionable notifications.

The host mounts shared components including the native grid, channel and
search result lists, sports boards, video and text inputs. The native Search
list keeps each row's position, press, focus and accessibility label.
On desktop `DefaultSearchRow` paints inside that row with colors the host
resolved for the window that owns it. Mobile Screens keep the native row
paint until its scrolling cost has been measured on a device. The host retains sensitive
editors, focus routing, permissions and action validation. Call the callbacks
from the current props and discard them when the view closes. Linux file-key
recovery stays native so private filesystem details stay out of the plugin.

Run `bash tools/screen-sdk/test.sh` with the mixed-pilot test executable
and split bundle as its two arguments. The test runs the journeys twice, first
with the local package and then with the bundled entry alone. Each pass
labels non-null draws in its own diagnostic build. A visually identical fallback cannot pass
the per-journey checks. The installable build contains no tracing.
