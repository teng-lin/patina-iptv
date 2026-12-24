"""Check the pinned updater API, then exercise Settings with an offline fake."""
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

MIXED = Path(__file__).resolve().parent


class UiUpdatesTests(unittest.TestCase):
    def test_ui_updates(self):
        cli = Path(os.environ["NSH_CLI"]).absolute()
        tsc = Path(os.environ["NSH_TSC"]).absolute()
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            app = root / "app"
            shutil.copytree(MIXED / "test-fixtures/ui-updates", app)
            for name in ("UiUpdates.tsx", "settingsTheme.ts", "DefaultTheme.ts"):
                shutil.copy2(MIXED / name, app)
            (app / "nsh.json").write_text("{}", encoding="utf-8")
            env = {"PATH": "/usr/bin:/bin", "NSH_TSC": str(tsc)}
            if "NSH_RUNTIME" in os.environ:
                env["NSH_RUNTIME"] = os.environ["NSH_RUNTIME"]
            for key in ("HOME", "NSH_HOME", "TMPDIR", "XDG_CONFIG_HOME", "XDG_CACHE_HOME",
                        "XDG_DATA_HOME", "XDG_RUNTIME_DIR", "XDG_STATE_HOME"):
                (root / key).mkdir(mode=0o700)
                env[key] = str(root / key)

            def run(*args):
                result = subprocess.run([str(cli), *args], cwd=app, env=env, capture_output=True,
                                        encoding="utf-8", timeout=60)
                output = result.stdout + result.stderr
                self.assertEqual(result.returncode, 0, output)
                return output

            check = ("check", "App.tsx", "--tsc", str(tsc))
            run(*check)
            panel = app / "UiUpdates.tsx"
            source = panel.read_text(encoding="utf-8")
            self.assertEqual(source.count('"nsh/updater"'), 1)
            panel.write_text(source.replace('"nsh/updater"', '"./fake"'), encoding="utf-8")
            run(*check)
            self.assertIn("5 passed, 0 failed", run("test", "."))


if __name__ == "__main__":
    unittest.main()
