#!/usr/bin/env python3
"""Pictures of Patina page states and of the whole app, taken on a hidden display (Linux).

  tools/ui-shot.py list
  tools/ui-shot.py render [STATE ...] [--size 1920x1080 ...] [--out DIR] [--no-build]
  tools/ui-shot.py watch STATE [--size 1920x1080] [--out DIR] [--window]
  tools/ui-shot.py app NAME [STEP ...] [--size 1920x1080] [--streams DIR] [--out DIR] [--renderer mixed-screens|previous-tsx] [--ui-bundle FILE] [--no-build]

A state is a name `list` prints: a real page and its store on synthetic
in-memory data (crates/iptv-app/src/test_support/pages.rs). `render` without a
state renders them all. Pictures are written to
target/ui-shots/<state>@<width>x<height>.png.

`watch` renders once, then again after every source or asset change under
crates/, vendor/, mixed/ or art/ that still builds; `--window` also keeps a live window of the state open on this display
and replaces it after each successful build.

`app` starts the whole app on a generated library (the guide_window_preview
example), follows the steps and saves target/ui-shots/app-<NAME>@<size>.png.
A step is a key to press (Return, Down, Escape, m: a keysym name),
`wait:SECONDS`, or `shot:LABEL` for one more picture on the way,
app-<NAME>.<LABEL>@<size>.png. Channels play the synthetic streams of
fixtures/hls (tools/make-hls-fixtures.sh), or of `--streams DIR`.

The preview runs in a headless sway session with a private home, runtime
directory and D-Bus session, so nothing shows on the desktop (but for
`watch --window`), nothing reads the viewer's profile, and several runs can go
at once. A Linux window always reports a desktop: a TV or phone size here
is the desktop layout at that size, not the device's own layout.
"""
import argparse
import contextlib
import functools
import hashlib
import http.server
import json
import os
from pathlib import Path
import re
import shlex
import shutil
import signal
import struct
import subprocess
import sys
import tempfile
import threading
import time
import zlib

ROOT = Path(__file__).resolve().parents[1]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))
from tools import preview_bundle  # noqa: E402

EXAMPLE = "page_state"
# The preview's application id (crates/iptv-app/examples/page_state.rs).
APP_ID = "org.example.patina.page-state"
# The whole app's preview and its id (crates/iptv-app/examples/guide_window_preview.rs).
APP_EXAMPLE = "guide_window_preview"
APP_PREVIEW_ID = "com.hantekllc.iptvrs.guidepreview"
UI_BUNDLE_ENV = preview_bundle.UI_BUNDLE_ENV
APP_RENDERERS = preview_bundle.RENDERERS
APP_RENDERER_CONFIG = preview_bundle.RENDERER_CONFIG
DEFAULT_SIZE = (1280, 720)
# The whole app: how long its window may take to open, how long the first
# screen gets to load, and the pause after each key.
WINDOW_SECONDS = 20
LOAD_SECONDS = 3.0
KEY_SECONDS = 0.5
# One picture: the window opens, draws, stays still, and is saved.
JOB_SECONDS = 40
# Sources and what they embed: queries, tables, fonts, pictures.
WATCHED = (".rs", ".toml", ".lock", ".tsv", ".sql", ".json", ".ts", ".tsx", ".md", ".rev", ".svg", ".png", ".woff2")
# What `watch` looks at: our crates, the vendored one and the embedded art.
# A new NSH pin or a dependency change needs a restart of `watch`.
WATCH_ROOTS = ("crates", "vendor", "art", "mixed")
SKIPPED = {"target", ".nsh", ".git", "node_modules"}


# What the tool runs beside cargo, and what for.
NEEDS = {
    "sway": "its hidden display (WLR_BACKENDS=headless)",
    "dbus-run-session": "a D-Bus session of its own",
    "grim": "the whole app's pictures",
    "wtype": "the whole app's key presses",
}
# A request to end: the terminal's, another process's, a closed terminal's.
ENDING = {signal.SIGINT, signal.SIGTERM, signal.SIGHUP}
# What would put another library in front of the pinned player.
LOADER = ("LD_PRELOAD", "LD_AUDIT")


def require(*tools):
    for tool in tools:
        if shutil.which(tool) is None:
            raise SystemExit(f"ui-shot needs {tool} for {NEEDS[tool]}; install it.")


@contextlib.contextmanager
def undisturbed():
    """Holds back a request to end until the block is done: cleanup cut short leaves what it was removing."""
    before = signal.pthread_sigmask(signal.SIG_BLOCK, ENDING)
    try:
        yield
    finally:
        signal.pthread_sigmask(signal.SIG_SETMASK, before)


