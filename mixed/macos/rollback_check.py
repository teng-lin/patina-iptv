#!/usr/bin/env python3
"""Install the current and previous UI from two local DMGs over one disposable profile.

Runs the packaged executables in the logged-in session. dyld loads ax_agent.m into
each process to read the AppKit accessibility tree and perform its actions, so
no pointer or keyboard event reaches the desktop and a locked screen works. The
applications folder, home, preferences and keychain are temporary. A sandbox
denies the real profile, the real keychains and every network except loopback.

Scope limit: the packages are ad hoc signed. Their code identities differ, so
the disposable keychain holds a synthetic key that both may read. This run does
not show that a Developer ID update keeps keychain access, and its report never
satisfies mixed/rollout.py.
"""
from __future__ import annotations

import argparse
import contextlib
import hashlib
import http.server
import json
import mmap
import os
from pathlib import Path
import plistlib
import re
import runpy
import secrets
import select
import shutil
import subprocess
import sys
import tempfile
import threading
import time

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT), str(ROOT / "tools/ci")]
from tools.ci import verified_ui  # noqa: E402

HOST = runpy.run_path(str(ROOT / "tools/ci/macos-release-host.py"))
MODES = ("mixed-screens", "previous-tsx")
KEY = "appearance.ui_transparency"
CHANNEL = "Synthetic Channel"
SETTINGS = {
    "format": "iptv-rs.settings", "version": 7,
    "global": {
        "appearance.accent": "amber", KEY: 65,
        "general.auto_update": False, "general.resume_last_channel": False,
        "guide.autoplay": False,
    },
    "playlists": {}, "groups": {},
}
# phase, package, stored value on opening Settings, stored value at exit
PHASES = (
    ("import", "mixed-screens", 65, 65),
    ("edit-current", "mixed-screens", 65, 70),
    ("restart-current", "mixed-screens", 70, 70),
    ("edit-previous", "previous-tsx", 70, 75),
    ("restart-previous", "previous-tsx", 75, 75),
    ("recover-current", "mixed-screens", 75, 75),
)
STARTUP = ("rust root", "settings loaded", "store opened", "splash hidden")
FATAL = ("panicked at", "storage initialization failed", "migration failed", "failed to migrate",
         "failed to deserialize", "credential broker is locked", "database key is missing")


def sha256(path):
    with path.open("rb") as source:
        return hashlib.file_digest(source, "sha256").hexdigest()


def run(*command, timeout=60, **options):
    return subprocess.run([str(c) for c in command], check=True, text=True,
                          capture_output=True, timeout=timeout, **options).stdout


def check_pair(apps, evidence):
    """Bind each package to its own bundle and reject a pair that cannot show a rollback."""
    payloads = {}
    for mode in MODES:
        HOST["verify"](apps[mode], mode, evidence[mode])
        payloads[mode] = (evidence[mode] / "bundle.js").read_bytes()
    if payloads["previous-tsx"] != verified_ui.verified_files("macos")["js"]:
        raise ValueError("The previous package does not embed the pinned bundle")
    if payloads["mixed-screens"] == payloads["previous-tsx"]:
        raise ValueError("Identical bundles cannot demonstrate a rollback")
    result = {}
    for mode, other in (MODES, MODES[::-1]):
        binary = executable(apps[mode])
        with binary.open("rb") as source, mmap.mmap(source.fileno(), 0, access=mmap.ACCESS_READ) as image:
            if image.find(payloads[other]) != -1:
                raise ValueError(f"The {mode} executable also embeds the {other} bundle")
        result[mode] = {"js_sha256": hashlib.sha256(payloads[mode]).hexdigest(),
                        "executable_sha256": sha256(binary),
                        "cdhash": cdhash(apps[mode])}
    return result


def executable(app):
    info = plistlib.loads((app / "Contents/Info.plist").read_bytes())
    return app / "Contents/MacOS" / info["CFBundleExecutable"]


