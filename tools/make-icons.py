"""Builds the app's icons and TV banner from the SVG masters in art/icon.

Masters (see art/icon/README.md):
  glyph.svg   the TV set with its antennas and the "p" on screen, 100x100,
              transparent: every icon draws it on the Dark ground
  banner.svg  the TV banner, 320x180: the whole wordmark on the set

Writes:
  crates/iptv-app/icon.png                     macOS icon, 1024
  crates/iptv-app/icon-linux.png               Linux and NSH Windows icon, 512
  crates/iptv-app/icon.ico                     Windows executable/window icon
  crates/iptv-app/icon-ios.png                 opaque, full-bleed iOS icon, 1024
  hosts/android/.../mipmap-*/ic_launcher_{foreground,background}.png
  hosts/android/.../drawable/ic_launcher_monochrome.xml  themed icon (vector)
  hosts/android/.../drawable-*/banner.png      Android TV banner, 320x180 dp
  art/icon/play-512.png                        Play Store listing icon

The startup splash draws art/icon/splash.svg itself (host::splash_artwork).

Needs Pillow and rsvg-convert:
  uv run --no-project --with pillow python -I tools/make-icons.py
"""
import argparse
import io
import pathlib
import re
import subprocess
import xml.etree.ElementTree as ET

from PIL import Image

ROOT = pathlib.Path(__file__).resolve().parent.parent
ART = ROOT / "art" / "icon"
RES = ROOT / "hosts" / "android" / "app" / "src" / "main" / "res"
APP = ROOT / "crates" / "iptv-app"

GROUND = "#141C21"  # the Dark background's window color (theme.rs)
RIM = "#C8DDEB"
SVG_NS = "http://www.w3.org/2000/svg"
GLYPH = (ART / "glyph.svg").read_text()
# The glyph's drawing without its <svg> element and <title>, to nest it.
GLYPH_BODY = re.sub(r"<title>.*?</title>", "", GLYPH.split(">", 1)[1].rsplit("</svg>", 1)[0], flags=re.S)
# Share of a square tile the glyph's 100-unit box takes.
GLYPH_FRAC = 0.77


def glyph(x, y, size):
    return f'<svg x="{x:.2f}" y="{y:.2f}" width="{size:.2f}" height="{size:.2f}" viewBox="0 0 100 100">{GLYPH_BODY}</svg>'


def render(svg, width, height=None):
    """The SVG markup drawn at width x height px, RGBA."""
    args = ["rsvg-convert", "-w", str(width), "-h", str(height or width)]
    png = subprocess.run(args, input=svg.encode(), capture_output=True, check=True).stdout
    return Image.open(io.BytesIO(png)).convert("RGBA")


def doc(view, body, extent=1024):
    return f'<svg xmlns="{SVG_NS}" width="{extent}" height="{extent}" viewBox="{view}">{body}</svg>'


def squircle(x, y, w, h, r):
    """Apple's continuous-corner rounded rectangle."""
    k = [1.52866483, 1.08849323, 0.86840689, 0.66993427, 0.06549600, 0.37282392, 0.18120408]
    a, b, c, d, e, f, g = (v * r for v in k)
    X, Y = x + w, y + h
    return (
        f"M{x + a:.2f},{y:.2f}H{X - a:.2f}"
        f"C{X - b:.2f},{y:.2f} {X - c:.2f},{y:.2f} {X - d:.2f},{y + e:.2f}"
        f"C{X - f:.2f},{y + g:.2f} {X - g:.2f},{y + f:.2f} {X - e:.2f},{y + d:.2f}"
        f"C{X:.2f},{y + c:.2f} {X:.2f},{y + b:.2f} {X:.2f},{y + a:.2f}"
        f"V{Y - a:.2f}"
        f"C{X:.2f},{Y - b:.2f} {X:.2f},{Y - c:.2f} {X - e:.2f},{Y - d:.2f}"
        f"C{X - g:.2f},{Y - f:.2f} {X - f:.2f},{Y - g:.2f} {X - d:.2f},{Y - e:.2f}"
        f"C{X - c:.2f},{Y:.2f} {X - b:.2f},{Y:.2f} {X - a:.2f},{Y:.2f}"
        f"H{x + a:.2f}"
        f"C{x + b:.2f},{Y:.2f} {x + c:.2f},{Y:.2f} {x + d:.2f},{Y - e:.2f}"
        f"C{x + f:.2f},{Y - g:.2f} {x + g:.2f},{Y - f:.2f} {x + e:.2f},{Y - d:.2f}"
        f"C{x:.2f},{Y - c:.2f} {x:.2f},{Y - b:.2f} {x:.2f},{Y - a:.2f}"
        f"V{y + a:.2f}"
        f"C{x:.2f},{y + b:.2f} {x:.2f},{y + c:.2f} {x + e:.2f},{y + d:.2f}"
        f"C{x + g:.2f},{y + f:.2f} {x + f:.2f},{y + g:.2f} {x + d:.2f},{y + e:.2f}"
        f"C{x + c:.2f},{y:.2f} {x + b:.2f},{y:.2f} {x + a:.2f},{y:.2f}Z"
    )


