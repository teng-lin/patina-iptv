#!/usr/bin/env python3
"""Pictures of Patina page states and of the whole app, taken on a hidden display (Linux).

  tools/ui-shot.py list
  tools/ui-shot.py render [STATE ...] [--size 1920x1080 ...] [--out DIR] [--no-build]
  tools/ui-shot.py watch STATE [--size 1920x1080] [--out DIR] [--window]
  tools/ui-shot.py app NAME [STEP ...] [--size 1920x1080] [--streams DIR] [--out DIR] [--no-build]

A state is a name `list` prints: a real page and its store on synthetic
in-memory data (crates/iptv-app/src/test_support/pages.rs). `render` without a
state renders them all. Pictures are written to
target/ui-shots/<state>@<width>x<height>.png.

`watch` renders once, then again after every change under crates/ that still
builds; `--window` also keeps a live window of the state open on this display
and replaces it after each successful build.

`app` starts the whole app on a generated library (the guide_window_preview
example), follows the steps and saves target/ui-shots/app-<NAME>@<size>.png.
A step is a key to press (Return, Down, Escape, m: a keysym name),
`wait:SECONDS`, or `shot:LABEL` for one more picture on the way,
app-<NAME>-<LABEL>@<size>.png. Channels play the synthetic streams of
fixtures/hls (tools/make-hls-fixtures.sh), or of `--streams DIR`.

The preview runs in a headless sway session with a private home, so nothing
shows on the desktop, nothing reads the viewer's profile, and several runs can
go at once. A Linux window always reports a desktop: a TV or phone size here
is the desktop layout at that size, not the device's own layout.
"""
import argparse
import functools
import http.server
import json
import os
from pathlib import Path
import shlex
import shutil
import struct
import subprocess
import sys
import tempfile
import threading
import time

ROOT = Path(__file__).resolve().parents[1]
EXAMPLE = "page_state"
# The preview's application id (crates/iptv-app/examples/page_state.rs).
APP_ID = "org.example.patina.page-state"
# The whole app's preview and its id (crates/iptv-app/examples/guide_window_preview.rs).
APP_EXAMPLE = "guide_window_preview"
APP_PREVIEW_ID = "com.hantekllc.iptvrs.guidepreview"
DEFAULT_SIZE = (1280, 720)
# The whole app: how long its window may take to open, how long the first
# screen gets to load, and the pause after each key.
WINDOW_SECONDS = 20
LOAD_SECONDS = 3.0
KEY_SECONDS = 0.5
# One picture: the window opens, draws, stays still, and is saved.
JOB_SECONDS = 40
WATCHED = (".rs", ".toml", ".lock", ".tsv", ".ttf", ".otf", ".svg")
SKIPPED = {"target", ".nsh", ".git", "node_modules"}


def parse_size(text):
    """`1920x1080` as (1920, 1080)."""
    width, _, height = text.lower().partition("x")
    if not (width.isdigit() and height.isdigit()) or int(width) < 1 or int(height) < 1:
        raise argparse.ArgumentTypeError(f"{text!r}: expected WIDTHxHEIGHT, such as 1920x1080")
    return int(width), int(height)


def png_size(path):
    """A PNG file's (width, height), or None when it is not a PNG."""
    with open(path, "rb") as file:
        head = file.read(24)
    if len(head) < 24 or head[:8] != b"\x89PNG\r\n\x1a\n" or head[12:16] != b"IHDR":
        return None
    return struct.unpack(">II", head[16:24])


def picture(out, state, size):
    return Path(out) / f"{state}@{size[0]}x{size[1]}.png"


def sway_config(output, runner):
    """A session with one output large enough for every window, running `runner`."""
    return "\n".join([
        f"output HEADLESS-1 mode {output[0]}x{output[1]} position 0 0 scale 1",
        "default_border none",
        "default_floating_border none",
        # A floating window keeps the size it asks for; a tiled one fills the output.
        f'for_window [app_id="{APP_ID}"] floating enable',
        # The whole app fills the output, whatever size it asks for.
        f'for_window [app_id="{APP_PREVIEW_ID}"] fullscreen enable',
        f"exec {shlex.quote(str(runner))}",
        "",
    ])


