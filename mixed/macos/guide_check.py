#!/usr/bin/env python3
"""Switch, restart and break the bundled guides in a packaged macOS release build.

Reuses rollback_check.py's isolation: a disposable home and keychain, loopback
network only, and accessibility actions inside the process, so nothing reaches
the desktop. Broken guides are made by overwriting bytes of the embedded copy
in a scratch app, which the build itself would refuse to embed.
"""
import argparse
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

import rollback_check as base

ROOT = Path(__file__).resolve().parents[2]
GUIDES = ROOT / "mixed/guides"
OFFER = rb"const guides = \[\{\n\tid: \"cinema\""
# The bundler puts the guide between these, and may add `$1` to its names.
BEGIN, END = b"//#region guides/cinema.js", b"//#region guides/uhf.js"
# The first statement of the guide's top level.
START = rb"(?<=var init_cinema = __esmMin\(\(\(\) => \{\n\t)[\w$]+ = \{[^}]*\};"
DAMAGE = {
    "absent": [(OFFER, b"const guides = [];[{id:\"cinema\"")],
    "import": [(START, b"throw 1;")],
    "hang": [(START, b"for (;;);")],
    "render": [(rb"\tconst behind = computed\(\(\) => behindDrawer[\w$]*\(live\(\)\)\);", b"throw 1;"),
               (rb"\treturn behindDrawer[\w$]*\(f\) \? \(\(\) => \{", b"throw 1; return 0 ? (() => {")],
}
BUILT_IN, CINEMA, UHF = "Built-in", "Cinema", "UHF"
# Accessible names only that guide draws.
DRAWN = {CINEMA: "Guide time ", UHF: "Channel groups"}


def patched(image, mode):
    """Same-length damage to the embedded copy. Each original must occur once."""
    if image.count(BEGIN) != 1 or image.count(END) != 1:
        raise ValueError("the executable does not embed exactly one copy of the guide")
    begin, end = (0, len(image)) if mode == "absent" else (image.index(BEGIN), image.index(END))
    code = image[begin:end]
    for pattern, damage in DAMAGE[mode]:
        found = re.findall(pattern, code)
        if len(found) != 1 or len(damage) > len(found[0]):
            raise ValueError(f"cannot damage the guide: {pattern!r}")
        code = code.replace(found[0], damage.ljust(len(found[0])))
    return image[:begin] + code + image[end:]


def make_app(source, target, mode=None):
    base.install(source, target)
    if mode:
        binary = base.executable(target)
        binary.write_bytes(patched(binary.read_bytes(), mode))
    base.run("codesign", "--force", "--deep", "--sign", "-", target, timeout=120)
    return base.cdhash(target)


def shown(ui):
    return [name for _, _, names in ui.request(op="dump")["tree"] for name in names]


def row(entry):
    """Settings > General > Layout. A note about the last choice may follow."""
    return f"Layout · {entry}*"


def refreshed(ui):
    log = max(ui.logs.glob("*.log"), key=lambda path: path.stat().st_mtime_ns)
    text = log.read_text(errors="replace")
    return "iptv startup: guide frame" in text and "iptv data: next guide check" in text


def settle(ui):
    """Startup redraws the guide when its first refresh ends, and a guide's
    buttons answer only for the frame that drew them. Act once it is still."""
    base.wait_until(lambda: refreshed(ui), "first refresh")
    trees = []

    def still():
        trees.append(shown(ui))
        return len(trees) >= 5 and all(tree == trees[-1] for tree in trees[-5:])

    base.wait_until(still, "a still guide")


def open_settings(ui, active):
    ui.ui("wait", base.CHANNEL + "*") if active == BUILT_IN else ui.ui("wait", DRAWN[active] + "*")
    settle(ui)
    ui.ui("press", "Settings")
    ui.ui("wait", row(active))


def choose(ui, before, after):
    ui.ui("press", row(before))
    for entry in (BUILT_IN, CINEMA, UHF):
        ui.ui("wait", entry)
    ui.ui("press", after)


def switch(before, after):
    def actions(ui):
        open_settings(ui, before)
        if after != before:
            choose(ui, before, after)
            ui.ui("wait", row(after))
            ui.ui("press", "Close*")
            ui.ui("wait", DRAWN.get(after, base.CHANNEL) + "*")
        names = shown(ui)
        for guide, name in DRAWN.items():
            if guide != after and any(n.startswith(name) for n in names):
                raise RuntimeError(f"{guide} is still on screen")
    return actions


def not_offered(ui):
    ui.ui("wait", base.CHANNEL + "*")
    ui.ui("press", "Settings")
    ui.ui("wait", "Play the last channel on start*")
    if any(name.startswith("Layout · ") for name in shown(ui)):
        raise RuntimeError("Settings offers layouts without the embedded offer")


def refused(status):
    """The damaged guide is chosen. Built-in must stay or come back."""
    def actions(ui):
        open_settings(ui, BUILT_IN)
        choose(ui, BUILT_IN, CINEMA)
        ui.ui("wait", f"Layout · {BUILT_IN} · {status}")
    return actions


