#!/usr/bin/env python3
"""Checks the parts of tools/ui-shot.py that need no display: sizes, the
hidden session's files, and reading back what a run reports."""

import argparse
import importlib.util
import os
from pathlib import Path
import shlex
import struct
import sys
import tempfile
import time
import unittest
from unittest import mock
import zlib

spec = importlib.util.spec_from_file_location("ui_shot", Path(__file__).resolve().parents[1] / "ui-shot.py")
shot = importlib.util.module_from_spec(spec)
spec.loader.exec_module(shot)


def png(width, height):
    """The smallest PNG file with that header."""
    header = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    chunk = b"IHDR" + header
    return b"\x89PNG\r\n\x1a\n" + struct.pack(">I", len(header)) + chunk + struct.pack(">I", zlib.crc32(chunk))


class Sizes(unittest.TestCase):
    def test_a_size_is_width_by_height(self):
        self.assertEqual(shot.parse_size("1920x1080"), (1920, 1080))
        self.assertEqual(shot.parse_size("360X792"), (360, 792))

    def test_a_malformed_size_is_refused(self):
        for text in ("1920", "x1080", "1920x", "0x720", "wide x tall", "-5x5"):
            with self.assertRaises(argparse.ArgumentTypeError, msg=text):
                shot.parse_size(text)

    def test_a_picture_is_named_for_its_state_and_size(self):
        self.assertEqual(shot.picture("out", "vod-loaded", (1280, 720)), Path("out/vod-loaded@1280x720.png"))

    def test_a_png_reports_its_size_and_anything_else_reports_none(self):
        with tempfile.TemporaryDirectory() as directory:
            good, bad = Path(directory, "good.png"), Path(directory, "bad.png")
            good.write_bytes(png(1920, 1080))
            bad.write_bytes(b"not a picture, only text that is long enough")
            self.assertEqual(shot.png_size(good), (1920, 1080))
            self.assertIsNone(shot.png_size(bad))


class Session(unittest.TestCase):
    def test_the_session_has_one_output_of_the_wanted_size_and_floats_the_preview(self):
        config = shot.sway_config((1920, 1080), Path("/tmp/a run/run.sh"))
        self.assertIn("output HEADLESS-1 mode 1920x1080 position 0 0 scale 1", config)
        self.assertIn(f'for_window [app_id="{shot.APP_ID}"] floating enable', config)
        self.assertIn("exec '/tmp/a run/run.sh'", config)

    def test_the_runner_quotes_arguments_records_each_job_and_ends_the_session(self):
        jobs = [(["/bin/preview", "state one", "--shot", "/out/a b.png"], Path("/logs/0.log")), (["/bin/preview", "two"], Path("/logs/1.log"))]
        script = shot.runner_script(jobs, Path("/run/status"), {"LD_LIBRARY_PATH": "/pinned player/lib", "HOME": "/tmp/home"}, 40)
        self.assertTrue(script.startswith("#!/bin/sh\n"))
        # The pinned player's path is set inside the session: sway may drop it.
        self.assertIn("export LD_LIBRARY_PATH='/pinned player/lib'\n", script)
        self.assertLess(script.index("export LD_LIBRARY_PATH"), script.index("/bin/preview"))
        # Each job has its own time limit.
        self.assertIn("timeout -k 3 40 " + shlex.join(jobs[0][0]) + " > /logs/0.log 2>&1", script)
        self.assertIn('echo "1 $? ', script)
        self.assertTrue(script.rstrip().endswith("swaymsg exit"))
        # Every job runs before the session ends.
        self.assertLess(script.index("/logs/1.log"), script.index("swaymsg exit"))

    def test_status_lines_give_each_finished_job_its_code_and_time(self):
        done = shot.read_status("0 0 1510\n1 1 15020\nnoise here\n2 0\n")
        self.assertEqual(done, {0: (0, 1510), 1: (1, 15020)})

    def test_the_preview_gets_a_private_home_fixed_fonts_and_the_pinned_player(self):
        with tempfile.TemporaryDirectory() as home:
            env = shot.app_environment(Path(home), Path("/runtime/lib"))
            self.assertEqual(env["HOME"], home)
            self.assertEqual(env["XDG_CONFIG_HOME"], f"{home}/.config")
            self.assertEqual(env["LD_LIBRARY_PATH"].split(":")[0], "/runtime/lib")
            settings = Path(home, ".config/gtk-4.0/settings.ini").read_text()
            self.assertIn("gtk-xft-hintstyle=hintslight", settings)


