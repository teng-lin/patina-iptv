#!/usr/bin/env python3
"""Exercise the report with synthetic lists in a real two-commit Git history."""
import importlib.util
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch


SPEC = importlib.util.spec_from_file_location("coupling_report", Path(__file__).with_name("coupling-report.py"))
REPORT = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(REPORT)


class CouplingReportTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        root = Path(directory.name)
        root_patch = patch.object(REPORT, "ROOT", root)
        root_patch.start()
        self.addCleanup(root_patch.stop)
        REPORT.git("init", "--quiet")
        REPORT.git("config", "user.name", "Synthetic")
        REPORT.git("config", "user.email", "synthetic@example.test")
        self.base = self.commit("before data")
        self.data = root / REPORT.DATA
        self.data.mkdir(parents=True)

    def commit(self, message):
        REPORT.git("add", ".")
        REPORT.git("commit", "--quiet", "--allow-empty", "-m", message)
        return REPORT.revision("HEAD")

    def rows(self, name, content):
        (self.data / f"{name}.tsv").write_text(content, encoding="utf-8")

    def test_tables_use_checked_in_revision_and_expose_bootstrap_base(self):
        self.rows("converted-store-needs", "a\tfind\tb\nb\tread\ta\n")
        self.rows("converted-stores", "a\tstores/a.rs\t\t\nb\tstores/b.rs\t\t\n")
        self.rows("root-file-limits", "root/a.rs\t5\t0\t2\n")
        self.rows("store-root-operation-edges", "stores/a.rs\troot::find\n")
        self.rows("cross-screen-imports", "")
        self.rows("window-stores-outside-shell-and-root", "")
        for name in ("owner-parameter-limits", "root-call-site-limits",
                     "view-runtime-settings-ref-limits", "ui-parameter-limits",
                     "external-signal-write-limits"):
            self.rows(name, "crate\t1\n")
        self.rows("root-call-site-limits", "crate\t1\nroot\t2\n")
        self.rows("ambient-service-call-limits", "playback\t2\nroot\t3\n")
        head = self.commit("with data")
        self.rows("converted-store-needs", "")
        report = "\n".join(REPORT.render(head, "Head").lines)
        self.assertIn("| Checked-in needs | 2 |", report)
        self.assertIn("| Root forwarders | 2 |", report)
        self.assertIn("| Root call sites outside root | 1 |", report)
        self.assertIn("| Root-to-root call sites | 2 |", report)
        self.assertIn("| Ambient runtime, schedule and settings calls | 5 |", report)
        self.assertIn("| a | b | 1 | 1 |", report)
        self.assertIn("predates the architecture data files", "\n".join(REPORT.render(self.base, "Base").lines))
        self.assertEqual(REPORT.git("merge-base", head, self.base), self.base)

    def test_missing_and_malformed_lists(self):
        self.assertIsNone(REPORT.load_rows(self.base, "missing", 2))
        with self.assertRaisesRegex(ValueError, "has no converted-store-needs.tsv"):
            REPORT.render(self.base, "Head", required=True)
        self.rows("explicit", "a\t1\n")
        self.assertEqual(REPORT.load_rows(self.data, "explicit", 2), [("a", "1")])
        with self.assertRaisesRegex(ValueError, "has no missing.tsv"):
            REPORT.load_rows(self.base, "missing", 2, required=True)
        self.rows("bad", "b\t1\na\t2\n")
        with self.assertRaisesRegex(ValueError, "strictly sorted"):
            REPORT.load_rows(None, "bad", 2)
        self.rows("bad", "a\t1\na\t2\n")
        with self.assertRaisesRegex(ValueError, "unique keys"):
            REPORT.load_rows(None, "bad", 2, key_columns=1)
        self.rows("bad", "a\n")
        with self.assertRaisesRegex(ValueError, "2 columns"):
            REPORT.load_rows(None, "bad", 2)

    def test_scanner_receives_committed_source_and_lists_from_each_revision(self):
        for name in ("iptv-app", "iptv-runtime"):
            source = self.data.parents[3] / name / "src"
            source.mkdir(parents=True)
            (source / "lib.rs").write_text("// base\n", encoding="utf-8")
        app_source = self.data.parents[2] / "src/lib.rs"
        self.rows("converted-store-needs", "a\told\tb\n")
        base = self.commit("base source and lists")
        app_source.write_text("// head\n", encoding="utf-8")
        self.rows("converted-store-needs", "a\tnew\tb\n")
        self.rows("root-caller-ledger", "reviewed in head\n")
        head = self.commit("head source and lists")
        app_source.write_text("// dirty\n", encoding="utf-8")

        seen = []

        def scan(args, **_kwargs):
            self.assertEqual(args[:4], ["cargo", "run", "--quiet", "--locked"])
            tree, data, output = args[-3:]
            self.assertEqual(data, output)
            source = tree / "crates/iptv-app/src/lib.rs"
            needs = data / "converted-store-needs.tsv"
            ledger = tree / REPORT.DATA / "root-caller-ledger.tsv"
            seen.append((
                source.read_text(encoding="utf-8"),
                needs.read_text(encoding="utf-8"),
                ledger.read_text(encoding="utf-8") if ledger.exists() else None,
            ))

        with tempfile.TemporaryDirectory() as temporary, patch.object(REPORT.subprocess, "run", side_effect=scan):
            for ref, side in ((base, "base"), (head, "head")):
                output = Path(temporary) / side
                REPORT.scan_revision(ref, output)
                self.assertEqual((output / "revision.txt").read_text(encoding="utf-8").strip(), ref)
        self.assertEqual(seen, [
            ("// base\n", "a\told\tb\n", None),
            ("// head\n", "a\tnew\tb\n", "reviewed in head\n"),
        ])

    def test_head_scenario_timings_use_existing_host_artifacts(self):
        self.rows("ignored", "not a timing")
        (self.data / "vod-empty.txt").write_text("250\n", encoding="utf-8")
        (self.data / "vod-loaded.txt").write_text("320\n", encoding="utf-8")
        self.assertEqual(REPORT.scenario_timings(self.data), [("vod-empty", 250), ("vod-loaded", 320)])

    def test_crossings_use_operation_identity_and_summarize_measure_rows(self):
        data = {
            "crossings": "guide\tplayer\tplaying\tfact\nplayer\tguide\tfocus\tmethod\n",
            "crossing-owner-evidence": "guide\tplayer\tplaying\tGuideHooks::playing\n",
            "screen-references": "Overlay::Guide\tshell/app.rs\t3\n",
            "runtime-ports": "guide\tload\n",
            "runtime-state-accesses": "opening\tcatalog\tcatalog\topening.rs::read\t2\n",
            "wiring": "effect\tshell/app.rs\tcompose\t2\n",
            "root-functions": "root/player.rs\tpause\tforwarder\n",
            "test-tiers": "scenario\ttests/app/guide.rs\topen_guide\n",
            "app-size": "guide\t100\nshell\t200\n",
        }
        for name, rows in data.items():
            self.rows(name, rows)
        out = []
        head = REPORT.crossing_inventory(None)
        REPORT.crossing_tables(out, None, head)
        report = "\n".join(out)
        self.assertIn("| Overlay::Guide | 3 |", report)
        self.assertIn("Owners inherited from round one labels", report)
        self.assertIn("| opening | catalog | 2 |", report)
        self.assertIn("| Total | 300 |", report)
        self.assertIn("| forwarder | 1 |", report)
        self.assertNotIn("M5 root caller evidence", report)

        self.rows("root-functions", (
            "root/player.rs\tpause\tentry-point\tMay run after window close.\n"
            "root/player.rs\tresume\tfeature-operation\t-\n"
        ))
        reviewed = []
        REPORT.crossing_tables(reviewed, None, head)
        report = "\n".join(reviewed)
        self.assertIn("| entry-point | 1 |", report)
        self.assertIn("| feature-operation | 1 |", report)
        self.assertIn("| root/player.rs | pause | entry-point | May run after window close. |", report)
        self.assertNotIn("| root/player.rs | resume |", report)

        # Only a fresh scan has the source sizes.
        (self.data / "app-size.tsv").unlink()
        unscanned = []
        REPORT.crossing_tables(unscanned, None, head)
        self.assertIn("### M6 test tiers", unscanned)
        self.assertNotIn("### M7 non-test app source lines", unscanned)

        base = {("guide", "player", "playing"): "method", ("guide", "player", "old"): "method"}
        REPORT.crossing_changes(out, head, base)
        report = "\n".join(out)
        self.assertIn("| Same identity, different evidence route | 1 |", report)
        self.assertIn("| Added identities | 1 |", report)
        self.assertIn("| Missing identities awaiting disposition | 1 |", report)

    def test_two_routes_cannot_duplicate_a_crossing_identity(self):
        self.rows("crossings", "guide\tplayer\tpause\tcallback\nguide\tplayer\tpause\tmethod\n")
        with self.assertRaisesRegex(ValueError, "duplicate"):
            REPORT.crossing_inventory(None)

    def test_comparison_leads_with_changes_and_folds_each_revision(self):
        edge = ("guide", "player", "playing")
        head = REPORT.RevisionReport(
            ["## Head", "", "head metrics and records"],
            {"Root functions": 3, "Ports": 2, "Owners": 7, "Head only": 0},
            {edge: "fact"},
        )
        base = REPORT.RevisionReport(
            ["## Merge base", "", "base metrics and records"],
            {"Root functions": 4, "Ports": 2, "Owners": 5, "Base only": 1},
            {edge: "method"},
        )
        lines = REPORT.compare(head, base, "Head (123)", "Merge base (456)")
        self.assertEqual(lines[2], "### Crossing changes")
        self.assertLess(lines.index("### Architecture"), lines.index("<details><summary>Head (123) details</summary>"))
        report = "\n".join(lines)
        self.assertIn("| Same identity, different evidence route | 1 |", report)
        self.assertIn("| Root functions | 3 | 4 | -1 |", report)
        self.assertIn("| Ports | 2 | 2 | 0 |", report)
        self.assertIn("| Owners | 7 | 5 | +2 |", report)
        self.assertIn("| Head only | 0 | — | — |", report)
        self.assertIn("| Base only | — | 1 | — |", report)
        self.assertIn("<details><summary>Head (123) details</summary>\n\nhead metrics and records\n\n</details>", report)
        self.assertIn("<details><summary>Merge base (456) details</summary>\n\nbase metrics and records\n\n</details>", report)

    def test_playback_to_chooser_keeps_file_parts_and_deduplicates_operations(self):
        self.rows("playback-to-chooser", """playback\tclose\tplayback/pip.rs
playback\topen\tplayback/player_keys.rs
playback-root\tclose\troot/panels.rs
playback-root\tclose\troot/play_bar.rs
playback-root\topen\troot/play_bar.rs
playback-root\topen_more\troot/play_bar.rs
""")
        self.assertEqual(REPORT.playback_chooser_counts(None), (2, 3, 5, 3))

    def test_invalid_revision_fails_instead_of_looking_like_missing_data(self):
        with self.assertRaises(subprocess.CalledProcessError):
            REPORT.revision("missing-revision")


if __name__ == "__main__":
    unittest.main()
