#!/usr/bin/env python3
"""Checks the parts of tools/ui-shot.py that need no display: sizes, the
hidden session's files, and reading back what a run reports."""

import argparse
import importlib.util
import json
import os
from pathlib import Path
import shlex
import signal
import struct
import sys
import tempfile
import threading
import time
import unittest
from unittest import mock
import zlib

spec = importlib.util.spec_from_file_location("ui_shot", Path(__file__).resolve().parents[1] / "ui-shot.py")
shot = importlib.util.module_from_spec(spec)
spec.loader.exec_module(shot)


def png(width, height, rows=None):
    """A black picture of that size, or one that holds only `rows` rows."""

    def chunk(kind, body):
        return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body))

    pixels = bytes((1 + width * 4) * (height if rows is None else rows))
    image = chunk(b"IDAT", zlib.compress(pixels)) if pixels else b""
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)) + image + chunk(b"IEND", b"")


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

    def test_nothing_of_the_developers_is_left_for_the_preview_to_write_to_or_load(self):
        mine = {"LD_PRELOAD": "/usr/lib/libmpv.so.2", "LD_AUDIT": "/x.so", "XDG_STATE_HOME": "/home/me/.local/state", "TMPDIR": "/home/me/tmp"}
        with tempfile.TemporaryDirectory() as home, mock.patch.dict(os.environ, mine):
            env = shot.app_environment(Path(home), Path("/runtime/lib"))
            self.assertNotIn("LD_PRELOAD", env)
            self.assertNotIn("LD_AUDIT", env)
            for name in ("XDG_STATE_HOME", "TMPDIR", "XDG_CACHE_HOME", "XDG_DATA_HOME"):
                self.assertTrue(env[name].startswith(home + "/"), name)
            self.assertTrue(Path(env["TMPDIR"]).is_dir())

    def test_a_job_killed_for_running_on_is_said_to_be_still_running(self):
        self.assertEqual(shot.failure(None, 40), "did not finish")
        self.assertEqual(shot.failure(124, 40), "still running after 40 s")
        self.assertEqual(shot.failure(137, 40), "still running after 40 s")
        self.assertEqual(shot.failure(3, 40), "exit 3")

    def test_a_missing_tool_is_named(self):
        with mock.patch.object(shot.shutil, "which", side_effect=lambda tool: None if tool == "grim" else "/usr/bin/" + tool):
            shot.require("sway", "dbus-run-session")
            with self.assertRaisesRegex(SystemExit, "grim"):
                shot.require(*shot.NEEDS)

    def test_a_request_to_end_waits_for_cleanup(self):
        seen = []
        before = signal.signal(signal.SIGTERM, lambda *_: seen.append("asked"))
        try:
            with shot.undisturbed():
                os.kill(os.getpid(), signal.SIGTERM)
                seen.append("cleaned")
            self.assertEqual(seen, ["cleaned", "asked"])
        finally:
            signal.signal(signal.SIGTERM, before)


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
        # Someone else's check of the session's config is not the session.
        with process([b"sway", b"--validate", b"-c", b"/tmp/ui-shot-test-sway/sway.conf"]):
            self.assertFalse(shot.in_session(1, work))
        with process([b"sway", b"-c", b"/tmp/ui-shot-test-sway/sway.conf", b"--validate"]):
            self.assertFalse(shot.in_session(1, work))

    def test_the_session_bus_starts_no_installed_service(self):
        config = shot.BUS_CONFIG.format(runtime="/tmp/work/runtime")
        self.assertIn("<listen>unix:dir=/tmp/work/runtime</listen>", config)
        self.assertNotIn("servicedir", config)

    def test_the_sessions_files_have_a_path_its_configurations_can_hold(self):
        for name in ("A&B", "a run", "long" * 20):
            with tempfile.TemporaryDirectory() as directory:
                parent = Path(directory, name)
                parent.mkdir()
                with mock.patch.object(shot.tempfile, "tempdir", str(parent)):
                    work = shot.session_directory()
                work.rmdir()
                self.assertEqual(work.parent, Path("/tmp"), name)
                self.assertEqual(os.listdir(parent), [], name)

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
    def test_a_failed_run_removes_the_older_picture_but_not_another_runs(self):
        with tempfile.TemporaryDirectory() as directory:
            final, other = Path(directory, "final.png"), Path(directory, "other.png")
            final.write_bytes(png(1, 1))
            before = shot.identity(final)
            other.write_bytes(png(2, 2))
            os.replace(other, final)
            shot.discard(final, before)
            self.assertEqual(shot.png_size(final), (2, 2))
            shot.discard(final, shot.identity(final))
            self.assertFalse(final.exists())
            # Nothing there when the run began: what is there now is another's.
            final.write_bytes(png(3, 3))
            shot.discard(final, None)
            self.assertTrue(final.exists())

    def test_a_picture_cut_short_is_not_one(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory, "cut.png")
            path.write_bytes(png(1280, 720)[:-5])
            self.assertIsNone(shot.png_size(path))

    def test_a_picture_without_all_of_its_image_is_not_one(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory, "empty.png")
            for rows in (0, 719):
                path.write_bytes(png(1280, 720, rows=rows))
                self.assertIsNone(shot.png_size(path), rows)
            # No bits in a pixel: rows of filter bytes alone would add up.
            header = struct.pack(">IIBBBBB", 2, 2, 0, 6, 0, 0, 0)
            image = zlib.compress(bytes(2))
            chunks = b"".join(struct.pack(">I", len(body)) + kind + body + bytes(4) for kind, body in ((b"IHDR", header), (b"IDAT", image)))
            path.write_bytes(png(2, 2)[:8] + chunks + png(2, 2)[-12:])
            self.assertIsNone(shot.png_size(path))

    @unittest.skipUnless(sys.platform == "linux", "the tool runs on Linux")
    def test_an_interrupted_build_takes_its_children_with_it(self):
        with tempfile.TemporaryDirectory(prefix="a run ") as directory:
            note = Path(directory, "child")
            # The child ignores the polite request, and outlives its parent.
            script = """(trap '' TERM; echo $BASHPID > "$1.new"; mv "$1.new" "$1"; while :; do sleep 0.1; done) & wait"""
            before = signal.signal(signal.SIGALRM, lambda *_: (_ for _ in ()).throw(KeyboardInterrupt()))

            def interrupt():
                deadline = time.monotonic() + 10
                while not note.exists() and time.monotonic() < deadline:
                    time.sleep(0.02)
                os.kill(os.getpid(), signal.SIGALRM)

            waiter = threading.Thread(target=interrupt)
            waiter.start()
            try:
                with self.assertRaises(KeyboardInterrupt):
                    shot.run_group(["bash", "-c", script, "bash", str(note)])
            finally:
                waiter.join()
                signal.signal(signal.SIGALRM, before)
            child = Path("/proc", note.read_text().strip(), "stat")

            def ended():
                try:
                    return child.read_text().rsplit(") ", 1)[1][0] == "Z"
                except OSError:
                    # Gone, perhaps between opening the file and reading it.
                    return True

            deadline = time.monotonic() + 5
            while not ended() and time.monotonic() < deadline:
                time.sleep(0.02)
            self.assertTrue(ended())

    def test_a_group_already_waited_for_is_not_signalled(self):
        process = mock.Mock(returncode=0, pid=12345)
        process.communicate.side_effect = KeyboardInterrupt
        with mock.patch.object(shot.subprocess, "Popen", return_value=process), mock.patch.object(shot.os, "killpg") as killpg:
            with self.assertRaises(KeyboardInterrupt):
                shot.run_group(["cargo"])
        killpg.assert_not_called()

    def test_a_label_used_twice_is_refused(self):
        with self.assertRaises(SystemExit):
            shot.app_pictures("out", "demo", (1280, 720), [("shot", "step"), ("key", "Down"), ("shot", "step")])


