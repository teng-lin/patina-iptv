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


RELEASE_AND_PILOT_IDS = {
    "linux-default-binary", "linux-embedded-pilot", "macos-package", "macos-embedded-pilot",
    "windows-package", "windows-embedded-pilot", "android-host", "android-tablet-pilot", "ios-host",
}
TEST_AND_TOOL_IDS = {
    "app-headless-test-suite", "guide-services-headless", "native-player-integration-tests",
    "preview-examples-and-shots", "ci-lint-and-contract-references",
}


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
        for entry in data["entries"] + data.get("non_consumers", []):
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
        data = json.loads(INVENTORY_PATH.read_text(encoding="utf-8"))
        entries = {e["id"] for e in data["entries"]}
        independent = {e["id"] for e in data.get("non_consumers", [])}
        self.assertEqual(entries | independent, RELEASE_AND_PILOT_IDS | TEST_AND_TOOL_IDS)
        self.assertTrue(entries.isdisjoint(independent))
        self.assertIn("guide-services-headless", independent)
        self.assertEqual({e["id"] for e in data["entries"]
                          if e["kind"] in ("platform-release", "pilot-build")}, RELEASE_AND_PILOT_IDS)
        self.assertCountEqual([reason.split()[0] for reason in blockers], entries)

    def test_non_consumer_requires_reviewable_evidence(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = self._stage_minimal_repo(Path(tmp))
            data = json.loads(INVENTORY_PATH.read_text(encoding="utf-8"))
            inventory = root / "inventory.json"
            rel = "crates/synthetic-host/src/probe.rs"
            source = root / rel
            source.parent.mkdir(parents=True)
            source.write_text("fn probe() {}", encoding="utf-8")
            proof = "probe-source.txt"
            shutil.copy2(source, root / proof)
            row = {
                "id": "synthetic-probe", "kind": "test-host", "entry_paths": [rel],
                "marker_checks": [{"path": rel, "substring": "fn probe()"}],
                "evidence_paths": [proof], "reason": "Standalone probe with no UI.",
            }
            rows = data.setdefault("non_consumers", [])
            rows.append(row)

            def verify(**changes):
                rows[-1] = {**row, **changes}
                inventory.write_text(json.dumps(data), encoding="utf-8")
                return retirement.verify(root, inventory)

            self.assertEqual(verify(), [])
            self.assertEqual(verify(kind="tooling"), [])
            for changes in (
                {"kind": "platform-release"}, {"kind": "pilot-build"},
                {"id": "linux-default-binary"}, {"id": "guide-services-headless"},
                {"reason": "  "}, {"entry_paths": []}, {"entry_paths": ["missing.rs"]},
                {"marker_checks": []}, {"marker_checks": [{"path": rel, "substring": "absent"}]},
                {"evidence_paths": []}, {"evidence_paths": ["missing.py"]},
            ):
                with self.subTest(changes=changes):
                    self.assertTrue(verify(**changes), changes)
            self.assertEqual(verify(), [])
            source.write_text("fn probe() { settings_view::layer (); }", encoding="utf-8")
            errors = verify()
            self.assertTrue(any(rel in error for error in errors), errors)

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
        with tempfile.TemporaryDirectory() as tmp:
            root = self._stage_minimal_repo(Path(tmp))
            data = json.loads(INVENTORY_PATH.read_text(encoding="utf-8"))
            host = next(e for e in data["entries"] if e["id"] == "linux-embedded-pilot")
            rel = "crates/synthetic-host/src/pages.rs"
            host["entry_paths"].append(rel)
            caller = root / rel
            caller.parent.mkdir(parents=True)
            caller.write_text("fn preview() { settings_view::layer(); }", encoding="utf-8")
            inventory = root / "inventory.json"
            inventory.write_text(json.dumps(data), encoding="utf-8")
            self.assertEqual(retirement.verify(root, inventory), [])
            host.update(retirement_ready=True, compile_status="tsx-verified",
                        artifact_status="tsx-release-verified", runtime_status="tsx-device-verified",
                        blocking_evidence=[])
            inventory.write_text(json.dumps(data), encoding="utf-8")
            errors = retirement.verify(root, inventory)
            self.assertTrue(any(rel in error for error in errors), errors)
            caller.write_text("fn preview() {}", encoding="utf-8")
            self.assertEqual(retirement.verify(root, inventory), [])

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

    def _native_control(self, data: dict) -> dict:
        host = next(e for e in data["entries"] if e["id"] == "linux-default-binary")
        host.update(settings_renderer="rust-native", compile_status="rust-native",
                    artifact_status="rust-native", runtime_status="rust-native",
                    retirement_ready=False, blocking_evidence=["Synthetic native control"])
        return host

    def test_native_host_cannot_claim_tsx_evidence(self) -> None:
        def relabel(data):
            host = self._native_control(data)
            host["runtime_status"] = "tsx-device-verified"

        errors = self._verify_mutated_inventory(relabel)
        self.assertTrue(any("inconsistent runtime" in e for e in errors), errors)

    def test_negative_control_missing_rust_renderer_file_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = self._stage_minimal_repo(Path(tmp))
            data = json.loads(INVENTORY_PATH.read_text(encoding="utf-8"))
            self._native_control(data)
            inventory = root / "inventory.json"
            inventory.write_text(json.dumps(data), encoding="utf-8")
            self.assertEqual(retirement.verify(root, inventory), [])
            (root / "crates/iptv-app/src/screens/settings_view/view.rs").unlink()
            errors = retirement.verify(root, inventory)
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
            self._native_control(data)["retirement_ready"] = True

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
        data = json.loads(INVENTORY_PATH.read_text(encoding="utf-8"))
        self.assertEqual(payload["remaining_blockers"], len(data["entries"]))
        self.assertCountEqual([b.split()[0] for b in payload["blockers"]],
                              [e["id"] for e in data["entries"]])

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
