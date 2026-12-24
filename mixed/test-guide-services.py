#!/usr/bin/env python3
"""Synthetic guide/catalog integration. Run alongside test-plugin-pages.py with NSH_CLI and NSH_TSC."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

MIXED = Path(__file__).resolve().parent
FIXTURE = Path("test-fixtures/guide-services")


class GuideServiceTests(unittest.TestCase):
    def test_guide_services(self):
        cli = Path(os.environ.get("NSH_CLI", MIXED.parents[1] / "nsh-patina/target/release/nsh")).absolute()
        tsc = Path(os.environ["NSH_TSC"]).absolute()
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            app = root / "mixed"
            shutil.copytree(MIXED / FIXTURE, app / FIXTURE, ignore=shutil.ignore_patterns(".nsh"))
            for name in ("GuideServices.ts", "CatalogServices.ts", "ServiceSDK.ts", "playback.ts", "native.d.ts"):
                shutil.copy2(MIXED / name, app)
            manifest = json.loads((app / FIXTURE / "nsh.json").read_text(encoding="utf-8"))
            self.assertCountEqual(manifest["capabilities"]["host"], ["channels", "media"])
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

            check = ("check", str(FIXTURE / "App.tsx"), "--tsc", str(tsc))
            run(*check)
            # Check the real adapter first, then expose only the frames and pilots
            # available headlessly. Even unused references to Settings must fail.
            native = app / "native.d.ts"
            native.rename(app / "desktop-api.d.ts")
            native.write_text(
                'export type { CatalogFrame, MediaCatalogFrame, GuideHeaderFrame } from "./desktop-api";\n'
                'export { CatalogPilot, MediaCatalogPilot } from "./desktop-api";\n',
                encoding="utf-8",
            )
            adapter = app / "CatalogServices.ts"
            source = adapter.read_text(encoding="utf-8")
            binding = 'import { cleanup, nativeModule, untracked } from "nsh";'
            self.assertEqual(source.count(binding), 1)
            stub = ('import { cleanup, untracked } from "nsh";\n'
                    'import { nativeModule } from "./test-fixtures/guide-services/desktop";')
            adapter.write_text(source.replace(binding, stub), encoding="utf-8")
            run(*check)
            self.assertIn("10 passed, 0 failed", run("test", str(FIXTURE)))


if __name__ == "__main__":
    unittest.main()
