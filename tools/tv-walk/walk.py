#!/usr/bin/env python3
"""See Patina's TV interface as a viewer does, and walk it with the remote's keys.

  walk.py setup --apk app-debug.apk          install, import the synthetic playlist, keep a copy of that profile
  walk.py press --out look Down Right OK     press keys from a fresh start; a picture of every step and one sheet
  walk.py press --out look --continue Back   the same from where the app is now
  walk.py walk  --out runs settings          try every key from every item of a screen; graph, problems, sheets

Runs on an Android TV emulator you created, never on a real device. See README.md.
"""
import argparse
import html
import json
from pathlib import Path
import re
import sys
import time

HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE), str(HERE.parent / "android-input-replay")]

from device import Device, Failure, PKG  # noqa: E402
import graph  # noqa: E402
import replay  # noqa: E402
import sight  # noqa: E402

AVD = "tvwalk"
QUIET, LIMIT = 400, 12000  # ms without a change, and the longest wait for them
OPENING = "the start"
TWO = ("does not reverse", "Back lands elsewhere", "Back skips a level")  # problems it takes two presses to see


def rail(n):
    return n["b"][0] < 30 and n["b"][2] <= 420 and not n["id"]


def ident(prefix):
    return lambda n: n["id"].startswith(prefix)


# name: keys from a fresh start, the items to try keys from, how many of one kind of item (rows of a long list)
SCREENS = {
    "home": (["Left", "Right"], lambda n: rail(n) or not n["id"], 12),
    "side-menu": (["Left"], rail, 12),
    "guide": (["Right"], ident("guide-"), 5),
    "guide-menu": (["Right", "Menu"], lambda n: True, 12),
    "sports": (["Left", "@Sports hub", "OK"], ident("sports-"), 4),
    "settings": (["Left", "@Settings", "OK"], lambda n: n["id"].startswith(("page-", "row-")), 6),
}
# What is in front, by the first of these IDs in the tree.
FRONT = (("tsx-search", "Search"), ("search-screen", "Search"), ("search-field", "Search"), ("recordings-", "Recordings"), ("option-", "Choices"), ("page-", "Settings"), ("tsx-menu", "Menu"), ("menu-panel", "Menu"), ("sports-details", "Game details"),
         ("sports-", "Sports hub"), ("play-bar", "Player"), ("guide-channel", "Live TV"), ("wizard", "Add playlist"))