def runner_script(jobs, status, exports):
    """Runs each job in turn, records `<index> <exit code> <milliseconds>`, then ends the session.

    `exports` is set here and not left to the session to pass on: a sway
    installed with file capabilities starts in the loader's secure mode,
    which drops LD_LIBRARY_PATH, and the preview would load the system's
    libmpv in place of the pinned one.
    """
    lines = ["#!/bin/sh"]
    lines += [f"export {name}={shlex.quote(value)}" for name, value in sorted(exports.items())]
    for index, (command, log) in enumerate(jobs):
        lines += [
            "start=$(date +%s%N)",
            f"{shlex.join(command)} > {shlex.quote(str(log))} 2>&1",
            f'echo "{index} $? $(( ($(date +%s%N) - start) / 1000000 ))" >> {shlex.quote(str(status))}',
        ]
    lines += ["swaymsg exit", ""]
    return "\n".join(lines)


def read_status(text):
    """{job index: (exit code, milliseconds)} from the runner's status lines."""
    done = {}
    for line in text.splitlines():
        parts = line.split()
        if len(parts) == 3 and all(part.lstrip("-").isdigit() for part in parts):
            done[int(parts[0])] = (int(parts[1]), int(parts[2]))
    return done


def player_runtime():
    """The pinned libmpv's directory: the preview binary links it (AGENTS.md)."""
    runtime = Path(os.environ.get("IPTV_RS_MPV_LIB_DIR", ROOT / "target/mpv-runtime-linux/lib")).resolve()
    if not (runtime / "libmpv.so.2").exists():
        raise SystemExit(
            "Fetch the pinned player runtime first:\n"
            "  python3 tools/mpv-runtime-unix/runtime.py fetch --platform linux "
            "--destination target/mpv-runtime-linux\n"
            "or set IPTV_RS_MPV_LIB_DIR to its lib directory."
        )
    return runtime


# Without a desktop's settings GTK draws small text unhinted, and thin strokes
# (the bar of a T) all but vanish. Every picture uses these instead.
GTK_SETTINGS = """[Settings]
gtk-font-rendering=manual
gtk-xft-antialias=1
gtk-xft-hinting=1
gtk-xft-hintstyle=hintslight
gtk-hint-font-metrics=true
"""


def app_environment(home, runtime):
    """The preview's environment: a private home with fixed font rendering, and the pinned player library."""
    settings = Path(home) / ".config/gtk-4.0/settings.ini"
    settings.parent.mkdir(parents=True, exist_ok=True)
    settings.write_text(GTK_SETTINGS)
    env = dict(os.environ)
    path = env.get("LD_LIBRARY_PATH")
    env.update(
        HOME=str(home),
        XDG_DATA_HOME=str(home / ".local/share"),
        XDG_CONFIG_HOME=str(home / ".config"),
        XDG_CACHE_HOME=str(home / ".cache"),
        LD_LIBRARY_PATH=f"{runtime}{os.pathsep}{path}" if path else str(runtime),
        IPTV_RS_AUDIO="null",
        # No screen reader listens on the hidden display.
        GTK_A11Y="none",
    )
    # GTK's software renderer: the same pixels on every machine, with or
    # without a GPU. Set GSK_RENDERER yourself to compare another one.
    env.setdefault("GSK_RENDERER", "cairo")
    return env


def build(no_build, example=EXAMPLE):
    """Builds a preview and returns its path; with `no_build`, the path of the last build."""
    cargo = ["cargo", "build", "--locked", "-p", "iptv-app", "--features", "test-support", "--example", example]
    if not no_build:
        process = subprocess.run(
            [*cargo, "--message-format=json-render-diagnostics"], cwd=ROOT, stdout=subprocess.PIPE, text=True
        )
        if process.returncode != 0:
            return None
        for line in process.stdout.splitlines():
            if not line.startswith("{"):
                continue
            message = json.loads(line)
            if message.get("reason") == "compiler-artifact" and message["target"]["name"] == example and message.get("executable"):
                return Path(message["executable"])
    metadata = subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--no-deps"], cwd=ROOT, check=True, capture_output=True, text=True
    )
    binary = (ROOT / json.loads(metadata.stdout)["target_directory"] / "debug/examples" / example).resolve()
    return binary if binary.exists() else None


