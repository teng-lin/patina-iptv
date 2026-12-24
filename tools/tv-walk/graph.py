"""What a walk recorded, and what in it a viewer with a remote would call broken. No device, no pictures."""
from collections import defaultdict

ARROWS = {"Up": "Down", "Down": "Up", "Left": "Right", "Right": "Left"}
KEYS = {"Up": "DPAD_UP", "Down": "DPAD_DOWN", "Left": "DPAD_LEFT", "Right": "DPAD_RIGHT", "OK": "DPAD_CENTER",
        "Back": "BACK", "Menu": "MENU"}
# The part of a TV picture that no set may cut off: 5% on every side (48 x 27 dp), as Android TV asks for.
SAFE = 0.05
# WCAG 2.2 1.4.11: a focus indicator against what is around it.
CONTRAST = 3.0


def outside_safe(box, size):
    """By how many pixels `box` leaves the safe area, per side it does."""
    w, h = size
    left, top, right, bottom = box
    over = dict(left=w * SAFE - left, top=h * SAFE - top, right=right - w * (1 - SAFE), bottom=bottom - h * (1 - SAFE))
    return {side: round(by) for side, by in over.items() if by >= 1}


def cut_off(box, size):
    """The screen edges a box runs into: Android clips its bounds there."""
    w, h = size
    return [side for side, at in dict(left=box[0] <= 0, top=box[1] <= 0, right=box[2] >= w, bottom=box[3] >= h).items() if at]


def problem(kind, move, text):
    return dict(kind=kind, text=text, step=move["n"], item=move["to"].get("name", ""))


def of_move(move):
    """The problems one press shows by itself. `move` is a record of walk.py."""
    out, to, key = [], move["to"], move["key"]
    name = to.get("name") or "?"
    if move.get("left_app"):
        return out  # judged by `of_walk`: leaving can be right
    if not move["settled"]:
        out.append(problem("unsettled", move, f"The screen was still changing when the wait after {key} ended"))
    if not move["heard"]:
        out.append(problem("key not heard", move, f"The app logged no {key}"))
    if to.get("lost"):
        said = ", ".join(repr(s) for s in to.get("selected", [])) or "nothing"
        out.append(problem("focus not visible", move, f"After {key} no item is drawn focused. Android's tree marks {said} as selected"))
        return out
    if to.get("twins"):
        out.append(problem("two items look focused", move, f"{name!r} and {', '.join(map(repr, to['twins']))} have the same highlight"))
    if to.get("contrast") is not None and to["contrast"] < CONTRAST:
        out.append(problem("weak highlight", move, f"The highlight of {name!r} has {to['contrast']:.1f}:1 contrast with what is around it"))
    if to.get("box"):
        if cut := cut_off(to["box"], move["size"]):
            out.append(problem("focused item cut off", move, f"{name!r} runs off the {' and '.join(cut)} of the screen"))
        elif over := outside_safe(to["box"], move["size"]):
            sides = ", ".join(f"{by} px at the {side}" for side, by in over.items())
            out.append(problem("outside the safe area", move, f"{name!r}: {sides}"))
    if to.get("unlabelled"):
        out.append(problem("no label", move, f"The focused item at {to['box']} has no node with a label in Android's tree"))
    if to.get("misplaced"):
        out.append(problem("wrong bounds in the tree", move, f"{name!r} is drawn at {to['box']}, but the tree says {to['misplaced']}"))
    if to.get("unsaid"):
        out.append(problem("focus not in the tree", move, f"{name!r} is drawn focused, but the tree marks neither focus nor selection on it"))
    return out


def of_walk(walk):
    """Every problem of a walk, one entry per distinct kind and text."""
    moves, out = walk["moves"], []
    for move in moves:
        out += of_move(move)
    tried = defaultdict(dict)
    for move in moves:
        if move.get("from"):
            tried[move["from"]].setdefault(move["key"], move)
    names = walk["names"]
    for item, keys in tried.items():
        name = names[item]
        for key, back in ARROWS.items():
            move = keys.get(key)
            answer = move and move.get("reverse")
            if answer and answer["to"] != item:
                there = names.get(move["to"]["key"], "?")
                landed = names.get(answer["to"], "no visible focus")
                out.append(problem("does not reverse", move, f"{key} from {name!r} goes to {there!r}, then {back} goes to {landed!r}"))
        arrows = [keys[k] for k in ARROWS if k in keys]
        if len(arrows) == 4 and all(m["to"].get("key") == item for m in arrows):
            out.append(problem("dead end", arrows[0], f"No arrow leaves {name!r}"))
        if opened := keys.get("OK"):
            trail = opened.get("returns")
            if opened.get("nothing"):
                out.append(problem("OK shows nothing", opened, f"OK on {name!r} changed nothing on the screen"))
            elif trail is not None:
                if trail["left_app"]:
                    out.append(problem("Back skips a level", opened, f"OK on {name!r} opens {trail['opened']!r}, and Back leaves the app"))
                elif trail["to"] != item:
                    landed = names.get(trail["to"], "no visible focus")
                    kind = "Back skips a level" if trail["screen"] not in (opened["from_screen"], opened["to"].get("screen")) else "Back lands elsewhere"
                    out.append(problem(kind, opened, f"OK on {name!r}, then Back {trail['presses']}x, lands on {landed!r} ({trail['screen']})"))
                elif trail["presses"] > 1 + bool(trail.get("keyboard")):  # the first Back closes the keyboard
                    out.append(problem("Back needs several presses", opened, f"{name!r}: Back {trail['presses']}x to return after OK"))
    reached = {m["to"].get("key") for m in moves}
    for seen in walk["seen"].values():
        if seen["key"] not in reached and walk["complete"]:
            out.append(dict(kind="not reached", text=f"{seen['name']!r} can be pressed, but no key moved the focus there", step=seen["step"], item=seen["name"]))
    unique = {}
    for p in out:
        unique.setdefault((p["kind"], p["text"]), p)
    return list(unique.values())


def path(edges, start, targets):
    """The fewest known moves from `start` to an item of `targets`: [(key, item), ...], or None."""
    queue, seen = [(start, [])], {start}
    while queue:
        at, way = queue.pop(0)
        if at in targets:
            return way
        for key, to in edges.get(at, {}).items():
            if to not in seen:
                seen.add(to)
                queue.append((to, way + [(key, to)]))
    return None
