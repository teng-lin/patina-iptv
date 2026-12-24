#!/usr/bin/env python3
"""Replay the Guide and list-row input baseline on an owned emulator.

  replay.py setup  --avd w336tv --serial emulator-5636 --server-log server.log --apk app-debug.apk
  replay.py run    --avd w336tv --serial emulator-5636 --server-log server.log --out runs/tv-a [SCENARIO ...]

`setup` installs the synthetic validation APK, imports the synthetic playlist
through the app and keeps a copy of that app data. Every scenario starts from
that copy, with the device clock at the same instant, so a run can be compared
with another by compare.py. A step is recorded once the app has logged the
sent keys and the screen has stayed the same for 0.8 s.
"""
import argparse
import json
from pathlib import Path
import re
import sys
import time

from device import Device, Failure, PKG
from scenarios import READY, SCENARIOS

SEED = "w336-seed"
STORES = "files databases shared_prefs no_backup"
SURFACES = ("guide-lineup-layer", "guide-groups", "channel-list", "channel-list-groups", "menu-panel", "tsx-menu",
            "play-bar-panel", "navigation-rail", "tsx-navigation-rail", "tsx-description-card")


def inside(inner, outer):
    a, b = inner["b"], outer["b"]
    return inner is not outer and b[0] <= a[0] and b[1] <= a[1] and a[2] <= b[2] and a[3] <= b[3]


class Screen:
    """What Android's accessibility tree shows, reduced to what a viewer can tell apart."""

    def __init__(self, nodes):
        self.nodes = [dict(n, id=n["id"].split("/")[-1]) for n in nodes]
        for n in self.nodes:  # a row without its own label is named by the text inside it, as TalkBack reads it
            if not n["label"] and (n["click"] or n["selected"]):
                n["label"] = " · ".join(t["label"] for t in self.nodes if t["label"] and not t["click"] and inside(t, n))

    def of(self, rid):
        return [n for n in self.nodes if n["id"] == rid and n["b"][2] > n["b"][0] and n["b"][3] > n["b"][1]]

    def list_rows(self):
        """Channel rows of the open player list, top first."""
        pane = self.of("channel-list")
        return sorted((n for n in self.nodes if pane and n["click"] and n["long"] and "Synth " in n["label"] and inside(n, pane[0])), key=lambda n: n["b"][1])

    def state(self):
        rows = sorted(self.of("guide-channel"), key=lambda n: n["b"][1])
        ids = {n["id"] for n in self.nodes}
        return dict(
            package=next((n["package"] for n in self.nodes if n["package"]), ""),
            surfaces=[s for s in SURFACES if s in ids] + ["hint-card"] * any(n["label"] == "Back to close" for n in self.nodes),
            focus=[dict(id=n["id"], label=n["label"], hint=n["hint"], b=n["b"]) for n in self.nodes if n["selected"]],
            guide_rows=[n["label"] for n in rows],
            list_rows=[n["label"] for n in self.list_rows()],
            guide_top=rows[0]["b"][1] if rows else None,
            programs=[dict(label=n["label"], hint=n["hint"], b=n["b"]) for n in self.of("guide-program")],
            texts=[n["label"] for n in self.nodes if n["label"] and n["id"] not in ("guide-channel", "guide-program")],
        )


def held(lines):
    """OK and Back act on release after a press that did nothing: is that release still to come?"""
    last = lines[-1] if lines else None
    return bool(last and last["key"] in ("ok", "back") and last["phase"] == "Down" and last["action"] == "None")


def settle(dev, quiet=1.5, limit=20, keys=0):
    """The first screen that stays the same, with no new key or player line, for `quiet` seconds,
    once the app has logged `keys` keys and the release of a held one.
    Text that a clock drives is in `texts`, which takes no part."""
    last, since, end = None, 0, time.monotonic() + limit
    while time.monotonic() < end:
        screen = Screen(dev.nodes())
        now = {k: v for k, v in screen.state().items() if k != "texts"}, len(dev.key_lines()), len(dev.app_opens())
        if now != last or now[1] < keys or held(dev.key_lines()):
            last, since = now, time.monotonic()
        elif time.monotonic() - since >= quiet and now[0]["package"]:
            return screen, True
        time.sleep(0.05)
    return screen, False


def reset(dev):
    dev.stop()
    dev.app(f"rm -rf {STORES}; cp -a {SEED}/* .")
    dev.set_clock()
    dev.clear_log()
    dev.launch()
    dev.wait_log(r"iptv pip: supported", 60)


def setup(dev, args):
    dev.push_dex(args.scratch)
    dev.prepare()
    try:
        dev.adb("uninstall", PKG)
    except Failure:
        pass
    dev.adb("install", "-r", str(args.apk), timeout=180)
    dev.set_clock()
    dev.sh("logcat -b events -c")
    dev.clear_log()
    dev.launch()
    dev.wait_log(r"iptv pip: supported", 90)
    settle(dev)
    dev.inject("key DPAD_CENTER")
    dev.wait_log(r"key=ok .*ctx=Editor", 15)
    settle(dev)
    dev.inject("key DPAD_DOWN / key DPAD_DOWN / key DPAD_DOWN / key DPAD_CENTER")
    dev.wait_log(r"iptv data: guide switched to \d+ imported channels", 120)
    settle(dev)
    dev.inject("key DPAD_CENTER")
    dev.wait_log(r"iptv wizard: closed", 15)
    screen, _ = settle(dev)
    # Home flushes queued writes before the copy.
    dev.inject("key HOME")
    end = time.monotonic() + 40
    while "com.hantekllc.iptvrs.host." not in dev.sh("logcat -b events -d -s wm_on_stop_called:I"):
        if time.monotonic() > end:
            raise Failure("the activity did not stop")
        time.sleep(0.5)
    dev.stop()
    dev.app(f"rm -rf {SEED}; mkdir {SEED}; for d in {STORES}; do test -e $d && cp -a $d {SEED}/; done; true")
    print("seeded:", dev.app(f"du -s {SEED}"))


