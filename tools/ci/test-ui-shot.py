#!/usr/bin/env python3
"""Checks the parts of tools/ui-shot.py that need no display: sizes, the
hidden session's files, and reading back what a run reports."""

import argparse
import importlib.util
from pathlib import Path
import shlex
import struct
import tempfile
import unittest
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
        script = shot.runner_script(jobs, Path("/run/status"))
        self.assertTrue(script.startswith("#!/bin/sh\n"))
        self.assertIn(shlex.join(jobs[0][0]) + " > /logs/0.log 2>&1", script)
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


if __name__ == "__main__":
    unittest.main()