class Viewer:
    """The app on the emulator: presses keys and says what is drawn focused."""

    def __init__(self, args):
        self.dev = Device(args.serial, args.avd, args.server_log, owned=AVD)
        if self.dev.sh("getprop ro.boot.qemu") != "1" or not self.dev.tv:
            raise SystemExit("refusing: not an Android TV emulator")
        self.out = Path(args.out)
        self.out.mkdir(parents=True, exist_ok=True)
        self.steps, self.names, self.last = [], {}, None
        self.edges = {}  # item: {key: the item it last went to}

    def start(self):
        self.dev.stop()
        replay.reset(self.dev)
        self.dev.ask("still 800 20000")
        self.last = None
        return self.look()

    def look(self):
        """The screen now: picture, items, and the focus in both."""
        late = 0
        while True:
            wait = json.loads(self.dev.ask(f"still {QUIET} {LIMIT}"))
            wait["video"] = [tuple(wait["video"])] if wait["video"] else []
            image = sight.screenshot(self.dev)
            nodes = replay.Screen(json.loads(self.dev.ask("tree"))).nodes
            # The picture and the tree are read one after the other: they must be of one screen.
            if wait["video"] or int(self.dev.ask("moved")) < 60:
                break
            late += 1
            if late == 4:
                wait["settled"] = False
                break
        wait["late"] = late
        items = [n for n in nodes if (n["click"] or n["focusable"] or n["selected"]) and n["id"] != "remote-input-root"]
        package = next((n["package"] for n in nodes if n["package"]), "")
        ids = [n["id"] for n in nodes]
        front = next((name for prefix, name in FRONT if any(i.startswith(prefix) for i in ids)), "Other screen")
        lit = sight.focused(image, items)
        style = lit[0][0] if lit else None
        same = [entry for entry in lit if entry[0] == style]
        # Of several, the one that was not lit before the key is the one it moved to.
        if self.last and len(same) > 1:
            before = [tuple(b) for _, _, b in self.last["lit"]]
            same.sort(key=lambda entry: tuple(entry[2]) in before)
        # The on-screen keyboard is a window of its own, which the tree of the app does not show.
        typing = any(n["class"].endswith("EditText") for n in nodes) and "mInputShown=true" in self.dev.sh("dumpsys input_method | grep mInputShown || true")
        if typing:
            front += " with keyboard"
        focus = dict(screen=front, keyboard=typing, selected=[n["label"] for n in nodes if n["selected"]][:6])
        whole = [0, 0, *image.size]
        if not same and any(n["id"].endswith("video-player") and sight.holds(n["b"], whole) for n in nodes):
            focus.update(key=f"{front}|full-screen video", name="full-screen video", video=True)
        elif not same:
            focus.update(lost=True, key=f"{front}|no visible focus", name="no visible focus")
        else:
            _, item, box = same[0]
            label = item and (item["label"] or item["hint"] or item["id"])
            focus.update(box=box, name=label or f"unlabelled item at {box}", style=style, id=item["id"] if item else "",
                         contrast=sight.contrast(image, box), unlabelled=not label,
                         unsaid=bool(item) and not (item["selected"] or item["focused"]),
                         misplaced=item["b"] if item and item.get("misplaced") else None,
                         twins=[(i and (i["label"] or i["id"])) or f"an area at {b}" for _, i, b in same[1:]],
                         rail=bool(item) and rail(item))
            # An ID that only this item has names it whatever its label says: OK can turn "On" into "Off".
            focus["key"] = f"{front}|{focus['id']}" if item and sum(n["id"] == item["id"] for n in items) == 1 else \
                "|".join((front, focus["id"], focus["name"], item["hint"] if item else ""))
        self.names[focus["key"]] = focus["name"]
        seen = dict(image=image, nodes=nodes, items=items, focus=focus, lit=lit, package=package, wait=wait)
        self.last = seen
        return seen

    def press(self, key, why=""):
        """One key, and the settled screen after it, as a record with its picture."""
        before = self.last or self.look()
        count = len(self.dev.key_lines())
        self.dev.ask(f"key {graph.KEYS[key]}")
        end = time.monotonic() + 4
        while time.monotonic() < end and (len(self.dev.key_lines()) <= count or replay.held(self.dev.key_lines())):
            time.sleep(0.03)
        heard = len(self.dev.key_lines()) > count
        after = self.look()
        left = after["package"] not in ("", PKG)
        n = len(self.steps) + 1
        shot = self.out / f"{n:03d}-{key.lower()}.jpg"
        after["image"].resize((1280, 720)).save(shot, quality=85)
        move = dict(n=n, key=key, why=why, heard=heard or left, settled=after["wait"]["settled"], ms=after["wait"]["ms"], late=after["wait"]["late"], left_app=left,
                    to=after["focus"], from_name=before["focus"]["name"], from_screen=before["focus"]["screen"], from_box=before["focus"].get("box"), shot=shot.name,
                    size=after["image"].size, nothing=before["focus"]["key"] == after["focus"]["key"] and sight.same(before["image"], after["image"], after["wait"]["video"]))
        move["from"] = before["focus"]["key"]
        self.steps.append(move)
        if move["from"] != move["to"]["key"] and not left:
            self.edges.setdefault(move["from"], {})[key] = move["to"]["key"]
        print(f"{n:4d} {key:<5} {before['focus']['name'][:34]!r} -> {move['to']['name'][:44]!r} [{move['to']['screen']}] {move['ms']} ms"
              + (f" changed late {move['late']}x" if move["late"] else "") + ("" if move["settled"] else " UNSETTLED") + (" LEFT THE APP" if left else ""), flush=True)
        return move

    def go(self, keys):
        """Fresh start, then `keys`; "@Label" presses Down until that item is focused."""
        self.start()
        for key in keys:
            if key.startswith("@"):
                for _ in range(15):
                    if self.last["focus"]["name"] == key[1:]:
                        break
                    self.press("Down", OPENING)
                else:
                    raise Failure(f"no item {key[1:]!r} below the start")
            else:
                self.press(key, OPENING)