def cdhash(app):
    shown = subprocess.run(["codesign", "-dvvv", str(app)], capture_output=True, text=True,
                           check=True, timeout=30).stderr
    if "Signature=adhoc" not in shown:
        raise ValueError("This check covers ad hoc signed local packages only")
    return re.search(r"^CDHash=([0-9a-f]+)$", shown, re.M).group(1)


@contextlib.contextmanager
def mounted(image, work):
    tool = ROOT / "tools/ci/verify-macos-dmg.py"
    mount = Path(tempfile.mkdtemp(prefix="mount-", dir=work))
    run(sys.executable, tool, "--attach", mount, image, timeout=400)
    try:
        yield mount / "Patina.app"
    finally:
        run(sys.executable, tool, "--detach", image, timeout=120)


def install(source, target):
    """Replace the installed bundle at one path, as dragging from a DMG does."""
    if target.exists():
        shutil.rmtree(target)
    run("ditto", source, target, timeout=120)


def sandbox_profile(real_home):
    home = json.dumps(str(real_home))
    # Rules read last to first. Loopback serves the synthetic playlist.
    return f"""(version 1)
(allow default)
(deny file-read* file-write*
  (subpath (string-append {home} "/Library/Application Support/iptv-rs"))
  (subpath (string-append {home} "/Library/Keychains"))
  (literal (string-append {home} "/Library/Preferences/com.hantekllc.iptvrs.plist")))
(deny network*)
(allow network-outbound (remote ip "localhost:*"))
(allow network-bind network-inbound (local ip "localhost:*"))
"""


def app_environment(home):
    keep = {k: v for k, v in os.environ.items() if k in ("PATH", "TMPDIR", "USER", "LOGNAME", "__CF_USER_TEXT_ENCODING")}
    # Foundation reads CFFIXED_USER_HOME. Patina and the Security framework read HOME.
    return dict(keep, HOME=str(home), CFFIXED_USER_HOME=str(home), LANG="en_US.UTF-8", RUST_LOG="info")


def keychain_state():
    return [subprocess.run(["security", *args], capture_output=True, text=True, timeout=30).stdout
            for args in (["list-keychains"], ["default-keychain"])]


def link_handler():
    script = ('ObjC.import("AppKit"); const u = $.NSWorkspace.sharedWorkspace.URLForApplicationToOpenURL('
              '$.NSURL.URLWithString("patina://check")); u.isNil() ? "none" : ObjC.unwrap(u.path)')
    return run("osascript", "-l", "JavaScript", "-e", script).strip()


def create_keychain(home, hashes):
    env = app_environment(home)
    (home / "Library/Preferences").mkdir(parents=True)
    (home / "Library/Keychains").mkdir()
    path = home / "Library/Keychains/patina-check.keychain-db"
    password = secrets.token_hex(16)

    def security(*args):
        return run("security", *args, env=env)

    security("create-keychain", "-p", password, path)
    security("list-keychains", "-d", "user", "-s", path)
    security("default-keychain", "-d", "user", "-s", path)
    security("set-keychain-settings", path)
    security("unlock-keychain", "-p", password, path)
    if json.loads(security("default-keychain").strip()) != str(path):
        raise RuntimeError("The disposable keychain is not the default. Refusing to launch.")
    security("add-generic-password", "-A", "-s", "org.iptv-rs.database", "-a", "catalog-v1",
             "-w", secrets.token_hex(32), path)
    partitions = ",".join(["apple-tool:", "apple:", *(f"cdhash:{value}" for value in hashes)])
    security("set-generic-password-partition-list", "-S", partitions, "-s", "org.iptv-rs.database",
             "-k", password, path)