def desktop_svg(inset):
    """The desktop tile with a drop shadow and a thin light rim."""
    width = 1024 - 2 * inset
    body = squircle(inset, inset, width, width, width * 0.225)
    size = width * GLYPH_FRAC
    return doc("0 0 1024 1024", (
        '<defs><filter id="shadow" x="-10%" y="-10%" width="120%" height="120%">'
        '<feGaussianBlur stdDeviation="14"/></filter>'
        f'<clipPath id="body"><path d="{body}"/></clipPath></defs>'
        f'<path d="{body}" transform="translate(0 12)" fill="#000" fill-opacity="0.34" filter="url(#shadow)"/>'
        f'<path d="{body}" fill="{GROUND}"/>'
        f'<path d="{body}" fill="none" stroke="{RIM}" stroke-opacity="0.22" stroke-width="5" clip-path="url(#body)"/>'
        + glyph(512 - size / 2, 512 - size / 2, size)
    ))


def tile_svg(n=1024):
    """Opaque full-bleed square: the platform supplies the mask."""
    size = n * GLYPH_FRAC
    return doc(f"0 0 {n} {n}", f'<rect width="{n}" height="{n}" fill="{GROUND}"/>' + glyph((n - size) / 2, (n - size) / 2, size), n)


def macos():
    # The macOS Big Sur grid uses an 824 px body.
    render(desktop_svg(100), 1024).save(APP / "icon.png", optimize=True)


def linux():
    # Fill more of the canvas for launcher icons at small sizes.
    render(desktop_svg(32), 512).save(APP / "icon-linux.png", optimize=True)


def windows():
    # The pinned taskbar icon has a little less inset than the Linux tile.
    svg = desktop_svg(8)
    # Draw each Windows size at its own pixels.
    sizes = [16, 24, 32, 48, 64, 128, 256]
    frames = [render(svg, n) for n in sizes]
    frames[-1].save(APP / "icon.ico", sizes=[(n, n) for n in sizes], append_images=frames[:-1])


def ios():
    render(tile_svg(), 1024).convert("RGB").save(APP / "icon-ios.png", optimize=True)


def play():
    render(tile_svg(), 512).convert("RGB").save(ART / "play-512.png", optimize=True)


# Android adaptive icons: 108 dp layers. The glyph's 100-unit box takes 60 dp,
# which keeps its farthest point (a foot, ~53 units from the center) inside
# the 66 dp safe circle every launcher mask shows.
ADAPTIVE_BOX = 60.0


def android():
    off = (108 - ADAPTIVE_BOX) / 2
    fg = doc("0 0 108 108", glyph(off, off, ADAPTIVE_BOX))
    bg = doc("0 0 108 108", f'<rect width="108" height="108" fill="{GROUND}"/>')
    for d, k in {"mdpi": 1, "hdpi": 1.5, "xhdpi": 2, "xxhdpi": 3, "xxxhdpi": 4}.items():
        n = round(108 * k)
        out = RES / f"mipmap-{d}"
        out.mkdir(exist_ok=True)
        render(bg, n).convert("RGB").save(out / "ic_launcher_background.png", optimize=True)
        render(fg, n).save(out / "ic_launcher_foreground.png", optimize=True)
    (RES / "drawable" / "ic_launcher_monochrome.xml").write_text(monochrome(off))


def _attrs(elem, inherited):
    paint = dict(inherited)
    for key in ("fill", "stroke", "stroke-width", "stroke-linecap"):
        if key in elem.attrib:
            paint[key] = elem.attrib[key]
    return paint


