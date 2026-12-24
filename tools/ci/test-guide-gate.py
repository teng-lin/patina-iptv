"""Mutate Guide evidence so each known failure mode must trip the gate."""
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import guide_gate as gate


class GuideGate(unittest.TestCase):
    def test_registry_and_selector_cover_the_same_history_independently(self):
        names = gate.select(["crates/iptv-app/src/guide/grid.rs"])
        self.assertEqual(len(names), 8)
        self.assertEqual(gate.cases([gate.REGISTRY]), names)
        rows = (gate.ROOT / gate.REGISTRY).read_text().splitlines()
        with tempfile.TemporaryDirectory() as tmp:
            registry = Path(tmp) / "missing.tsv"
            for i in range(1, len(rows)):
                with self.subTest(row=i):
                    registry.write_text("\n".join(rows[:i] + rows[i+1:]))
                    with self.assertRaises(ValueError):
                        gate.cases(["mixed/GuideHeader.tsx"], registry)
            registry.write_text("\n".join(rows + rows[1:2]))
            with self.assertRaises(ValueError):
                gate.cases([], registry)

    def test_registry_patterns_add_coverage(self):
        with tempfile.TemporaryDirectory() as tmp:
            registry = Path(tmp) / "extra.tsv"
            registry.write_text((gate.ROOT / gate.REGISTRY).read_text()
                                + "extra\tother/*\tfuture::case\tregression\n")
            self.assertEqual(gate.cases(["other/a.rs"], registry), {"future::case"})

    def test_qualification_runs_every_minute_and_the_non_sports_controls(self):
        names = gate.cases(["tools/ci/hooks/pre-push"])
        self.assertEqual(len(names), 8)
        with patch.object(gate.sys, "platform", "linux"), patch.object(gate.subprocess, "run"), \
                patch.object(gate, "run") as run:
            gate.qualify("binary", names)
        self.assertEqual(len(run.call_args_list[0].args[1]), 3)
        self.assertEqual([c.args[3] for c in run.call_args_list[1:]], [0, 1, 28, 29, 30, 31, 58, 59])
        for call in run.call_args_list[1:]:
            self.assertEqual(len(call.args[1]), 5)

    def test_reject_wrong_minute_even_on_success(self):
        ok = "test sports_watch::a ... ok\ntest result: ok. 1 passed; 0 failed; 0 ignored;\n"
        receipt = "REPLAY 1798091955 sports_watch::a\n"

        def check(out, err, code=0):
            gate.verify(subprocess.CompletedProcess([], code, out, err), {"sports_watch::a"}, 59)

        check(ok * 2, receipt)
        for out, err in [(ok, receipt), (ok * 2, ""), (ok * 2, receipt * 2),
                         (ok * 2, receipt.replace("1798091955", "1798088475")),
                         (ok * 2, receipt.replace("::a", "::b")),
                         (ok.replace("0 ignored", "1 ignored") * 2, receipt),
                         (ok.replace("::a", "::b") * 2, receipt)]:
            with self.subTest(out=out, err=err), self.assertRaises(ValueError):
                check(out, err)
        with self.assertRaises(ValueError):
            check(ok * 2, receipt, 1)

    def test_zero_matches_or_duplicate_passes_cannot_cover_a_missing_name(self):
        for out in ["test result: ok. 0 passed; 0 failed; 0 ignored;",
                    "test a ... ok\n" * 2 + "test result: ok. 2 passed; 0 failed; 0 ignored;"]:
            with self.assertRaises(ValueError):
                gate.verify(subprocess.CompletedProcess([], 0, out, ""), {"a", "b"}, None)


if __name__ == "__main__":
    unittest.main()
