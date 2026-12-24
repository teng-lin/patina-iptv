"""The one-command path: pinned downloads, plain questions, live preview and packaging."""
import contextlib
from datetime import datetime, timezone
import hashlib
import io
import json
import os
from pathlib import Path
import queue
import re
import signal
import subprocess
import sys
import tarfile
import tempfile
import threading
import unittest
from unittest.mock import patch
import urllib.error
import urllib.request
import xml.etree.ElementTree as ET

import design_studio
import made_up_tv
import my_guide
import toolchain

KIT = Path(__file__).resolve().parent
ANSWERS = {"priority": "compare", "input": "keyboard", "density": "large", "accent": "mint"}
pinned = unittest.skipUnless(os.environ.get("NSH_TSC") and os.environ.get("NSH_CLI"), "requires pinned offline NSH")
browser = unittest.skipUnless((Path(os.environ.get("NSH_CLI", "")).parent.parent / "runtime/web/nsh.js").is_file(),
                              "requires the pinned browser runtime")


def sha(data):
    return hashlib.sha256(data).hexdigest()


class Folder(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory(prefix="my guide ")
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)


class Toolchain(Folder):
    """Serve small stand-in archives from disk, under pins made for them."""

    def setUp(self):
        super().setUp()
        self.cli = b"#!/bin/sh\necho 'nsh 1.0 (abcdef0)'\n"
        self.tsc = b"#!/bin/sh\n"
        self.files = {
            "nsh.tgz": self.archive("nsh.tgz", {"nsh/bin/nsh": self.cli, "nsh/runtime/linux/host": b"unused"}),
            "web.tgz": self.archive("web.tgz", {"nsh/runtime/web/nsh.js": b"web", "nsh/components/web.json": b"{}"}),
            "ts.tgz": self.archive("ts.tgz", {"package/lib/tsc": self.tsc, "package/lib/lib.d.ts": b"types"}),
        }
        self.cache = self.root / "cache"
        self.pin()

    def archive(self, name, files, kind=tarfile.REGTYPE):
        with tarfile.open(self.root / name, "w:gz") as tar:
            for path, data in files.items():
                item = tarfile.TarInfo(path)
                item.type, item.mode = kind, 0o755
                item.size = len(data) if kind == tarfile.REGTYPE else 0
                item.linkname = "/etc/hostname" if kind != tarfile.REGTYPE else ""
                tar.addfile(item, io.BytesIO(data))
        return sha((self.root / name).read_bytes())

    def pin(self):
        url, host = self.root.as_uri() + "/", toolchain.host()
        self.pins = self.root / "pins.json"
        self.pins.write_text(json.dumps({
            "nsh": {"version": "1.0", "commit": "abcdef0123", "url": url, "web": ["web.tgz", self.files["web.tgz"]],
                    "platforms": {host: ["nsh.tgz", self.files["nsh.tgz"], sha(self.cli)]}},
            "typescript": {"version": "2.0", "url": url,
                           "platforms": {host: ["ts.tgz", self.files["ts.tgz"], sha(self.tsc)]}}}))

    def install(self):
        self.log = []
        return toolchain.install(self.cache, self.pins, self.log.append)

    def refused(self, reason):
        with self.assertRaisesRegex(toolchain.Unavailable, reason):
            self.install()
        self.assertIsNone(toolchain.installed(self.cache, self.pins))
        self.assertEqual([p for p in self.cache.glob(".partial-*")], [])

    def test_installs_once_then_works_offline(self):
        cli, tsc = self.install()
        self.assertEqual((cli.read_bytes(), tsc.read_bytes()), (self.cli, self.tsc))
        self.assertFalse((cli.parent.parent / "runtime/linux").exists())
        toolchain.runs(cli, self.pins)
        for name in self.files:
            (self.root / name).unlink()
        self.assertEqual(self.install(), (cli, tsc))
        self.assertEqual(self.log, [])

    def test_changed_download_is_refused(self):
        for name in self.files:
            with self.subTest(name):
                self.cache = self.root / ("cache " + name)
                original = (self.root / name).read_bytes()
                (self.root / name).write_bytes(original + b"\0")
                self.refused("thrown away")
                (self.root / name).write_bytes(original)

    def test_archive_with_the_wrong_program_is_refused(self):
        self.files["nsh.tgz"] = self.archive("nsh.tgz", {"nsh/bin/nsh": b"other"})
        self.pin()
        self.refused("unexpected program")

    def test_links_and_escaping_names_are_refused(self):
        for files, kind in (({"nsh/runtime/web/nsh.js": b""}, tarfile.SYMTYPE),
                            ({"nsh/runtime/web/../../../../escape": b"x"}, tarfile.REGTYPE)):
            with self.subTest(files):
                self.files["web.tgz"] = self.archive("web.tgz", files, kind)
                self.pin()
                self.refused("unexpected entry")
                self.assertFalse((self.root / "escape").exists())

    def test_damaged_program_is_replaced(self):
        cli, _ = self.install()
        cli.write_bytes(b"#!/bin/sh\necho changed\n")
        self.assertIsNone(toolchain.installed(self.cache, self.pins))
        self.assertEqual(self.install()[0].read_bytes(), self.cli)

    def test_no_network_explains_itself(self):
        (self.root / "ts.tgz").unlink()
        self.refused("Check the internet connection")

    def test_program_of_another_version_is_reported(self):
        cli, _ = self.install()
        cli.write_bytes(b"#!/bin/sh\necho 'nsh 9.9 (fffffff)'\n")
        with self.assertRaisesRegex(toolchain.Unavailable, "do not run on this computer"):
            toolchain.runs(cli, self.pins)

    def test_unsupported_computer(self):
        with patch.object(toolchain, "host", return_value="win32-x64"):
            self.assertIsNone(toolchain.installed(self.cache))
            with self.assertRaisesRegex(toolchain.Unavailable, "no ready-made tools"):
                toolchain.install(self.cache)

    def test_committed_pins_follow_the_kit(self):
        data = json.loads(toolchain.PINS.read_text())
        self.assertIn(data["nsh"]["commit"], (KIT / "README.md").read_text())
        rev = KIT.parents[2] / "nsh.rev"
        if rev.is_file():
            self.assertEqual(data["nsh"]["commit"], rev.read_text().strip())
        for tool in ("nsh", "typescript"):
            self.assertTrue(data[tool]["url"].startswith("https://"))
            self.assertEqual(set(data[tool]["platforms"]),
                             {"linux-x64", "linux-arm64", "darwin-arm64", "darwin-x64"})
            for entry in data[tool]["platforms"].values():
                for value in entry[1:]:
                    self.assertRegex(value, r"^[0-9a-f]{64}$")