@contextlib.contextmanager
def playlist_server():
    body = (f'#EXTM3U\n#EXTINF:-1 tvg-id="synthetic" group-title="Synthetic",{CHANNEL}\n'
            "http://stream.example.com/synthetic.ts\n").encode()

    class Handler(http.server.BaseHTTPRequestHandler):
        def do_GET(self):
            found = self.path == "/synthetic.m3u"
            self.send_response(200 if found else 404)
            self.send_header("Content-Length", str(len(body) if found else 0))
            self.end_headers()
            if found:
                self.wfile.write(body)

        def log_message(self, *_):
            pass

    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    try:
        yield f"http://127.0.0.1:{server.server_port}/synthetic.m3u"
    finally:
        server.shutdown()
        server.server_close()
        thread.join(5)


def wait_until(done, what, seconds=30):
    deadline = time.monotonic() + seconds
    while not done():
        if time.monotonic() > deadline:
            raise RuntimeError(f"timeout: {what}")
        time.sleep(0.1)


def check_store(data, forbidden):
    store = data / "iptv.sqlite"
    content = store.read_bytes()
    if len(content) < 4096 or content.startswith(b"SQLite format 3"):
        raise ValueError("The library store is missing or is not encrypted")
    if any(value.encode() in content for value in forbidden):
        raise ValueError("The library store exposes synthetic content")


def check_phase(phase, log, settings, expected):
    """Reject a phase that did not start fully, logged a fatal error or saved another value."""
    for marker in STARTUP:
        if f"iptv startup: {marker}" not in log:
            raise ValueError(f"{phase}: missing startup marker {marker!r}")
    for marker in FATAL:
        if marker in log.lower():
            raise ValueError(f"{phase}: unexpected error {marker!r}")
    saved = settings.get("global", {})
    if saved.get(KEY) != expected or saved.get("appearance.accent") != "amber":
        raise ValueError(f"{phase}: expected {KEY}={expected}, found {saved.get(KEY)!r}")


class Session:
    def __init__(self, driver, home, profile, target, logs):
        self.driver, self.home, self.profile, self.target, self.logs = driver, home, profile, target, logs
        self.data = home / "Library/Application Support/iptv-rs"
        self.process = None

    def settings(self):
        return json.loads((self.data / "settings.json").read_text(encoding="utf-8"))

    def request(self, **request):
        self.requests.write(json.dumps(request) + "\n")
        self.requests.flush()
        if not select.select([self.replies], [], [], 10)[0]:
            raise RuntimeError(f"the app did not answer {request}")
        reply = self.replies.readline()
        if not reply:
            raise RuntimeError(f"the app exited during {request}")
        return json.loads(reply)

    def ui(self, op, label="", role="", text=""):
        """Wait for a control by its accessible name, then act on it once."""
        prefix = label.endswith("*")
        request = {"op": op, "label": label.removesuffix("*"), "prefix": prefix, "role": role, "text": text}
        deadline = time.monotonic() + 10
        while True:
            reply = self.request(**request)
            if reply["found"]:
                if not reply.get("done", True):
                    raise RuntimeError(f"{op} refused for {label!r} {reply.get('why', '')}")
                return
            if time.monotonic() > deadline:
                tree = self.request(op="dump")["tree"]
                (self.logs / "failure-tree.txt").write_text(
                    "".join(f"{' ' * depth}{role} {names}\n" for depth, role, names in tree), encoding="utf-8")
                raise RuntimeError(f"timeout: {op} {label!r} (see failure-tree.txt)")
            time.sleep(0.05)

    @contextlib.contextmanager
    def agent(self):
        """Pipes inherited by the app. Its accessibility agent answers on them."""
        app_in, ours_out = os.pipe()
        ours_in, app_out = os.pipe()
        with open(ours_out, "w", encoding="utf-8") as self.requests, open(ours_in, encoding="utf-8") as self.replies:
            try:
                yield app_in, app_out
            finally:
                for descriptor in (app_in, app_out):
                    with contextlib.suppress(OSError):
                        os.close(descriptor)

    def phase(self, name, expected_sha, actions, final):
        binary = executable(self.target)
        if sha256(binary) != expected_sha:
            raise RuntimeError(f"{name}: unexpected installed executable")
        path = self.logs / f"{name}.log"
        started = time.monotonic()
        with path.open("w") as log, self.agent() as descriptors:
            # env sets the variable last: macOS strips DYLD_* from its own tools.
            self.process = subprocess.Popen(
                ["sandbox-exec", "-f", str(self.profile), "/usr/bin/env",
                 f"DYLD_INSERT_LIBRARIES={self.driver}", str(binary)],
                env=dict(app_environment(self.home), PATINA_CHECK_AGENT_FDS="%d,%d" % descriptors),
                pass_fds=descriptors, cwd=self.home, stdout=log, stderr=subprocess.STDOUT)
            for descriptor in descriptors:
                os.close(descriptor)
            try:
                def ready():
                    if self.process.poll() is not None:
                        raise RuntimeError(f"{name}: the app exited with {self.process.returncode}")
                    text = path.read_text(errors="replace")
                    return all(f"iptv startup: {marker}" in text for marker in STARTUP)

                wait_until(ready, f"{name} startup")
                running = run("ps", "-o", "comm=", "-p", self.process.pid).strip()
                if Path(running).resolve() != binary.resolve():
                    raise RuntimeError(f"{name}: another executable is running: {running}")
                actions(self)
                self.ui("quit")
                status = self.process.wait(timeout=20)
                if status:
                    raise RuntimeError(f"{name}: unclean exit {status}")
            finally:
                if self.process.poll() is None:
                    self.process.terminate()
                    try:
                        self.process.wait(timeout=5)
                    except subprocess.TimeoutExpired:
                        self.process.kill()
                        self.process.wait()
        check_phase(name, path.read_text(errors="replace"), self.settings(), final)
        check_store(self.data, (CHANNEL, "synthetic.m3u"))
        print(f"PASS {name} value={final} {time.monotonic() - started:.1f}s", flush=True)
        return {"phase": name, "executable_sha256": expected_sha, "stored_value": final, "exit": 0}