SESSION = {
    **shot.session_environment({}, Path("/tmp/work")),
    "SWAYSOCK": "/tmp/work/runtime/sway.sock",
    "WAYLAND_DISPLAY": "wayland-1",
    "PATINA_PREVIEW_PORT": "4321",
}


class Driving(unittest.TestCase):
    def drive(self, steps, alive, window, seeded="seeded http://127.0.0.1:4321\n", on_run=None):
        """Runs `drive` on a fake app: `alive` and `window` answer each liveness check in turn."""
        app = mock.Mock()
        app.poll.side_effect = lambda: None if next(alive) else 3
        app.returncode = 3
        commands = []

        def run(command, **_):
            commands.append(command)
            if on_run:
                on_run(command)
            return mock.Mock(stdout=seeded)

        with (
            mock.patch.dict(os.environ, SESSION, clear=True),
            mock.patch.object(shot.subprocess, "run", side_effect=run),
            mock.patch.object(shot.subprocess, "Popen", return_value=app) as started,
            mock.patch.object(shot, "window_open", side_effect=lambda _: next(window)),
            mock.patch.object(shot.time, "sleep"),
        ):
            code = shot.drive("/bin/preview", steps, {"": "/out/last.png", "a": "/out/a.png"})
        return code, commands, started

    def test_keys_and_pictures_follow_the_script(self):
        forever = iter(lambda: True, None)
        code, commands, started = self.drive([("key", "Return"), ("shot", "a"), ("wait", 2.0), ("key", "Down")], forever, forever)
        self.assertEqual(code, 0)

        def key(name):
            return ["wtype", "-s", "250", "-k", name, "-s", "100"]

        # Each key by name and each picture to its own file, in the script's order.
        self.assertEqual(commands, [["/bin/preview", "seed"], key("Return"), ["grim", "/out/a.png"], key("Down"), ["grim", "/out/last.png"]])
        started.assert_called_once_with(["/bin/preview"])

    def test_a_preview_built_before_it_could_be_told_its_port_is_not_started(self):
        forever = iter(lambda: True, None)
        for seeded in ("", "seeded http://127.0.0.1:18091\n"):
            code, commands, started = self.drive([("key", "Return")], forever, forever, seeded=seeded)
            self.assertEqual(code, 1)
            self.assertEqual(commands, [["/bin/preview", "seed"]])
            started.assert_not_called()

    def test_an_app_that_ended_is_not_pictured(self):
        # Alive while its window opens and for the first key, then gone.
        alive = iter([True, False, False, False])
        code, commands, _ = self.drive([("key", "Return"), ("shot", "a")], alive, iter(lambda: True, None))
        self.assertEqual(code, 1)
        self.assertNotIn("grim", [command[0] for command in commands])

    def test_a_picture_taken_as_the_app_ended_is_not_kept(self):
        with tempfile.TemporaryDirectory() as directory:
            last = Path(directory, "last.png")
            app = mock.Mock()
            # Alive at the look before the picture, gone at the look after it.
            app.poll.side_effect = [None, 3, 3, 3]
            app.returncode = 3

            def run(command, **_):
                if command[0] == "grim":
                    last.write_bytes(b"png")
                return mock.Mock(stdout="seeded http://127.0.0.1:4321\n")

            with (
                mock.patch.dict(os.environ, SESSION, clear=True),
                mock.patch.object(shot.subprocess, "run", side_effect=run),
                mock.patch.object(shot.subprocess, "Popen", return_value=app),
                mock.patch.object(shot, "window_open", return_value=True),
                mock.patch.object(shot.time, "sleep"),
            ):
                self.assertEqual(shot.drive("/bin/preview", [], {"": str(last)}), 1)
            self.assertFalse(last.exists())

    def test_a_closed_window_is_not_pictured(self):
        window = iter([True, False])
        code, commands, _ = self.drive([], iter(lambda: True, None), window)
        self.assertEqual(code, 1)
        self.assertNotIn("grim", [command[0] for command in commands])