class Isolation(unittest.TestCase):
    def test_the_session_is_cut_off_from_this_desktop(self):
        desktop = {name: "here" for name in shot.DESKTOP}
        session = shot.session_environment({**desktop, "HOME": "/tmp/home", "GDK_BACKEND": "x11"}, Path("/tmp/work"))
        for name in shot.DESKTOP:
            self.assertNotIn(name, session)
        self.assertEqual(session["HOME"], "/tmp/home")
        self.assertEqual(session["XDG_RUNTIME_DIR"], "/tmp/work/runtime")
        self.assertEqual(session["GDK_BACKEND"], "wayland")
        self.assertEqual(session["WLR_BACKENDS"], "headless")
        self.assertIn("xwayland disable", shot.sway_config((1280, 720), Path("/tmp/run.sh")))

    def test_the_runner_sets_the_players_path_even_when_the_developer_already_exports_it(self):
        current = {"LD_LIBRARY_PATH": "/pinned/lib", "HOME": "/home/me", "LANG": "C"}
        session = {"LD_LIBRARY_PATH": "/pinned/lib", "HOME": "/tmp/home", "LANG": "C"}
        self.assertEqual(shot.session_exports(session, current), {"LD_LIBRARY_PATH": "/pinned/lib", "HOME": "/tmp/home"})

    @unittest.skipUnless(sys.platform == "linux", "reads /proc")
    def test_a_sessions_processes_are_found_by_its_marker_and_ended(self):
        # Its own marker: another run of this test must not match these.
        work = f"/tmp/ui-shot-test-{os.getpid()}-{time.monotonic_ns()}"
        child = shot.subprocess.Popen(["sleep", "30"], env={"UI_SHOT_SESSION": work})
        other = shot.subprocess.Popen(["sleep", "30"], env={"UI_SHOT_SESSION": work + "-other"})
        # A reader of a session file is not part of the session.
        reader = shot.subprocess.Popen([sys.executable, "-c", "import time; time.sleep(30)", f"{work}/sway.conf"], env={})
        try:
            deadline = time.monotonic() + 5
            # A child shows its own environment only once it has started.
            while shot.session_processes(work) != [child.pid] and time.monotonic() < deadline:
                time.sleep(0.02)
            self.assertEqual(shot.session_processes(work), [child.pid])
            shot.end_session(work)
            self.assertIsNotNone(child.wait(timeout=5))
            # Another session's process and the reader are left alone.
            self.assertIsNone(other.poll())
            self.assertIsNone(reader.poll())
        finally:
            for process in (child, other, reader):
                process.kill()
                process.wait()

    def test_sway_is_known_by_the_sessions_config_and_nothing_else_is(self):
        work = "/tmp/ui-shot-test-sway"

        def process(arguments):
            opened = mock.mock_open(read_data=b"\0".join(arguments) + b"\0")
            def choose(path, mode="r"):
                if path.endswith("/environ"):
                    raise PermissionError(path)
                return opened(path, mode)
            return mock.patch("builtins.open", side_effect=choose)

        with process([b"sway", b"-c", b"/tmp/ui-shot-test-sway/sway.conf"]):
            self.assertTrue(shot.in_session(1, work))
        with process([b"/usr/bin/sway", b"-c", b"/tmp/ui-shot-test-sway/sway.conf"]):
            self.assertTrue(shot.in_session(1, work))
        with process([b"sway", b"-c", b"/home/me/.config/sway/config"]):
            self.assertFalse(shot.in_session(1, work))
        with process([b"tail", b"-f", b"/tmp/ui-shot-test-sway/job-0.log"]):
            self.assertFalse(shot.in_session(1, work))
        with process([b"vim", b"/tmp/ui-shot-test-sway/sway.conf"]):
            self.assertFalse(shot.in_session(1, work))

    def test_the_session_bus_starts_no_installed_service(self):
        config = shot.BUS_CONFIG.format(runtime="/tmp/work/runtime")
        self.assertIn("<listen>unix:dir=/tmp/work/runtime</listen>", config)
        self.assertNotIn("servicedir", config)

    def test_the_ids_matched_here_are_the_previews_own(self):
        examples = Path(__file__).resolve().parents[2] / "crates/iptv-app/examples"
        self.assertIn(f'"{shot.APP_ID}"', (examples / "page_state.rs").read_text())
        self.assertIn(f'"{shot.APP_PREVIEW_ID}"', (examples / "guide_window_preview.rs").read_text())

    def test_drive_refuses_to_run_outside_the_hidden_session(self):
        session = {**shot.session_environment({}, Path("/tmp/work")), "WAYLAND_DISPLAY": "wayland-1"}
        self.assertTrue(shot.inside_session({**session, "SWAYSOCK": "/tmp/work/runtime/sway.sock"}))
        # This desktop's own sway, or a stray runtime directory, is not it.
        self.assertFalse(shot.inside_session({"SWAYSOCK": "/run/user/1000/sway.sock", "XDG_RUNTIME_DIR": "/run/user/1000", "WAYLAND_DISPLAY": "wayland-1"}))
        self.assertFalse(shot.inside_session({**session, "SWAYSOCK": "/tmp/work/runtime/sway.sock", "XDG_RUNTIME_DIR": "/run/user/1000"}))
        # Nor is the session's marker beside this desktop's sockets.
        self.assertFalse(shot.inside_session({**session, "SWAYSOCK": "/run/user/1000/sway.sock"}))
        self.assertFalse(shot.inside_session({**session, "SWAYSOCK": "/tmp/work/runtime/sway.sock", "WAYLAND_DISPLAY": "/run/user/1000/wayland-1"}))
        with mock.patch.dict(os.environ, {"XDG_RUNTIME_DIR": "/run/user/1000"}, clear=True), mock.patch.object(shot.subprocess, "run") as run, mock.patch.object(shot.subprocess, "Popen") as popen:
            self.assertEqual(shot.drive("/bin/preview", [], {"": "/out/a.png"}), 2)
        run.assert_not_called()
        popen.assert_not_called()

    def test_only_the_runtime_of_the_committed_pin_is_the_pinned_player(self):
        with tempfile.TemporaryDirectory() as directory:
            lib, pin = Path(directory, "lib"), Path(directory, "pin.json")
            lib.mkdir()
            (lib / "libmpv.so.2").write_bytes(b"player")
            manifest = {"tag": "current", "library_sha256": shot.hashlib.sha256(b"player").hexdigest()}
            pin.write_text(shot.json.dumps(manifest))
            with mock.patch.dict(os.environ, {"IPTV_RS_MPV_LIB_DIR": str(lib)}):
                # A system library directory has no manifest beside it.
                with self.assertRaises(SystemExit):
                    shot.player_runtime(pin)
                # The runtime of an older pin, left in target/ by a checkout.
                Path(directory, "runtime.json").write_text(shot.json.dumps({**manifest, "tag": "older"}))
                with self.assertRaises(SystemExit):
                    shot.player_runtime(pin)
                Path(directory, "runtime.json").write_text(shot.json.dumps(manifest))
                self.assertEqual(shot.player_runtime(pin), lib.resolve())
                # Another library under the current manifest.
                (lib / "libmpv.so.2").write_bytes(b"another")
                with self.assertRaises(SystemExit):
                    shot.player_runtime(pin)


