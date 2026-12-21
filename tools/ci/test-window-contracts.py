"""Exercise the proof gate without a Docker dependency."""
import importlib.util
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

import antt_contracts

spec = importlib.util.spec_from_file_location("windows", Path(__file__).with_name("window-contracts.py"))
windows = importlib.util.module_from_spec(spec)
spec.loader.exec_module(windows)


def verify(check):
    antt_contracts.verify(windows.PROJECT, check, windows.CLAIMS, windows.MUTATIONS)


def result(code, text):
    return subprocess.CompletedProcess(["antt"], code, stdout=text)


CLEAN = "\n".join(f"src/{module}.antt: 1 declaration(s) admitted, 0 rejected, 0 with holes"
                  for module in windows.CLAIMS)


class WindowContracts(unittest.TestCase):
    def test_missing_claim_cannot_silently_shrink_project(self):
        antt_contracts.inventory(windows.PROJECT, windows.CLAIMS)
        with tempfile.TemporaryDirectory() as tmp:
            project = shutil.copytree(windows.PROJECT, Path(tmp) / "windows")
            path = project / "src/Settings.antt"
            path.write_text(path.read_text().replace("pub conditional_convergence", "pub renamed"))
            with self.assertRaisesRegex(ValueError, "conditional_convergence"):
                antt_contracts.inventory(project, windows.CLAIMS)

    def test_holes_fail_even_with_success_status(self):
        with self.assertRaisesRegex(ValueError, "incomplete proof"):
            verify(lambda _: result(0, CLEAN.replace("0 with holes", "1 with holes")))

    def test_mutant_must_break_intended_theorem(self):
        for invalid in (result(0, CLEAN), result(1, "syntax error"),
                        result(1, "src/Lifecycle.antt:7:1: TypeMismatch: in `other`: mismatch")):
            with self.subTest(invalid=invalid):
                replies = iter([result(0, CLEAN), invalid])
                with self.assertRaisesRegex(ValueError, "semantic rejection"):
                    verify(lambda _: next(replies))

    def test_mutations_are_independent_copies(self):
        mutations = iter(windows.MUTATIONS)

        def check(project):
            if project == windows.PROJECT:
                return result(0, CLEAN)
            module, old, new, theorem = next(mutations)
            for name in windows.CLAIMS:
                original = (windows.PROJECT / "src" / f"{name}.antt").read_text()
                modified = (project / "src" / f"{name}.antt").read_text()
                self.assertEqual(modified, original.replace(old, new) if name == module else original)
            return result(1, f"src/{module}.antt:8:4: TypeMismatch: in `{theorem}`: mismatch")

        verify(check)
        self.assertIsNone(next(mutations, None))


if __name__ == "__main__":
    unittest.main()