class Results(unittest.TestCase):
    """What `render` and `app` make of a session's result, with the session stood in for."""

    SIZE = (1280, 720)

    def render(self, out, states, sizes, codes, write=SIZE):
        """Renders with a session whose job `index` ends with `codes[index]` after writing a picture of size `write`."""
        ran = []

        def session(jobs, output, env, seconds=shot.JOB_SECONDS):
            ran.extend(jobs)
            for job in jobs:
                if write:
                    Path(job[-1]).write_bytes(png(*write))
            return {index: (code, 500) for index, code in enumerate(codes) if code is not None}, ["ui shot: note"] * len(jobs)

        with mock.patch.object(shot, "hidden_run", side_effect=session), mock.patch("sys.stdout"), mock.patch("sys.stderr"):
            failed = shot.render("/bin/preview", states, sizes, out, Path("/runtime/lib"))
        return failed, ran

    def test_a_rendered_picture_is_moved_in_and_nothing_else_is_left(self):
        with tempfile.TemporaryDirectory() as out:
            failed, ran = self.render(out, ["a", "b"], [self.SIZE], [0, 0])
            self.assertEqual(failed, 0)
            self.assertEqual(len(ran), 2)
            self.assertEqual(sorted(os.listdir(out)), ["a@1280x720.png", "b@1280x720.png"])

    def test_a_state_or_size_given_twice_is_rendered_once(self):
        with tempfile.TemporaryDirectory() as out:
            failed, ran = self.render(out, ["a", "a"], [self.SIZE, self.SIZE], [0])
            self.assertEqual(failed, 0)
            self.assertEqual(len(ran), 1)
            self.assertEqual(os.listdir(out), ["a@1280x720.png"])

    def test_a_job_that_failed_leaves_no_picture_old_or_new(self):
        for code in (1, 124, 137, None):
            with tempfile.TemporaryDirectory() as out:
                Path(out, "a@1280x720.png").write_bytes(png(*self.SIZE))
                # It wrote a picture and then failed: the picture is not a result.
                failed, _ = self.render(out, ["a", "b"], [self.SIZE], [code, 0])
                self.assertEqual(failed, 1, code)
                self.assertEqual(os.listdir(out), ["b@1280x720.png"], code)

    def test_a_picture_of_another_size_or_none_at_all_fails(self):
        for write in ((640, 360), None):
            with tempfile.TemporaryDirectory() as out:
                Path(out, "a@1280x720.png").write_bytes(png(*self.SIZE))
                failed, _ = self.render(out, ["a"], [self.SIZE], [0], write=write)
                self.assertEqual(failed, 1)
                self.assertEqual(os.listdir(out), [])

    def app(self, out, steps, code, written=("", "bar")):
        def session(jobs, output, env, seconds):
            # A server of this run's own, and no search of the network.
            self.assertTrue(env["PATINA_PREVIEW_PORT"].isdigit())
            self.assertEqual(env["PATINA_PREVIEW_NO_CAST"], "1")
            plan = json.loads(jobs[0][-1])
            for label in written:
                Path(plan["pictures"][label]).write_bytes(png(*self.SIZE))
            return ({0: (code, 900)} if code is not None else {}), ["the app ended"]

        args = argparse.Namespace(name="demo", steps=steps, size=self.SIZE, out=out, streams=Path(out, "no-streams"))
        with (
            mock.patch.object(shot, "hidden_run", side_effect=session),
            mock.patch.object(shot, "require"),
            mock.patch("sys.stdout"),
            mock.patch("sys.stderr"),
        ):
            return shot.run_app("/bin/preview", args, Path("/runtime/lib"))

    STEPS = [("key", "Return"), ("shot", "bar"), ("key", "Down")]

    def test_a_script_that_ran_to_its_end_saves_every_picture(self):
        with tempfile.TemporaryDirectory() as out:
            self.assertEqual(self.app(out, self.STEPS, 0), 0)
            self.assertEqual(sorted(os.listdir(out)), ["app-demo.bar@1280x720.png", "app-demo@1280x720.png"])

    def test_a_script_that_did_not_reach_its_end_keeps_no_picture(self):
        for code in (1, 124, 137, None):
            with tempfile.TemporaryDirectory() as out:
                Path(out, "app-demo@1280x720.png").write_bytes(png(*self.SIZE))
                # Both pictures were written before it failed or ran out of time.
                self.assertEqual(self.app(out, self.STEPS, code), 1, code)
                self.assertEqual(os.listdir(out), [], code)

    def test_a_script_that_ended_well_without_a_picture_fails(self):
        with tempfile.TemporaryDirectory() as out:
            self.assertEqual(self.app(out, self.STEPS, 0, written=("bar",)), 1)
            self.assertEqual(os.listdir(out), [])
            # The one that is missing may also come after one that is there.
            self.assertEqual(self.app(out, self.STEPS, 0, written=("",)), 1)
            self.assertEqual(os.listdir(out), [])

    def test_pictures_that_cannot_all_be_moved_in_are_not_saved(self):
        with tempfile.TemporaryDirectory() as out:
            Path(out, "app-demo@1280x720.png").write_bytes(png(*self.SIZE))
            # In the way of the second picture, after the first has moved.
            Path(out, "app-demo.bar@1280x720.png").mkdir()
            self.assertEqual(self.app(out, self.STEPS, 0), 1)
            self.assertEqual(os.listdir(out), ["app-demo.bar@1280x720.png"])

    def test_a_rendered_picture_that_cannot_be_moved_in_fails_alone(self):
        with tempfile.TemporaryDirectory() as out:
            Path(out, "a@1280x720.png").mkdir()
            self.assertEqual(self.render(out, ["a", "b"], [self.SIZE], [0, 0])[0], 1)
            self.assertTrue(Path(out, "b@1280x720.png").is_file())


