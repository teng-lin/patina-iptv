#!/usr/bin/env python3
"""The input replay's comparer accepts equal runs and rejects a changed focus or an unintended tune."""
import contextlib
import copy
import importlib.util
import io
import json
from pathlib import Path
import tempfile
import unittest
from unittest import mock

SOURCE = Path(__file__).resolve().parents[1] / "android-input-replay" / "compare.py"
spec = importlib.util.spec_from_file_location("input_replay_compare", SOURCE)
compare = importlib.util.module_from_spec(spec)
spec.loader.exec_module(compare)


def step(name, label, **changes):
    focus = [dict(id="guide-program", label=label, hint="", b=[0, 0, 90, 90])]
    return dict(dict(step=name, settled=True, keys=[], tuned=[], app_opens=0, tunes=False, surfaces=[], guide_rows=["One", "Two"],
                     list_rows=[], guide_top=100, programs=[], focus=focus, highlight=[0, 0, 90, 90]), **changes)


BASE = dict(name="rows", crash="", steps=[step("Down", "Two"), step("OK", "Two", tuned=["ch2"], app_opens=1, tunes=True)])


class CompareTest(unittest.TestCase):
    def run_compare(self, change=lambda run: None, *options):
        run = copy.deepcopy(BASE)
        change(run)
        with tempfile.TemporaryDirectory() as folder:
            for name, value in (("base", BASE), ("run", run)):
                (Path(folder) / name).mkdir()
                (Path(folder) / name / "rows.json").write_text(json.dumps(value))
            out = io.StringIO()
            with mock.patch("sys.argv", ["compare.py", f"{folder}/base", f"{folder}/run", *options]), contextlib.redirect_stdout(out):
                return compare.main(), out.getvalue()

    def test_equal_runs_pass(self):
        self.assertEqual(self.run_compare()[0], 0)

    def test_changed_focus_fails(self):
        code, text = self.run_compare(lambda run: run["steps"][0]["focus"][0].update(label="One"))
        self.assertEqual(code, 1)
        self.assertIn("rows / Down: focus", text)

    def test_unintended_tune_fails(self):
        code, text = self.run_compare(lambda run: run["steps"][0].update(tuned=["ch2"], app_opens=1))
        self.assertEqual(code, 1)
        self.assertIn("unintended tune", text)

    def test_missing_tune_fails(self):
        code, text = self.run_compare(lambda run: run["steps"][1].update(tuned=[], app_opens=0))
        self.assertEqual(code, 1)
        self.assertIn("0 player opens, expected 1", text)

    def test_moved_highlight_fails_unless_geometry_is_ignored(self):
        def move(run):
            run["steps"][0]["highlight"] = [0, 80, 90, 170]
        self.assertEqual(self.run_compare(move)[0], 1)
        self.assertEqual(self.run_compare(move, "--no-geometry")[0], 0)


if __name__ == "__main__":
    unittest.main()