def appear(dev, command, limit=5):
    """The first screen on which `command` finds its target."""
    end = time.monotonic() + limit
    while True:
        screen = Screen(dev.nodes())
        try:
            command(screen)
            return screen
        except LookupError:
            if time.monotonic() > end:
                raise


def run_scenario(dev, name, steps, out):
    began = time.monotonic()
    reset(dev)
    screen, settled = settle(dev)
    record = dict(name=name, steps=[])
    keys_before, opens_before, app_before = len(dev.key_lines()), len(dev.opened()), len(dev.app_opens())

    def capture(step, sent, settled):
        nonlocal keys_before, opens_before, app_before
        keys, opens, app = dev.key_lines(), dev.opened(), dev.app_opens()
        entry = dict(step=step, sent=sent, settled=settled, **screen.state(),
                     keys=[{k: v for k, v in e.items() if k not in ("us", "n")} for e in keys[keys_before:]],
                     handler_us=[e["us"] for e in keys[keys_before:]],
                     highlight=dev.highlight(), tuned=opens[opens_before:], app_opens=len(app) - app_before)
        keys_before, opens_before, app_before = len(keys), len(opens), len(app)
        record["steps"].append(entry)
        shot = f"{name}-{len(record['steps']) - 1:02d}-{re.sub(r'[^a-z0-9]+', '-', step.lower()).strip('-')}.png"
        dev.screenshot(out / shot)
        entry["shot"] = shot
        focus = "; ".join(f"{f['id']}:{f['label'][:40]}" for f in entry["focus"]) or "-"
        mode = entry["keys"][-1]["mode"] if entry["keys"] else ""
        print(f"  {name}: {step:<44} focus={focus} at={entry['highlight']} tuned={entry['tuned']} {mode} {'' if settled else 'UNSETTLED'}", flush=True)

    if not screen.of("guide-channel"):
        raise Failure(f"the Guide is not in front at the start: {screen.state()['package']}")
    capture("start", "", settled)
    for step, command, *rest in steps:
        logged = len(dev.log())
        if isinstance(command, tuple):  # the first input shows a control that hides itself: use it once it is there
            first, command = command
            dev.inject(first(screen))
            screen = appear(dev, command)
        sent = command(screen) if callable(command) else command
        want = len(re.findall(r"(?:^|/ )(?:key|hold) ", sent)) + sum(1 + int(n) for n in re.findall(r"repeat \w+ (\d+)", sent))
        before = len(dev.key_lines())
        dev.inject(sent)
        if rest:  # a log line this step must cause: earlier lines do not count
            dev.wait_log(rest[0], 30, after=logged)
        screen, settled = settle(dev, keys=before + (want if "leaves" not in step else 0))
        capture(step, sent, settled)
        front = record["steps"][-1]["package"]
        if front != PKG and "leaves" not in step:  # a system dialog, or the app went away
            raise Failure(f"{front} is in front after {step!r}")
        record["steps"][-1].update(keys_sent=want, tunes=bool(rest and rest[0] == READY))
    record["crash"] = dev.adb("logcat", "-d", "-b", "crash").replace("--------- beginning of crash", "").strip()
    record["seconds"] = round(time.monotonic() - began)
    (out / f"{name}.json").write_text(json.dumps(record, indent=1, ensure_ascii=False))
    return record


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("action", choices=("setup", "run", "dump"))
    p.add_argument("scenarios", nargs="*")
    p.add_argument("--avd", required=True)
    p.add_argument("--serial", required=True)
    p.add_argument("--server-log", required=True)
    p.add_argument("--apk", type=Path)
    p.add_argument("--out", type=Path)
    p.add_argument("--fault", metavar="STEP=COMMAND", help="failing control: send COMMAND in place of the step named STEP")
    p.add_argument("--scratch", default="/tmp/w336-dex")
    args = p.parse_args()
    dev = Device(args.serial, args.avd, args.server_log)
    try:
        return act(dev, args)
    finally:
        dev.close()


def act(dev, args):
    if args.action == "setup":
        return setup(dev, args)
    if args.action == "dump":
        args.out.write_text(json.dumps(dev.nodes(), indent=1, ensure_ascii=False))
        return dev.screenshot(args.out.with_suffix(".png"))
    dev.push_dex(args.scratch)
    args.out.mkdir(parents=True, exist_ok=True)
    known = SCENARIOS["tv" if dev.tv else "touch"]
    failed = []
    for name in args.scenarios or known:
        try:
            steps = known[name]
            if args.fault:
                step, command = args.fault.split("=", 1)
                assert step in [s[0] for s in steps], f"no step {step!r}"
                steps = [(s[0], command, *s[2:]) if s[0] == step else s for s in steps]
            run_scenario(dev, name, steps, args.out)
        except (Failure, LookupError, ValueError) as error:  # LookupError: a touch target is not on screen
            failed.append(name)
            print(f"  {name}: FAILED {error}", flush=True)
            dev.screenshot(args.out / f"{name}-failed.png")
    print("failed:", failed or "none")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
