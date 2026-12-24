#!/usr/bin/env python3
"""Positive synthetic fixture and fail-closed negative-control tests for mixed/rollout.py."""
from __future__ import annotations

import contextlib
import io
import hashlib
import json
from pathlib import Path
import shutil
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import rollout

REPO_ROOT = Path(__file__).resolve().parents[1]
INVENTORY_PATH = Path(__file__).resolve().parent / "retirement-inventory.json"


class StagedRolloutPolicyTests(unittest.TestCase):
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
        rels.add("nsh.rev")
        rels.update(str(f.relative_to(REPO_ROOT)) for f in (REPO_ROOT / "tools/ci/previous-tsx").iterdir())
        for rel in rels:
            src = REPO_ROOT / rel
            dst = tmp / rel
            dst.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(src, dst)
        return tmp

    def _make_linux_ready_fixture(self, tmp: Path) -> tuple[Path, Path, Path]:
        """Stage a synthetic repo where ONLY Linux release host has full evidence + rollback."""
        root = self._stage_minimal_repo(tmp)
        ev_dir = root / "target" / "synthetic-evidence"
        ev_dir.mkdir(parents=True, exist_ok=True)
        release_ev = ev_dir / "linux-release-qa.txt"
        rollback_ev = ev_dir / "linux-rollback-qa.txt"
        release_ev.write_text("synthetic linux release + device verification\n", encoding="utf-8")
        rollback_ev.write_text("synthetic linux revert + isolated fallback verification\n", encoding="utf-8")

        data = json.loads(INVENTORY_PATH.read_text(encoding="utf-8"))
        for entry in data["entries"]:
            if entry["id"] == "linux-default-binary":
                entry["settings_renderer"] = "tsx-embedded"
                entry["compile_status"] = "tsx-verified"
                entry["artifact_status"] = "tsx-release-verified"
                entry["runtime_status"] = "tsx-device-verified"
                entry["retirement_ready"] = True
                entry["evidence_paths"] = ["target/synthetic-evidence/linux-release-qa.txt"]
                entry["blocking_evidence"] = []

        inv_path = root / "mixed" / "retirement-inventory.json"
        inv_path.parent.mkdir(parents=True, exist_ok=True)
        inv_path.write_text(json.dumps(data, indent=2), encoding="utf-8")

        rb_json = root / "target" / "synthetic-evidence" / "rollback.json"
        rb_json.write_text(
            json.dumps(
                {
                    "platform": "linux",
                    "tested": True,
                    "renderer": "previous-tsx",
                    "js_sha256": hashlib.sha256(rollout.verified_files("linux", root)["js"]).hexdigest(),
                    "same_profile_restart_verified": True,
                    "isolated_package_fallback_verified": True,
                    "evidence_paths": ["target/synthetic-evidence/linux-rollback-qa.txt"],
                },
                indent=2,
            ),
            encoding="utf-8",
        )
        return root, inv_path, rb_json

    def test_real_repo_holds_all_platforms_and_distinguishes_pilot_from_release(self) -> None:
        report = rollout.evaluate_all(REPO_ROOT, INVENTORY_PATH)
        self.assertTrue(report["ok"])
        self.assertFalse(report["global_rust_renderer_deletable"])
        by_name = {p["platform"]: p for p in report["platforms"]}
        self.assertEqual(set(by_name), {"linux", "macos", "windows", "android", "ios"})
        for name, item in by_name.items():
            self.assertFalse(item["eligible"], f"{name} must not be eligible on current repo")
            self.assertEqual(item["recommendation"], "hold-release")
            self.assertEqual(item["release_host"]["settings_renderer"], "tsx-embedded")
            self.assertTrue(item["rollback_target_intact"])
            self.assertFalse(item["rollback_tested"])
        # Pilot builds are tracked separately from release hosts.
        self.assertEqual(by_name["linux"]["pilot_build"]["settings_renderer"], "tsx-embedded")
        self.assertEqual(by_name["android"]["pilot_build"]["id"], "android-tablet-pilot")
        self.assertIsNone(by_name["ios"]["pilot_build"])

        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            rc = rollout.main(["--platform", "linux", "--require-eligible", "--json"])
        self.assertEqual(rc, 1)
        payload = json.loads(buf.getvalue())
        self.assertTrue(payload["ok"])
        self.assertFalse(payload["platforms"][0]["eligible"])

    def test_positive_synthetic_fixture_allows_single_host_without_unrelated_blockers(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root, inv_path, rb_json = self._make_linux_ready_fixture(Path(tmp))
            report = rollout.evaluate_all(root, inv_path, rollback_evidence_path=rb_json)
            self.assertTrue(report["ok"])
            self.assertFalse(
                report["global_rust_renderer_deletable"],
                "global Rust renderer deletion must stay blocked while other hosts are rust-native",
            )
            by_name = {p["platform"]: p for p in report["platforms"]}
            self.assertTrue(by_name["linux"]["eligible"], by_name["linux"]["blockers"])
            self.assertEqual(by_name["linux"]["recommendation"], "switch-eligible")
            for other in ("macos", "windows", "android", "ios"):
                self.assertFalse(by_name[other]["eligible"], other)

    def test_rollback_needs_pinned_bytes_and_profile_restart(self):
        with tempfile.TemporaryDirectory() as tmp:
            root, inventory, proof = self._make_linux_ready_fixture(Path(tmp))
            original = json.loads(proof.read_text())
            for key, value in (("js_sha256", "0" * 64), ("renderer", "rust"),
                               ("same_profile_restart_verified", False)):
                with self.subTest(key=key):
                    proof.write_text(json.dumps({**original, key: value}))
                    self.assertFalse(rollout.evaluate_platform(root, inventory, "linux",
                                     rollback_evidence_path=proof)["eligible"])
            proof.write_text(json.dumps(original))
            (root / "tools/ci/previous-tsx/desktop.js.xz").unlink()
            result = rollout.evaluate_platform(root, inventory, "linux", rollback_evidence_path=proof)
            self.assertFalse(result["eligible"])
            self.assertFalse(result["rollback_target_intact"])

    def test_negative_control_missing_rollback_evidence_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root, inv_path, _ = self._make_linux_ready_fixture(Path(tmp))
            res = rollout.evaluate_platform(root, inv_path, "linux", rollback_evidence_path=None)
            self.assertTrue(res["ok"])
            self.assertFalse(res["eligible"])
            self.assertTrue(any("tested rollback evidence" in b for b in res["blockers"]))

    def test_negative_control_wrong_platform_rollback_evidence_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root, inv_path, rb_json = self._make_linux_ready_fixture(Path(tmp))
            bad = json.loads(rb_json.read_text(encoding="utf-8"))
            bad["platform"] = "macos"
            rb_json.write_text(json.dumps(bad), encoding="utf-8")
            res = rollout.evaluate_platform(root, inv_path, "linux", rollback_evidence_path=rb_json)
            self.assertFalse(res["eligible"])
            self.assertTrue(any("platform mismatch" in b for b in res["blockers"]))

    def test_negative_control_unverified_package_fallback_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root, inv_path, rb_json = self._make_linux_ready_fixture(Path(tmp))
            bad = json.loads(rb_json.read_text(encoding="utf-8"))
            bad["isolated_package_fallback_verified"] = False
            rb_json.write_text(json.dumps(bad), encoding="utf-8")
            res = rollout.evaluate_platform(root, inv_path, "linux", rollback_evidence_path=rb_json)
            self.assertFalse(res["eligible"])
            self.assertTrue(
                any("isolated_package_fallback_verified=true" in b for b in res["blockers"])
            )

    def test_negative_control_pilot_ready_does_not_qualify_release_host(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root, inv_path, rb_json = self._make_linux_ready_fixture(Path(tmp))
            data = json.loads(INVENTORY_PATH.read_text(encoding="utf-8"))
            for entry in data["entries"]:
                if entry["id"] == "linux-default-binary":
                    entry.update(
                        settings_renderer="rust-native",
                        compile_status="rust-native",
                        artifact_status="rust-native",
                        runtime_status="rust-native",
                        retirement_ready=False,
                        blocking_evidence=["Synthetic native release host"],
                    )
                if entry["id"] == "linux-embedded-pilot":
                    entry["artifact_status"] = "tsx-release-verified"
                    entry["runtime_status"] = "tsx-device-verified"
                    entry["retirement_ready"] = True
                    entry["blocking_evidence"] = []
            inv_path.write_text(json.dumps(data, indent=2), encoding="utf-8")
            res = rollout.evaluate_platform(root, inv_path, "linux", rollback_evidence_path=rb_json)
            self.assertTrue(res["ok"])
            self.assertFalse(res["eligible"])
            self.assertTrue(
                any("pilot readiness does not substitute for release host" in b for b in res["blockers"])
            )

    def test_negative_control_headless_only_or_debug_only_release_host_fails_closed(self) -> None:
        for field, bad_value, expected in (
            ("artifact_status", "tsx-debug-only", "artifact_status='tsx-release-verified'"),
            ("runtime_status", "tsx-headless-only", "runtime_status='tsx-device-verified'"),
        ):
            with tempfile.TemporaryDirectory() as tmp:
                root, inv_path, rb_json = self._make_linux_ready_fixture(Path(tmp))
                data = json.loads(inv_path.read_text(encoding="utf-8"))
                for entry in data["entries"]:
                    if entry["id"] == "linux-default-binary":
                        entry[field] = bad_value
                        entry["retirement_ready"] = False
                        entry["blocking_evidence"] = ["missing release/device verification"]
                inv_path.write_text(json.dumps(data, indent=2), encoding="utf-8")
                res = rollout.evaluate_platform(
                    root, inv_path, "linux", rollback_evidence_path=rb_json
                )
                self.assertTrue(res["ok"])
                self.assertFalse(res["eligible"])
                self.assertTrue(any(expected in b for b in res["blockers"]), res["blockers"])

    def test_missing_native_developer_source_still_breaks_inventory(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root, inv_path, rb_json = self._make_linux_ready_fixture(Path(tmp))
            (root / "crates/iptv-app/src/screens/settings_view/view.rs").unlink()
            res = rollout.evaluate_platform(root, inv_path, "linux", rollback_evidence_path=rb_json)
            self.assertFalse(res["eligible"])
            self.assertFalse(res["ok"])

    def test_negative_control_malformed_or_outside_repo_rollback_evidence_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root, inv_path, rb_json = self._make_linux_ready_fixture(Path(tmp))
            original = json.loads(rb_json.read_text())
            rb_json.write_text('{"platforms": []}', encoding="utf-8")
            res = rollout.evaluate_platform(root, inv_path, "linux", rollback_evidence_path=rb_json)
            self.assertFalse(res["eligible"])
            self.assertTrue(any("must be a JSON object" in b for b in res["blockers"]))

            (root / "empty.log").touch()
            for invalid in ("/etc/hosts", "empty.log", "crates/iptv-app/src/screens/settings_view/view.rs"):
                with self.subTest(invalid=invalid):
                    rb_json.write_text(json.dumps(dict(original, evidence_paths=[invalid])), encoding="utf-8")
                    res = rollout.evaluate_platform(root, inv_path, "linux", rollback_evidence_path=rb_json)
                    self.assertFalse(res["eligible"])
                    self.assertTrue(any("invalid rollback evidence_path" in b for b in res["blockers"]))

    def test_negative_control_missing_inventory_and_unknown_platform_fail_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            missing = Path(tmp) / "does-not-exist.json"
            res = rollout.evaluate_platform(REPO_ROOT, missing, "linux")
            self.assertFalse(res["ok"])
            self.assertFalse(res["eligible"])
        bad_plat = rollout.evaluate_platform(REPO_ROOT, INVENTORY_PATH, "beos")
        self.assertFalse(bad_plat["ok"])
        self.assertFalse(bad_plat["eligible"])


if __name__ == "__main__":
    unittest.main()
