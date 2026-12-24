"""Keep the isolated platform builds on exactly the public Default component sources."""
import argparse
import json
import re
from pathlib import Path

from kit.native_css import parse_css

ROOT = Path(__file__).resolve().parent
VIEWS = "Guide Media Menu Playback Rail Recordings Search Settings Sports Confirmation GameCheck Info Missing Multiview Pip PlayerPanels Recovery Status Toast Library Picker Playlists Inspect".split()
FILES = {"Default" + name + ".tsx" for name in VIEWS} | {"DefaultUI.ts", "DefaultTheme.ts"}


# Rust owns the native palette and layout. Read only the literal declarations
# below. A renamed token or an expression requires an explicit mapping review.
THEME = Path("crates/iptv-app/src/theme.rs")
SETTINGS = Path("crates/iptv-app/src/screens/settings_view/view.rs")
COLORS = {
    "focusedCell": "FOCUSED_CELL", "focusedText": "FOCUSED_TEXT",
    "brightText": "BRIGHT_TEXT", "listText": "LIST_TEXT",
    "error": "ERROR", "errorFocused": "ERROR_FOCUSED",
    "vpnConnected": "VPN_CONNECTED", "vpnConnectedFocused": "VPN_CONNECTED_FOCUSED",
}


def literal(source, name, kind, pattern):
    matches = re.findall(rf"^(?:pub )?const {name}: {kind} = ({pattern});$", source, re.M)
    if len(matches) != 1:
        raise ValueError(f"Expected one literal Rust {name} declaration")
    return matches[0]


def native_theme(repo, current):
    theme = (repo / THEME).read_text()
    panel = (repo / SETTINGS).read_text()
    values = {}
    for key, name in COLORS.items():
        rgb = literal(theme, name, "u32", "0x[0-9A-Fa-f]{6}")
        values[key] = f'"#{rgb[2:].upper()}"'
    alpha = int(literal(theme, "RESTING_ALPHA", "u8", "0x[0-9A-Fa-f]{2}"), 16)
    values["restingBg"] = f'"rgba(255, 255, 255, {alpha / 255:.3f})"'
    for key, name in (("panelWidth", "PANEL_W"), ("pagesWidth", "PAGES_W"),
                      ("footerHeight", "FOOTER_H"), ("rowRadius", "RADIUS")):
        source = theme if name == "RADIUS" else panel
        values[key] = literal(source, name, "f32", r"[0-9]+\.0").removesuffix(".0")
    for key, value in values.items():
        current, count = re.subn(rf"^  {key}: .+,$", f"  {key}: {value},", current, flags=re.M)
        if count != 1:
            raise ValueError(f"Expected one DefaultTheme field {key}")
    return current, values


def check(root=ROOT, sync=False):
    public = root / "kit/patina-sdk"
    host = root.parent.parent / "mixed"
    for folder in (public, host):
        found = {f.name for f in folder.glob("Default*.ts*")}
        if found != FILES:
            raise ValueError(f"Default inventory mismatch in {folder}: {sorted(found ^ FILES)}")
        for name in FILES:
            if (folder / name).is_symlink():
                raise ValueError(f"Unexpected symlink at {folder / name}")
    exports = ''.join(f'export * from "./{Path(f).stem}";\n' for f in sorted(FILES - {"DefaultUI.ts"}))
    if (public / "DefaultUI.ts").read_text() != exports or (
        'export * from "./DefaultUI";' not in (public / "index.ts").read_text().splitlines()
    ):
        raise ValueError("Default SDK exports are incomplete")
    theme = public / "DefaultTheme.ts"
    generated, values = native_theme(root.parent.parent, theme.read_text())
    if generated != theme.read_text():
        if not sync:
            raise ValueError("Native theme changed. Run default_ui.py --sync")
        theme.write_text(generated)
    # Keep static JSX properties literal. NSH creates a reactive binding for
    # a property access even when the referenced theme object is immutable.
    styles = parse_css((root / "DefaultSettings.css").read_text())
    for name in ("DefaultSettings.tsx", "DefaultSports.tsx", "DefaultRecordings.tsx"):
        path = public / name
        source = path.read_text()

        def color(match):
            key = match[2]
            if key not in COLORS:
                raise ValueError(f"Unknown theme color {key}")
            return match[1] + values[key]

        source, count = re.subn(r'(/\* token:(\w+) \*/ )"#[0-9A-Fa-f]{6}"', color, source)
        if count != source.count("/* token:"):
            raise ValueError(f"Malformed theme color in {name}")
        if name == "DefaultSettings.tsx":
            for key, style in styles.items():
                pattern = r"(/\* css:" + re.escape(key) + r" \*/ )\{[^{}]*\}"
                source, count = re.subn(pattern, lambda m: m[1] + json.dumps(style), source)
                if count != 1:
                    raise ValueError(f"Missing or duplicate CSS slot {key}")
            if set(re.findall(r"/\* css:([\w-]+) \*/", source)) != styles.keys():
                raise ValueError("DefaultSettings.css is missing a rule")
        if source != path.read_text():
            if not sync:
                raise ValueError(f"Stale generated styles in {name}. Check DefaultSettings.css and theme.rs")
            path.write_text(source)
    for name in sorted(FILES):
        contents = (public / name).read_bytes()
        if (host / name).read_bytes() != contents:
            if not sync:
                raise ValueError(f"Host differs from SDK in {name}. Run default_ui.py --sync")
            (host / name).write_bytes(contents)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sync", action="store_true", help="Regenerate styles and copy SDK sources to mixed/")
    try:
        check(sync=parser.parse_args().sync)
    except (OSError, ValueError) as error:
        parser.error(str(error))
