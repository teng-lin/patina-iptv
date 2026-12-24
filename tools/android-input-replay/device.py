"""One owned emulator: adb, input injection, and evidence of what the app did."""
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import time

PKG = "com.hantekllc.iptvrs.validation"
HERE = Path(__file__).resolve().parent
SDK = Path(os.environ.get("ANDROID_HOME", Path.home() / "Android/Sdk"))
DEX = "/data/local/tmp/w336-replay.dex"
# Fixture time (tools/make-iptv-fixtures.py --now) plus one minute: every
# scenario starts here, so the programs on air are the same in every run.
CLOCK = 1798210800 + 60
KEY_LINE = re.compile(r"iptv key=(\S+) phase=(\w+) ctx=(\w+) action=(.*?) n=(\d+) handler_us=(\d+) mode=(\w+) panels=(.*)$")


class Failure(Exception):
    pass


class Device:
    def __init__(self, serial, avd, server_log, owned="w336"):
        # Never a physical device: an emulator serial whose AVD name is ours.
        if not re.fullmatch(r"emulator-\d+", serial) or not avd.startswith(owned):
            raise SystemExit(f"refusing: needs an emulator serial and a {owned}* AVD name")
        self.serial, self.server_log = serial, Path(server_log)
        actual = self.adb("emu", "avd", "name").splitlines()[0].strip()
        if actual != avd:
            raise SystemExit(f"refusing: {serial} is {actual}, not {avd}")
        self.server_at, self.agent = 0, None
        self.stream, self.log_at = None, 0
        self.stream_path = Path(tempfile.mkdtemp(prefix="w336-log-")) / "nsh.log"
        self.tv = self.sh("pm has-feature android.software.leanback || true") == "true"

    def adb(self, *args, timeout=60, raw=False, stdin=None):
        done = subprocess.run(["adb", "-s", self.serial, *args], capture_output=True, timeout=timeout, input=stdin)
        if done.returncode:
            raise Failure(f"adb {args[:3]}: {done.stderr.decode(errors='replace').strip() or done.stdout.decode(errors='replace')[:300]}")
        return done.stdout if raw else done.stdout.decode(errors="replace").replace("\r", "").strip()

    def sh(self, command, **kw):
        return self.adb("shell", command, **kw)

    def app(self, command, **kw):
        return self.sh(f"run-as {PKG} sh -c '{command}'", **kw)

    # -- set-up -----------------------------------------------------------
    def push_dex(self, scratch):
        scratch = Path(scratch)
        scratch.mkdir(parents=True, exist_ok=True)
        subprocess.run(["javac", "--release", "11", "-cp", str(SDK / "platforms/android-36/android.jar"), "-d", str(scratch), str(HERE / "Replay.java")], check=True, capture_output=True)
        d8 = sorted((SDK / "build-tools").glob("*/d8"))[-1]
        subprocess.run([str(d8), "--lib", str(SDK / "platforms/android-36/android.jar"), "--output", str(scratch), str(scratch / "Replay.class")], check=True, capture_output=True)
        self.adb("push", str(scratch / "classes.dex"), DEX)

    def prepare(self):
        self.sh("settings put global auto_time 0; cmd alarm set-timezone Etc/UTC; "
                "settings put secure immersive_mode_confirmations confirmed; "
                "settings put global window_animation_scale 1; settings put system accelerometer_rotation 0; "
                "settings put system screen_off_timeout 1800000; svc power stayon true; "
                "input keyevent KEYCODE_WAKEUP; wm dismiss-keyguard || true")

        # The store updates the TV launcher, whose promotions then open over the app.
        self.sh("pm disable-user --user 0 com.android.vending || true")
        self.sh("settings put global hide_error_dialogs 1")  # a slow launcher on a busy host must not cover the app

    def set_clock(self):
        self.sh(f"cmd alarm set-time {CLOCK * 1000}")

    def launch(self):
        category = "LEANBACK_LAUNCHER" if self.tv else "LAUNCHER"
        name = self.sh(f"cmd package resolve-activity --brief -a android.intent.action.MAIN -c android.intent.category.{category} -p {PKG}").splitlines()[-1]
        self.sh(f"am start -W -n {name} -a android.intent.action.MAIN -c android.intent.category.{category}", timeout=90)

    def stop(self):
        self.sh(f"am force-stop {PKG}")

    # -- evidence ---------------------------------------------------------
    def log(self):
        """The app's lines since clear_log, from one logcat kept open."""
        with open(self.stream_path, "rb") as f:
            f.seek(self.log_at)
            text = f.read().decode(errors="replace")
        return [line.rstrip("\r") for line in text[:text.rfind("\n") + 1].split("\n")[:-1]]

    def clear_log(self):
        if self.stream is None:
            self.sh("logcat -b main -b system -c")
            out = open(self.stream_path, "wb")
            self.stream = subprocess.Popen(["adb", "-s", self.serial, "logcat", "-v", "epoch", "-s", "nsh:I"], stdout=out, stderr=subprocess.DEVNULL)
        self.sh("logcat -b crash -c")
        self.log_at = os.path.getsize(self.stream_path)
        self.server_at = self.server_log.stat().st_size

    def close(self):
        for process in (self.agent, self.stream):
            if process:
                process.kill()

    def wait_log(self, pattern, limit=60, after=0):
        end = time.monotonic() + limit
        while time.monotonic() < end:
            for line in self.log()[after:]:
                if re.search(pattern, line):
                    return line
            time.sleep(0.3)
        raise Failure(f"no log line /{pattern}/ within {limit} s")

    def key_lines(self):
        out = []
        for line in self.log():
            if m := KEY_LINE.search(line):
                out.append(dict(key=m[1], phase=m[2], ctx=m[3], action=m[4], n=int(m[5]), us=int(m[6]), mode=m[7], panels=m[8]))
        return out

    def opened(self):
        """Channels the server was asked for (?c=N, one per playlist entry), first request per run of one channel."""
        text = self.server_log.read_bytes()[self.server_at:].decode(errors="replace")
        seen = []
        for m in re.finditer(r'"GET /(?:(archive)/)?ch\d+/index\.m3u8\?(\S+)', text):
            query = m[2]
            c = re.search(r"c=(\d+)", query)
            name = f"ch{c[1]}" if c else "archive?" + query if m[1] else "?" + query
            if not seen or seen[-1] != name:
                seen.append(name)
        return seen

    def app_opens(self):
        return [m[0] for line in self.log() if (m := re.search(r"iptv player \d+ open: session \d+, token \d+", line))]

    def ask(self, line):
        """One command to the on-device agent, one answer."""
        if self.agent is None:
            # Android serves one such agent: an interrupted run may have left its own.
            left = [line.split()[0] for line in self.sh("ps -A -o PID,ARGS").splitlines() if line.endswith("/system/bin Replay")]
            if left:
                self.sh("kill -9 " + " ".join(left))
            self.agent = subprocess.Popen(["adb", "-s", self.serial, "shell", "-T", f"CLASSPATH={DEX} exec app_process /system/bin Replay"],
                                          stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
            if self.agent.stdout.readline().strip() != b"ready":
                raise Failure("the on-device agent did not start")
        self.agent.stdin.write(line.encode() + b"\n")
        self.agent.stdin.flush()
        answer = self.agent.stdout.readline().decode().strip()
        if not answer or answer.startswith("error"):
            raise Failure(f"agent: {line[:60]}: {answer or 'gone'}")
        return answer

    def nodes(self):
        return json.loads(self.ask("dump"))

    def highlight(self):
        """Where the focus highlight (default theme) is drawn, or []."""
        return json.loads(self.ask("highlight 200 221 236"))

    def inject(self, command):
        self.ask(command)

    def screenshot(self, path):
        Path(path).write_bytes(self.adb("exec-out", "screencap", "-p", raw=True))