class Conversation(Folder):
    def talk(self, answers, *args):
        """Answer the prompts, and return the exit code and everything shown."""
        out = io.StringIO()
        with (patch("builtins.input", side_effect=[*answers, EOFError]), patch.object(my_guide, "tools"),
              contextlib.redirect_stdout(out), contextlib.redirect_stderr(out)):
            code = my_guide.main([*args])
        return code, out.getvalue()

    def test_every_question_has_the_kits_choices(self):
        self.assertEqual({key: tuple(options) for key, (_, options) in my_guide.WORDS.items()},
                         {key: choices for key, (_, choices) in design_studio.QUESTIONS.items()})
        self.assertEqual(set(my_guide.LOOKS), set(design_studio.LAYOUTS))

    def test_blank_and_wrong_answers_choose_nothing(self):
        code, shown = self.talk(["", "7", "remote", "\u00b2"], "start", str(self.root / "tv"))
        self.assertEqual(code, 0)
        self.assertEqual(shown.count("Please type a number"), 4)
        self.assertNotIn("What will you control it with", shown)
        self.assertFalse((self.root / "tv").exists())

    def test_answers_reach_the_design_and_survive_a_stop(self):
        folder = self.root / "tv"
        _, shown = self.talk(["1", "3", "2", "2", "q"], "start", str(folder))
        self.assertIn("carry on", shown)
        self.assertEqual(json.loads((folder / "design/brief.json").read_text())["answers"], ANSWERS)
        self.assertFalse((folder / "guide").exists())
        _, shown = self.talk(["q"], "start", str(folder))
        self.assertNotIn("When you open Live TV", shown)
        self.assertIn("(try this first)", shown)

    def test_other_folders_are_left_alone(self):
        (self.root / "notes.txt").write_text("mine")
        code, shown = self.talk([], "start", str(self.root))
        self.assertEqual(code, 1)
        self.assertIn("something else", shown)
        self.assertEqual([p.name for p in self.root.iterdir()], ["notes.txt"])

    def test_released_app_is_refused_before_anything_runs(self):
        (self.root / "project").mkdir()
        (self.root / "project/Plugin.tsx").write_text("")
        app = self.root / "patina"
        app.write_bytes(b"release build")
        with patch.object(my_guide.sys, "platform", "linux"), patch.object(my_guide.subprocess, "call") as call:
            code, shown = self.talk(["1"], "try", str(self.root), "--app", str(app))
            self.assertEqual(code, 1)
            self.assertIn("cannot load your own guide", shown)
            app.write_bytes(b"debug PATINA_TRUST_LOCAL_VIEW build")
            self.assertIn("Package the guide first", self.talk(["1"], "try", str(self.root), "--app", str(app))[1])
            for name, digest in (("pin", "a" * 64), ("view-2.pin", "b" * 64), ("view-10.pin", "c" * 64)):
                (self.root / name).write_text(digest + "\n")
            self.talk(["2"], "try", str(self.root), "--app", str(app))
            self.talk([], "try", str(self.root), "--app", str(app))
            call.assert_not_called()
            call.return_value = 0
            self.talk(["1"], "try", str(self.root), "--app", str(app))
        words = [str(word) for word in call.call_args.args[0]]
        self.assertIn(str(self.root / "view-10"), words)
        self.assertEqual(words[words.index("--expect-sha256") + 1], "c" * 64)
        self.assertIn("--trust-local", words)


