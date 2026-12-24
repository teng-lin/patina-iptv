"""Lower a small, explicit CSS module to immutable NSH style objects before TSX compilation."""
import json
from pathlib import Path
import re
import sys

IMPORT = re.compile(r"""import\s+styles\s+from\s+(['"])\./styles\.css\1\s*;?""")
RULE = re.compile(r"\.([A-Za-z_][A-Za-z0-9_-]*)\s*\{([^{}]*)\}")
LENGTHS = set("""
width min-width max-width height min-height max-height gap border-radius border-width font-size
padding padding-top padding-bottom padding-left padding-right
margin margin-top margin-bottom margin-left margin-right
""".split())
CHOICES = {
    "flex-direction": {"row", "column"},
    "align-items": {"center", "stretch", "flex-start", "flex-end"},
    "justify-content": {"center", "flex-start", "flex-end", "space-between", "space-around"},
    "overflow": {"hidden", "visible"},
    "text-align": {"center", "left", "right"},
}


def value_for(key, raw):
    if key in LENGTHS and re.fullmatch(r"(?:0|(?:0|[1-9][0-9]{0,4})(?:\.[0-9]+)?px)", raw):
        return json.loads(raw.removesuffix("px"))
    if key in {"color", "background-color", "border-color"} and re.fullmatch(
            r"#[0-9a-fA-F]{6}(?:[0-9a-fA-F]{2})?", raw):
        return raw
    if key in {"flex-grow", "flex-shrink", "opacity"} and re.fullmatch(r"(?:0(?:\.[0-9]+)?|1)", raw):
        return json.loads(raw)
    if raw in CHOICES.get(key, ()):
        return raw
    raise ValueError(f"Unsupported native style {key}: {raw}")


def parse_css(css):
    css = re.sub(r"/\*.*?\*/", " ", css, flags=re.S).strip()
    styles = {}
    while css:
        rule = RULE.match(css)
        if not rule:
            raise ValueError(f"Expected a single .class rule near {css[:48]!r}")
        name, body = rule.groups()
        if name in styles or name == "__proto__":
            raise ValueError(f"Duplicate or reserved style .{name}")
        props = {}
        for entry in body.strip().removesuffix(";").split(";"):
            key, _, raw = entry.partition(":")
            key = key.strip()
            prop = re.sub("-([a-z])", lambda m: m[1].upper(), key)
            if prop in props:
                raise ValueError(f"Duplicate {key} in .{name}")
            props[prop] = value_for(key, raw.strip())
        styles[name] = props
        css = css[rule.end():].lstrip()
    if not styles:
        raise ValueError("Empty styles.css")
    return styles


def compile_css(css):
    return json.dumps(parse_css(css), indent=2) + " as const;"


def stage(source, output):
    # Only replace the first line. Never scan arbitrary TSX strings or comments for imports.
    data = source.read_bytes()
    first, _, rest = data.partition(b"\n")
    line = first.decode("utf-8").strip()
    if line.startswith("import ") and ".css" in line and not IMPORT.fullmatch(line):
        raise ValueError('Use import styles from "./styles.css"; on line one and style={styles.card}')
    if IMPORT.fullmatch(line):
        path = source.with_name("styles.css")
        if path.is_symlink() or not path.is_file() or path.stat().st_size > 65536:
            raise ValueError("Expected a regular styles.css up to 64 KiB beside the entry")
        data = ("const styles = " + compile_css(path.read_text(encoding="utf-8")) + "\n").encode() + rest
    output.write_bytes(data)


if __name__ == "__main__":
    try:
        stage(Path(sys.argv[1]), Path(sys.argv[2]))
    except (OSError, ValueError) as error:
        sys.exit(f"CSS staging failed. {error}")