def _vector_path(d, paint, indent):
    """One VectorDrawable path in white: the system tints the themed layer."""
    attrs = [f'android:pathData="{d}"']
    if paint.get("fill", "#000") != "none":
        attrs.append('android:fillColor="#FFFFFFFF"')
    if paint.get("stroke", "none") != "none":
        attrs.append('android:strokeColor="#FFFFFFFF"')
        attrs.append(f'android:strokeWidth="{paint.get("stroke-width", "1")}"')
        if "stroke-linecap" in paint:
            attrs.append(f'android:strokeLineCap="{paint["stroke-linecap"]}"')
    sep = "\n" + indent + "    "
    return f"{indent}<path{sep}{sep.join(attrs)} />\n"


def _vector_children(elem, inherited, indent):
    out = ""
    for child in elem:
        tag = child.tag.split("}")[-1]
        paint = _attrs(child, inherited)
        a = {k: float(v) for k, v in child.attrib.items() if re.fullmatch(r"-?[\d.]+", v)}
        if tag == "g":
            m = re.fullmatch(r"translate\(([-\d.]+)[ ,]+([-\d.]+)\)\s*scale\(([-\d.]+)\)", child.get("transform", ""))
            if m:
                tx, ty, s = m.groups()
                inner = _vector_children(child, paint, indent + "    ")
                out += (f'{indent}<group android:translateX="{tx}" android:translateY="{ty}"'
                        f' android:scaleX="{s}" android:scaleY="{s}">\n{inner}{indent}</group>\n')
            elif "transform" in child.attrib:
                raise ValueError(f"unsupported transform {child.get('transform')}")
            else:
                out += _vector_children(child, paint, indent)
        elif tag == "path":
            out += _vector_path(child.get("d"), paint, indent)
        elif tag == "circle":
            cx, cy, r = a["cx"], a["cy"], a["r"]
            out += _vector_path(f"M{cx - r:g},{cy:g}a{r:g},{r:g} 0 1,0 {2 * r:g},0a{r:g},{r:g} 0 1,0 {-2 * r:g},0Z", paint, indent)
        elif tag == "rect":
            x, y, w, h, r = a["x"], a["y"], a["width"], a["height"], a.get("rx", 0)
            X, Y = x + w, y + h
            d = (f"M{x + r:g},{y:g}H{X - r:g}A{r:g},{r:g} 0 0,1 {X:g},{y + r:g}V{Y - r:g}"
                 f"A{r:g},{r:g} 0 0,1 {X - r:g},{Y:g}H{x + r:g}A{r:g},{r:g} 0 0,1 {x:g},{Y - r:g}"
                 f"V{y + r:g}A{r:g},{r:g} 0 0,1 {x + r:g},{y:g}Z")
            out += _vector_path(d, paint, indent)
        elif tag != "title":
            raise ValueError(f"glyph.svg: no VectorDrawable form for <{tag}>")
    return out


def monochrome(off):
    """The themed icon layer: glyph.svg's shapes as a VectorDrawable."""
    root = ET.fromstring(GLYPH)
    s = ADAPTIVE_BOX / 100
    return (
        '<?xml version="1.0" encoding="utf-8"?>\n'
        "<!-- Themed icon layer (Android 13+): the TV glyph (art/icon/glyph.svg),\n"
        "     tinted by the system. Generated by tools/make-icons.py. -->\n"
        '<vector xmlns:android="http://schemas.android.com/apk/res/android"\n'
        '    android:width="108dp" android:height="108dp"\n'
        '    android:viewportWidth="108" android:viewportHeight="108">\n'
        f'    <group android:translateX="{off:g}" android:translateY="{off:g}"'
        f' android:scaleX="{s:g}" android:scaleY="{s:g}">\n'
        + _vector_children(root, {}, "        ")
        + "    </group>\n</vector>\n"
    )


def banner():
    """Android TV banner, 320x180 dp."""
    svg = (ART / "banner.svg").read_text()
    for d, k in {"xhdpi": 1, "xxhdpi": 1.5, "xxxhdpi": 2}.items():
        out = RES / f"drawable-{d}"
        out.mkdir(exist_ok=True)
        render(svg, round(320 * k), round(180 * k)).convert("RGB").save(out / "banner.png", optimize=True)


if __name__ == "__main__":
    generators = {
        "macos": macos,
        "linux": linux,
        "windows": windows,
        "ios": ios,
        "android": android,
        "banner": banner,
        "play": play,
    }
    groups = {
        "all": tuple(generators),
        "desktop": ("macos", "linux", "windows"),
        "linux-windows": ("linux", "windows"),
    }
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--only", choices=[*groups, *generators], default="all")
    selected = parser.parse_args().only
    for name in groups.get(selected, (selected,)):
        generators[name]()
    print("icons written")