class MadeUpTv(unittest.TestCase):
    def test_every_channel_has_something_on_now_and_next(self):
        now = datetime(2026, 1, 2, 23, 45, tzinfo=timezone.utc)
        with made_up_tv.serve(now) as (link, schedule):
            self.assertTrue(link.startswith("http://127.0.0.1:"))
            with urllib.request.urlopen(link, timeout=30) as page:
                playlist = page.read().decode()
            with urllib.request.urlopen(schedule, timeout=30) as page:
                tv = ET.fromstring(page.read())
            with self.assertRaises(urllib.error.HTTPError) as missing:
                urllib.request.urlopen(link.replace("tv.m3u", "../etc/hostname"), timeout=30)
            missing.exception.close()
        # Patina rejects a playlist that itself names a private address.
        self.assertNotIn("127.0.0.1", playlist)
        ids = re.findall('tvg-id="([^"]+)"', playlist)
        self.assertEqual(len(ids), made_up_tv.CHANNELS)
        stamp = now.strftime("%Y%m%d%H%M%S +0000")
        for channel in ids:
            shows = [p for p in tv.findall("programme") if p.get("channel") == channel]
            self.assertEqual(sum(p.get("start") <= stamp < p.get("stop") for p in shows), 1)
            self.assertTrue(any(p.get("start") > stamp for p in shows))
        with self.assertRaises(OSError):
            urllib.request.urlopen(link, timeout=5)