def failure(code, seconds):
    """Why a job that ended with `code` has no result."""
    if code is None:
        return "did not finish"
    # `timeout` reports 124, or 137 when the job had to be killed.
    if code in (124, 137):
        return f"still running after {seconds:g} s"
    return f"exit {code}"


def parse_size(text):
    """`1920x1080` as (1920, 1080)."""
    width, _, height = text.lower().partition("x")
    if not (width.isdigit() and height.isdigit()) or int(width) < 1 or int(height) < 1:
        raise argparse.ArgumentTypeError(f"{text!r}: expected WIDTHxHEIGHT, such as 1920x1080")
    return int(width), int(height)


def png_size(path):
    """A PNG file's (width, height), or None when it is not a whole PNG with every row of its image."""
    data = Path(path).read_bytes()
    if data[:8] != b"\x89PNG\r\n\x1a\n":
        return None
    chunks, at = [], 8
    while at + 12 <= len(data):
        length = struct.unpack_from(">I", data, at)[0]
        chunks.append((data[at + 4 : at + 8], data[at + 8 : at + 8 + length]))
        at += 12 + length
    # The closing chunk: a writer stopped halfway never got to it.
    if at != len(data) or not data.endswith(b"\0\0\0\0IEND\xaeB`\x82") or chunks[0][0] != b"IHDR" or len(chunks[0][1]) != 13:
        return None
    width, height, depth, color, _, _, interlaced = struct.unpack(">IIBBBBB", chunks[0][1])
    # Samples in a pixel, by colour type. GTK and grim write whole bytes and
    # do not interlace.
    samples = {0: 1, 2: 3, 3: 1, 4: 2, 6: 4}.get(color)
    if samples is None or depth not in (8, 16) or interlaced:
        return None
    try:
        rows = zlib.decompress(b"".join(body for kind, body in chunks if kind == b"IDAT"))
    except zlib.error:
        return None
    # Each row is a filter byte and its pixels.
    if len(rows) != height * (1 + (width * samples * depth + 7) // 8):
        return None
    return width, height


def picture(out, state, size):
    return Path(out) / f"{state}@{size[0]}x{size[1]}.png"


def sway_config(output, runner):
    """A session with one output large enough for every window, running `runner`."""
    return "\n".join([
        f"output HEADLESS-1 mode {output[0]}x{output[1]} position 0 0 scale 1",
        "default_border none",
        "default_floating_border none",
        # Wayland clients only: an X11 window has no app_id to match below.
        "xwayland disable",
        # A floating window keeps the size it asks for; a tiled one fills the output.
        f'for_window [app_id="{APP_ID}"] floating enable',
        # The whole app fills the output, whatever size it asks for.
        f'for_window [app_id="{APP_PREVIEW_ID}"] fullscreen enable',
        f"exec {shlex.quote(str(runner))}",
        "",
    ])


def runner_script(jobs, status, exports, seconds):
    """Runs each job in turn for at most `seconds`, records `<index> <exit code> <milliseconds>`, then ends the session.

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
            # A job that hangs must not use up the others' time (exit 124).
            f"timeout -k 3 {seconds} {shlex.join(command)} > {shlex.quote(str(log))} 2>&1",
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


# The committed pin of the Linux player runtime; a fetch copies it beside lib/.
PLAYER_PIN = ROOT / "tools/mpv-runtime-unix/runtime-linux.json"


def player_runtime(pin=PLAYER_PIN):
    """The pinned libmpv's directory: the preview binary links it (AGENTS.md).

    It is the pinned one when its manifest is the committed pin and its
    library has the pin's hash: not a system library directory, and not the
    runtime of an older pin left in target/.
    """
    runtime = Path(os.environ.get("IPTV_RS_MPV_LIB_DIR", ROOT / "target/mpv-runtime-linux/lib")).resolve()
    library, installed = runtime / "libmpv.so.2", runtime.parent / "runtime.json"
    try:
        wanted = json.loads(Path(pin).read_text())
        current = json.loads(installed.read_text()) == wanted and hashlib.sha256(library.read_bytes()).hexdigest() == wanted["library_sha256"]
    except (OSError, ValueError, KeyError):
        current = False
    if os.pathsep in str(runtime):
        # LD_LIBRARY_PATH would read it as two folders, and find neither.
        raise SystemExit(f"{runtime}: the player runtime's path cannot contain {os.pathsep!r}")
    if not current:
        raise SystemExit(
            f"{runtime} is not the pinned player runtime. Fetch it:\n"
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
    temporary = Path(home) / "tmp"
    temporary.mkdir(exist_ok=True)
    env = {name: value for name, value in os.environ.items() if name not in LOADER}
    env.pop(UI_BUNDLE_ENV, None)
    path = env.get("LD_LIBRARY_PATH")
    env.update(
        HOME=str(home),
        XDG_DATA_HOME=str(home / ".local/share"),
        XDG_CONFIG_HOME=str(home / ".config"),
        XDG_CACHE_HOME=str(home / ".cache"),
        XDG_STATE_HOME=str(home / ".local/state"),
        TMPDIR=str(temporary),
        LD_LIBRARY_PATH=f"{runtime}{os.pathsep}{path}" if path else str(runtime),
        IPTV_RS_AUDIO="null",
        # No screen reader listens on the hidden display.
        GTK_A11Y="none",
    )
    # GTK's software renderer: the same pixels on every machine, with or
    # without a GPU. Set GSK_RENDERER yourself to compare another one.
    env.setdefault("GSK_RENDERER", "cairo")
    return env


def run_group(command, **options):
    """Runs a command that has children of its own (cargo's compilers). Returns (exit code, output).

    They are a group, ended together when this is interrupted: on its own
    cargo would go and leave them compiling.
    """
    process = subprocess.Popen(command, start_new_session=True, stdout=subprocess.PIPE, text=True, **options)
    try:
        output, _ = process.communicate()
    except BaseException:
        with undisturbed():
            # Until the leader is waited for, the group's number is its own;
            # after that it may be another's, and is left alone.
            if process.returncode is None:
                os.killpg(process.pid, signal.SIGTERM)
                deadline = time.monotonic() + 5
                # WNOWAIT looks without waiting for it.
                while os.waitid(os.P_PID, process.pid, os.WEXITED | os.WNOWAIT | os.WNOHANG) is None and time.monotonic() < deadline:
                    time.sleep(0.02)
                # Also a compiler that outlived cargo.
                os.killpg(process.pid, signal.SIGKILL)
                process.wait()
            process.stdout.close()
        raise
    return process.returncode, output


def prepare_ui_bundle(renderer, ui_bundle, no_build):
    """Returns the validated Screens bundle path for `renderer`, including restored previous-tsx."""
    if renderer not in APP_RENDERERS:
        raise SystemExit(
            f"unsupported renderer {renderer!r}; expected one of {', '.join(APP_RENDERERS)}"
        )
    return preview_bundle.prepare_ui_bundle(
        renderer,
        ui_bundle,
        no_build,
        target=ROOT / "target/ui-shots/.bundles" / renderer / "bundle.js",
        tool_name="ui-shot",
        root=ROOT,
        run=run_group,
    )


def build(no_build, runtime, example=EXAMPLE, features="test-support"):
    """Builds a preview and returns its path; with `no_build`, the path of the last build."""
    # The linker finds libmpv in the pinned runtime, as tools/preview-guide-windows.py has it.
    env = dict(os.environ, IPTV_RS_MPV_LIB_DIR=str(runtime), LIBRARY_PATH=str(runtime))
    cargo = ["cargo", "build", "--locked", "-p", "iptv-app", "--features", features, "--example", example]
    if not no_build:
        code, output = run_group([*cargo, "--message-format=json-render-diagnostics"], cwd=ROOT, env=env)
        if code != 0:
            return None
        for line in output.splitlines():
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


# What ties a process to this desktop: the hidden session gets none of it.
DESKTOP = ("WAYLAND_DISPLAY", "DISPLAY", "SWAYSOCK", "I3SOCK", "HYPRLAND_INSTANCE_SIGNATURE", "DBUS_SESSION_BUS_ADDRESS")


def session_environment(env, work):
    """The hidden session's environment: `env` cut off from this desktop.

    Its Wayland socket, its D-Bus session (dbus-run-session starts one) and
    everything else under the runtime directory are the session's own, so a
    preview cannot reach this desktop's portal, keyring or windows.
    """
    session = {name: value for name, value in env.items() if name not in DESKTOP}
    session.update(
        WLR_BACKENDS="headless",
        WLR_LIBINPUT_NO_DEVICES="1",
        GDK_BACKEND="wayland",
        XDG_RUNTIME_DIR=str(Path(work) / "runtime"),
        # `drive` runs only where this is set (see inside_session).
        UI_SHOT_SESSION=str(work),
    )
    return session


def inside_session(env):
    """Whether `env` is a hidden session's: its runtime directory is the session's own, and so are its sockets."""
    work = env.get("UI_SHOT_SESSION")
    if not work or not env.get("SWAYSOCK") or not env.get("WAYLAND_DISPLAY"):
        return False
    runtime = Path(work) / "runtime"
    # sway keeps both sockets in its runtime directory: this desktop's own are elsewhere.
    return env.get("XDG_RUNTIME_DIR") == str(runtime) and Path(env["SWAYSOCK"]).parent == runtime and "/" not in env["WAYLAND_DISPLAY"]


# The session's D-Bus: no service directories, so nothing installed on this
# machine (a portal, a keyring) is started on a preview's request.
BUS_CONFIG = """<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <keep_umask/>
  <listen>unix:dir={runtime}</listen>
  <auth>EXTERNAL</auth>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>
"""



def session_exports(session, current):
    """What the runner sets itself: all that differs from `current`, and the player's path always.

    The path is the same as `current`'s for a developer who exports it as
    AGENTS.md says, and sway may still drop it (see runner_script).
    """
    return {name: value for name, value in session.items() if current.get(name) != value or name == "LD_LIBRARY_PATH"}


def in_session(pid, work):
    """Whether process `pid` was started in the session of `work`.

    Its processes carry the session's UI_SHOT_SESSION. A sway installed with
    file capabilities hides its environment even from its owner, so sway is
    known by its whole command line, as hidden_run starts it. Nothing else
    is: a `tail` of a job's log, or a `sway --validate` of the session's
    config, names a session file too.
    """
    try:
        with open(f"/proc/{pid}/environ", "rb") as file:
            if f"UI_SHOT_SESSION={work}".encode() in file.read().split(b"\0"):
                return True
    except OSError:
        pass
    try:
        with open(f"/proc/{pid}/cmdline", "rb") as file:
            arguments = file.read().rstrip(b"\0").split(b"\0")
    except OSError:
        return False
    return os.path.basename(arguments[0]) == b"sway" and arguments[1:] == [b"-c", f"{work}/sway.conf".encode()]


def session_processes(work):
    """The processes started in the session of `work`."""
    return [int(entry) for entry in os.listdir("/proc") if entry.isdigit() and int(entry) != os.getpid() and in_session(int(entry), work)]


def signal_session(work, wanted):
    """Sends `wanted` to the session's processes. Returns how many there were."""
    found = session_processes(work)
    for pid in found:
        try:
            # Held open, the process cannot be replaced by another of the
            # same number between the second look and the signal.
            handle = os.pidfd_open(pid)
        except OSError:
            continue
        try:
            if in_session(pid, work):
                signal.pidfd_send_signal(handle, wanted)
        except OSError:
            pass
        finally:
            os.close(handle)
    return len(found)


def end_session(work):
    """Ends whatever a session left running: asked first, then by force.

    sway starts the runner in a session of its own, so ending sway (or this
    command) does not end a preview that hangs.
    """
    if not signal_session(work, signal.SIGTERM):
        # A process that is just starting its program shows no environment
        # for a moment: look once more before taking the session for empty.
        time.sleep(0.05)
        if not signal_session(work, signal.SIGTERM):
            return
    asked = time.monotonic()
    while session_processes(work) and time.monotonic() - asked < 3:
        time.sleep(0.05)
    # Until none is left: one may start another between two looks.
    forced = time.monotonic()
    while signal_session(work, signal.SIGKILL) and time.monotonic() - forced < 5:
        time.sleep(0.05)


def session_directory():
    """A new directory for a session's files, with a short and plain path.

    A Unix socket's path holds about a hundred characters, and the runtime
    directory's sockets add about fifty to this one. The path also goes into
    sway's and the bus's configuration, where a space or an & means something.
    """
    work = tempfile.mkdtemp(prefix="ui-shot-")
    if len(work) > 48 or not re.fullmatch(r"[A-Za-z0-9/._-]+", work):
        os.rmdir(work)
        work = tempfile.mkdtemp(prefix="ui-shot-", dir="/tmp")
    return Path(work)


def hidden_run(jobs, output, env, seconds=JOB_SECONDS):
    """Runs `jobs` (lists of arguments) one after another on a hidden display.

    Each job gets `seconds`. Returns {job index: (exit code, milliseconds)}
    and each job's output.
    """
    require("sway", "dbus-run-session")
    work = session_directory()
    try:
        runtime = work / "runtime"
        runtime.mkdir(mode=0o700)
        logs = [work / f"job-{index}.log" for index in range(len(jobs))]
        status = work / "status"
        session = session_environment(env, work)
        runner = work / "run.sh"
        runner.write_text(runner_script(list(zip(jobs, logs)), status, session_exports(session, os.environ), seconds))
        runner.chmod(0o755)
        config = work / "sway.conf"
        config.write_text(sway_config(output, runner))
        bus = work / "bus.conf"
        bus.write_text(BUS_CONFIG.format(runtime=runtime))
        errors = work / "sway.log"
        try:
            with open(errors, "wb") as log:
                subprocess.run(
                    ["dbus-run-session", f"--config-file={bus}", "--", "sway", "-c", str(config)],
                    env=session,
                    stdout=subprocess.DEVNULL,
                    stderr=log,
                    # The runner limits each job; this is for a session that will not end.
                    timeout=(seconds + 5) * len(jobs) + 15,
                )
        except subprocess.TimeoutExpired:
            pass
        finally:
            # Also on Ctrl-C, SIGTERM and a closed terminal, before the
            # session's files go; a second request waits until it is done.
            with undisturbed():
                end_session(work)
        done = read_status(status.read_text() if status.exists() else "")
        output_logs = [log.read_text(errors="replace") if log.exists() else "" for log in logs]
        if len(done) < len(jobs):
            # A session that never ran its jobs says why here, not in their logs.
            for line in errors.read_text(errors="replace").splitlines()[-8:]:
                print(f"  sway: {line}", file=sys.stderr)
    finally:
        with undisturbed():
            shutil.rmtree(work, ignore_errors=True)
    return done, output_logs


def identity(path):
    """Which file is at `path` now, or None."""
    try:
        stat = os.stat(path)
    except FileNotFoundError:
        return None
    return stat.st_ino, stat.st_mtime_ns


def staged_size(staged):
    return png_size(staged) if Path(staged).exists() else None


def discard(path, before):
    """Removes the picture that was at `path` when the run began: after a failure it must not look current.

    One that another run has put there since is that run's result, and stays.
    """
    if before is not None and identity(path) == before:
        try:
            Path(path).unlink(missing_ok=True)
        except OSError as error:
            # Such as a folder, or another user's file: say so, and go on to the rest.
            print(f"  cannot remove the older {Path(path).name}: {error.strerror}", file=sys.stderr)


def publish(moves):
    """Moves each checked picture to its place: all of `moves` ((staged, path) pairs), or none.

    Returns None, or why they could not be moved.
    """
    placed = []
    # A request to end waits, so it cannot leave half of them either.
    with undisturbed():
        for staged, path in moves:
            ours = identity(staged)
            try:
                os.replace(staged, path)
            except OSError as error:
                for other, identified in placed:
                    discard(other, identified)
                return f"cannot save {path.name}: {error.strerror}"
            placed.append((path, ours))
    return None


def shown(path):
    return path.relative_to(ROOT) if path.is_relative_to(ROOT) else path


def build_pages(no_build, runtime, states):
    if not states or any(state.startswith("settings-") for state in states):
        return build(no_build, runtime, features=APP_RENDERER_CONFIG["mixed-screens"]["features"])
    return build(no_build, runtime)


def page_command(binary, state, size, ui_bundle):
    command = [str(binary), state, "--size", f"{size[0]}x{size[1]}"]
    if state.startswith("settings-"):
        if ui_bundle is None:
            raise SystemExit("Settings previews require a Screens bundle")
        # Older --no-build binaries must reject the request instead of rendering native Settings.
        return ["env", f"{UI_BUNDLE_ENV}={ui_bundle}", *command, "--require-tsx"]
    return command


def render(binary, states, sizes, out, runtime, ui_bundle=None):
    """Renders every state at every size. Returns the number that failed."""
    out = Path(out)
    out.mkdir(parents=True, exist_ok=True)
    # Each picture once: a state or size given twice names one file.
    states, sizes = list(dict.fromkeys(states)), list(dict.fromkeys(sizes))
    wanted = [(state, size, picture(out, state, size)) for state in states for size in sizes]
    output = (max(size[0] for size in sizes), max(size[1] for size in sizes))
    before = [identity(path) for _, _, path in wanted]
    failed = 0
    # Each run writes beside the pictures and moves in what it checked, so two
    # runs into one folder never read or remove each other's files.
    with tempfile.TemporaryDirectory(prefix="ui-shot-home-") as home, tempfile.TemporaryDirectory(prefix=".ui-shot-", dir=out) as stage:
        staged = [Path(stage) / path.name for _, _, path in wanted]
        jobs = [[*page_command(binary, state, size, ui_bundle), "--shot", str(file)] for (state, size, _), file in zip(wanted, staged)]
        done, logs = hidden_run(jobs, output, app_environment(Path(home), runtime))
        for index, (state, size, path) in enumerate(wanted):
            code, millis = done.get(index, (None, None))
            actual = staged_size(staged[index])
            unsaved = None
            if code == 0 and actual == size and (unsaved := publish([(staged[index], path)])) is None:
                print(f"saved {shown(path)}  ({millis / 1000:.1f} s)")
                # Such as a page that was still drawing when its time ran out.
                for line in logs[index].splitlines():
                    if line.startswith("ui shot:"):
                        print(f"  warning: {line}", file=sys.stderr)
                continue
            failed += 1
            discard(path, before[index])
            if code != 0:
                reason = failure(code, JOB_SECONDS)
            elif actual is None:
                reason = "wrote no picture"
            elif unsaved:
                reason = unsaved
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
            if value in paths:
                # The second would replace the first under one file name.
                raise SystemExit(f"shot:{value} is used twice; give each picture its own label")
            # A dot, which neither part can hold: `demo shot:open` and
            # `demo-open` are different pictures.
            paths[value] = picture(out, f"app-{name}.{value}", size)
    return paths


def window_open(app_id):
    tree = subprocess.run(["swaymsg", "-t", "get_tree"], capture_output=True, text=True)
    return tree.returncode == 0 and f'"app_id": "{app_id}"' in tree.stdout


def drive(binary, steps, pictures):
    """Inside the hidden session: seeds a profile, starts the app, follows the steps, saves the pictures."""
    if not inside_session(os.environ):
        # Here it would seed the caller's own profile and open on their desktop.
        print("`drive` runs inside the hidden session that `ui-shot.py app` starts; use `app`.", file=sys.stderr)
        return 2
    seeded = subprocess.run([binary, "seed"], check=True, stdout=subprocess.PIPE, text=True)
    origin = f"http://127.0.0.1:{os.environ.get('PATINA_PREVIEW_PORT')}"
    if f"seeded {origin}" not in seeded.stdout.splitlines():
        # Built before the preview could be told its port and to leave the
        # network alone: it would play from whatever listens on its old port.
        print("this preview is older than ui-shot; run without --no-build", file=sys.stderr)
        return 1
    app = subprocess.Popen([binary])

    def gone():
        """Why the app can no longer be pictured, or None while its window is up."""
        if app.poll() is not None:
            return f"the app ended with code {app.returncode}"
        return None if window_open(APP_PREVIEW_ID) else "the app's window closed"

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
        for kind, value in [*steps, ("shot", "")]:
            if kind == "wait":
                time.sleep(value)
                continue
            # A picture of the empty output would look like a result.
            reason = gone()
            if reason:
                print(f"{reason} before {kind} {value or 'the last picture'}", file=sys.stderr)
                return 1
            if kind == "shot":
                subprocess.run(["grim", pictures[value]], check=True)
                # Gone while the screen was read: this may be a picture of nothing.
                reason = gone()
                if reason:
                    Path(pictures[value]).unlink(missing_ok=True)
                    print(f"{reason} during {kind} {value or 'the last picture'}", file=sys.stderr)
                    return 1
            else:
                # wtype's keyboard is new each time: the app needs a moment
                # to read its keymap before the key, and to see the release
                # before the keyboard goes away.
                subprocess.run(["wtype", "-s", "250", "-k", value, "-s", "100"], check=True)
                time.sleep(KEY_SECONDS)
        return 0
    finally:
        stop(app)


def stop(process):
    """Ends a preview, by force if it does not end when asked."""
    if process.poll() is None:
        process.terminate()
        try:
            process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()


class QuietHandler(http.server.SimpleHTTPRequestHandler):
    def log_message(self, *args):
        pass


def run_app(binary, args, runtime, ui_bundle=None):
    """Runs the whole app through `args.steps` on a hidden display. Returns 0 when every picture was saved."""
    require(*NEEDS)
    out = Path(args.out)
    out.mkdir(parents=True, exist_ok=True)
    pictures = app_pictures(out, args.name, args.size, args.steps)
    streams = Path(args.streams)
    seconds = script_seconds(args.steps)
    before = {label: identity(path) for label, path in pictures.items()}
    with tempfile.TemporaryDirectory(prefix="ui-shot-home-") as home, tempfile.TemporaryDirectory(prefix=".ui-shot-", dir=out) as stage:
        env = app_environment(Path(home), runtime)
        if ui_bundle is not None:
            env[UI_BUNDLE_ENV] = str(ui_bundle)
        else:
            env.pop(UI_BUNDLE_ENV, None)
        if not all((streams / f"ch{index}/index.m3u8").exists() for index in range(3)):
            print(f"no synthetic streams in {streams}: channels will not play (bash tools/make-hls-fixtures.sh, or --streams DIR)", file=sys.stderr)
            # Still a server of this run's own, with nothing to serve: the
            # generated playlist must not point at whatever else listens here.
            streams = Path(home) / "no-streams"
            streams.mkdir()
        # A free port: several runs can go at once.
        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), functools.partial(QuietHandler, directory=str(streams)))
        # The thread keeps the mask it starts with: a request to end must come
        # to the main thread, which holds it back during cleanup.
        with undisturbed():
            threading.Thread(target=server.serve_forever, daemon=True).start()
        env["PATINA_PREVIEW_PORT"] = str(server.server_address[1])
        # No search of the viewer's network for cast devices.
        env["PATINA_PREVIEW_NO_CAST"] = "1"
        # Written beside the pictures and moved in once checked (see render).
        staged = {label: Path(stage) / path.name for label, path in pictures.items()}
        plan = json.dumps({"binary": str(binary), "steps": args.steps, "pictures": {label: str(path) for label, path in staged.items()}})
        try:
            done, logs = hidden_run([[sys.executable, str(Path(__file__).resolve()), "drive", plan]], args.size, env, seconds)
        finally:
            server.shutdown()
            server.server_close()
        code = done.get(0, (None,))[0]
        # All of a script's pictures or none: one of a run that went wrong may
        # show the app as it went.
        wrong = {label: actual for label, file in staged.items() if (actual := staged_size(file)) != args.size}
        failed = code != 0 or bool(wrong)
        if code != 0:
            print(f"FAILED {args.name}: {failure(code, seconds)}", file=sys.stderr)
        else:
            for label, actual in wrong.items():
                print(f"FAILED {pictures[label].name}: {'wrote no whole picture' if actual is None else 'wrong size'}", file=sys.stderr)
        if not failed and (unsaved := publish([(staged[label], path) for label, path in pictures.items()])):
            failed = True
            print(f"FAILED {args.name}: {unsaved}", file=sys.stderr)
        for label, path in pictures.items():
            if failed:
                discard(path, before[label])
            else:
                print(f"saved {shown(path)}")
    if failed:
        for line in logs[0].splitlines()[-12:]:
            print(f"    {line}", file=sys.stderr)
    return 1 if failed else 0


