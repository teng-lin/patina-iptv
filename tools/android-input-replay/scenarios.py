"""The recorded journeys. A step is (name, command) or (name, command, log line it must cause).

A command is a Replay.java command line, or a function of the screen before the
step that returns one: touch targets are found by accessibility ID and label,
never by fixed coordinates, so a replacement renderer is hit in the same place.
"""
import re

NOW = 15 * 60 + 1  # the device clock at the start of a scenario, in minutes


# -- touch targets ----------------------------------------------------------
def _minutes(text):
    h, m, half = re.match(r"(\d+):(\d+)\s*([AP]M)?", text).groups()
    h = int(h)
    if half:
        h = h % 12 + (12 if half == "PM" else 0)
    return h * 60 + int(m)


def rows(screen):
    """Fully visible channel rows, top first."""
    found = sorted(screen.of("guide-channel"), key=lambda n: n["b"][1])
    tall = max(n["b"][3] - n["b"][1] for n in found)
    return [n for n in found if n["b"][3] - n["b"][1] >= tall - 1]


def center(node):
    x0, y0, x1, y1 = node["b"]
    return (x0 + x1) // 2, (y0 + y1) // 2


def program(screen, row, when):
    """The program cell of visible row `row`: "now", or the next one after it."""
    _, y = center(rows(screen)[row])
    cells = sorted((n for n in screen.of("guide-program") if n["b"][1] <= y < n["b"][3]), key=lambda n: n["b"][0])
    for at, cell in enumerate(cells):
        times = re.findall(r"\d+:\d+(?:\s*[AP]M)?", cell["hint"].replace("\u202f", " ").replace("\u00a0", " "))
        start, end = _minutes(times[-2]), _minutes(times[-1])
        if start <= NOW < end or (end < start and NOW >= start):
            return cell if when == "now" else cells[at + 1]
    raise LookupError(f"no program on air in row {row}")


def labelled(text, rid=None):
    def find(screen):
        found = [n for n in screen.nodes if n["label"] == text and (rid is None or n["id"] == rid)]
        return found[0]
    return find


def channel(row):
    return lambda screen: rows(screen)[row]


def now(row):
    return lambda screen: program(screen, row, "now")


def later(row):
    """The next program of the first row from `row` down that shows one."""
    def find(screen):
        for at in range(row, len(rows(screen))):
            try:
                return program(screen, at, "next")
            except (IndexError, LookupError):
                continue
        raise LookupError("no upcoming program on screen")
    return find


# -- gestures: distances in dp-independent pixels of the owned AVD ----------
def tap(target):
    return lambda s: "touch 40 0 10 %d,%d" % center(target(s))


def press(target, ms=900):
    return lambda s: f"touch {ms} 0 10 %d,%d" % center(target(s))


def drag(target, dx, dy, hold=0, rest=400, steps=20, step_ms=16):
    """A path that rests before release, so it scrolls exactly that far; rest=0 flings."""
    def command(s):
        x, y = center(target(s))
        points = " ".join(f"{x + dx * i // steps},{y + dy * i // steps}" for i in range(steps + 1))
        return f"touch {hold} {rest} {step_ms} {points}"
    return command


def pan(target, dx, dy=0):
    return drag(target, dx, dy, rest=150, steps=10)