@pinned
class Working(Folder):
    def setUp(self):
        super().setUp()
        self.folder = self.root / "tv"
        self.folder.mkdir()
        design_studio.create(self.folder / "design", ANSWERS)

    def kit(self, *args, code=0):
        result = subprocess.run([sys.executable, "-B", *map(str, args)], text=True, capture_output=True, timeout=120)
        self.assertEqual(result.returncode, code, result.stderr + result.stdout)
        return result.stdout + result.stderr

    def test_an_edit_is_packaged_beside_the_first_version(self):
        guide = self.folder / "guide"
        self.kit(KIT / "design.py", "build", self.folder / "design", "--choose", "schedule",
                 "--id", "local.my-guide", "--output", guide)
        first = (guide / "view/Plugin.js").read_bytes()
        plugin = guide / "project/Plugin.tsx"
        good = plugin.read_text()
        self.assertIn("Next · ", good)
        with patch.object(my_guide, "tools"), contextlib.redirect_stdout(io.StringIO()):
            plugin.write_text(good.replace("Next · ", "Later · "))
            self.assertEqual(my_guide.main(["build", str(self.folder)]), 0)
            plugin.write_text("broken(")
            with contextlib.redirect_stderr(io.StringIO()) as errors:
                self.assertEqual(my_guide.main(["build", str(self.folder)]), 1)
        self.assertIn("did not work", errors.getvalue())
        self.assertEqual((guide / "view/Plugin.js").read_bytes(), first)
        code = (guide / "view-2/Plugin.js").read_bytes()
        self.assertIn("Later", code.decode())
        self.assertEqual((guide / "view-2.pin").read_text().strip(), sha(code))
        self.assertFalse((guide / "view-3").exists())
        self.assertEqual([view[0] for view in my_guide.views(guide)], [1, 2])

    def preview(self, entry):
        """Start a browser preview. Return its process and a wait for a line it prints."""
        env = {key: value for key, value in os.environ.items() if key not in ("DISPLAY", "WAYLAND_DISPLAY")}
        preview = subprocess.Popen([sys.executable, "-B", KIT / "playground/launch.py", entry, "--browser"],
                                   env=env, text=True, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                   stderr=subprocess.STDOUT)
        lines = queue.Queue()

        def read():
            for line in preview.stdout:
                lines.put(line)
            lines.put(None)

        reader = threading.Thread(target=read, daemon=True)
        reader.start()

        def stop():
            preview.terminate()
            preview.wait(30)
            reader.join(30)
            preview.stdout.close()

        self.addCleanup(stop)

        def expect(pattern):
            seen = []
            while True:
                try:
                    seen.append(lines.get(timeout=60))
                except queue.Empty:
                    self.fail(f"no {pattern!r} in {seen}")
                if seen[-1] is None:
                    self.fail(f"the preview ended before {pattern!r}: {seen}")
                if found := re.search(pattern, seen[-1]):
                    return found

        return preview, expect

    @browser
    def test_browser_preview_shows_a_saved_edit_and_closes_on_enter(self):
        entry = self.folder / "design/schedule.tsx"
        preview, expect = self.preview(entry)
        url = expect(r"Your guide is at (http://127\.0\.0\.1:\d+/)")[1]
        with urllib.request.urlopen(url, timeout=30) as page:
            self.assertIn(b"nsh", page.read())
        # NSH prints the reason when a restaged edit cannot be compiled.
        good = entry.read_text()
        entry.write_text(good + "\nconst broken = ;\n")
        expect("PARSE_ERROR|building App.tsx failed")
        entry.write_text(good + "\n// saved\n")
        expect("built App.tsx")
        preview.stdin.write("\n")
        preview.stdin.close()
        self.assertEqual(preview.wait(30), 0)
        with self.assertRaises(OSError):
            urllib.request.urlopen(url, timeout=5)

    @browser
    def test_closing_the_terminal_stops_the_server(self):
        preview, expect = self.preview(self.folder / "design/schedule.tsx")
        url = expect(r"Your guide is at (http://\S+)")[1]
        preview.send_signal(signal.SIGHUP)
        self.assertEqual(preview.wait(30), 128 + signal.SIGHUP)
        with self.assertRaises(OSError):
            urllib.request.urlopen(url, timeout=5)


class Preview(Folder):
    def test_a_cli_without_the_pinned_browser_runtime_is_refused(self):
        sys.path.insert(0, str(KIT / "playground"))
        self.addCleanup(sys.path.remove, str(KIT / "playground"))
        import launch
        cli = self.root / "bin/nsh"
        with patch.object(launch.subprocess, "Popen") as started, self.assertRaisesRegex(SystemExit, "my_guide.py tools"):
            launch.browser(str(cli), self.root / "Plugin.tsx", self.root, {}, [])
        started.assert_not_called()


if __name__ == "__main__":
    unittest.main()
