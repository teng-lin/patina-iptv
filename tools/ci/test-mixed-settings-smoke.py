#!/usr/bin/env python3
"""Unit and negative-control tests for tools/ci/mixed-settings-smoke.py."""
from __future__ import annotations

import importlib.util
from pathlib import Path
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location(
    "mixed_settings_smoke", ROOT / "tools/ci/mixed-settings-smoke.py"
)
smoke = importlib.util.module_from_spec(SPEC)
assert SPEC.loader is not None
SPEC.loader.exec_module(smoke)


def _libtest_ok(tests: tuple[str, ...] | list[str]) -> str:
    lines = [f"running {len(tests)} tests"]
    for name in tests:
        lines.append(f"test {name} ... ok")
    lines.append(
        f"test result: ok. {len(tests)} passed; 0 failed; 0 ignored; 0 measured; 100 filtered out"
    )
    return "\n".join(lines) + "\n"


class MixedSettingsSmokeTests(unittest.TestCase):
    def test_verify_exact_libtest_run_accepts_exact_match(self) -> None:
        out = _libtest_ok(smoke.POSITIVE_TSX_SETTINGS_TESTS)
        self.assertEqual(smoke.verify_exact_libtest_run(out, smoke.POSITIVE_TSX_SETTINGS_TESTS), [])

    def test_verify_exact_libtest_run_rejects_zero_or_missing_or_ignored(self) -> None:
        zero = "running 0 tests\ntest result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n"
        self.assertTrue(smoke.verify_exact_libtest_run(zero, smoke.POSITIVE_TSX_SETTINGS_TESTS))

        partial = _libtest_ok(smoke.POSITIVE_TSX_SETTINGS_TESTS[:-1])
        self.assertTrue(
            any(
                "missing expected passing test" in err
                for err in smoke.verify_exact_libtest_run(partial, smoke.POSITIVE_TSX_SETTINGS_TESTS)
            )
        )

        ignored = (
            f"test {smoke.NATIVE_REJECT_CONTROL} ... ok\n"
            "test result: ok. 1 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out\n"
        )
        self.assertTrue(
            any(
                "0 ignored" in err
                for err in smoke.verify_exact_libtest_run(ignored, (smoke.NATIVE_REJECT_CONTROL,))
            )
        )

    def _run_with_fake_runner(
        self,
        *,
        reuse_bundle: bool = False,
        stripped_bundle_passes: bool = False,
        stripped_bundle_wrong_error: bool = False,
        explicit_native_fails: bool = False,
    ) -> tuple[int, list[tuple[list[str], dict[str, str]]]]:
        calls: list[tuple[list[str], dict[str, str]]] = []
        with tempfile.TemporaryDirectory() as tmp:
            tmp_dir = Path(tmp)
            fake_nsh = tmp_dir / "nsh"
            fake_nsh.write_text("#!/bin/sh\n", encoding="utf-8")
            fake_app = tmp_dir / "app"
            fake_app.write_text("#!/bin/sh\n", encoding="utf-8")
            bundle_dir = tmp_dir / "smoke"
            prebuilt: Path | None = None
            if reuse_bundle:
                prebuilt = tmp_dir / "prebuilt.js"
                prebuilt.write_text("// prebuilt\n", encoding="utf-8")

            def fake_runner(argv, cwd, env, text, capture_output, check):
                calls.append((list(argv), dict(env)))
                if argv[0] == str(fake_nsh):
                    if argv[1] == "build":
                        if argv[2].endswith("fallback-src/Lab.tsx"):
                            stripped = Path(argv[2]).read_text(encoding="utf-8")
                            self.assertNotIn(smoke.RENDER_SETTINGS_PROP, stripped)
                            self.assertIn("<MixedRoot", stripped)
                        out_dir = Path(argv[argv.index("-o") + 1])
                        out_dir.mkdir(parents=True, exist_ok=True)
                        (out_dir / "bundle.js").write_text("// built\n", encoding="utf-8")
                    return subprocess.CompletedProcess(argv, 0, stdout="", stderr="")
                exact_idx = argv.index("--exact")
                selected = argv[exact_idx + 1 :]
                bundle = env.get("PATINA_MIXED_BUNDLE")
                if env.get("PATINA_SCREENS_GATE_TEST") == "missing:renderSettings":
                    self.assertEqual(selected, [smoke.STRICT_CONTROL])
                    self.assertIn("fallback-out", bundle)
                    return subprocess.CompletedProcess(argv, 0, stdout=_libtest_ok(selected), stderr="")
                native_opt_in = env.get("PATINA_NATIVE_SETTINGS") == "1"
                if bundle and "fallback-out" in bundle and not native_opt_in:
                    if stripped_bundle_passes:
                        return subprocess.CompletedProcess(
                            argv, 0, stdout=_libtest_ok(selected), stderr=""
                        )
                    msg = (
                        "unrelated failure\n"
                        if stripped_bundle_wrong_error
                        else f"{smoke.FALLBACK_ERROR_MARKER}\n"
                    )
                    return subprocess.CompletedProcess(argv, 101, stdout=msg, stderr="")
                if bundle and "fallback-out" in bundle and native_opt_in and explicit_native_fails:
                    return subprocess.CompletedProcess(argv, 101, stdout="failed\n", stderr="")
                return subprocess.CompletedProcess(argv, 0, stdout=_libtest_ok(selected), stderr="")

            rc = smoke.run_smoke(
                app_bin=fake_app,
                bundle_dir=bundle_dir,
                nsh=fake_nsh,
                reuse_bundle=prebuilt,
                root=ROOT,
                base_env={
                    "PATINA_MIXED_BUNDLE": "stale",
                    "PATINA_SCREENS_GATE_TEST": "stale",
                    "PATINA_NATIVE_SETTINGS": "1",
                    "PATINA_LAB_SLOTS": "1",
                },
                runner=fake_runner,
            )
            return rc, calls

    def test_run_smoke_executes_positive_native_and_negative_controls(self) -> None:
        rc, calls = self._run_with_fake_runner(reuse_bundle=False)
        self.assertEqual(rc, 0)
        # 1 nsh check + 1 nsh build (Lab.tsx) + 1 tsx positive + 1 native reject +
        # 1 nsh build (fallback) + 1 stripped negative + 1 explicit native fallback + 1 strict omission = 8
        self.assertEqual(len(calls), 8)
        self.assertEqual(calls[0][0][1:], ["check", "mixed/Lab.tsx"])
        self.assertEqual(calls[1][0][1:3], ["build", "mixed/Lab.tsx"])
        self.assertEqual(calls[2][0][3:], [*smoke.POSITIVE_TSX_SETTINGS_TESTS, *smoke.CURRENT_UI_TESTS])
        # Positive Screens TSX run sets PATINA_LAB_SLOTS=1 and clears PATINA_NATIVE_SETTINGS.
        tsx_env = calls[2][1]
        self.assertIn("PATINA_MIXED_BUNDLE", tsx_env)
        self.assertEqual(tsx_env.get("PATINA_LAB_SLOTS"), "1")
        self.assertNotIn("PATINA_NATIVE_SETTINGS", tsx_env)
        # Isolated native reject run clears PATINA_MIXED_BUNDLE, PATINA_LAB_SLOTS, and opt-in.
        self.assertEqual(tsx_env.get("PATINA_SCREENS_GATE_TEST"), "present")
        self.assertEqual(calls[-1][1]["PATINA_SCREENS_GATE_TEST"], "missing:renderSettings")
        for _, env in calls[3:-1]:
            self.assertNotIn("PATINA_SCREENS_GATE_TEST", env)
        native_env = calls[3][1]
        self.assertNotIn("PATINA_MIXED_BUNDLE", native_env)
        self.assertNotIn("PATINA_LAB_SLOTS", native_env)
        self.assertNotIn("PATINA_NATIVE_SETTINGS", native_env)
        # Stripped fallback build compiles fallback-src/Lab.tsx without renderSettings.
        self.assertIn("fallback-src/Lab.tsx", calls[4][0][2])
        # Stripped negative control sets PATINA_LAB_SLOTS=1 and clears PATINA_NATIVE_SETTINGS.
        self.assertEqual(calls[5][1].get("PATINA_LAB_SLOTS"), "1")
        self.assertNotIn("PATINA_NATIVE_SETTINGS", calls[5][1])
        # Explicit native fallback sets PATINA_NATIVE_SETTINGS=1 and PATINA_LAB_SLOTS=1.
        self.assertEqual(calls[6][1].get("PATINA_LAB_SLOTS"), "1")
        self.assertEqual(calls[6][1].get("PATINA_NATIVE_SETTINGS"), "1")

    def test_run_smoke_reuses_precompiled_bundle(self) -> None:
        rc, calls = self._run_with_fake_runner(reuse_bundle=True)
        self.assertEqual(rc, 0)
        nsh_cmds = [argv for argv, _ in calls if argv[0].endswith("/nsh")]
        self.assertEqual(len(nsh_cmds), 1)
        # The pinned previous UI cannot pass tests of newer behavior.
        self.assertEqual(calls[0][0][3:], [*smoke.POSITIVE_TSX_SETTINGS_TESTS])
        self.assertIn("fallback-src/Lab.tsx", nsh_cmds[0][2])

    def test_run_smoke_fails_closed_when_negative_controls_break(self) -> None:
        rc, _ = self._run_with_fake_runner(stripped_bundle_passes=True)
        self.assertNotEqual(rc, 0)
        rc, _ = self._run_with_fake_runner(stripped_bundle_wrong_error=True)
        self.assertNotEqual(rc, 0)
        rc, _ = self._run_with_fake_runner(explicit_native_fails=True)
        self.assertNotEqual(rc, 0)


if __name__ == "__main__":
    unittest.main()
