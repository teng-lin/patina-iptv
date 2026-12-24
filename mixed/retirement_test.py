#!/usr/bin/env python3
"""Positive and fail-closed negative-control tests for mixed/retirement.py."""
from __future__ import annotations

import contextlib
import copy
import io
import json
from pathlib import Path
import shutil
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import retirement

REPO_ROOT = Path(__file__).resolve().parents[1]
INVENTORY_PATH = Path(__file__).resolve().parent / "retirement-inventory.json"


class SettingsRetirementGateTests(unittest.TestCase):
    def test_unqualified_tsx_only_inventory_still_requires_rollback(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = self._stage_minimal_repo(Path(tmp))
            data = json.loads(INVENTORY_PATH.read_text(encoding="utf-8"))
            for entry in data["entries"]:
                if entry["settings_renderer"] == "rust-native":
                    entry.update(settings_renderer="tsx-embedded", compile_status="tsx-unverified",
                                 artifact_status="tsx-unverified", runtime_status="tsx-unverified")
            inventory = root / "inventory.json"
            inventory.write_text(json.dumps(data), encoding="utf-8")
            self.assertEqual(retirement.verify(root, inventory), [])
            rel = data["rust_renderer_files"][0]
            (root / rel).unlink()
            errors = retirement.verify(root, inventory)
            self.assertTrue(any(f"renderer file, missing: {rel}" in e for e in errors), errors)

    def _verify_mutated_inventory(self, mutator) -> list[str]:
        data = json.loads(INVENTORY_PATH.read_text(encoding="utf-8"))
        mutated = copy.deepcopy(data)
        mutator(mutated)
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "retirement-inventory.json"
            path.write_text(json.dumps(mutated, indent=2), encoding="utf-8")
            return retirement.verify(REPO_ROOT, path)

    def _stage_minimal_repo(self, tmp: Path) -> Path:
        data = json.loads(INVENTORY_PATH.read_text(encoding="utf-8"))
        rels: set[str] = set(data["rust_renderer_files"])
        for exp in data["rust_renderer_exports"]:
            rels.add(exp["path"])
        for entry in data["entries"]:
            rels.update(entry["entry_paths"])
            rels.update(entry.get("evidence_paths") or [])
            for chk in entry.get("marker_checks") or []:
                rels.add(chk["path"])
        for rel in rels:
            src = REPO_ROOT / rel
            dst = tmp / rel
            dst.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(src, dst)
        return tmp

    def test_real_repo_passes_gate_and_blocks_renderer_deletion(self) -> None:
        errors = retirement.verify(REPO_ROOT, INVENTORY_PATH)
        self.assertEqual(errors, [], f"expected zero gate errors, got: {errors}")
        can_delete, blockers = retirement.can_delete_rust_settings_renderer(
            REPO_ROOT, INVENTORY_PATH
        )
        self.assertFalse(can_delete, "Rust Settings renderer must not be deletable yet")
        self.assertEqual(len(blockers), 14)
        self.assertTrue(any("guide-services-headless" in reason for reason in blockers))

    def test_direct_settings_caller_cannot_disappear_with_a_retired_host(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = self._stage_minimal_repo(Path(tmp))
            rel = "crates/synthetic-host/src/nested/preview.rs"
            caller = root / rel
            caller.parent.mkdir(parents=True)
            caller.write_text("fn preview() { settings_view::layer (); }", encoding="utf-8")
            errors = retirement.verify(root, INVENTORY_PATH)
            self.assertTrue(any(rel in error for error in errors), errors)
            caller.unlink()
            self.assertEqual(retirement.verify(root, INVENTORY_PATH), [])

    def test_ready_entry_cannot_still_mount_the_rust_settings_layer(self) -> None:
        def claim_ready(data: dict) -> None:
            host = next(e for e in data["entries"] if e["id"] == "preview-examples-and-shots")
            host.update(settings_renderer="tsx-embedded", retirement_ready=True,
                        compile_status="tsx-verified", artifact_status="tsx-release-verified",
                        runtime_status="tsx-device-verified", blocking_evidence=[],
                        evidence_paths=["tools/ui-shot.py"])

        errors = self._verify_mutated_inventory(claim_ready)
        self.assertTrue(any("test_support/pages.rs" in error for error in errors), errors)

    def test_new_mixed_host_requires_inventory(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = self._stage_minimal_repo(Path(tmp))
            manifest = root / "mixed" / "new-platform" / "nsh.json"
            manifest.parent.mkdir(parents=True)
            manifest.write_text("{}", encoding="utf-8")
            errors = retirement.verify(root, INVENTORY_PATH)
            self.assertTrue(any("mixed/new-platform/nsh.json" in e for e in errors), errors)

    def test_nested_mixed_host_manifest_requires_inventory(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = self._stage_minimal_repo(Path(tmp))
            manifest = root / "mixed" / "new-platform" / "screens" / "nsh.json"
            manifest.parent.mkdir(parents=True)
            manifest.write_text("{}", encoding="utf-8")
            errors = retirement.verify(root, INVENTORY_PATH)
            self.assertTrue(
                any("mixed/new-platform/screens/nsh.json" in e for e in errors),
                errors,
            )

    def test_ci_packaging_script_requires_inventory(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = self._stage_minimal_repo(Path(tmp))
            script = root / "tools" / "ci" / "package-newos.sh"
            script.parent.mkdir(parents=True, exist_ok=True)
            script.write_text("#!/bin/sh\n", encoding="utf-8")
            errors = retirement.verify(root, INVENTORY_PATH)
            self.assertTrue(
                any("tools/ci/package-newos.sh" in e for e in errors),
                errors,
            )

    def test_native_host_cannot_claim_tsx_evidence(self) -> None:
        def relabel(data):
            host = next(e for e in data["entries"] if e["id"] == "native-player-integration-tests")
            host["runtime_status"] = "tsx-device-verified"

        errors = self._verify_mutated_inventory(relabel)
        self.assertTrue(any("inconsistent runtime" in e for e in errors), errors)

    def test_negative_control_missing_rust_renderer_file_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = self._stage_minimal_repo(Path(tmp))
            (root / "crates/iptv-app/src/screens/settings_view/view.rs").unlink()
            errors = retirement.verify(root, INVENTORY_PATH)
            self.assertTrue(
                any("still-native host requires Rust Settings renderer file" in e for e in errors),
                errors,
            )

    def test_negative_control_missing_rust_layer_export_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = self._stage_minimal_repo(Path(tmp))
            sv = root / "crates/iptv-app/src/screens/settings_view.rs"
            sv.write_text(
                sv.read_text(encoding="utf-8").replace("pub(crate) use view::layer;", ""),
                encoding="utf-8",
            )
            errors = retirement.verify(root, INVENTORY_PATH)
            self.assertTrue(
                any("requires Rust Settings export" in e for e in errors),
                errors,
            )

    def test_negative_control_ready_claim_without_release_artifact_fails_closed(self) -> None:
        def mark_linux_pilot_ready(data: dict) -> None:
            for e in data["entries"]:
                if e["id"] == "linux-embedded-pilot":
                    e["retirement_ready"] = True
                    e["blocking_evidence"] = []

        errors = self._verify_mutated_inventory(mark_linux_pilot_ready)
        self.assertTrue(
            any("requires artifact_status='tsx-release-verified'" in e for e in errors),
            errors,
        )
        self.assertTrue(
            any("requires runtime_status='tsx-device-verified'" in e for e in errors),
            errors,
        )

    def test_negative_control_ready_claim_without_device_runtime_fails_closed(self) -> None:
        def mark_ready_headless_only(data: dict) -> None:
            for e in data["entries"]:
                if e["id"] == "linux-embedded-pilot":
                    e["retirement_ready"] = True
                    e["artifact_status"] = "tsx-release-verified"
                    e["blocking_evidence"] = []

        errors = self._verify_mutated_inventory(mark_ready_headless_only)
        self.assertTrue(
            any("requires runtime_status='tsx-device-verified'" in e for e in errors),
            errors,
        )

    def test_negative_control_ready_claim_on_still_native_host_fails_closed(self) -> None:
        def mark_native_ready(data: dict) -> None:
            for e in data["entries"]:
                if e["id"] == "native-player-integration-tests":
                    e["retirement_ready"] = True

        errors = self._verify_mutated_inventory(mark_native_ready)
        self.assertTrue(
            any("still-native host cannot claim retirement_ready=true" in e for e in errors),
            errors,
        )

    def test_negative_control_untracked_packaging_script_fails_closed(self) -> None:
        def drop_windows_pkg(data: dict) -> None:
            data["entries"] = [e for e in data["entries"] if e["id"] != "windows-package"]

        errors = self._verify_mutated_inventory(drop_windows_pkg)
        self.assertTrue(
            any("untracked host/package/example" in e and "package-windows.ps1" in e for e in errors),
            errors,
        )

    def test_negative_control_stale_entry_path_fails_closed(self) -> None:
        def corrupt_path(data: dict) -> None:
            data["entries"][0]["entry_paths"].append("tools/nonexistent-host.sh")

        errors = self._verify_mutated_inventory(corrupt_path)
        self.assertTrue(
            any("missing entry_path tools/nonexistent-host.sh" in e for e in errors),
            errors,
        )

    def test_negative_control_stripped_renderer_inventory_fails_closed(self) -> None:
        def strip_renderer_files(data: dict) -> None:
            data["rust_renderer_files"] = []

        errors = self._verify_mutated_inventory(strip_renderer_files)
        self.assertTrue(
            any("requires non-empty rust_renderer_files" in e for e in errors),
            errors,
        )

    def test_negative_control_require_ready_cli_fails_closed_while_blocked(self) -> None:
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            rc = retirement.main(["--require-ready", "--json"])
        self.assertEqual(rc, 1)
        payload = json.loads(buf.getvalue())
        self.assertTrue(payload["ok"])
        self.assertFalse(payload["can_delete"])
        self.assertEqual(payload["remaining_blockers"], 14)

    def test_negative_control_untracked_ci_package_script_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = self._stage_minimal_repo(Path(tmp))
            extra = root / "tools/ci/package-new.sh"
            extra.parent.mkdir(parents=True, exist_ok=True)
            extra.write_text("#!/usr/bin/env bash\n", encoding="utf-8")
            errors = retirement.verify(root, INVENTORY_PATH)
            self.assertTrue(
                any("untracked host/package/example" in e and "tools/ci/package-new.sh" in e for e in errors),
                errors,
            )

        def drop_linux_ci_pkg(data: dict) -> None:
            for e in data["entries"]:
                e["entry_paths"] = [p for p in e["entry_paths"] if p != "tools/ci/package-linux.sh"]

        errors = self._verify_mutated_inventory(drop_linux_ci_pkg)
        self.assertTrue(
            any("untracked host/package/example" in e and "tools/ci/package-linux.sh" in e for e in errors),
            errors,
        )

    def test_linux_release_verified_without_device_runtime_stays_blocked(self) -> None:
        data = json.loads(INVENTORY_PATH.read_text(encoding="utf-8"))
        for e in data["entries"]:
            if e["id"] == "linux-embedded-pilot":
                e["artifact_status"] = "tsx-release-verified"
                e["runtime_status"] = "tsx-headless-only"
                e["retirement_ready"] = False
                e["blocking_evidence"] = [
                    "Physical IME, assistive technology, and live VPN connection runtime checks remain unverified"
                ]
        with tempfile.TemporaryDirectory() as tmp:
            inv = Path(tmp) / "retirement-inventory.json"
            inv.write_text(json.dumps(data, indent=2), encoding="utf-8")
            errors = retirement.verify(REPO_ROOT, inv)
            self.assertEqual(errors, [])
            can_delete, blockers = retirement.can_delete_rust_settings_renderer(REPO_ROOT, inv)
            self.assertFalse(can_delete)
            self.assertTrue(
                any(
                    "linux-embedded-pilot" in b and "tsx-release-verified" in b and "tsx-headless-only" in b
                    for b in blockers
                ),
                blockers,
            )

    def test_artifact_verification_alone_never_qualifies_shipping_host(self) -> None:
        def promote_native_artifact_only(data: dict) -> None:
            host = next(e for e in data["entries"] if e["id"] == "linux-default-binary")
            host.update(settings_renderer="rust-native", compile_status="rust-native", runtime_status="rust-native")
            host["artifact_status"] = "tsx-release-verified"
            host["retirement_ready"] = True

        errors = self._verify_mutated_inventory(promote_native_artifact_only)
        self.assertTrue(any("inconsistent artifact status" in e for e in errors), errors)
        self.assertTrue(any("still-native host cannot claim retirement_ready=true" in e for e in errors), errors)

        def promote_shipping_without_device_runtime(data: dict) -> None:
            host = next(e for e in data["entries"] if e["id"] == "linux-default-binary")
            host["settings_renderer"] = "tsx-embedded"
            host["compile_status"] = "tsx-verified"
            host["artifact_status"] = "tsx-release-verified"
            host["runtime_status"] = "tsx-headless-only"
            host["retirement_ready"] = True
            host["evidence_paths"] = ["tools/ci/linux-release-host.py"]
            host["blocking_evidence"] = []

        errors = self._verify_mutated_inventory(promote_shipping_without_device_runtime)
        self.assertTrue(
            any("linux-default-binary" in e and "requires runtime_status='tsx-device-verified'" in e for e in errors),
            errors,
        )


if __name__ == "__main__":
    unittest.main()