class Publishing(unittest.TestCase):
    def test_a_checked_picture_moves_in_and_a_failed_one_removes_the_old(self):
        with tempfile.TemporaryDirectory() as directory:
            staged, final = Path(directory, "staged.png"), Path(directory, "final.png")
            final.write_bytes(png(1, 1))
            staged.write_bytes(png(1280, 720))
            self.assertEqual(shot.publish(staged, final, (1280, 720)), (1280, 720))
            self.assertEqual(shot.png_size(final), (1280, 720))
            self.assertFalse(staged.exists())
            # Nothing written this time: the older picture must not look current.
            self.assertIsNone(shot.publish(staged, final, (1280, 720)))
            self.assertFalse(final.exists())
            # The wrong size is not published either.
            staged.write_bytes(png(640, 360))
            self.assertEqual(shot.publish(staged, final, (1280, 720)), (640, 360))
            self.assertFalse(final.exists())

    def test_a_label_used_twice_is_refused(self):
        with self.assertRaises(SystemExit):
            shot.app_pictures("out", "demo", (1280, 720), [("shot", "step"), ("key", "Down"), ("shot", "step")])


class Driving(unittest.TestCase):
    def drive(self, steps, alive, window):
        """Runs `drive` on a fake app: `alive` and `window` answer each liveness check in turn."""
        app = mock.Mock()
        app.poll.side_effect = lambda: None if next(alive) else 3
        app.returncode = 3
        commands = []
        session = {**shot.session_environment({}, Path("/tmp/work")), "SWAYSOCK": "/tmp/work/runtime/sway.sock", "WAYLAND_DISPLAY": "wayland-1"}
        with (
            mock.patch.dict(os.environ, session, clear=True),
            mock.patch.object(shot.subprocess, "run", side_effect=lambda command, **_: commands.append(command[0])),
            mock.patch.object(shot.subprocess, "Popen", return_value=app),
            mock.patch.object(shot, "window_open", side_effect=lambda _: next(window)),
            mock.patch.object(shot.time, "sleep"),
        ):
            code = shot.drive("/bin/preview", steps, {"": "/out/last.png", "a": "/out/a.png"})
        return code, commands

    def test_keys_and_pictures_follow_the_script(self):
        forever = iter(lambda: True, None)
        code, commands = self.drive([("key", "Return"), ("shot", "a"), ("wait", 2.0), ("key", "Down")], forever, forever)
        self.assertEqual(code, 0)
        self.assertEqual(commands, ["/bin/preview", "wtype", "grim", "wtype", "grim"])

    def test_an_app_that_ended_is_not_pictured(self):
        # Alive while its window opens and for the first key, then gone.
        alive = iter([True, False, False, False])
        code, commands = self.drive([("key", "Return"), ("shot", "a")], alive, iter(lambda: True, None))
        self.assertEqual(code, 1)
        self.assertNotIn("grim", commands)

    def test_a_picture_taken_as_the_app_ended_is_not_kept(self):
        with tempfile.TemporaryDirectory() as directory:
            last = Path(directory, "last.png")
            app = mock.Mock()
            # Alive at the look before the picture, gone at the look after it.
            app.poll.side_effect = [None, 3, 3, 3]
            app.returncode = 3
            session = {**shot.session_environment({}, Path("/tmp/work")), "SWAYSOCK": "/tmp/work/runtime/sway.sock", "WAYLAND_DISPLAY": "wayland-1"}
            with (
                mock.patch.dict(os.environ, session, clear=True),
                mock.patch.object(shot.subprocess, "run", side_effect=lambda command, **_: last.write_bytes(b"png") if command[0] == "grim" else None),
                mock.patch.object(shot.subprocess, "Popen", return_value=app),
                mock.patch.object(shot, "window_open", return_value=True),
                mock.patch.object(shot.time, "sleep"),
            ):
                self.assertEqual(shot.drive("/bin/preview", [], {"": str(last)}), 1)
            self.assertFalse(last.exists())

    def test_a_closed_window_is_not_pictured(self):
        window = iter([True, False])
        code, commands = self.drive([], iter(lambda: True, None), window)
        self.assertEqual(code, 1)
        self.assertNotIn("grim", commands)