def import_playlist(url):
    def actions(ui):
        ui.ui("press", "Add a playlist*")
        ui.ui("press", "Playlist link")
        ui.ui("type", "http://*", "AXTextField", url)
        ui.ui("press", "Done")
        ui.ui("press", "Add playlist")
        ui.ui("wait", "1 channel in 1 group*")
        ui.ui("press", "Watch")
        ui.ui("wait", CHANNEL + "*")
    return actions


def settings_actions(phase, before, after):
    label = "Video showing through screens · {} %"

    def actions(ui):
        # The channel proves this package decrypted and read the stored library.
        ui.ui("wait", CHANNEL + "*")
        ui.ui("press", "Settings")
        ui.ui("press", "Appearance")
        ui.ui("wait", "Accent color · Amber")
        ui.ui("press", label.format(before))
        ui.ui("wait", f"◀  {before} %  ▶")
        if after == before:
            ui.ui("press", "Cancel")
            ui.ui("wait", label.format(before))
            return
        ui.ui("press", "+")
        ui.ui("wait", f"◀  {after} %  ▶")
        if ui.settings()["global"][KEY] != before:
            raise RuntimeError(f"{phase}: the draft was saved before Keep")
        ui.ui("press", "Keep")
        ui.ui("wait", label.format(after))
        wait_until(lambda: ui.settings()["global"][KEY] == after, f"{phase} saved value")
    return actions


