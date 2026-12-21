#!/usr/bin/env python3
"""Synchronous fixtures for the opt-in topology study."""

from collections import Counter
from pathlib import Path
import runpy
import tempfile
import unittest
from unittest.mock import patch

study = runpy.run_path(str(Path(__file__).with_name("coupling-study.py")))


class Study(unittest.TestCase):
    def test_interrupted_scan_cannot_poison_reuse(self):
        with tempfile.TemporaryDirectory() as temp:
            report = Path(temp)
            for name in study["INVENTORIES"]:
                (report / name).write_text("previous")
            self.assertFalse(study["complete"](report))

            def interrupted(_cmd, *, stdout=None, **_options):
                if stdout is not None:
                    stdout.write("partial")
                    raise OSError("interrupted")

            with patch("shutil.unpack_archive"), patch("subprocess.run") as run:
                study["scan"]("fixture", report)
                self.assertTrue(study["complete"](report))
                run.side_effect = interrupted
                with self.assertRaisesRegex(OSError, "interrupted"):
                    study["scan"]("fixture", report)
                self.assertFalse(study["complete"](report))
                self.assertEqual((report / "syntax.tsv").read_text(), "")
                run.side_effect = None
                study["scan"]("fixture", report)
                self.assertTrue(study["complete"](report))
                (report / "crossings.tsv").write_text("")
                self.assertFalse(study["complete"](report))

    def test_only_mutual_reach_creates_component(self):
        groups, reach = study["graph_stats"](
            {"a", "b", "c", "d"}, {("a", "b"), ("b", "a"), ("b", "c")}
        )
        self.assertEqual(groups["a"], {"a", "b"})
        self.assertEqual(groups["c"], {"c"})
        self.assertEqual(groups["d"], {"d"})
        self.assertEqual(reach, {("a", "b"), ("b", "a"), ("b", "c"), ("a", "c")})

    def test_callback_restores_cycle(self):
        edges = {
            ("media", "player_windows"),
            ("media", "multiview"),
            ("player", "media"),
            ("multiview", "player_windows"),
            ("player_windows", "multiview"),
            ("multiview", "player"),
        }
        for cuts, _ in study["SCENARIOS"].values():
            edges.update(cuts)
        results = {
            name: (scc, lost, gained) for name, *_, scc, lost, gained in study["scenarios"](edges)
        }
        self.assertEqual(results["existing_media"], (3, 3, 0))
        self.assertEqual(results["media_callback"], (4, 0, 0))
        self.assertEqual(results["sound_with_callback"], (4, 0, 0))
        self.assertEqual(results["forwarding_only"], (4, 0, 0))
        with self.assertRaisesRegex(ValueError, "missing links"):
            list(study["scenarios"](set()))

    def test_separate_weights_and_exclude_unknowns(self):
        with tempfile.TemporaryDirectory() as tmp:
            report = Path(tmp)
            (report / "root-call-sites.tsv").write_text("root/a/b.rs\troot::z::x\tlateral\t5\n")
            (report / "syntax.tsv").write_text("a\tz\troot::a\tx\t2\na\tz\troot::a\ty\t1\n")
            (report / "crossings.tsv").write_text("a\ta\tx\ty\na\tunresolved\tx\ty\na\tz\tx\ty\n")
            graphs = study["inventories"](report)
            for key, n in [("syntax", 3), ("legacy", 5), ("crossings", 1)]:
                self.assertEqual(graphs[key], Counter({("a", "z"): n}))

    def test_source_filter(self):
        paths = [
            "root/a.rs",
            "root/a/b.rs",
            "root/a_tests.rs",
            "root/a/tests.rs",
            "root/tests/a.rs",
            "fakes/b.rs",
            "test_support/b.rs",
            "root/a.md",
        ]
        files = {study["APP"] + "/" + p for p in paths} | {"other/src/root/a.rs"}
        self.assertEqual(study["module_paths"](files), set(paths[:2]))


if __name__ == "__main__":
    unittest.main()
