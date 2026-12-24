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
    def example_root(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        root = Path(tmp.name)
        shutil.copytree(ownership.ROOT / ownership.PROJECT, root / ownership.PROJECT)
        for examples in ownership.COMPANIONS.values():
            for source, _ in examples:
                path = root / "crates" / source
                path.parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(ownership.ROOT / "crates" / source, path)
        ownership.inventory(root)
        return root

    def test_companions_must_still_be_tests(self):
        ownership.inventory(ownership.ROOT)
        root = self.example_root()
        for module, examples in ownership.COMPANIONS.items():
            for source, name in examples:
                path = root / "crates" / source
                original = path.read_text()
                with self.subTest(module=module, name=name):
                    path.write_text(original.replace(f"fn {name}(", f"fn renamed_{name}("))
                    with self.assertRaisesRegex(ValueError, name):
                        ownership.inventory(root)
                path.write_text(original)

    def test_native_picker_requires_its_example_only_while_present(self):
        root = self.example_root()
        picker = root / "crates/iptv-app/src/screens/settings_view/dialog.rs"
        picker.parent.mkdir(parents=True)
        name = "a_vpn_link_is_checked_then_its_servers_are_picked_and_saved"
        view = "fn vpn_server_picker() {}\n"
        picker.write_text(view + f"fn {name}() {{}}")
        with self.assertRaisesRegex(ValueError, name):
            ownership.inventory(root)
        picker.write_text(view + f"#[test]\nfn {name}() {{}}")
        ownership.inventory(root)

    def test_each_model_has_two_distinct_negative_controls(self):
        for module, names in ownership.CLAIMS.items():
            controls = [(old, new, claim) for target, old, new, claim in ownership.MUTATIONS if target == module]
            self.assertGreaterEqual(len({old for old, _, _ in controls}), 2)
            for old, new, claim in controls:
                self.assertIn(claim, names)
                self.assertNotEqual(old, new)


if __name__ == "__main__":
    unittest.main()