def out_and_back(target, dy, steps=10):
    def command(s):
        x, y = center(target(s))
        path = [dy * i // steps for i in range(steps + 1)]
        return "touch 0 200 16 " + " ".join(f"{x},{y + d}" for d in path + path[-2::-1])
    return command


def video(screen):
    x0, y0, x1, y1 = screen.nodes[0]["b"]
    return f"touch 40 0 10 {(x0 + x1) // 2},{(y0 + y1) // 2}"


def entry(at):
    """Row `at` of the open channel list."""
    return lambda screen: screen.list_rows()[at]


def key(*names):
    return " / ".join(f"key {n}" for n in names)


UP, DOWN, LEFT, RIGHT = "DPAD_UP", "DPAD_DOWN", "DPAD_LEFT", "DPAD_RIGHT"
OK, BACK = "DPAD_CENTER", "BACK"
READY = r"iptv player 0 firstRender"
ALONE = r"panels auto-hide"  # the banner full screen opens with is gone: Back would act on it first

TV = {
    "guide-vertical": [
        ("Down 1", key(DOWN)), ("Down 2", key(DOWN)), ("Down 3", key(DOWN)), ("Up", key(UP)),
        ("held Down, 12 repeats", f"repeat {DOWN} 12 50"), ("burst of 6 Up", key(*[UP] * 6)),
        ("page Ch+", key("CHANNEL_UP")), ("page Ch-", key("CHANNEL_DOWN")),
        ("Page Down", key("PAGE_DOWN")), ("Page Up", key("PAGE_UP")),
        ("tune barrier: OK", key(OK), READY),
    ],
    "guide-wrap": [
        ("Up from the first row wraps", key(UP)), ("Down from the last row wraps", key(DOWN)),
        ("tune barrier: OK", key(OK), READY),
    ],
    "guide-horizontal": [
        ("Right 1", key(RIGHT)), ("Right 2", key(RIGHT)), ("held Right, 8 repeats", f"repeat {RIGHT} 8 60"),
        ("Down keeps the time", key(DOWN)), ("Back returns to now", key(BACK)),
        ("Left 1 (earlier)", key(LEFT)), ("Left 2", key(LEFT)), ("Back again", key(BACK)),
        ("tune barrier: OK", key(OK), READY),
    ],
    "guide-groups-rail": [
        ("held Left opens groups", f"hold {LEFT} 1000"), ("Down in groups", key(DOWN)), ("Up in groups", key(UP)),
        ("Up to Recently watched", key(UP)), ("Up to Favorites", key(UP)), ("Up wraps in groups", key(UP)),
        ("Down wraps in groups", key(DOWN)), ("three Down to News", key(DOWN, DOWN, DOWN)),
        ("OK on the group enters its rows", key(OK)), ("Right to the next program", key(RIGHT)), ("Down in the rows", key(DOWN)),
        ("tune barrier: OK", key(OK), READY),
    ],
    "guide-back-order": [
        ("Right", key(RIGHT)), ("Back to now", key(BACK)), ("Back opens groups", key(BACK)), ("Back to the rail", key(BACK)),
        ("Right from there", key(RIGHT)), ("Right again", key(RIGHT)), ("tune barrier: OK", key(OK), READY),
    ],
    "guide-leave": [
        ("Back closes the hint card", key(BACK)), ("Back opens groups", key(BACK)), ("Back to the rail", key(BACK)), ("Back twice leaves", key(BACK, BACK)),
    ],
    "guide-tune": [
        ("Down", key(DOWN)), ("OK previews", key(OK), READY), ("Down does not tune", key(DOWN)),
        ("Down again does not tune", key(DOWN)), ("Back with a preview", key(BACK)), ("Right", key(RIGHT)),
        ("Up", key(UP)), ("Up to the playing channel", key(UP)), ("OK goes full screen", key(OK), ALONE),
        ("Back to the guide", key(BACK)),
        ("Down after return", key(DOWN)), ("held Back returns to the video", f"hold {BACK} 1000"),
        ("Back to the guide again", key(BACK)),
        ("Down to another channel", key(DOWN)), ("OK previews another", key(OK), READY),
    ],
    "guide-menu": [
        ("Down", key(DOWN)), ("held OK opens the menu", f"hold {OK} 1000"), ("Down in the menu", key(DOWN)),
        ("Back closes the menu", key(BACK)), ("Menu key opens it", key("MENU")), ("Menu key closes it", key("MENU")),
        ("Right", key(RIGHT)), ("held OK on an upcoming program", f"hold {OK} 1000"), ("Back closes it", key(BACK)),
        ("OK on an upcoming program", key(OK)), ("Back closes details", key(BACK)), ("Back to now", key(BACK)),
        ("tune barrier: OK", key(OK), READY),
    ],
    "list-over-video": [
        ("OK previews", key(OK), READY), ("OK goes full screen", key(OK), ALONE),
        ("Left opens the channel list", key(LEFT)), ("Up from the first row", key(UP)), ("Down from there", key(DOWN)),
        ("Down 1", key(DOWN)), ("Down 2", key(DOWN)), ("Up", key(UP)),
        ("held Down, 10 repeats", f"repeat {DOWN} 10 50"), ("held OK opens the menu", f"hold {OK} 1000"),
        ("Back closes the menu", key(BACK)), ("Back closes the list", key(BACK)),
        ("Left opens the list again", key(LEFT)), ("Up again", key(UP)), ("Down again", key(DOWN)),
        ("Left to groups", key(LEFT)), ("Down in groups", key(DOWN)), ("Right to the rows", key(RIGHT)),
        ("Down in the rows", key(DOWN)), ("tune barrier: OK", key(OK), READY),
    ],
}
# A TV starts in the groups column; OK on the shown group enters its rows.
TV = {name: [("enter the rows: OK", key(OK)), *steps] for name, steps in TV.items()}

# Fractions of the scenario's own row height would change with the renderer, so
# distances are fixed pixels; a row is about 100 px on the tablet and phone AVDs.
TOUCH = {
    "touch-scroll": [
        ("drag up 300 px from a program", drag(now(4), 0, -300)), ("drag up 300 px from a channel", drag(channel(4), 0, -300)),
        ("drag down 450 px", drag(now(1), 0, 450)), ("drag down past the top", drag(now(1), 0, 450)),
        ("drag up slowly", drag(now(4), 0, -200, steps=60)), ("tune barrier: tap", tap(now(1)), READY),
    ],
    "touch-fling": [
        ("fling up", drag(now(4), 0, -400, rest=0, steps=10)), ("fling down", drag(now(1), 0, 400, rest=0, steps=10)),
        ("tune barrier: tap", tap(now(1)), READY),
    ],
    "touch-pan": [
        # Shorter than a long press, with a rest that stops the fling. Each starts on another
        # channel: f01c0da50 takes the release for a tap, and a second tap goes full screen.
        ("pan left 250 px", pan(later(2), -250)), ("pan right 250 px", pan(channel(2), 250)),
        ("pan right from a program", pan(now(0), 250)), ("pan back left", pan(now(1), -250)),
        ("diagonal, mostly vertical", drag(now(4), -120, -300)), ("diagonal, mostly horizontal", pan(now(1), -250, 100)),
        ("pan for longer than a long press", drag(now(2), -250, 0, rest=0, step_ms=45)), ("Back", key(BACK)),
        ("tune barrier: tap", tap(channel(3)), READY),
    ],
    "touch-tap": [
        ("tap a program on air", tap(now(2)), READY), ("tap it again: full screen", tap(now(2)), ALONE),
        ("Back", key(BACK)), ("tap an upcoming program", tap(later(1))), ("Back closes it", key(BACK)),
        ("tap another channel name", tap(channel(3)), READY), ("drag up while playing", drag(now(3), 0, -250)),
        ("Back after a drag", key(BACK)),
    ],
    "touch-threshold": [
        ("move under the threshold is a tap", drag(now(1), 0, -8, rest=0, steps=2), READY),
        ("move just over it is a scroll", drag(now(3), 0, -60, steps=6)),
        ("out 150 px and back is no tap", out_and_back(now(2), -150)), ("tune barrier: tap", tap(now(2)), READY),
    ],
    "touch-long-press": [
        ("long press a program", press(now(2))), ("Back closes the menu", key(BACK)),
        ("long press a channel name", press(channel(1))), ("Back closes the menu again", key(BACK)),
        ("long press an upcoming program", press(later(1))), ("Back closes it", key(BACK)),
        ("hold, then drag", drag(now(3), 0, -250, hold=900)), ("Back", key(BACK)),
        ("drag, then rest long", drag(now(3), 0, -200, rest=1200)), ("tune barrier: tap", tap(now(1)), READY),
    ],
    "touch-list-over-video": [
        ("tap a program on air", tap(now(0)), READY), ("tap it again: full screen", tap(now(0)), ALONE),
        ("tap the video, then Channel list", (video, tap(labelled("Channel list")))),
        ("drag the list up 300 px", drag(entry(4), 0, -300)), ("fling the list down", drag(entry(1), 0, 400, rest=0, steps=10)),
        ("long press a row", press(entry(2))), ("Back closes the menu", key(BACK)),
        ("tune barrier: tap a row", tap(entry(3)), READY),
    ],
}
SCENARIOS = {"tv": TV, "touch": TOUCH}
