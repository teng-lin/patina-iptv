"""The offline kit and independently staged platform views must never diverge."""
from pathlib import Path
import shutil
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "screen-sdk"))
import default_ui


class Parity(unittest.TestCase):
    def test_real_sources(self):
        default_ui.check()

    def test_drift(self):
        with tempfile.TemporaryDirectory() as tmp:
            host = Path(tmp) / "mixed"
            root = Path(tmp) / "tools/screen-sdk"
            sdk = root / "kit/patina-sdk"
            host.mkdir()
            sdk.mkdir(parents=True)
            for name in default_ui.FILES | {"index.ts"}:
                shutil.copyfile(default_ui.ROOT / "kit/patina-sdk" / name, sdk / name)
            for name in default_ui.FILES:
                shutil.copyfile(sdk / name, host / name)
            entry = Path("examples/default/Plugin.tsx")
            (root / entry).parent.mkdir(parents=True)
            shutil.copyfile(default_ui.ROOT / entry, root / entry)
            shutil.copyfile(default_ui.ROOT.parents[1] / "mixed/BundledDefault.ts", host / "BundledDefault.ts")
            bundled = host / "BundledDefault.ts"
            bundled.write_text(bundled.read_text().replace("DefaultChooser,", ""))
            with self.assertRaisesRegex(ValueError, "BundledDefault"):
                default_ui.check(root)
            shutil.copyfile(default_ui.ROOT.parents[1] / "mixed/BundledDefault.ts", bundled)
            css = root / "DefaultSettings.css"
            shutil.copyfile(default_ui.ROOT / css.name, css)
            # The SDK must still sync after the native Settings view retires.
            theme = Path(tmp) / default_ui.THEME
            theme.parent.mkdir(parents=True)
            shutil.copyfile(default_ui.ROOT.parent.parent / default_ui.THEME, theme)
            default_ui.check(root)
            dimensions = theme.read_text()
            for name, old, new in (
                ("SETTINGS_PANEL_WIDTH", 860, 900),
                ("SETTINGS_PAGES_WIDTH", 230, 250),
                ("SETTINGS_FOOTER_HEIGHT", 72, 80),
            ):
                dimensions = dimensions.replace(f"{name}: f32 = {old}.0;", f"{name}: f32 = {new}.0;")
            theme.write_text(dimensions)
            with self.assertRaisesRegex(ValueError, "Native theme"):
                default_ui.check(root)
            default_ui.check(root, sync=True)
            default_ui.check(root)
            for folder in (sdk, host):
                generated = (folder / "DefaultTheme.ts").read_text()
                self.assertIn("panelWidth: 900,", generated)
                self.assertIn("pagesWidth: 250,", generated)
                self.assertIn("footerHeight: 80,", generated)
            theme.write_text(theme.read_text().replace("0xC8DDEB", "0x123456"))
            with self.assertRaisesRegex(ValueError, "Native theme"):
                default_ui.check(root)
            default_ui.check(root, sync=True)
            self.assertIn('focusedCell: "#123456"', (host / "DefaultTheme.ts").read_text())
            (host / "DefaultRail.tsx").write_text("stale")
            with self.assertRaisesRegex(ValueError, "DefaultRail"):
                default_ui.check(root)
            sports = sdk / "DefaultSports.tsx"
            self.assertIn('/* token:focusedCell */ "#123456"', sports.read_text())
            original = sports.read_text()
            sports.write_text(original.replace('"#123456"', '"invalid"'))
            with self.assertRaisesRegex(ValueError, "Malformed theme color"):
                default_ui.check(root, sync=True)
            sports.write_text(original)
            css.write_text(css.read_text().replace("gap: 6px", "gap: 7px"))
            with self.assertRaisesRegex(ValueError, "DefaultSettings.css"):
                default_ui.check(root)
            default_ui.check(root, sync=True)
            default_ui.check(root)
            (sdk / "DefaultUI.ts").write_text("")
            with self.assertRaisesRegex(ValueError, "exports"):
                default_ui.check(root)
            (host / "DefaultTheme.ts").unlink()
            with self.assertRaisesRegex(ValueError, "inventory"):
                default_ui.check(root)


if __name__ == "__main__":
    unittest.main()