def hidden_run(jobs, output, env, seconds=JOB_SECONDS):
    """Runs `jobs` (lists of arguments) one after another on a hidden display.

    Each job gets `seconds`. Returns {job index: (exit code, milliseconds)}
    and each job's output.
    """
    if shutil.which("sway") is None:
        raise SystemExit("ui-shot needs sway for its hidden display (WLR_BACKENDS=headless); install sway.")
    with tempfile.TemporaryDirectory(prefix="ui-shot-") as work:
        work = Path(work)
        logs = [work / f"job-{index}.log" for index in range(len(jobs))]
        status = work / "status"
        runner = work / "run.sh"
        exports = {name: value for name, value in env.items() if os.environ.get(name) != value or name == "LD_LIBRARY_PATH"}
        runner.write_text(runner_script(list(zip(jobs, logs)), status, exports))
        runner.chmod(0o755)
        config = work / "sway.conf"
        config.write_text(sway_config(output, runner))
        session = dict(env, WLR_BACKENDS="headless", WLR_LIBINPUT_NO_DEVICES="1")
        # The session must not attach to the display this command runs on.
        for name in ("WAYLAND_DISPLAY", "DISPLAY", "SWAYSOCK", "I3SOCK", "HYPRLAND_INSTANCE_SIGNATURE"):
            session.pop(name, None)
        try:
            subprocess.run(
                ["sway", "-c", str(config)],
                env=session,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                timeout=seconds * len(jobs) + 10,
            )
        except subprocess.TimeoutExpired:
            pass
        done = read_status(status.read_text() if status.exists() else "")
        output_logs = [log.read_text(errors="replace") if log.exists() else "" for log in logs]
    return done, output_logs


def render(binary, states, sizes, out, runtime):
    """Renders every state at every size. Returns the number that failed."""
    out = Path(out)
    out.mkdir(parents=True, exist_ok=True)
    wanted = [(state, size, picture(out, state, size)) for state in states for size in sizes]
    for _, _, path in wanted:
        # A failed run must not leave an older picture that looks current.
        path.unlink(missing_ok=True)
    output = (max(size[0] for size in sizes), max(size[1] for size in sizes))
    with tempfile.TemporaryDirectory(prefix="ui-shot-home-") as home:
        jobs = [[str(binary), state, "--size", f"{size[0]}x{size[1]}", "--shot", str(path)] for state, size, path in wanted]
        done, logs = hidden_run(jobs, output, app_environment(Path(home), runtime))
    failed = 0
    for index, (state, size, path) in enumerate(wanted):
        code, millis = done.get(index, (None, None))
        actual = png_size(path) if path.exists() else None
        if code == 0 and actual == size:
            print(f"saved {path.relative_to(ROOT) if path.is_relative_to(ROOT) else path}  ({millis / 1000:.1f} s)")
            continue
        failed += 1
        if code is None:
            reason = "did not finish"
        elif code != 0:
            reason = f"exit {code}"
        elif actual is None:
            reason = "wrote no picture"
        else:
            reason = f"picture is {actual[0]}x{actual[1]}"
        print(f"FAILED {state} at {size[0]}x{size[1]}: {reason}", file=sys.stderr)
        for line in logs[index].splitlines()[-12:]:
            print(f"    {line}", file=sys.stderr)
    return failed


def parse_step(text):
    """A step of an app script: ("key", name), ("wait", seconds) or ("shot", label)."""
    kind, colon, value = text.partition(":")
    if colon and kind == "wait":
        try:
            seconds = float(value)
        except ValueError:
            seconds = -1.0
        if not 0 <= seconds <= 120:
            raise argparse.ArgumentTypeError(f"{text!r}: expected wait:SECONDS, up to 120")
        return "wait", seconds
    if colon and kind == "shot":
        if not value or not all(c.isalnum() or c in "-_" for c in value):
            raise argparse.ArgumentTypeError(f"{text!r}: a shot's label is letters, digits, - and _")
        return "shot", value
    if not text or not all(c.isalnum() or c == "_" for c in text):
        raise argparse.ArgumentTypeError(f"{text!r}: expected a key such as Return, wait:SECONDS or shot:LABEL")
    return "key", text


def script_seconds(steps):
    """The longest an app script may take, for the session's time limit."""
    waits = sum(value if kind == "wait" else KEY_SECONDS + 1 for kind, value in steps)
    return WINDOW_SECONDS + LOAD_SECONDS + waits + 15


def app_pictures(out, name, size, steps):
    """{label: path} for a script's pictures; the last one's label is ""."""
    paths = {"": picture(out, f"app-{name}", size)}
    for kind, value in steps:
        if kind == "shot":
            paths[value] = picture(out, f"app-{name}-{value}", size)
    return paths


