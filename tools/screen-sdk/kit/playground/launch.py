#!/usr/bin/env python3
"""Offline preview for a trusted, single-file API 5 guide."""

import argparse
import os
from pathlib import Path
import select
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import webbrowser

HERE = Path(__file__).resolve().parent
KIT = HERE.parent

sys.path.insert(0, str(KIT))
from native_css import stage
from offline import compiler, executable
from verify import run


READY = "open in a browser: "


def restage(entry, project):
    """Publish an edit in one step, so the preview never reads half a file."""
    fresh = project / ".Plugin.next"
    stage(entry, fresh)
    os.replace(fresh, project / "Plugin.tsx")


def stamps(entry):
    files = (entry, entry.with_name("styles.css"))
    return [(f.stat().st_mtime_ns, f.stat().st_size) if f.is_file() else None for f in files]


def show_url(line):
    url = line.split(READY, 1)[1].strip()
    print(f"\nYour guide is at {url}", flush=True)
    print("Press Size there for a TV-sized picture. Channels and programmes are made up.")
    print("Edits you save appear by themselves. Press Enter here to close the preview.", flush=True)
    # Without a desktop, webbrowser may start a text browser in this terminal.
    if sys.platform == "darwin" or os.environ.get("DISPLAY") or os.environ.get("WAYLAND_DISPLAY"):
        webbrowser.open(url)


def browser(cli, entry, project, env, seen):
    """Serve the guide to this computer's browser until Enter, Ctrl+C or the server ends.

    seen holds the stamps read before the first copy, so no edit since then is missed.
    """
    if not (Path(cli).parent.parent / "runtime/web/nsh.js").is_file():
        # Otherwise NSH would download that runtime itself, without this kit's pin.
        raise SystemExit("The browser preview needs the downloaded tools. Unset NSH_CLI and run my_guide.py tools.")
    def closed(number, _frame):
        raise SystemExit(128 + number)

    # Closing the terminal must stop the server too.
    for number in (signal.SIGTERM, signal.SIGHUP):
        signal.signal(number, closed)
    # Port 0: the system assigns one. NSH's own search can pick a port another preview is about to take.
    server = subprocess.Popen([cli, "dev", "App.tsx", "--target", "web", "--host", "127.0.0.1", "--port", "0"],
                              cwd=project, env=env, text=True, stdin=subprocess.DEVNULL,
                              stdout=subprocess.PIPE, stderr=subprocess.STDOUT)

    def relay():
        for line in server.stdout:
            if READY in line:
                show_url(line)
            elif "connected" not in line:
                print(line, end="", flush=True)

    reader = threading.Thread(target=relay, daemon=True)
    reader.start()
    typing = True
    try:
        while server.poll() is None:
            if typing:
                if select.select([sys.stdin], [], [], 0.3)[0]:
                    if sys.stdin.readline():
                        return
                    typing = False  # Started without a terminal. Serve until stopped.
            else:
                try:
                    server.wait(0.3)
                except subprocess.TimeoutExpired:
                    pass
            now = stamps(entry)
            if now != seen:
                seen = now
                try:
                    restage(entry, project)
                except (OSError, ValueError) as error:
                    print(f"That edit is not shown yet. {error}", flush=True)
        reader.join(5)
        raise SystemExit("The preview stopped. See the messages above.")
    except KeyboardInterrupt:
        print()
    finally:
        server.terminate()
        try:
            server.wait(10)
        except subprocess.TimeoutExpired:
            server.kill()
            server.wait()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("entry", type=Path)
    how = parser.add_mutually_exclusive_group()
    how.add_argument("--interactive", action="store_true", help="open the NSH desktop window")
    how.add_argument("--browser", action="store_true", help="open the guide in a web browser")
    args = parser.parse_args()

    entry = args.entry.expanduser()
    if entry.is_symlink() or not entry.is_file():
        parser.error("Supply a regular, trusted TSX entry.")
    if entry.suffix != ".tsx":
        parser.error("Expected a .tsx entry.")

    if (KIT / "patina-sdk").is_symlink():
        parser.error("Use a local patina-sdk directory without symlinks.")
    cli = executable()
    tsc = compiler()

    with tempfile.TemporaryDirectory(prefix="playground-") as tmp:
        root = Path(tmp)
        project = root / "preview"
        project.mkdir()

        for name in ("App.tsx", "App.test.tsx", "model.ts"):
            shutil.copyfile(HERE / name, project / name)

        for name in ("nsh.json", "tsconfig.json"):
            shutil.copyfile(KIT / "starter" / name, project / name)

        seen = stamps(entry)
        stage(entry, project / "Plugin.tsx")
        shutil.copytree(
            KIT / "patina-sdk",
            project / "patina-sdk",
            symlinks=True,
        )

        env = dict(
            os.environ,
            HOME=tmp,
            NSH_HOME=str(root / ".nsh-home"),
            XDG_CACHE_HOME=str(root / ".cache"),
            TMPDIR=tmp,
            NSH_TSC=tsc,
            NSH_CLI=cli,
            PYTHONDONTWRITEBYTECODE="1",
        )

        pin = (KIT / "sdk.pin").read_text().strip()
        run("SDK pin", [sys.executable, "-B", KIT / "module_digest.py", "digest",
                        "patina-sdk", "--expect=" + pin], project, env)
        run("check", [cli, "check", "App.tsx", "--tsc", tsc], project, env)
        run("test", [cli, "test", "App.test.tsx"], project, env)

        if args.browser:
            browser(cli, entry.absolute(), project, env, seen)
        elif args.interactive:
            subprocess.run(
                [cli, "dev", "App.tsx"],
                cwd=project,
                env=env,
                check=True,
            )


if __name__ == "__main__":
    try:
        main()
    except subprocess.CalledProcessError as error:
        raise SystemExit(error.returncode)
    except (OSError, ValueError, subprocess.TimeoutExpired) as error:
        raise SystemExit(f"Preview failed. {error}")