class CommandLine(unittest.TestCase):
    def main(self, argv, **stand_ins):
        """Runs `main` with the build, the session and the tools stood in for."""
        handlers = {wanted: signal.getsignal(wanted) for wanted in (signal.SIGTERM, signal.SIGHUP)}
        patches = {
            "player_runtime": mock.Mock(return_value=Path("/runtime/lib")),
            "prepare_ui_bundle": mock.Mock(return_value=Path("/bundles/mixed-screens/bundle.js")),
            "build": mock.Mock(return_value=Path("/bin/preview")),
            "state_names": mock.Mock(return_value=["a", "b"]),
            "render": mock.Mock(return_value=0),
            "run_app": mock.Mock(return_value=0),
            "require": mock.Mock(),
            **stand_ins,
        }
        try:
            with mock.patch.multiple(shot, **patches), mock.patch.object(shot.sys, "platform", "linux"), mock.patch("sys.stderr"), mock.patch("sys.stdout"):
                return shot.main(argv), patches
        finally:
            for wanted, handler in handlers.items():
                signal.signal(wanted, handler)

    def test_options_may_stand_between_states(self):
        code, used = self.main(["render", "a", "--size", "1920x1080", "b", "--no-build"])
        self.assertEqual(code, 0)
        used["build"].assert_called_once_with(True, Path("/runtime/lib"))
        self.assertEqual(used["render"].call_args.args[1:3], (["a", "b"], [(1920, 1080)]))

    def test_options_may_stand_between_steps(self):
        code, used = self.main(["app", "demo", "Return", "--size", "1920x1080", "shot:bar", "Down"])
        self.assertEqual(code, 0)
        args = used["run_app"].call_args.args[1]
        self.assertEqual(args.steps, [("key", "Return"), ("shot", "bar"), ("key", "Down")])
        self.assertEqual(args.size, (1920, 1080))

    def test_a_failed_render_or_script_exits_with_one(self):
        self.assertEqual(self.main(["render", "a"], render=mock.Mock(return_value=2))[0], 1)
        self.assertEqual(self.main(["app", "demo"], run_app=mock.Mock(return_value=1))[0], 1)

    def test_what_cannot_work_is_refused_before_the_build(self):
        missing = mock.Mock(side_effect=SystemExit("ui-shot needs sway"))
        for argv in (["app", ""], ["app", "a/b"], ["app", "demo", "shot:x", "Down", "shot:x"], ["render", "nowhere"]):
            build = mock.Mock(return_value=Path("/bin/preview"))
            with self.assertRaises(SystemExit, msg=argv):
                self.main(argv, build=build)
            if argv[0] == "app":
                build.assert_not_called()
        for argv in (["render"], ["watch", "a"], ["app", "demo"]):
            build = mock.Mock()
            with self.assertRaises(SystemExit, msg=argv):
                self.main(argv, build=build, require=missing)
            build.assert_not_called()
        # The names alone need no display.
        self.assertEqual(self.main(["list"], require=missing)[0], 0)

    def test_a_closed_terminal_ends_the_run_as_a_request_to_end_does(self):
        handlers = {wanted: signal.getsignal(wanted) for wanted in (signal.SIGTERM, signal.SIGHUP)}
        try:
            with mock.patch.multiple(shot, player_runtime=mock.Mock(), build=mock.Mock(return_value=Path("/bin/preview")), state_names=mock.Mock(return_value=[])), mock.patch.object(shot.sys, "platform", "linux"), mock.patch("sys.stdout"):
                shot.main(["list"])
            for wanted in (signal.SIGTERM, signal.SIGHUP):
                with self.assertRaises(SystemExit) as ended:
                    signal.getsignal(wanted)(wanted, None)
                self.assertEqual(ended.exception.code, 128 + wanted)
        finally:
            for wanted, handler in handlers.items():
                signal.signal(wanted, handler)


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

    def test_what_the_build_embeds_is_watched_and_an_editors_leftovers_are_not(self):
        with tempfile.TemporaryDirectory() as directory:
            before = shot.fingerprint([directory])
            Path(directory, "view.rs.swp").write_text("x")
            Path(directory, "view.rs~").write_text("x")
            self.assertEqual(before, shot.fingerprint([directory]))
            for name in ("Roboto.woff2", "001_init.sql", "messages.json", "splash.svg", "tiers.tsv", "Settings.tsx"):
                Path(directory, name).write_text("x")
                after = shot.fingerprint([directory])
                self.assertNotEqual(before, after, name)
                before = after

    def test_every_watched_folder_is_in_the_checkout(self):
        for name in shot.WATCH_ROOTS:
            self.assertTrue((shot.ROOT / name).is_dir(), name)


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
        # At least what `drive` spends before the first step.
        self.assertGreaterEqual(short, shot.WINDOW_SECONDS + shot.LOAD_SECONDS)
        # A key costs its two pauses in wtype and the one after it.
        self.assertGreaterEqual(shot.script_seconds([("key", "Return")]) - short, 0.35 + shot.KEY_SECONDS)
        self.assertEqual(shot.script_seconds([("wait", 30.0)]) - short, 30)
        # A picture takes time too.
        self.assertGreater(shot.script_seconds([("shot", "a")]), short)

    def test_each_named_picture_and_the_last_one_get_a_file(self):
        steps = [("key", "Return"), ("shot", "open"), ("key", "Down")]
        pictures = shot.app_pictures("out", "play-bar", (1280, 720), steps)
        self.assertEqual(pictures, {"": Path("out/app-play-bar@1280x720.png"), "open": Path("out/app-play-bar.open@1280x720.png")})
        # Another script's last picture is not this one's named picture.
        self.assertNotIn(shot.app_pictures("out", "play-bar-open", (1280, 720), [])[""], pictures.values())

    def test_the_whole_app_fills_the_hidden_output(self):
        config = shot.sway_config((1920, 1080), Path("/tmp/run.sh"))
        self.assertIn(f'for_window [app_id="{shot.APP_PREVIEW_ID}"] fullscreen enable', config)