def build_report(packages, phases, revision):
    """Record measurements. Release claims stay false: see the module's scope limit."""
    return {
        "platform": "macos",
        "kind": "unsigned-local-package-interaction",
        "renderer": "previous-tsx",
        "js_sha256": packages["previous-tsx"]["js_sha256"],
        "checker_revision": revision,
        "tested": False,
        "same_profile_restart_verified": False,
        "isolated_package_fallback_verified": False,
        "packages": packages,
        "measured_phases": phases,
        "unverified_requirements": [
            "Developer ID signature, notarization, stapling and Gatekeeper",
            "keychain access across two signed packages without a preset access list",
            "Finder installation into /Applications and Sparkle update",
            "keyboard, pointer, VoiceOver, playback and VPN behavior",
            "rollback from a published release to a published release",
        ],
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--current-dmg", type=Path, required=True)
    parser.add_argument("--current-evidence", type=Path, required=True)
    parser.add_argument("--previous-dmg", type=Path, required=True)
    parser.add_argument("--previous-evidence", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True, help="new directory for logs and report.json")
    args = parser.parse_args()
    if sys.platform != "darwin":
        parser.error("this check requires macOS")
    logs = args.output.resolve()
    logs.mkdir(parents=True)
    real_home = Path.home()
    before = keychain_state()
    with tempfile.TemporaryDirectory(prefix="patina-macos-rollback-") as temporary:
        work = Path(temporary).resolve()
        driver = work / "ax_agent.dylib"
        run("clang", "-dynamiclib", "-fobjc-arc", "-Wall", "-Werror", "-framework", "AppKit",
            "-o", driver, ROOT / "mixed/macos/ax_agent.m", timeout=120)
        handler = link_handler()
        images = {"mixed-screens": args.current_dmg.resolve(), "previous-tsx": args.previous_dmg.resolve()}
        evidence = {"mixed-screens": args.current_evidence.resolve(),
                    "previous-tsx": args.previous_evidence.resolve()}
        apps = {}
        for mode, image in images.items():
            apps[mode] = work / mode / "Patina.app"
            apps[mode].parent.mkdir()
            with mounted(image, work) as source:
                install(source, apps[mode])
        packages = check_pair(apps, evidence)
        for mode, image in images.items():
            packages[mode]["dmg_sha256"] = sha256(image)
        home = work / "home"
        create_keychain(home, [packages[mode]["cdhash"] for mode in MODES])
        if keychain_state() != before:
            raise RuntimeError("The user's keychain search list changed. Refusing to launch.")
        data = home / "Library/Application Support/iptv-rs"
        data.mkdir(parents=True, mode=0o700)
        (data / "settings.json").write_text(json.dumps(SETTINGS), encoding="utf-8")
        profile = work / "sandbox.sb"
        profile.write_text(sandbox_profile(real_home), encoding="utf-8")
        target = work / "Applications/Patina.app"
        target.parent.mkdir()
        session = Session(driver, home, profile, target, logs)
        phases, installed = [], None
        try:
            for name, mode, opening, final in PHASES:
                if installed != mode:
                    install(apps[mode], target)
                    installed = mode
                # Serve the playlist for the import only. Afterwards a refresh
                # fails, so the channel can come only from the stored library.
                with playlist_server() if name == "import" else contextlib.nullcontext() as url:
                    actions = import_playlist(url) if url else settings_actions(name, opening, final)
                    phases.append(dict(session.phase(name, packages[mode]["executable_sha256"], actions, final),
                                       package=mode))
        finally:
            register = ("/System/Library/Frameworks/CoreServices.framework/Frameworks/"
                        "LaunchServices.framework/Support/lsregister")
            for app in (target, *apps.values()):
                subprocess.run([register, "-u", str(app)], capture_output=True, timeout=60)
            subprocess.run(["security", "delete-keychain", str(home / "Library/Keychains/patina-check.keychain-db")],
                           env=app_environment(home), capture_output=True, timeout=30)
        if keychain_state() != before or link_handler() != handler:
            raise RuntimeError("The run changed the user's keychain list or link handler")
    revision = run("git", "rev-parse", "HEAD", cwd=ROOT).strip()
    (logs / "report.json").write_text(json.dumps(build_report(packages, phases, revision), indent=2) + "\n",
                                      encoding="utf-8")
    print(f"REPORT={logs / 'report.json'}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
