"""Controls for the report-only app assertion inventory."""

import importlib.util
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).with_name("audit-negative-assertions.py")
spec = importlib.util.spec_from_file_location("audit", SCRIPT)
audit = importlib.util.module_from_spec(spec)
spec.loader.exec_module(audit)


class NegativeAssertions(unittest.TestCase):
    def test_ignores_literals_comments_and_helper_calls(self):
        source = """
        fn journey() {
            fn here() {}
            // assert!(!flag);
            /* /* assert!(items.is_empty()); */ */
            let _ = r##"assert_eq!(requests(), 0);"##;
            let _ = "assert!(!enabled)";
            app.assert_quiet(DELAY);
            seen.never("changed", |s| s.is_empty());
            app.settle();
            assert_eq!(
                iptv_app::player_opens(0),
                before, "no call"
            );
        }
        """
        (row,) = audit.scan(source)
        self.assertEqual(row[:5], (11, "journey", "counter-same?", "settle", "iptv_app::player_opens(0), before"))

    def test_submit_and_barrier_are_distinct(self):
        source = """
        step(app.submit("text:Enter text"));
        assert!(open_database(path).unwrap().groups().is_empty());
        step(app.wait_for("text:Enter a group name."));
        assert!(open_database(path).unwrap().groups().is_empty());
        """
        self.assertEqual([row[2:4] for row in audit.scan(source)], [("empty", "input"), ("empty", "wait")])

    def test_shapes_include_positive_controls(self):
        source = """
        assert_eq!(urls, ["not empty"]);
        assert!(!urls.is_empty());
        assert_eq!(calls(1, 2), 0);
        assert_eq!(server.requests(), before + 1);
        assert_eq!(items.len(), 0);
        assert!(items.get(1).is_none());
        assert!(hits <= 1);
        assert_ne!(flag, expected);
        """
        self.assertEqual(
            [row[2] for row in audit.scan(source)],
            [
                "negated",
                "counter-zero",
                "counter-other",
                "empty",
                "none-or-error",
                "counter-upper",
                "inequality",
            ],
        )

    def test_cli_sorted_output_and_no_candidate_limit(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            app = root / audit.APP
            for name in ("z.rs", "architecture.rs", "catalog_lint.rs", "architecture/rules.rs", "a/test.rs"):
                path = app / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text("assert!(!enabled);", encoding="utf-8")
            cmd = [sys.executable, str(SCRIPT), "--root", temp]
            result = subprocess.check_output(cmd, text=True, timeout=30)
            output = root / "report.tsv"
            subprocess.run([*cmd, "--output", str(output)], check=True, timeout=30)
            self.assertEqual(output.read_text(encoding="utf-8"), result)
            self.assertEqual([line.split("\t")[0] for line in result.splitlines()], ["file", "a/test.rs", "z.rs"])


if __name__ == "__main__":
    unittest.main()
