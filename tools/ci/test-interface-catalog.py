#!/usr/bin/env python3
"""Check translation columns and release validation."""
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[2]
CHECKER = ROOT / "tools/ci/catalog.py"
LANGUAGES = ROOT / "crates/iptv-presentation/src/i18n.rs"


class CatalogTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.messages = self.root / "messages.tsv"

    def run_catalog(self, *options):
        return subprocess.run(
            [sys.executable, CHECKER, self.messages, LANGUAGES, *options],
            capture_output=True, text=True, timeout=30,
        )

    def test_english_only_and_partial_rows_preserve_column_positions(self):
        self.messages.write_text("Synthetic label\nSynthetic choice\t\tChoix fictif\n", encoding="utf-8")
        report = self.run_catalog("--check")
        self.assertEqual(report.returncode, 0, report.stderr)
        self.assertIn("1: Synthetic label (es, fr,", report.stdout)
        self.assertIn("2: Synthetic choice (es, de,", report.stdout)
        release = self.run_catalog("--require-complete")
        self.assertEqual(release.returncode, 1)
        self.assertEqual(release.stdout, report.stdout)

    def test_complete_row_passes_release_validation(self):
        self.messages.write_text(
            "Synthetic item\t" + "\t".join(f"Synthetic locale {i}" for i in range(10)) + "\n",
            encoding="utf-8",
        )
        self.run_catalog("--require-complete").check_returncode()

    def test_invalid_rows_fail_even_without_a_completeness_requirement(self):
        for row in ("\tEmpty English\n", "Synthetic\t \n", "Synthetic\nSynthetic\n", "Extra" + "\tx" * 11 + "\n"):
            with self.subTest(row=row):
                self.messages.write_text(row, encoding="utf-8")
                result = self.run_catalog("--check")
                self.assertEqual(result.returncode, 1)
                self.assertIn("invalid or duplicate catalog row", result.stderr)

    def test_release_workflow_runs_catalog_require_complete(self):
        release = (ROOT / ".github/workflows/release.yml").read_text(encoding="utf-8")
        self.assertIn("python3 tools/ci/catalog.py --require-complete", release)
        self.assertTrue(CHECKER.is_file())


if __name__ == "__main__":
    unittest.main()