class Watching(unittest.TestCase):
    def test_an_edit_to_an_older_file_is_seen(self):
        with tempfile.TemporaryDirectory() as directory:
            old, new = Path(directory, "old.rs"), Path(directory, "new.rs")
            old.write_text("a")
            new.write_text("b")
            os.utime(old, ns=(1_000_000_000, 1_000_000_000))
            os.utime(new, ns=(9_000_000_000, 9_000_000_000))
            before = shot.fingerprint([directory])
            self.assertEqual(before, shot.fingerprint([directory]))
            os.utime(old, ns=(2_000_000_000, 2_000_000_000))
            self.assertNotEqual(before, shot.fingerprint([directory]))


class AppScript(unittest.TestCase):
    def test_a_step_is_a_key_a_wait_or_a_named_picture(self):
        self.assertEqual(shot.parse_step("Return"), ("key", "Return"))
        self.assertEqual(shot.parse_step("m"), ("key", "m"))
        self.assertEqual(shot.parse_step("wait:2.5"), ("wait", 2.5))
        self.assertEqual(shot.parse_step("shot:bar-open"), ("shot", "bar-open"))

    def test_a_malformed_step_is_refused(self):
        for text in ("", "wait:", "wait:soon", "wait:-1", "wait:999", "shot:", "shot:a/b", "Ctrl+F", "-k", "press:Return"):
            with self.assertRaises(argparse.ArgumentTypeError, msg=text):
                shot.parse_step(text)

    def test_the_session_gets_time_for_every_wait_and_key(self):
        short = shot.script_seconds([])
        steps = [("key", "Return"), ("wait", 30.0), ("shot", "a")]
        self.assertGreaterEqual(shot.script_seconds(steps), short + 30 + shot.KEY_SECONDS)

    def test_each_named_picture_and_the_last_one_get_a_file(self):
        steps = [("key", "Return"), ("shot", "open"), ("key", "Down")]
        pictures = shot.app_pictures("out", "play-bar", (1280, 720), steps)
        self.assertEqual(pictures, {"": Path("out/app-play-bar@1280x720.png"), "open": Path("out/app-play-bar-open@1280x720.png")})

    def test_the_whole_app_fills_the_hidden_output(self):
        config = shot.sway_config((1920, 1080), Path("/tmp/run.sh"))
        self.assertIn(f'for_window [app_id="{shot.APP_PREVIEW_ID}"] fullscreen enable', config)


if __name__ == "__main__":
    unittest.main()
