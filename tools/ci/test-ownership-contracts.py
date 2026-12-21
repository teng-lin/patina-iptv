"""Exercise the link between ownership models and the Rust test inventory."""
import importlib.util
from pathlib import Path
import shutil
import tempfile
import unittest

spec = importlib.util.spec_from_file_location("ownership", Path(__file__).with_name("ownership-contracts.py"))
ownership = importlib.util.module_from_spec(spec)
spec.loader.exec_module(ownership)


class OwnershipContracts(unittest.TestCase):
    def test_companions_must_still_be_tests(self):
        ownership.inventory(ownership.ROOT)
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            shutil.copytree(ownership.ROOT / ownership.PROJECT, root / ownership.PROJECT)
            for examples in ownership.COMPANIONS.values():
                for source, _ in examples:
                    path = root / "crates" / source
                    path.parent.mkdir(parents=True, exist_ok=True)
                    shutil.copyfile(ownership.ROOT / "crates" / source, path)
            for module, examples in ownership.COMPANIONS.items():
                source, name = examples[0]
                path = root / "crates" / source
                original = path.read_text()
                with self.subTest(module=module):
                    path.write_text(original.replace(f"fn {name}(", f"fn renamed_{name}("))
                    with self.assertRaisesRegex(ValueError, name):
                        ownership.inventory(root)
                path.write_text(original)

    def test_each_model_has_two_distinct_negative_controls(self):
        for module, names in ownership.CLAIMS.items():
            controls = [(old, new, claim) for target, old, new, claim in ownership.MUTATIONS if target == module]
            self.assertGreaterEqual(len({old for old, _, _ in controls}), 2)
            for old, new, claim in controls:
                self.assertIn(claim, names)
                self.assertNotEqual(old, new)


if __name__ == "__main__":
    unittest.main()
