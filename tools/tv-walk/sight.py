"""Finds the focus a viewer sees in a screenshot, and draws the contact sheets. Needs Pillow."""
from PIL import Image, ImageChops, ImageDraw, ImageFont

# How Patina draws a focused item: theme.rs FOCUSED_CELL, and the filled card or tab of the Sports hub.
# "dimmed" is the pale fill on a program that has ended: the guide fades the whole cell.
STYLES = {"pale": (0xC8, 0xDD, 0xEB), "blue": (0x28, 0x55, 0x75), "dimmed": (0x5C, 0x69, 0x72)}
FITS = 0.6  # how well a filled area and an item's bounds must agree
GRID = 12
LINE = 6  # the widest line that can cross an item


def screenshot(device):
    """adb exec-out screencap, uncompressed: 16 bytes of header, then RGBA."""
    raw = device.adb("exec-out", "screencap", raw=True)
    w, h = (int.from_bytes(raw[i:i + 4], "little") for i in (0, 4))
    return Image.frombytes("RGBA", (w, h), raw[-w * h * 4:]).convert("RGB")


def mask(image, colour):
    apart = ImageChops.difference(image, Image.new("RGB", image.size, colour)).split()
    near = [band.point(lambda v: 255 if v <= 4 else 0) for band in apart]
    return ImageChops.darker(ImageChops.darker(near[0], near[1]), near[2])


def areas(mask_image):
    """The bounds of each filled area large enough to be an item."""
    small = mask_image.resize((mask_image.width // GRID, mask_image.height // GRID), Image.Resampling.BOX)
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
        box = [(min(xs) - 1) * GRID, (min(ys) - 1) * GRID, (max(xs) + 2) * GRID, (max(ys) + 2) * GRID]
        exact = mask_image.crop(box).point(lambda v: v).getbbox()  # crop pads with black outside the picture
        box = [box[0] + exact[0], box[1] + exact[1], box[0] + exact[2], box[1] + exact[3]]
        if len(group) >= 8 and box[3] - box[1] >= 30:
            out.append(box)
    # Text and pictures can split one item's fill: an area inside another is part of it.
    return sorted(a for a in out if not any(b is not a and holds(b, a) for b in out))


def overlap(a, b):
    """Shared area over joint area: 1 for the same box."""
    w, h = min(a[2], b[2]) - max(a[0], b[0]), min(a[3], b[3]) - max(a[1], b[1])
    if w <= 0 or h <= 0:
        return 0.0
    joint = (a[2] - a[0]) * (a[3] - a[1]) + (b[2] - b[0]) * (b[3] - b[1]) - w * h
    return w * h / joint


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


def joined(found, items):
    """`found` with the two halves of an item made one: the guide's line for the present time crosses the focus.

    Only an item that fits the whole better than either half joins them, so two lit neighbours stay two.
    """
    def fit(box):
        return max((overlap(box, i["b"]) for i in items), default=0)

    out = []
    for b in sorted(found):
        a = out[-1] if out else None
        # Bounds are found on a grid, so halves can overlap by a cell on each side.
        if a and -2 * GRID <= b[0] - a[2] <= LINE and abs(a[1] - b[1]) <= 2 and abs(a[3] - b[3]) <= 2:
            whole = [a[0], min(a[1], b[1]), b[2], max(a[3], b[3])]
            if fit(whole) > max(fit(a), fit(b)):
                out[-1] = whole
                continue
        out.append(b)
    return out


def focused(image, items):
    """The items drawn focused, strongest style first: [(style, item or None, box), ...].

    `items` are nodes of Android's tree, with "b" for bounds. The tree also lists items that a panel covers, so a
    filled area belongs to the item with its shape, not to every item that lies in it. Of nodes with one shape, the
    one the tree marks or names by an ID speaks for the item.
    """
    out = []
    for style, colour in STYLES.items():
        for area in joined(areas(mask(image, colour)), items):
            fits = [(overlap(area, i["b"]), i) for i in items]
            fits = [(fit, i) for fit, i in fits if fit >= FITS]
            best = max((fit for fit, _ in fits), default=0)
            same_shape = [i for fit, i in fits if fit >= best - 0.05]
            item = max(same_shape, key=lambda i: (bool(i.get("selected") or i.get("focused")), bool(i.get("id")), bool(i.get("label"))), default=None)
            if not item:
                # A program that scrolled in can have a cut-off box in the tree: its corner and height still name it.
                near = [i for i in items if i["b"][2] > i["b"][0] and all(abs(area[n] - i["b"][n]) <= 4 for n in (0, 1, 3))]
                item = next((dict(i, misplaced=True) for i in near if i["label"]), None)
            out.append((style, item, item["b"] if item and not item.get("misplaced") else area))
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
        draw.rectangle(tuple(box), fill=0)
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
    text = 104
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
        for line, words in enumerate(notes[:3]):
            draw.text((x + 8, y + 32 + line * 22), fit(draw, words, note, width - 16), fill=(170, 0, 40), font=note)
    out.save(path, quality=82)


def fit(draw, text, font, width):
    if draw.textlength(text, font=font) <= width:
        return text
    while text and draw.textlength(text + "…", font=font) > width:
        text = text[:-1]
    return text + "…"
