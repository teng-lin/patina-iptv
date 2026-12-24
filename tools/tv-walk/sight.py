"""Finds the focus a viewer sees in a screenshot, and draws the contact sheets. Needs Pillow."""
from PIL import Image, ImageChops, ImageDraw, ImageFont

# How Patina draws a focused item: theme.rs FOCUSED_CELL, and the filled card or tab of the Sports hub.
STYLES = {"pale": (0xC8, 0xDD, 0xEB), "blue": (0x28, 0x55, 0x75)}
FILLED = 0.45   # of an item in the focus colour; the rest is its text and pictures
GRID = 12


def screenshot(device):
    """adb exec-out screencap, uncompressed: 16 bytes of header, then RGBA."""
    raw = device.adb("exec-out", "screencap", raw=True)
    w, h = (int.from_bytes(raw[i:i + 4], "little") for i in (0, 4))
    return Image.frombytes("RGBA", (w, h), raw[-w * h * 4:]).convert("RGB")


def mask(image, colour):
    apart = ImageChops.difference(image, Image.new("RGB", image.size, colour)).split()
    near = [band.point(lambda v: 255 if v <= 4 else 0) for band in apart]
    return ImageChops.darker(ImageChops.darker(near[0], near[1]), near[2])


def share(mask_image, box):
    part = mask_image.crop(box).resize((64, 32), Image.Resampling.BOX) if box[2] > box[0] and box[3] > box[1] else None
    return sum(part.tobytes()) / 255 / (64 * 32) if part else 0.0


def blobs(mask_image, known):
    """Large filled areas that no item of `known` accounts for."""
    small = mask_image.resize((mask_image.width // GRID, mask_image.height // GRID), Image.Resampling.BOX)
    draw = ImageDraw.Draw(small)
    for b in known:
        draw.rectangle([b[0] // GRID - 1, b[1] // GRID - 1, b[2] // GRID + 1, b[3] // GRID + 1], fill=0)
    full = {(i % small.width, i // small.width) for i, v in enumerate(small.tobytes()) if v >= 200}
    out = []
    while full:
        group, edge = set(), [full.pop()]
        while edge:
            x, y = edge.pop()
            group.add((x, y))
            for near in ((x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)):
                if near in full:
                    full.remove(near)
                    edge.append(near)
        xs, ys = [x for x, _ in group], [y for _, y in group]
        box = [min(xs) * GRID, min(ys) * GRID, (max(xs) + 1) * GRID, (max(ys) + 1) * GRID]
        if len(group) >= 8 and box[3] - box[1] >= 2 * GRID:
            out.append(box)
    return out


def luminance(colour):
    parts = [v / 255 for v in colour]
    parts = [v / 12.92 if v <= 0.04045 else ((v + 0.055) / 1.055) ** 2.4 for v in parts]
    return 0.2126 * parts[0] + 0.7152 * parts[1] + 0.0722 * parts[2]


def contrast(image, box):
    """The best contrast between the item's edge (its fill or outline) and what is around it."""
    def ring(grow):
        x0, y0, x1, y1 = box[0] - grow, box[1] - grow, box[2] + grow - 1, box[3] + grow - 1
        mx, my = (x0 + x1) // 2, (y0 + y1) // 2
        return [image.getpixel(p) for p in ((x0, my), (x1, my), (mx, y0), (mx, y1)) if 0 <= p[0] < image.width and 0 <= p[1] < image.height]
    outside = ring(8)
    if not outside:
        return None
    outside = sorted(luminance(c) for c in outside)[len(outside) // 2]
    best = 1.0
    for grow in (0, -1, -2, -3, -5, -8):
        inside = sorted(luminance(c) for c in ring(grow))
        if inside:
            at = inside[len(inside) // 2]
            best = max(best, (max(at, outside) + 0.05) / (min(at, outside) + 0.05))
    return best


def focused(image, items):
    """The items drawn focused, strongest style first: [(style, item or None, box), ...].

    `items` are nodes of Android's tree that a press could act on, with "b" for bounds.
    """
    whole, out = image.width * image.height, []
    for style, colour in STYLES.items():
        lit = mask(image, colour)
        if not lit.getbbox():
            continue
        found = []
        for item in items:
            x0, y0, x1, y1 = item["b"]
            if 900 <= (x1 - x0) * (y1 - y0) <= whole * 0.6 and share(lit, item["b"]) >= FILLED:
                found.append(item)
        # A focused row can hold controls of its own, and Android may name both a row and its wrapper: keep the outermost.
        outer = [a for a in found if not any(b is not a and holds(b["b"], a["b"]) and (b["b"] != a["b"] or found.index(b) < found.index(a)) for b in found)]
        out += [(style, item, item["b"]) for item in outer]
        out += [(style, None, box) for box in blobs(lit, [i["b"] for i in outer])]
    return out


def holds(outer, inner):
    return outer[0] <= inner[0] and outer[1] <= inner[1] and inner[2] <= outer[2] and inner[3] <= outer[3]


def same(a, b, ignore=()):
    """Whether two screenshots show the same, apart from `ignore` boxes (video)."""
    if a.size != b.size:
        return False
    difference = ImageChops.difference(a, b).convert("L").point(lambda v: 255 if v > 10 else 0)
    draw = ImageDraw.Draw(difference)
    for box in ignore:
        draw.rectangle(box, fill=0)
    return sum(difference.resize((192, 108), Image.Resampling.BOX).point(lambda v: 1 if v > 24 else 0).tobytes()) <= 1


RED, AMBER, INK, PAPER = (255, 40, 80), (255, 176, 0), (16, 16, 16), (245, 245, 245)


def boxed(image, box, colour=RED):
    out = image.copy()
    if box:
        x0, y0, x1, y1 = box
        ImageDraw.Draw(out).rectangle([max(1, x0 - 6), max(1, y0 - 6), min(out.width - 2, x1 + 5), min(out.height - 2, y1 + 5)], outline=colour, width=6)
    return out


def sheet(tiles, path, columns=3, width=620):
    """tiles: [(image path, focus box, caption, notes), ...]. One JPEG an agent can open: at most about 1900 px wide."""
    title, note = ImageFont.load_default(20), ImageFont.load_default(16)
    text = 82
    height = width * 9 // 16 + text
    rows = (len(tiles) + columns - 1) // columns
    out = Image.new("RGB", (columns * (width + 8) + 8, rows * (height + 8) + 8), INK)
    draw = ImageDraw.Draw(out)
    for i, (picture, box, caption, notes) in enumerate(tiles):
        x, y = 8 + i % columns * (width + 8), 8 + i // columns * (height + 8)
        image = Image.open(picture).convert("RGB")
        scale = image.width / 1920
        shown = boxed(image, box and [int(v * scale) for v in box], RED).resize((width, width * 9 // 16), Image.Resampling.LANCZOS)
        draw.rectangle([x, y, x + width - 1, y + height - 1], fill=PAPER, outline=AMBER if notes else PAPER, width=4)
        out.paste(shown, (x, y + text))
        draw.text((x + 8, y + 6), fit(draw, caption, title, width - 16), fill=INK, font=title)
        for line, words in enumerate(notes[:2]):
            draw.text((x + 8, y + 32 + line * 22), fit(draw, words, note, width - 16), fill=(170, 0, 40), font=note)
    out.save(path, quality=82)


def fit(draw, text, font, width):
    if draw.textlength(text, font=font) <= width:
        return text
    while text and draw.textlength(text + "…", font=font) > width:
        text = text[:-1]
    return text + "…"
