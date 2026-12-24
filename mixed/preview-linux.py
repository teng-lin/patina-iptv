#!/usr/bin/env python3
"""Launch the embedded desktop pilot with a disposable profile and private session bus."""
import argparse
import os
from pathlib import Path
import runpy
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
BINARY = ROOT / "target/mixed-desktop-screens/patina"

# The bus has no service activation directories. Wait for our temporary
# Secret Service before the library starts opening its database.
START = """
set -eu
head -c 32 /dev/urandom | base64 | gnome-keyring-daemon --foreground --unlock --components=secrets &
broker=$!
trap 'kill "$broker" 2>/dev/null || true' EXIT
gdbus wait --session --timeout 10 org.freedesktop.secrets
"$1"
"""


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--app", type=Path, default=BINARY, help="another desktop build to launch")
    binary = parser.parse_args().app.absolute()
    if not binary.is_file():
        raise SystemExit(f"No app at {binary}. Build with ./mixed/build-desktop.sh first")
    if "PATINA_MPV_LIB" in os.environ:
        os.environ["IPTV_RS_MPV_LIB_DIR"] = os.environ["PATINA_MPV_LIB"]
    shots = runpy.run_path(str(ROOT / "tools/ui-shot.py"))
    runtime = shots["player_runtime"]()
    bus = runpy.run_path(str(ROOT / "tools/ci/isolated-credentials.py"))
    with tempfile.TemporaryDirectory(prefix="patina-preview-") as directory:
        home = Path(directory).resolve()
        config = home / "bus.conf"
        config.write_text(bus["BUS_CONFIG"])
        private = home / "run"
        private.mkdir(mode=0o700)
        env = {k: v for k, v in os.environ.items()
               if not k.startswith(("DBUS_", "GNOME_KEYRING_")) and k not in shots["LOADER"]}
        # Resolve the compositor socket before switching runtime directories.
        if env.get("WAYLAND_DISPLAY") and env.get("XDG_RUNTIME_DIR"):
            env["WAYLAND_DISPLAY"] = str(Path(env["XDG_RUNTIME_DIR"]) / env["WAYLAND_DISPLAY"])
        env.setdefault("XAUTHORITY", str(Path.home() / ".Xauthority"))
        env.update(HOME=str(home), XDG_RUNTIME_DIR=str(private), XDG_CONFIG_HOME=str(home / "config"),
                   XDG_DATA_HOME=str(home / "data"), XDG_CACHE_HOME=str(home / "cache"),
                   XDG_STATE_HOME=str(home / "state"), LD_LIBRARY_PATH=str(runtime),
                   GIO_USE_VFS="local")
        print("Temporary Patina profile. Use synthetic playlists only. Closing removes changes.", flush=True)
        return subprocess.run(
            ["dbus-run-session", f"--config-file={config}", "--", "bash", "-c", START,
             "patina-preview", str(binary)], env=env, cwd=home
        ).returncode


if __name__ == "__main__":
    raise SystemExit(main())