def walk(viewer, name, minutes):
    keys, inside, most = SCREENS[name]
    viewer.go(keys)
    home, screen = viewer.last["focus"]["key"], viewer.last["focus"]["screen"]
    end = time.monotonic() + minutes * 60
    edges, tried, order, seen, kinds, skipped = viewer.edges, {}, [], {}, {}, set()

    def note():
        """Takes in the items of the screen in front, and the focused one as a place to try keys from."""
        view = viewer.last
        focus = view["focus"]
        if focus["screen"] != screen or focus.get("lost") or focus.get("video") or view["package"] != PKG:
            return
        for item in view["items"]:
            label = item["label"]
            if item["click"] and label and inside(item) and rail(item) == bool(focus.get("rail")):
                alone = item["id"] and sum(n["id"] == item["id"] for n in view["items"]) == 1
                key = f"{screen}|{item['id']}" if alone else "|".join((screen, item["id"], label, item["hint"]))
                seen.setdefault(key, dict(key=key, name=label, step=len(viewer.steps)))
        key = focus["key"]
        if key in tried or key in skipped:
            return
        if not inside(dict(id=focus["id"], b=focus["box"])):
            skipped.add(key)
            return
        kind = "rail" if focus.get("rail") else re.sub(r"[\d.].*", "", focus["id"])
        if kinds.get(kind, 0) >= most:
            skipped.add(key)
            return
        kinds[kind] = kinds.get(kind, 0) + 1
        tried[key] = set()
        order.append(key)

    def step(key, why):
        move = viewer.press(key, why)
        note()
        return move

    def reach(item):
        """Known moves to `item`, or a fresh start if they do not lead there."""
        for attempt in range(3):
            at = viewer.last["focus"]["key"]
            way = graph.path(edges, at, {item}) if viewer.last["package"] == PKG else None
            if way is None or attempt == 2:
                viewer.go(keys)
                way = graph.path(edges, viewer.last["focus"]["key"], {item}) or []
            for key, expected in way:
                if step(key, "on the way")["to"]["key"] != expected:
                    break
            if viewer.last["focus"]["key"] == item:
                return True
        return False

    note()
    while time.monotonic() < end:
        left = [k for k in order if len(tried[k]) < 6]
        if not left:
            break
        at = viewer.last["focus"]["key"]
        item = at if at in left else min(left, key=lambda k: len(graph.path(edges, at, {k}) or [0] * 99))
        if at != item and not reach(item):
            tried[item] |= set(graph.KEYS)  # reported below: it could not be reached twice the same way
            viewer.steps[-1]["unsteady"] = item
            continue
        for key in ("Up", "Down", "Left", "Right", "OK", "Back"):
            if key in tried[item] or viewer.last["focus"]["key"] != item or time.monotonic() > end:
                continue
            tried[item].add(key)
            move = step(key, "try")
            if move["left_app"]:
                break
            if key in graph.ARROWS and move["to"]["key"] != item:
                answer = step(graph.ARROWS[key], "does it reverse?")
                move["reverse"] = dict(to=answer["to"]["key"], n=answer["n"])
            elif key == "OK" and move["to"]["key"] != item and move["from_screen"] == move["to"]["screen"] and move["from_box"] == move["to"].get("box"):
                pass  # the same place under a new name: OK switched a setting, so there is nothing to go Back from
            elif key == "OK" and move["to"]["key"] != item:
                trail = dict(opened=move["to"]["screen"] + ": " + move["to"]["name"], presses=0, left_app=False, keyboard=move["to"]["keyboard"])
                while trail["presses"] < 3:
                    back = step("Back", "does Back return?")
                    trail.update(presses=trail["presses"] + 1, to=back["to"]["key"], screen=back["to"]["screen"], left_app=back["left_app"], n=back["n"])
                    if back["left_app"] or back["to"]["key"] == item or move["to"]["screen"] != back["to"]["screen"] == move["from_screen"]:
                        break
                move["returns"] = trail
    # Nothing is called unreachable if an item was left out, or keys were not tried.
    untried = {viewer.names[k]: sorted(set(graph.KEYS) - {"Menu"} - tried[k]) for k in order if len(tried[k]) < 6}
    result = dict(screen=name, moves=[m for m in viewer.steps], names=viewer.names, home=home, items=order, untried=untried,
                  left_out=sorted(viewer.names[k] for k in skipped if k.startswith(screen + "|")),
                  seen=seen, complete=not untried and not any(k.startswith(screen + "|") for k in skipped))
    result["problems"] = graph.of_walk(result)
    result["crash"] = viewer.dev.adb("logcat", "-d", "-b", "crash").replace("--------- beginning of crash", "").strip()
    return result