class TsxPreviewRenderer(unittest.TestCase):
    @staticmethod
    def _screens_bundle_js():
        from mixed.desktop_artifact import REQUIRED_SCREENS_RENDERERS

        screens_props = ", ".join(f'{prop}: () => "{marker}"' for prop, marker in REQUIRED_SCREENS_RENDERERS)
        return f'const id = "tsx-root-mixed-screens-v1"; const root = {{{screens_props}}};'

    def main(self, argv, **stand_ins):
        return CommandLine().main(argv, **stand_ins)

    def test_settings_render_including_all_requires_screens(self):
        states = ["vod-loaded", "settings-general"]
        for argv in (["render"], ["render", *states], ["render", "settings-general"]):
            code, used = self.main(argv + ["--no-build"], state_names=mock.Mock(return_value=states))
            self.assertEqual(code, 0)
            used["prepare_ui_bundle"].assert_called_once_with("mixed-screens", None, True)
            used["build"].assert_called_once_with(True, Path("/runtime/lib"), features="test-support,mixed-screens")
            self.assertEqual(used["render"].call_args.kwargs["ui_bundle"], used["prepare_ui_bundle"].return_value)
        _, used = self.main(["render", "vod-loaded"], state_names=mock.Mock(return_value=states))
        used["prepare_ui_bundle"].assert_not_called()
        render = mock.Mock()
        with self.assertRaisesRegex(SystemExit, "missing bundle"):
            self.main(["render"], state_names=mock.Mock(return_value=states), render=render,
                      prepare_ui_bundle=mock.Mock(side_effect=SystemExit("missing bundle")))
        render.assert_not_called()

    def test_watch_uses_one_bundle_for_the_window_and_shot_and_keeps_them_on_build_failure(self):
        state = "settings-font-size"
        bundle = Path("/fake path/screens.js")
        prepare = mock.Mock(side_effect=[bundle, SystemExit("invalid screens")])
        with (
            mock.patch.object(shot, "fingerprint", side_effect=[1, 2, 2, KeyboardInterrupt]),
            mock.patch.object(shot.time, "sleep"),
            mock.patch.object(shot.subprocess, "Popen") as window,
            mock.patch.object(shot, "stop") as stop,
        ):
            code, used = self.main(["watch", state, "--window"], state_names=mock.Mock(return_value=[state]),
                                   prepare_ui_bundle=prepare)
        self.assertEqual(code, 0)
        self.assertEqual(prepare.call_count, 2)
        window.assert_called_once()
        stop.assert_called_once_with(window.return_value)
        self.assertIn("--require-tsx", window.call_args.args[0])
        self.assertIn(f"{shot.UI_BUNDLE_ENV}={bundle}", window.call_args.args[0])
        used["render"].assert_called_once()
        self.assertEqual(used["render"].call_args.kwargs["ui_bundle"], bundle)

    def test_watch_propagates_termination_during_bundle_build(self):
        state = "settings-general"
        with self.assertRaises(SystemExit) as ended:
            self.main(["watch", state], state_names=mock.Mock(return_value=[state]),
                      fingerprint=mock.Mock(side_effect=[1, KeyboardInterrupt]),
                      prepare_ui_bundle=mock.Mock(side_effect=SystemExit(143)))
        self.assertEqual(ended.exception.code, 143)

    def test_settings_jobs_alone_get_the_selected_bundle(self):
        bundle = Path("/fake path/screens.js")
        with tempfile.TemporaryDirectory() as out, mock.patch.dict(os.environ, {shot.UI_BUNDLE_ENV: "stale"}), \
             mock.patch.object(shot, "hidden_run", return_value=({}, ["", ""])) as run, mock.patch("sys.stderr"):
            shot.render("preview", ["vod-loaded", "settings-general"], [(800, 600)], out, "/lib", ui_bundle=bundle)
            jobs, _, env = run.call_args.args
            self.assertNotIn(shot.UI_BUNDLE_ENV, env)
            self.assertEqual(jobs[0][:2], ["preview", "vod-loaded"])
            self.assertNotIn("--require-tsx", jobs[0])
            self.assertIn("--require-tsx", jobs[1])
            self.assertIn(f"{shot.UI_BUNDLE_ENV}={bundle}", jobs[1])

    def test_previous_always_restores_pinned_platform_bundle_even_with_no_build(self):
        from tools import preview_bundle

        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            target = root / "cache/bundle.js"
            target.parent.mkdir()
            target.write_text("stale")
            helper = root / "tools/ci/verified_ui.py"
            helper.parent.mkdir(parents=True)
            helper.write_text(
                "import sys, pathlib\n"
                "assert sys.argv[1:3] == ['restore', 'windows']\n"
                "with pathlib.Path(sys.argv[3]).open('x') as output:\n"
                f"    output.write({self._screens_bundle_js()!r})\n"
            )

            def restore():
                return preview_bundle.prepare_ui_bundle("previous-tsx", None, True, target=target,
                                                        tool_name="preview", platform_name="windows", root=root)

            self.assertEqual(restore().read_text(), self._screens_bundle_js())
            helper.write_text("raise SystemExit(1)")
            with self.assertRaises(SystemExit):
                restore()
            helper.write_text("import pathlib, sys\npathlib.Path(sys.argv[3]).write_text('bad')")
            with self.assertRaises(SystemExit):
                restore()

    def test_app_defaults_to_mixed_screens_renderer_and_passes_features_and_bundle(self):
        bundle = Path("/bundles/mixed-screens/bundle.js")
        code, used = self.main(["app", "demo"], prepare_ui_bundle=mock.Mock(return_value=bundle))
        self.assertEqual(code, 0)
        used["prepare_ui_bundle"].assert_called_once_with("mixed-screens", None, False)
        used["build"].assert_called_once_with(False, Path("/runtime/lib"), shot.APP_EXAMPLE, features="test-support,mixed-screens")
        self.assertEqual(used["run_app"].call_args.kwargs["ui_bundle"], bundle)

    def test_app_supports_mixed_screens_and_previous_renderers_and_rejects_retired_tsx(self):
        screens_bundle = Path("/bundles/mixed-screens/bundle.js")
        code, used = self.main(
            ["app", "demo", "--renderer", "mixed-screens", "--ui-bundle", str(screens_bundle)],
            prepare_ui_bundle=mock.Mock(return_value=screens_bundle),
        )
        self.assertEqual(code, 0)
        used["prepare_ui_bundle"].assert_called_once_with("mixed-screens", str(screens_bundle), False)
        used["build"].assert_called_once_with(False, Path("/runtime/lib"), shot.APP_EXAMPLE, features="test-support,mixed-screens")
        self.assertEqual(used["run_app"].call_args.kwargs["ui_bundle"], screens_bundle)

        code, used = self.main(
            ["app", "demo", "--renderer", "previous-tsx"],
            prepare_ui_bundle=mock.Mock(return_value=screens_bundle),
        )
        self.assertEqual(code, 0)
        used["prepare_ui_bundle"].assert_called_once_with("previous-tsx", None, False)
        used["build"].assert_called_once_with(False, Path("/runtime/lib"), shot.APP_EXAMPLE, features="test-support,mixed-screens")
        self.assertEqual(used["run_app"].call_args.kwargs["ui_bundle"], screens_bundle)

        with self.assertRaises(SystemExit):
            self.main(["app", "demo", "--renderer", "rust"])
        with self.assertRaises(SystemExit):
            self.main(["app", "demo", "--renderer", "tsx"])
        with self.assertRaisesRegex(SystemExit, "unsupported renderer"):
            shot.prepare_ui_bundle("tsx", None, False)

    def test_app_rejects_ui_bundle_with_previous_tsx_renderer_before_build(self):
        build = mock.Mock()
        require = mock.Mock()
        with self.assertRaisesRegex(SystemExit, "--ui-bundle"):
            self.main(["app", "demo", "--renderer", "previous-tsx", "--ui-bundle", "/tmp/bundle.js"], build=build, require=require)
        build.assert_not_called()
        require.assert_not_called()

    def test_run_app_sets_or_clears_ui_bundle_env(self):
        seen_envs = []

        def session(jobs, output, env, seconds):
            seen_envs.append(dict(env))
            plan = json.loads(jobs[0][-1])
            Path(plan["pictures"][""]).write_bytes(png(1280, 720))
            return {0: (0, 500)}, [""]

        with tempfile.TemporaryDirectory() as out:
            args = argparse.Namespace(name="demo", steps=[], size=(1280, 720), out=out, streams=Path(out, "no-streams"))
            with (
                mock.patch.dict(os.environ, {shot.UI_BUNDLE_ENV: "/stale/bundle.js"}),
                mock.patch.object(shot, "hidden_run", side_effect=session),
                mock.patch.object(shot, "require"),
                mock.patch("sys.stdout"),
                mock.patch("sys.stderr"),
            ):
                self.assertEqual(shot.run_app("/bin/preview", args, Path("/runtime/lib"), ui_bundle=Path("/good/bundle.js")), 0)
                self.assertEqual(shot.run_app("/bin/preview", args, Path("/runtime/lib"), ui_bundle=None), 0)
        self.assertEqual(seen_envs[0][shot.UI_BUNDLE_ENV], "/good/bundle.js")
        self.assertNotIn(shot.UI_BUNDLE_ENV, seen_envs[1])

    def test_validate_ui_bundle_accepts_screens_and_rejects_settings_only_or_invalid(self):
        from tools import preview_bundle

        screens_js = self._screens_bundle_js()
        incomplete_screens_js = 'const id = "tsx-root-mixed-screens-v1";'

        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            settings_only = root / "settings.js"
            settings_only.write_text('const id = "tsx-root-mixed-ui-v1";', encoding="utf-8")
            screens = root / "screens.js"
            screens.write_text(screens_js, encoding="utf-8")
            incomplete = root / "incomplete.js"
            incomplete.write_text(incomplete_screens_js, encoding="utf-8")
            both = root / "both.js"
            both.write_text(f'{screens_js} const a = "tsx-root-mixed-ui-v1";', encoding="utf-8")
            empty = root / "empty.js"
            empty.write_text("   \n", encoding="utf-8")
            wrong_ext = root / "bundle.txt"
            wrong_ext.write_text(screens_js, encoding="utf-8")

            preview_bundle.validate_ui_bundle(screens, "mixed-screens")

            for bad_path in (
                settings_only,
                incomplete,
                both,
                empty,
                wrong_ext,
                root / "missing.js",
            ):
                with self.assertRaises(SystemExit, msg=bad_path):
                    preview_bundle.validate_ui_bundle(bad_path, "mixed-screens")

    def test_prepare_ui_bundle_compiles_with_nsh_or_fails_closed(self):
        from tools import preview_bundle

        screens_js = self._screens_bundle_js()
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            commands = []

            def fake_run_group(command, cwd=None):
                commands.append(command)
                if command[1] == "build":
                    out_dir = Path(command[command.index("-o") + 1])
                    (out_dir / "bundle.js").write_text(screens_js, encoding="utf-8")
                return 0, ""

            with (
                mock.patch.object(shot, "ROOT", root),
                mock.patch.object(preview_bundle, "nsh_cli", return_value="/fake/nsh"),
                mock.patch.object(shot, "run_group", side_effect=fake_run_group),
            ):
                built = shot.prepare_ui_bundle("mixed-screens", None, False)
                self.assertEqual(built, root / "target/ui-shots/.bundles/mixed-screens/bundle.js")
                self.assertTrue(built.is_file())
                self.assertEqual([cmd[1] for cmd in commands], ["check", "build"])
                self.assertEqual(shot.prepare_ui_bundle("mixed-screens", None, True), built)

            with (
                mock.patch.object(shot, "ROOT", root),
                mock.patch.object(preview_bundle, "nsh_cli", return_value=None),
            ):
                with self.assertRaisesRegex(SystemExit, "nsh CLI"):
                    shot.prepare_ui_bundle("mixed-screens", None, False)
                with self.assertRaisesRegex(SystemExit, "no mixed-screens UI bundle"):
                    shot.prepare_ui_bundle("mixed-screens", None, True)

    def test_preview_guide_windows_supports_mixed_screens_and_rejects_mismatched_bundle(self):
        preview_spec = importlib.util.spec_from_file_location(
            "preview_guide_windows",
            Path(__file__).resolve().parents[1] / "preview-guide-windows.py",
        )
        preview = importlib.util.module_from_spec(preview_spec)
        preview_spec.loader.exec_module(preview)

        self.assertEqual(preview.RENDERER_CONFIG["mixed-screens"]["features"], "test-support,mixed-screens")
        self.assertEqual(preview.RENDERER_CONFIG["previous-tsx"]["features"], "test-support,mixed-screens")

        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            screens = root / "screens.js"
            screens.write_text(self._screens_bundle_js(), encoding="utf-8")
            settings_only = root / "settings.js"
            settings_only.write_text('const id = "tsx-root-mixed-ui-v1";', encoding="utf-8")
            self.assertEqual(preview.prepare_ui_bundle("mixed-screens", str(screens), True, "macos", root), screens.resolve())
            with self.assertRaises(SystemExit):
                preview.prepare_ui_bundle("rust", None, True, "macos", root)
            with self.assertRaises(SystemExit):
                preview.prepare_ui_bundle("previous-tsx", str(screens), True, "macos", root)
            with self.assertRaises(SystemExit):
                preview.prepare_ui_bundle("mixed-screens", str(settings_only), True, "macos", root)

    def test_nsh_cli_validates_pinned_rev_and_resolves_relative_spaced_paths(self):
        from tools import preview_bundle

        with tempfile.TemporaryDirectory(prefix="patina nsh ") as directory:
            tmp = Path(directory)
            repo = tmp / "repo with spaces"
            repo.mkdir()
            (repo / "nsh.rev").write_text("24aaed6cad66d4456cbaae5145694dd9c1aafae0\n", encoding="utf-8")

            caller = tmp / "caller dir"
            caller.mkdir()
            good = caller / "my nsh"
            good.write_text("#!/bin/sh\necho 'nsh 0.9.0 (24aaed6)'\n", encoding="utf-8")
            good.chmod(0o755)
            drifted = caller / "old nsh"
            drifted.write_text("#!/bin/sh\necho 'nsh 0.8.0 (deadbeef)'\n", encoding="utf-8")
            drifted.chmod(0o755)
            path_dir = tmp / "path dir"
            path_dir.mkdir()
            path_drifted = path_dir / "nsh"
            path_drifted.write_text("#!/bin/sh\necho 'nsh 0.8.0 (deadbeef)'\n", encoding="utf-8")
            path_drifted.chmod(0o755)

            cwd = os.getcwd()
            try:
                os.chdir(caller)
                with mock.patch.dict(os.environ, {"NSH_CLI": "./my nsh"}):
                    self.assertEqual(preview_bundle.nsh_cli(root=repo), str(good.resolve()))
                with mock.patch.dict(os.environ, {"NSH_CLI": str(drifted)}):
                    with self.assertRaisesRegex(SystemExit, "does not match nsh.rev"):
                        preview_bundle.nsh_cli(root=repo)
                env = {k: v for k, v in os.environ.items() if k != "NSH_CLI"}
                env["PATH"] = f"{path_dir}{os.pathsep}{env.get('PATH', '')}"
                with mock.patch.dict(os.environ, env, clear=True):
                    with self.assertRaisesRegex(SystemExit, "does not match nsh.rev"):
                        preview_bundle.nsh_cli(root=repo)
            finally:
                os.chdir(cwd)

    def test_preview_version_accepts_nightly_but_rejects_unrecognized_suffix(self):
        from tools import preview_bundle

        with tempfile.TemporaryDirectory() as directory:
            repo = Path(directory)
            (repo / "nsh.rev").write_text("24aaed6cad66d4456cbaae5145694dd9c1aafae0", encoding="utf-8")
            with mock.patch.object(preview_bundle.subprocess, "check_output") as version:
                version.return_value = "nsh 0.9.0 (24aaed6 nightly 2026-12-22)"
                self.assertEqual(preview_bundle.verify_nsh_cli("nsh", root=repo), "nsh")
                version.return_value = "nsh 0.9.0 (24aaed6 dirty)"
                with self.assertRaisesRegex(SystemExit, "does not match nsh.rev"):
                    preview_bundle.verify_nsh_cli("nsh", root=repo)

    def test_cache_directory_is_preserved_and_rejected_before_compilation(self):
        from tools import preview_bundle

        with tempfile.TemporaryDirectory() as directory:
            target = Path(directory) / "bundle.js"
            target.mkdir()
            with mock.patch.object(preview_bundle, "nsh_cli") as cli:
                with self.assertRaisesRegex(SystemExit, "expected a file"):
                    preview_bundle.prepare_ui_bundle("mixed-screens", None, False, target=target, tool_name="preview")
                cli.assert_not_called()
            self.assertTrue(target.is_dir())

    def test_failed_rebuild_discards_stale_cached_bundle_and_exits_cleanly(self):
        from tools import preview_bundle

        with tempfile.TemporaryDirectory(prefix="patina stale ") as directory:
            tmp = Path(directory)
            repo = tmp / "repo with spaces"
            repo.mkdir()
            (repo / "nsh.rev").write_text("24aaed6cad66d4456cbaae5145694dd9c1aafae0\n", encoding="utf-8")
            target = repo / "target with spaces/ui-bundles/mixed-screens/bundle.js"
            target.parent.mkdir(parents=True)
            target.write_text(self._screens_bundle_js() + "\n", encoding="utf-8")

            failing = tmp / "failing nsh"
            failing.write_text(
                "#!/bin/sh\n"
                'if [ "$1" = "--version" ]; then echo "nsh 0.9.0 (24aaed6)"; exit 0; fi\n'
                "exit 1\n",
                encoding="utf-8",
            )
            failing.chmod(0o755)

            with mock.patch.dict(os.environ, {"NSH_CLI": str(failing)}):
                with self.assertRaisesRegex(SystemExit, "failed to compile"):
                    preview_bundle.prepare_ui_bundle(
                        "mixed-screens", None, False, target=target, tool_name="preview-guide-windows", root=repo
                    )
            self.assertFalse(target.exists())
            with self.assertRaisesRegex(SystemExit, "no mixed-screens UI bundle is built yet"):
                preview_bundle.prepare_ui_bundle(
                    "mixed-screens", None, True, target=target, tool_name="preview-guide-windows", root=repo
                )

    def test_prepare_ui_bundle_with_relative_spaced_nsh_cli_compiles_into_spaced_target(self):
        from tools import preview_bundle

        screens_js = self._screens_bundle_js()
        with tempfile.TemporaryDirectory(prefix="patina compile ") as directory:
            tmp = Path(directory)
            repo = tmp / "repo with spaces"
            repo.mkdir()
            (repo / "nsh.rev").write_text("24aaed6cad66d4456cbaae5145694dd9c1aafae0\n", encoding="utf-8")

            caller = tmp / "caller dir"
            caller.mkdir()
            payload_file = caller / "screens-fixture.js"
            payload_file.write_text(screens_js + "\n", encoding="utf-8")
            cli = caller / "my nsh"
            cli.write_text(
                "#!/bin/sh\n"
                'if [ "$1" = "--version" ]; then echo "nsh 0.9.0 (24aaed6)"; exit 0; fi\n'
                'if [ "$1" = "check" ]; then exit 0; fi\n'
                'if [ "$1" = "build" ]; then\n'
                '  out=""\n'
                '  while [ $# -gt 0 ]; do\n'
                '    if [ "$1" = "-o" ]; then out="$2"; shift 2; continue; fi\n'
                "    shift\n"
                "  done\n"
                f'  cp {shlex.quote(str(payload_file))} "$out/bundle.js"\n'
                "  exit 0\n"
                "fi\n"
                "exit 1\n",
                encoding="utf-8",
            )
            cli.chmod(0o755)

            target = repo / "target with spaces/mixed-screens/bundle.js"
            cwd = os.getcwd()
            try:
                os.chdir(caller)
                with mock.patch.dict(os.environ, {"NSH_CLI": "./my nsh"}):
                    built = preview_bundle.prepare_ui_bundle(
                        "mixed-screens", None, False, target=target, tool_name="preview-guide-windows", root=repo
                    )
            finally:
                os.chdir(cwd)
            self.assertEqual(built, Path(os.path.abspath(target)))
            self.assertTrue(built.is_file())


if __name__ == "__main__":
    unittest.main()
