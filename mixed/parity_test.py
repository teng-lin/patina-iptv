#!/usr/bin/env python3
"""Positive and negative control regression tests for mixed/parity.py."""
from __future__ import annotations

import copy
import json
from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import parity

REPO_ROOT = Path(__file__).resolve().parents[1]
MATRIX_PATH = Path(__file__).resolve().parent / "parity-matrix.json"


class SettingsParityTests(unittest.TestCase):
    def _verify_mutated(self, mutator) -> list[str]:
        matrix = json.loads(MATRIX_PATH.read_text(encoding="utf-8"))
        mutated = copy.deepcopy(matrix)
        mutator(mutated)
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "parity-matrix.json"
            path.write_text(json.dumps(mutated, indent=2), encoding="utf-8")
            return parity.verify(REPO_ROOT, path)

    def test_real_repo_passes_parity_check(self) -> None:
        errors = parity.verify(REPO_ROOT, MATRIX_PATH)
        self.assertEqual(errors, [], f"expected zero parity errors, got: {errors}")

    def test_negative_control_missing_page_fails(self) -> None:
        errors = self._verify_mutated(lambda m: m["pages"].pop())
        self.assertTrue(any("pages mismatch" in e for e in errors), errors)

    def test_negative_control_missing_editor_kind_fails(self) -> None:
        def drop_choice(m: dict) -> None:
            m["editors"] = [e for e in m["editors"] if e["editor_kind"] != "Choice"]

        errors = self._verify_mutated(drop_choice)
        self.assertTrue(any("EditorKind mismatch" in e for e in errors), errors)
        self.assertTrue(any("contract.rs form mismatch" in e for e in errors), errors)

    def test_negative_control_missing_action_variant_fails(self) -> None:
        errors = self._verify_mutated(lambda m: m["actions"]["edit"].remove("CommitText"))
        self.assertTrue(any("actions.edit mismatch" in e for e in errors), errors)

    def test_negative_control_nonexistent_workflow_fails(self) -> None:
        errors = self._verify_mutated(
            lambda m: m["pages"][0]["mixed_workflows"].append(
                "desktop_workflows::nonexistent_parity_test"
            )
        )
        self.assertTrue(any("not found in tests/app" in e for e in errors), errors)

    def test_negative_control_missing_window_slot_fails(self) -> None:
        errors = self._verify_mutated(lambda m: m["window_slots"].pop())
        self.assertTrue(any("window_slots surfaces" in e for e in errors), errors)

    def test_negative_control_wrong_native_dialog_routing_fails(self) -> None:
        def corrupt_dialog(m: dict) -> None:
            for e in m["editors"]:
                if e["id"] == "vpn-scan-qr":
                    e["editor_kind"] = "VpnLink"

        errors = self._verify_mutated(corrupt_dialog)
        self.assertTrue(any("EditorKind mismatch" in e for e in errors), errors)
        self.assertTrue(any("native-device-dialog" in e for e in errors), errors)

    def test_negative_control_unreferenced_tsx_form_fails(self) -> None:
        def wrong_tsx(m: dict) -> None:
            for e in m["editors"]:
                if e["id"] == "choice":
                    e["tsx_file"] = "mixed/Search.tsx"

        errors = self._verify_mutated(wrong_tsx)
        self.assertTrue(any('form "choice" not referenced' in e for e in errors), errors)

    def test_negative_control_workflow_missing_from_run_sh_fails(self) -> None:
        errors = self._verify_mutated(
            lambda m: m["pages"][0]["rust_workflows"].append(
                "desktop_workflows::mixed_settings_types_follow_registry"
            )
        )
        self.assertTrue(any("not listed in mixed/run.sh" in e for e in errors), errors)


if __name__ == "__main__":
    unittest.main()