def tiles(steps, out, problems=()):
    notes = {}
    for p in problems:
        notes.setdefault(p["step"], []).append(f"{p['kind']}: {p['text']}")
    made = []
    for m in steps:
        to = m["to"]
        made.append((out / m["shot"], to.get("box"), f"{m['n']}. {m['key']} -> {'(left the app)' if m['left_app'] else to['name']}", notes.get(m["n"], [])))
    return made


def report(out, result):
    """walk.json, the sheets, and index.html that ties them together."""
    out = Path(out)
    problems = result["problems"]
    (out / "walk.json").write_text(json.dumps(result, indent=1, ensure_ascii=False))
    sheets = []

    def add(kind, made, size=9):
        for i in range(0, len(made), size):
            name = f"{kind}-{i // size + 1:02d}.jpg"
            sight.sheet(made[i:i + size], out / name)
            sheets.append(name)

    flagged, by_step = [], {m["n"]: m for m in result["moves"]}
    for n in sorted({p["step"] for p in problems}):
        m, here = by_step.get(n), [p for p in problems if p["step"] == n]
        if not m:
            continue
        # A move that did not come back shows in the picture after the answer to it.
        answer = by_step.get((m.get("reverse") or m.get("returns") or {}).get("n")) if any(p["kind"] in TWO for p in here) else None
        for one in [m] + [answer] * bool(answer):
            flagged.append((out / one["shot"], one["to"].get("box"), f"{one['n']}. {one['key']} -> {one['to']['name']}", [f"{p['kind']}: {p['text']}" for p in here]))
    add("problems", flagged)
    add("steps", tiles(result["moves"], out, problems))
    kinds = {}
    for p in problems:
        kinds.setdefault(p["kind"], []).append(p)
    esc = html.escape
    rows = []
    for key in result["items"]:
        cells = {m["key"]: m for m in reversed(result["moves"]) if m["from"] == key}
        rows.append("<tr><th>" + esc(result["names"][key]) + "</th>" + "".join(
            f"<td>{esc('stays' if m['to']['key'] == key else 'left the app' if m['left_app'] else m['to']['name'])} <small>{m['n']}</small></td>" if (m := cells.get(k)) else "<td>–</td>"
            for k in ("Up", "Down", "Left", "Right", "OK", "Back")) + "</tr>")
    page = f"""<!doctype html><meta charset="utf-8"><title>TV walk: {esc(result['screen'])}</title>
<style>body{{font:16px sans-serif;margin:24px;max-width:1900px}}td,th{{border:1px solid #bbb;padding:4px 8px;text-align:left}}table{{border-collapse:collapse}}img{{max-width:100%;margin:8px 0}}small{{color:#777}}</style>
<h1>{esc(result['screen'])}: {len(result['items'])} items, {len(result['moves'])} presses, {len(problems)} problems</h1>
<p>Not tried: {esc(json.dumps(result['untried'], ensure_ascii=False))}. Seen but left out (long lists, other parts): {len(result['left_out'])}.</p>
{''.join(f"<h2>{esc(k)} ({len(v)})</h2><ul>" + ''.join(f"<li>{esc(p['text'])} <small>step {p['step']}</small></li>" for p in v) + "</ul>" for k, v in kinds.items())}
<h2>Where each key goes</h2><table><tr><th>From</th><th>Up</th><th>Down</th><th>Left</th><th>Right</th><th>OK</th><th>Back</th></tr>{''.join(rows)}</table>
<h2>Sheets: look at every one</h2>{''.join(f'<h3>{s}</h3><img src="{s}" loading="lazy">' for s in sheets)}"""
    (out / "index.html").write_text(page)
    print(f"\n{result['screen']}: {len(result['items'])} items, {len(result['moves'])} presses, {len(problems)} problems, complete={result['complete']}")
    for kind, found in kinds.items():
        print(f"  {kind}: {len(found)}")
    print("LOOK at every sheet:", *(str(out / s) for s in sheets), sep="\n  ")


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("action", choices=("setup", "press", "walk"))
    p.add_argument("what", nargs="*", help="keys (" + ", ".join(graph.KEYS) + ", @Label) or screens (" + ", ".join(SCREENS) + ")")
    p.add_argument("--serial", default="emulator-5692")
    p.add_argument("--avd", default=AVD)
    p.add_argument("--server-log", default="server.log", help="output of tools/mock-server.py")
    p.add_argument("--out", type=Path, default=Path("tv-walk"))
    p.add_argument("--apk", type=Path)
    p.add_argument("--continue", dest="go_on", action="store_true", help="press: do not start the app again")
    p.add_argument("--minutes", type=float, default=5, help="walk: the most time for one screen")
    args = p.parse_args()
    if args.action == "setup":
        if not args.apk:
            p.error("setup needs --apk")
        args.scratch = args.out
        viewer = Viewer(args)
        try:
            replay.setup(viewer.dev, args)
            settings = json.loads(viewer.dev.app(f"cat {replay.SEED}/files/settings.json || true") or "null") or \
                dict(format="iptv-rs.settings", version=2, playlists={}, groups={})
            settings.setdefault("global", {})["sports.enabled"] = True  # off by default; the walk needs the hub
            viewer.dev.adb("shell", f"run-as {PKG} sh -c 'cat > {replay.SEED}/files/settings.json'", stdin=json.dumps(settings).encode())
        finally:
            viewer.dev.close()
        return
    base = args.out
    for name in args.what if args.action == "walk" else [None]:
        args.out = base / name if name else base
        viewer = Viewer(args)
        try:
            viewer.dev.clear_log()
            if name:
                report(args.out, walk(viewer, name, args.minutes))
                continue
            if not args.go_on:
                viewer.start()
            for key in args.what:
                viewer.press(key)
            found = [p for m in viewer.steps for p in graph.of_move(m)]
            (args.out / "steps.json").write_text(json.dumps(dict(moves=viewer.steps, problems=found), indent=1, ensure_ascii=False))
            made = tiles(viewer.steps, args.out, found)
            for i in range(0, len(made), 9):
                sight.sheet(made[i:i + 9], args.out / f"sheet-{i // 9 + 1:02d}.jpg")
                print("LOOK at", args.out / f"sheet-{i // 9 + 1:02d}.jpg")
            for problem in found:
                print(f"  step {problem['step']}: {problem['kind']}: {problem['text']}")
        finally:
            viewer.dev.close()


if __name__ == "__main__":
    main()