def force_quit_hung(session, starts):
    """The restored guide never returns, so the shell never appears and the user
    must force the app to quit. The start must already be on disk by then."""
    version = json.loads((GUIDES / "guides.json").read_text())["guides"][0]["sha256"][:12]
    record = f"cinema:{version}:{starts}".encode()
    log = session.logs / f"hang-{starts}.log"
    with log.open("w") as output:
        process = subprocess.Popen(
            ["sandbox-exec", "-f", str(session.profile), str(base.executable(session.target))],
            env=base.app_environment(session.home), cwd=session.home, stdout=output, stderr=subprocess.STDOUT)
        try:
            base.wait_until(lambda: any(record in path.read_bytes() for path in stored(session.home)),
                            f"start {starts} on disk")
            if process.poll() is not None or "iptv startup: splash hidden" in log.read_text(errors="replace"):
                raise RuntimeError("the damaged guide did not hang the launch")
        finally:
            process.kill()
            process.wait()
    print(f"PASS force-quit-hung-{starts}", flush=True)


def stored(home):
    support = home / "Library"
    return [path for path in support.rglob("*") if path.is_file() and path.stat().st_size < 2**20]


def paused(ui):
    """After two launches that never drew, Built-in starts and stays usable."""
    open_settings(ui, BUILT_IN)
    ui.ui("wait", f"Layout · {BUILT_IN} · Cinema did not open twice, so it is paused. Choose it to try again.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("app", type=Path, help="packaged release Patina.app")
    parser.add_argument("output", type=Path, help="new directory for logs")
    args = parser.parse_args()
    logs = args.output.resolve()
    logs.mkdir(parents=True)
    before, handler = base.keychain_state(), base.link_handler()
    with tempfile.TemporaryDirectory(prefix="patina-guides-") as temporary:
        work = Path(temporary).resolve()
        driver = work / "ax_agent.dylib"
        base.run("clang", "-dynamiclib", "-fobjc-arc", "-Wall", "-Werror", "-framework", "AppKit",
                 "-o", driver, ROOT / "mixed/macos/ax_agent.m", timeout=120)
        apps, hashes = {}, []
        for mode in (None, "absent", "import", "render", "hang"):
            app = work / (mode or "release") / "Patina.app"
            app.parent.mkdir()
            hashes.append(make_app(args.app.resolve(), app, mode))
            apps[mode] = app
        home = work / "home"
        base.create_keychain(home, hashes)
        if base.keychain_state() != before:
            raise RuntimeError("The user's keychain search list changed. Refusing to launch.")
        data = home / "Library/Application Support/iptv-rs"
        data.mkdir(parents=True, mode=0o700)
        (data / "settings.json").write_text(json.dumps(base.SETTINGS), encoding="utf-8")
        profile = work / "sandbox.sb"
        profile.write_text(base.sandbox_profile(Path.home()), encoding="utf-8")
        target = work / "Applications/Patina.app"
        target.parent.mkdir()
        session = base.Session(driver, home, profile, target, logs)
        failed_start = "Could not start Cinema. The current layout stays."
        failed_draw = "Could not show Cinema. The previous layout is back."
        phases = (
            ("not-offered", "absent", not_offered),
            ("choose-cinema", None, switch(BUILT_IN, CINEMA)),
            ("restart-cinema", None, switch(CINEMA, UHF)),
            ("restart-uhf", None, switch(UHF, CINEMA)),
            # Cinema is saved. This launch must reach Built-in by itself.
            ("launch-broken-import", "import", switch(BUILT_IN, BUILT_IN)),
            ("choose-broken-import", "import", refused(failed_start)),
            ("launch-broken-render", "render", switch(BUILT_IN, BUILT_IN)),
            ("choose-broken-render", "render", refused(failed_draw)),
            ("restart-built-in", None, switch(BUILT_IN, CINEMA)),
            ("launch-paused", "hang", paused),
            ("restart-after-pause", "hang", paused),
        )
        try:
            with base.playlist_server() as url:
                base.install(apps[None], target)
                session.phase("import", base.sha256(base.executable(target)), base.import_playlist(url), 65)
            for name, mode, actions in phases:
                base.install(apps[mode], target)
                if name == "launch-paused":
                    force_quit_hung(session, 1)
                    force_quit_hung(session, 2)
                session.phase(name, base.sha256(base.executable(target)), actions, 65)
        finally:
            register = ("/System/Library/Frameworks/CoreServices.framework/Frameworks/"
                        "LaunchServices.framework/Support/lsregister")
            for app in (target, *apps.values()):
                subprocess.run([register, "-u", str(app)], capture_output=True, timeout=60)
            subprocess.run(["security", "delete-keychain", str(home / "Library/Keychains/patina-check.keychain-db")],
                           env=base.app_environment(home), capture_output=True, timeout=30)
            shutil.rmtree(target, ignore_errors=True)
        if base.keychain_state() != before or base.link_handler() != handler:
            raise RuntimeError("The run changed the user's keychain list or link handler")
    print("PASS bundled guides")


if __name__ == "__main__":
    sys.exit(main())