def state_names(binary, runtime):
    env = {name: value for name, value in os.environ.items() if name not in LOADER}
    env["LD_LIBRARY_PATH"] = str(runtime)
    listed = subprocess.run([str(binary), "--list"], env=env, check=True, capture_output=True, text=True)
    return listed.stdout.split()


def fingerprint(roots=None):
    """Changes when a watched source file is added, removed or saved."""
    seen = []
    for root in roots or [ROOT / name for name in WATCH_ROOTS]:
        for directory, names, files in os.walk(root):
            names[:] = [name for name in names if name not in SKIPPED]
            for name in files:
                if name.endswith(WATCHED):
                    path = os.path.join(directory, name)
                    try:
                        stat = os.stat(path)
                    except FileNotFoundError:
                        continue
                    seen.append((path, stat.st_mtime_ns, stat.st_size))
    return hash(tuple(sorted(seen)))


def watch(args, runtime):
    size = args.size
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
            binary = build_pages(False, runtime, [args.state])
            built = time.monotonic() - started
            if binary is None:
                print(f"build failed after {built:.1f} s; keeping the last picture", file=sys.stderr)
                continue
            # Before the name becomes a file path.
            if args.state not in state_names(binary, runtime):
                raise SystemExit(f"unknown page state {args.state}; `tools/ui-shot.py list` names them")
            ui_bundle = None
            if args.state.startswith("settings-"):
                try:
                    ui_bundle = prepare_ui_bundle("mixed-screens", None, False)
                except SystemExit as error:
                    if isinstance(error.code, int):  # Termination from the signal handler.
                        raise
                    print(f"{error}; keeping the last picture", file=sys.stderr)
                    continue
            if args.window:
                if window is not None:
                    stop(window)
                # A request to end waits until the window is ours to close.
                with undisturbed():
                    window = subprocess.Popen(
                        page_command(binary, args.state, size, ui_bundle),
                        env=app_environment(Path(home.name), runtime),
                        preexec_fn=lambda: signal.pthread_sigmask(signal.SIG_UNBLOCK, ENDING),
                    )
            if render(binary, [args.state], [size], args.out, runtime, ui_bundle=ui_bundle) == 0:
                print(f"  build {built:.1f} s; watching {' and '.join(name + '/' for name in WATCH_ROOTS)} (Ctrl-C ends)", flush=True)
    except KeyboardInterrupt:
        return 0
    finally:
        with undisturbed():
            if window is not None:
                stop(window)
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
    live.add_argument("--size", type=parse_size, default=DEFAULT_SIZE)
    live.add_argument("--out", default=ROOT / "target/ui-shots")
    live.add_argument("--window", action="store_true", help="also keep a live window open on this display: the one thing here that shows on the desktop")
    whole = commands.add_parser("app", help="run the whole app through key presses and save pictures")
    whole.add_argument("name", metavar="NAME", help="names the pictures: app-NAME@SIZE.png")
    whole.add_argument("steps", nargs="*", type=parse_step, metavar="STEP", help="a key (Return, Down, m), wait:SECONDS or shot:LABEL")
    whole.add_argument("--size", type=parse_size, default=DEFAULT_SIZE)
    whole.add_argument("--streams", default=ROOT / "fixtures/hls", help="the synthetic streams' folder")
    whole.add_argument("--out", default=ROOT / "target/ui-shots")
    whole.add_argument("--renderer", choices=APP_RENDERERS, default="mixed-screens", help="UI renderer for the whole app preview (default: mixed-screens)")
    whole.add_argument("--ui-bundle", default=None, help="pre-built .js UI bundle for --renderer mixed-screens")
    whole.add_argument("--no-build", action="store_true", help="use the preview as last built")
    # Runs inside the hidden session; `app` starts it.
    inside = commands.add_parser("drive")
    inside.add_argument("plan", type=json.loads)
    argv = sys.argv[1:] if argv is None else list(argv)
    if argv and argv[0] in ("list", "render", "watch", "app"):
        # Options may stand between states or steps, not only after them.
        args = commands.choices[argv[0]].parse_intermixed_args(argv[1:])
        args.command = argv[0]
    else:
        args = parser.parse_args(argv)
    if sys.platform != "linux":
        raise SystemExit("ui-shot takes its pictures on Linux only.")
    # Ended from outside or by a closed terminal, still close windows and
    # sessions on the way out.
    for wanted in (signal.SIGTERM, signal.SIGHUP):
        signal.signal(wanted, lambda number, _frame: sys.exit(128 + number))
    if args.command == "drive":
        return drive(args.plan["binary"], [tuple(step) for step in args.plan["steps"]], args.plan["pictures"])
    # What a run cannot do without, said before the build and not after it.
    if args.command == "app":
        if not args.name or not all(c.isalnum() or c in "-_" for c in args.name):
            raise SystemExit("NAME is letters, digits, - and _")
        if args.renderer == "previous-tsx" and args.ui_bundle is not None:
            raise SystemExit("--ui-bundle cannot be combined with --renderer previous-tsx")
        app_pictures(args.out, args.name, args.size, args.steps)
        require(*NEEDS)
    elif args.command != "list":
        require("sway", "dbus-run-session")
    runtime = player_runtime()
    if args.command == "app":
        ui_bundle = prepare_ui_bundle(args.renderer, args.ui_bundle, args.no_build)
        features = APP_RENDERER_CONFIG[args.renderer]["features"]
        binary = build(args.no_build, runtime, APP_EXAMPLE, features=features)
        if binary is None:
            raise SystemExit(f"the {APP_EXAMPLE} preview did not build" if not args.no_build else f"no {APP_EXAMPLE} preview is built yet; run without --no-build")
        return 1 if run_app(binary, args, runtime, ui_bundle=ui_bundle) else 0
    if args.command == "watch":
        return watch(args, runtime)
    binary = build(args.no_build, runtime) if args.command == "list" else build_pages(args.no_build, runtime, args.states)
    if binary is None:
        raise SystemExit("the page_state preview did not build" if not getattr(args, "no_build", False) else "no page_state preview is built yet; run without --no-build")
    known = state_names(binary, runtime)
    if args.command == "list":
        print("\n".join(known))
        return 0
    unknown = [state for state in args.states if state not in known]
    if unknown:
        raise SystemExit(f"unknown page state {', '.join(unknown)}; `tools/ui-shot.py list` names them")
    states = args.states or known
    ui_bundle = None
    if any(state.startswith("settings-") for state in states):
        ui_bundle = prepare_ui_bundle("mixed-screens", None, args.no_build)
    failed = render(binary, states, args.size or [DEFAULT_SIZE], args.out, runtime, ui_bundle=ui_bundle)
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