def window_open(app_id):
    tree = subprocess.run(["swaymsg", "-t", "get_tree"], capture_output=True, text=True)
    return tree.returncode == 0 and f'"app_id": "{app_id}"' in tree.stdout


def drive(binary, steps, pictures):
    """Inside the hidden session: seeds a profile, starts the app, follows the steps, saves the pictures."""
    subprocess.run([binary, "seed"], check=True)
    app = subprocess.Popen([binary])
    try:
        deadline = time.monotonic() + WINDOW_SECONDS
        while not window_open(APP_PREVIEW_ID):
            if app.poll() is not None:
                print(f"the app ended with code {app.returncode} before its window opened", file=sys.stderr)
                return 1
            if time.monotonic() > deadline:
                print(f"no window within {WINDOW_SECONDS} s", file=sys.stderr)
                return 1
            time.sleep(0.1)
        time.sleep(LOAD_SECONDS)
        for kind, value in steps:
            if kind == "wait":
                time.sleep(value)
            elif kind == "shot":
                subprocess.run(["grim", pictures[value]], check=True)
            else:
                # wtype's keyboard is new each time: the app needs a moment
                # to read its keymap before the key, and to see the release
                # before the keyboard goes away.
                subprocess.run(["wtype", "-s", "250", "-k", value, "-s", "100"], check=True)
                time.sleep(KEY_SECONDS)
        subprocess.run(["grim", pictures[""]], check=True)
        return 0
    finally:
        app.terminate()
        try:
            app.wait(timeout=5)
        except subprocess.TimeoutExpired:
            app.kill()


class QuietHandler(http.server.SimpleHTTPRequestHandler):
    def log_message(self, *args):
        pass


def run_app(binary, args, runtime):
    """Runs the whole app through `args.steps` on a hidden display. Returns the number of pictures missing."""
    for tool in ("grim", "wtype"):
        if shutil.which(tool) is None:
            raise SystemExit(f"`ui-shot.py app` needs {tool} for its {'pictures' if tool == 'grim' else 'key presses'}; install {tool}.")
    out = Path(args.out)
    out.mkdir(parents=True, exist_ok=True)
    pictures = app_pictures(out, args.name, args.size, args.steps)
    for path in pictures.values():
        path.unlink(missing_ok=True)
    streams = Path(args.streams)
    server = None
    with tempfile.TemporaryDirectory(prefix="ui-shot-home-") as home:
        env = app_environment(Path(home), runtime)
        if all((streams / f"ch{index}/index.m3u8").exists() for index in range(3)):
            # A free port of this run's own: several can go at once.
            server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), functools.partial(QuietHandler, directory=str(streams)))
            threading.Thread(target=server.serve_forever, daemon=True).start()
            env["PATINA_PREVIEW_PORT"] = str(server.server_address[1])
        else:
            print(f"no synthetic streams in {streams}: channels will not play (bash tools/make-hls-fixtures.sh, or --streams DIR)", file=sys.stderr)
        plan = json.dumps({"binary": str(binary), "steps": args.steps, "pictures": {label: str(path) for label, path in pictures.items()}})
        try:
            done, logs = hidden_run([[sys.executable, str(Path(__file__).resolve()), "drive", plan]], args.size, env, script_seconds(args.steps))
        finally:
            if server is not None:
                server.shutdown()
                server.server_close()
    missing = 0
    for path in pictures.values():
        if path.exists() and png_size(path) == args.size:
            print(f"saved {path.relative_to(ROOT) if path.is_relative_to(ROOT) else path}")
        else:
            missing += 1
            print(f"FAILED {path.name}: {'wrote no picture' if not path.exists() else 'wrong size'}", file=sys.stderr)
    if missing or done.get(0, (None,))[0] != 0:
        for line in logs[0].splitlines()[-12:]:
            print(f"    {line}", file=sys.stderr)
        return missing or 1
    return 0


def state_names(binary, runtime):
    env = dict(os.environ, LD_LIBRARY_PATH=str(runtime))
    listed = subprocess.run([str(binary), "--list"], env=env, check=True, capture_output=True, text=True)
    return listed.stdout.split()


def fingerprint():
    """Changes when a watched source file is added, removed or saved."""
    newest, count = 0.0, 0
    for directory, names, files in os.walk(ROOT / "crates"):
        names[:] = [name for name in names if name not in SKIPPED]
        for name in files:
            if name.endswith(WATCHED):
                try:
                    newest = max(newest, os.stat(os.path.join(directory, name)).st_mtime)
                except FileNotFoundError:
                    continue
                count += 1
    return newest, count


def watch(args, runtime):
    size = args.size[0]
    window = None
    seen = None
    home = tempfile.TemporaryDirectory(prefix="ui-shot-window-")
    try:
        while True:
            now = fingerprint()
            if now == seen:
                time.sleep(0.3)
                continue
            if seen is not None:
                # Let an editor or a formatter finish writing.
                time.sleep(0.2)
                now = fingerprint()
            seen = now
            started = time.monotonic()
            binary = build(no_build=False)
            built = time.monotonic() - started
            if binary is None:
                print(f"build failed after {built:.1f} s; keeping the last picture", file=sys.stderr)
                continue
            if args.window:
                if window is not None:
                    window.terminate()
                    window.wait()
                window = subprocess.Popen(
                    [str(binary), args.state, "--size", f"{size[0]}x{size[1]}"], env=app_environment(Path(home.name), runtime)
                )
            if render(binary, [args.state], [size], args.out, runtime) == 0:
                print(f"  build {built:.1f} s; watching crates/ (Ctrl-C ends)", flush=True)
    except KeyboardInterrupt:
        return 0
    finally:
        if window is not None:
            window.terminate()
            window.wait()
        home.cleanup()


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest="command", required=True)
    names = commands.add_parser("list", help="print the page states")
    names.add_argument("--no-build", action="store_true", help="use the preview as last built")
    shot = commands.add_parser("render", help="render states to PNG")
    shot.add_argument("states", nargs="*", metavar="STATE")
    shot.add_argument("--size", type=parse_size, action="append", help="the window's size in points; repeat for several")
    shot.add_argument("--out", default=ROOT / "target/ui-shots")
    shot.add_argument("--no-build", action="store_true", help="use the preview as last built")
    live = commands.add_parser("watch", help="render one state again after every change")
    live.add_argument("state", metavar="STATE")
    live.add_argument("--size", type=parse_size, action="append")
    live.add_argument("--out", default=ROOT / "target/ui-shots")
    live.add_argument("--window", action="store_true", help="also keep a live window open on this display")
    whole = commands.add_parser("app", help="run the whole app through key presses and save pictures")
    whole.add_argument("name", metavar="NAME", help="names the pictures: app-NAME@SIZE.png")
    whole.add_argument("steps", nargs="*", type=parse_step, metavar="STEP", help="a key (Return, Down, m), wait:SECONDS or shot:LABEL")
    whole.add_argument("--size", type=parse_size, default=DEFAULT_SIZE)
    whole.add_argument("--streams", default=ROOT / "fixtures/hls", help="the synthetic streams' folder")
    whole.add_argument("--out", default=ROOT / "target/ui-shots")
    whole.add_argument("--no-build", action="store_true", help="use the preview as last built")
    # Runs inside the hidden session; `app` starts it.
    inside = commands.add_parser("drive")
    inside.add_argument("plan", type=json.loads)
    args = parser.parse_args(argv)
    if sys.platform != "linux":
        raise SystemExit("ui-shot takes its pictures on Linux only.")
    if args.command == "drive":
        return drive(args.plan["binary"], [tuple(step) for step in args.plan["steps"]], args.plan["pictures"])
    runtime = player_runtime()
    if args.command == "app":
        if not all(c.isalnum() or c in "-_" for c in args.name):
            raise SystemExit("NAME is letters, digits, - and _")
        binary = build(args.no_build, APP_EXAMPLE)
        if binary is None:
            raise SystemExit(f"the {APP_EXAMPLE} preview did not build" if not args.no_build else f"no {APP_EXAMPLE} preview is built yet; run without --no-build")
        return 1 if run_app(binary, args, runtime) else 0
    if args.command == "watch":
        args.size = args.size or [DEFAULT_SIZE]
        return watch(args, runtime)
    binary = build(getattr(args, "no_build", False))
    if binary is None:
        raise SystemExit("the page_state preview did not build" if not getattr(args, "no_build", False) else "no page_state preview is built yet; run without --no-build")
    known = state_names(binary, runtime)
    if args.command == "list":
        print("\n".join(known))
        return 0
    unknown = [state for state in args.states if state not in known]
    if unknown:
        raise SystemExit(f"unknown page state {', '.join(unknown)}; `tools/ui-shot.py list` names them")
    failed = render(binary, args.states or known, args.size or [DEFAULT_SIZE], args.out, runtime)
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
