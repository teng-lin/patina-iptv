#!/usr/bin/env python3
"""Unit tests for tools/ci/boundary-delay-sweep.py and its workflow contract."""
from __future__ import annotations

import importlib.util
import io
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]


def load_sweep():
    spec = importlib.util.spec_from_file_location(
        "boundary_delay_sweep",
        ROOT / "tools/ci/boundary-delay-sweep.py",
    )
    mod = importlib.util.module_from_spec(spec)
    # Register in sys.modules before exec so @dataclass can resolve annotations.
    import sys
    sys.modules[spec.name] = mod
    spec.loader.exec_module(mod)
    return mod


sweep = load_sweep()


class ChangedFileMapping(unittest.TestCase):
    def test_casting_screen_maps_to_cast_and_source_preparation(self):
        pairs = sweep.map_changed_files(["crates/iptv-app/src/stores/cast.rs"])
        self.assertIn(("casting", "cast"), pairs)
        self.assertIn(("casting", "source_preparation"), pairs)
        self.assertIn(("ipad_windows", "source_preparation"), pairs)
        self.assertIn(("multiview_menu", "source_preparation"), pairs)

    def test_shared_recordings_maps_to_playback_delay_modules(self):
        pairs = sweep.map_changed_files(["crates/iptv-runtime/src/recordings/shared.rs"])
        modules = {mod for mod, _ in pairs}
        ops = {op for _, op in pairs}
        self.assertEqual(
            ops, {"source_preparation", "playback_retirement", "live_viewing_capacity"}
        )
        for module in ("cov_nav", "guide_player_windows"):
            self.assertIn((module, "playback_retirement"), pairs)
            self.assertIn((module, "live_viewing_capacity"), pairs)
        self.assertTrue({"casting", "ipad_windows", "multiview_menu", "tv_player", "recordings"} <= modules)

    def test_app_test_file_maps_directly_and_skips_non_scenarios(self):
        pairs = sweep.map_changed_files([
            "crates/iptv-app/tests/app/casting.rs",
            "crates/iptv-app/tests/app/store_latency.rs",
            "crates/iptv-app/tests/app/architecture.rs",
            "crates/iptv-app/tests/app/isolated.rs",
            "crates/iptv-app/tests/app/catalog_lint.rs",
        ])
        self.assertIn(("casting", "cast"), pairs)
        self.assertIn(("casting", "source_preparation"), pairs)
        self.assertIn(("store_latency", "store_results"), pairs)
        modules = {mod for mod, _ in pairs}
        self.assertNotIn("architecture", modules)
        self.assertNotIn("isolated", modules)
        self.assertNotIn("catalog_lint", modules)

    def test_unrelated_files_produce_no_targets(self):
        pairs = sweep.map_changed_files([
            "README.md",
            "docs/development.md",
            "tools/ci/lint.sh",
            "hosts/android/app/build.gradle.kts",
        ])
        self.assertEqual(pairs, [])

    def test_duplicate_mappings_are_deduplicated_in_order(self):
        pairs = sweep.map_changed_files([
            "crates/iptv-app/src/stores/cast.rs",
            "crates/iptv-runtime/src/cast/pairing.rs",
            "crates/iptv-app/tests/app/casting.rs",
        ])
        self.assertEqual(len(pairs), len(set(pairs)))

    def test_iptv_net_vod_library_and_import_paths_map_to_expected_seams(self):
        resolver_pairs = sweep.map_changed_files(["crates/iptv-net/src/public_resolver.rs"])
        self.assertEqual(
            resolver_pairs,
            [
                ("boundary_delay", "dns"),
                ("foundation_repair", "dns"),
                ("phone_windows", "dns"),
                ("stalker_cancel", "dns"),
            ],
        )

        dns_delay_pairs = sweep.map_changed_files(["crates/iptv-net/src/dns_delay.rs"])
        self.assertEqual(dns_delay_pairs, resolver_pairs)

        client_pairs = sweep.map_changed_files(["crates/iptv-net/src/client.rs"])
        self.assertIn(("foundation_repair", "dns"), client_pairs)
        self.assertIn(("cold_start_slow_provider", "source_preparation"), client_pairs)
        self.assertNotIn(("boundary_delay", "dns"), client_pairs)
        self.assertNotIn(("guide_check_recovery", "dns"), client_pairs)

        playback_net_pairs = sweep.map_changed_files(["crates/iptv-net/src/playback/hls.rs"])
        self.assertIn(("tv_player", "source_preparation"), playback_net_pairs)
        self.assertIn(("recordings", "source_preparation"), playback_net_pairs)
        self.assertNotIn(("boundary_delay", "dns"), playback_net_pairs)

        vod_test_only = sweep.map_changed_files(["crates/iptv-app/tests/app/vod_library.rs"])
        self.assertEqual(
            vod_test_only,
            [
                ("vod_library", "source_preparation"),
                ("vod_library", "store_results"),
            ],
        )
        self.assertIn("vod_library", sweep.NIGHTLY_SWEEP_TARGETS["source_preparation"])
        self.assertIn("vod_library", sweep.NIGHTLY_SWEEP_TARGETS["store_results"])

        for vod_path in (
            "crates/iptv-runtime/src/vod.rs",
            "crates/iptv-runtime/src/vod/catalog.rs",
            "crates/iptv-import/src/on_demand.rs",
            "crates/iptv-runtime/src/storage.rs",
        ):
            with self.subTest(vod_path=vod_path):
                pairs = sweep.map_changed_files([vod_path])
                self.assertIn(("vod_library", "store_results"), pairs)
                self.assertIn(("vod_library", "source_preparation"), pairs)

        boundary_test_pairs = sweep.map_changed_files(["crates/iptv-app/tests/app/boundary_delay.rs"])
        self.assertEqual(
            [op for mod, op in boundary_test_pairs if mod == "boundary_delay"],
            list(sweep.KNOWN_OPERATIONS),
        )

        for path in (
            "crates/iptv-runtime/src/data/progress.rs",
            "crates/iptv-runtime/src/data/refresh_scheduler.rs",
            "crates/iptv-runtime/src/import_state.rs",
            "crates/iptv-runtime/src/guides.rs",
            "crates/iptv-import/src/catalog.rs",
        ):
            with self.subTest(path=path):
                pairs = sweep.map_changed_files([path])
                self.assertIn(("cold_start", "import_publication"), pairs)
                self.assertIn(("library_refresh", "import_publication"), pairs)

        non_import_data_pairs = sweep.map_changed_files(["crates/iptv-runtime/src/data/pages.rs"])
        self.assertIn(("vod_library", "store_results"), non_import_data_pairs)
        self.assertNotIn(("cold_start", "import_publication"), non_import_data_pairs)

    def test_all_configured_modules_and_rule_paths_exist_in_repo(self):
        for op, modules in sweep.NIGHTLY_SWEEP_TARGETS.items():
            for module in modules:
                with self.subTest(operation=op, module=module):
                    self.assertTrue(
                        (ROOT / f"crates/iptv-app/tests/app/{module}.rs").is_file(),
                        f"missing app scenario module: {module}",
                    )
        for rule in sweep.CHANGED_FILE_RULES:
            for module in rule.modules:
                with self.subTest(rule=rule.prefixes[0], module=module):
                    self.assertTrue(
                        (ROOT / f"crates/iptv-app/tests/app/{module}.rs").is_file(),
                        f"missing mapped module: {module}",
                    )
            for prefix in rule.prefixes:
                with self.subTest(prefix=prefix):
                    target = ROOT / prefix.rstrip("/")
                    self.assertTrue(target.exists(), f"missing mapped source path: {prefix}")


class TargetPlanning(unittest.TestCase):
    def test_parse_delay_list_and_operations(self):
        self.assertEqual(sweep.parse_delay_list("250, 1000, 250"), [250, 1000])
        self.assertEqual(sweep.parse_operations("all", "nightly"), sweep.DEFAULT_NIGHTLY_OPERATIONS)
        self.assertEqual(sweep.parse_operations("all", "pr"), sweep.KNOWN_OPERATIONS)
        self.assertEqual(sweep.parse_operations("cast,source_preparation", "nightly"), ("cast", "source_preparation"))
        with self.assertRaises(ValueError):
            sweep.parse_delay_list("abc")
        with self.assertRaises(ValueError):
            sweep.parse_operations("nonexistent_seam", "nightly")

    def test_build_targets_nightly_with_and_without_filter(self):
        targets = sweep.build_targets(
            mode="nightly",
            delays_ms=[250, 1000],
            operations=("cast",),
        )
        self.assertEqual(len(targets), 2)
        self.assertEqual([(t.module, t.operation, t.delay_ms) for t in targets], [
            ("casting", "cast", 250),
            ("casting", "cast", 1000),
        ])

        filtered = sweep.build_targets(
            mode="nightly",
            delays_ms=[250],
            operations=("cast",),
            filter_expr="casting::airplay_handoff",
        )
        self.assertEqual(len(filtered), 1)
        self.assertEqual(filtered[0].filter_expr, "casting::airplay_handoff")
        self.assertEqual(filtered[0].module, "casting")

    def test_build_cargo_command_and_env(self):
        target = sweep.SweepTarget(
            module="casting",
            filter_expr="casting::",
            operation="cast",
            delay_ms=250,
            phase="native.load",
        )
        cmd = sweep.build_cargo_command(target, test_threads=4)
        self.assertIn("--locked", cmd)
        self.assertIn("iptv-runtime/test-support,iptv-app/test-support", cmd)
        self.assertIn("--test", cmd)
        self.assertIn("app", cmd)
        self.assertIn("casting::", cmd)
        self.assertIn("--test-threads=4", cmd)

        log_dir = Path("/tmp/synthetic-logs")
        env = sweep.build_target_env(
            target,
            log_dir,
            base_env={
                "PATH": "/usr/bin",
                "IPTV_TEST_BOUNDARY_DELAY_OCCURRENCE": "9",
                "IPTV_TEST_BOUNDARY_DELAY": "ms=1",
            },
        )
        self.assertEqual(env[sweep.DELAY_MS_ENV], "250")
        self.assertEqual(env[sweep.OPERATION_SELECTOR_ENV], "cast")
        self.assertEqual(env[sweep.PHASE_SELECTOR_ENV], "native.load")
        self.assertEqual(env[sweep.LOG_ENV], str(log_dir))
        self.assertNotIn("IPTV_TEST_BOUNDARY_DELAY_OCCURRENCE", env)
        self.assertNotIn("IPTV_TEST_BOUNDARY_DELAY", env)


class HitClassification(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.log_dir = Path(self._tmp.name)

    def _write_jsonl(self, filename: str, records: list[dict | str]) -> None:
        lines = [
            rec if isinstance(rec, str) else json.dumps(rec)
            for rec in records
        ]
        (self.log_dir / filename).write_text("\n".join(lines) + "\n", encoding="utf-8")

    def test_zero_hits_is_classified_as_not_covered_never_passed(self):
        target = sweep.SweepTarget("casting", "casting::", "cast", 250)
        stdout = (
            "running 2 tests\n"
            "test casting::scenario_alpha ... ok\n"
            "test casting::scenario_beta ... ok\n"
            "test result: ok. 2 passed; 0 failed; 0 ignored\n"
        )
        result = sweep.classify_target_run(target, 0, stdout, "", self.log_dir, duration_s=1.2)
        self.assertEqual(result["status"], "not_covered")
        self.assertEqual(result["label"], "not covered (0 hits)")
        self.assertEqual(result["counts"]["passed_covered"], 0)
        self.assertEqual(result["counts"]["not_covered"], 2)
        for sc in result["scenarios"]:
            self.assertEqual(sc["status"], "not_covered")
            self.assertEqual(sc["label"], "not covered (0 hits)")
            self.assertFalse(sc["covered"])

    def test_mixed_covered_uncovered_and_failed_scenarios(self):
        self._write_jsonl("casting-scenario_covered.jsonl", [
            {
                "scenario": "casting::scenario_covered",
                "operation": "cast",
                "phase": "native.load",
                "occurrence": 1,
                "delay_ms": 250,
                "armed_at_ms": 1000,
                "outcome": "completed",
            },
            {
                "scenario": "casting::scenario_covered",
                "operation": "cast",
                "phase": "native.retire",
                "occurrence": 1,
                "delay_ms": 250,
                "armed_at_ms": 1300,
                "outcome": "cancelled",
            },
            # Different operation must not count toward 'cast' coverage.
            {
                "scenario": "casting::scenario_uncovered",
                "operation": "source_preparation",
                "phase": "cast_return",
                "surface": 0,
                "occurrence": 1,
                "delay_ms": 250,
                "armed_at_ms": 1400,
                "outcome": "completed",
            },
            "not-valid-json",
        ])
        target = sweep.SweepTarget("casting", "casting::", "cast", 250)
        stdout = (
            "test casting::scenario_covered ... ok\n"
            "test casting::scenario_uncovered ... ok\n"
            "test casting::scenario_failed ... FAILED\n"
            "test casting::scenario_ignored ... ignored\n"
        )
        result = sweep.classify_target_run(target, 101, stdout, "", self.log_dir, duration_s=3.4)
        self.assertEqual(result["status"], "failed")
        self.assertEqual(result["total_hits"], 2)
        self.assertEqual(result["completed_hits"], 1)
        self.assertEqual(result["cancelled_hits"], 1)
        self.assertEqual(result["malformed_log_lines"], 1)
        self.assertEqual(result["counts"], {
            "executed": 3,
            "passed_covered": 1,
            "not_covered": 1,
            "failed": 1,
            "ignored": 1,
        })
        by_name = {s["scenario"]: s for s in result["scenarios"]}
        self.assertEqual(by_name["casting::scenario_covered"]["label"], "passed (covered)")
        self.assertEqual(by_name["casting::scenario_covered"]["phases"], ["native.load", "native.retire"])
        self.assertEqual(by_name["casting::scenario_uncovered"]["label"], "not covered (0 hits)")
        self.assertEqual(by_name["casting::scenario_failed"]["label"], "failed")
        self.assertEqual(by_name["casting::scenario_ignored"]["label"], "ignored")

    def test_covered_pass_produces_markdown_and_json_summary(self):
        self._write_jsonl("ipad_windows-reauth.jsonl", [
            {
                "scenario": "ipad_windows::reauth",
                "operation": "source_preparation",
                "phase": "reauthorize",
                "surface": 0,
                "occurrence": 1,
                "delay_ms": 250,
                "armed_at_ms": 2000,
                "outcome": "completed",
            },
        ])
        target = sweep.SweepTarget("ipad_windows", "ipad_windows::", "source_preparation", 250)
        stdout = "test ipad_windows::reauth ... ok\n"
        result = sweep.classify_target_run(target, 0, stdout, "", self.log_dir, duration_s=0.8)
        self.assertEqual(result["status"], "passed")
        report = sweep.summarize_results("pr", [result], changed_files=["crates/iptv-runtime/src/recordings/shared.rs"])
        md = sweep.render_markdown_summary(report)
        self.assertIn("Boundary Delay Sweep (`pr`)", md)
        self.assertIn("passed (covered)", md)
        self.assertIn("`ipad_windows::`", md)
        self.assertNotIn("### Failed scenarios", md)
        self.assertNotIn("### Uncovered targets", md)


class CliExecution(unittest.TestCase):
    def test_cli_pr_mode_with_mocked_cargo_writes_json_and_step_summary(self):
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            log_root = tmp_path / "logs"
            json_out = tmp_path / "report.json"
            step_summary = tmp_path / "summary.md"

            def fake_run(cmd, cwd=None, env=None, capture_output=True, text=True):
                # Write a hit record for one scenario, leave the second uncovered.
                log_dir = Path(env[sweep.LOG_ENV])
                log_dir.mkdir(parents=True, exist_ok=True)
                (log_dir / "casting-hit.jsonl").write_text(
                    json.dumps({
                        "scenario": "casting::hit_one",
                        "operation": env[sweep.OPERATION_SELECTOR_ENV],
                        "phase": "native.load",
                        "occurrence": 1,
                        "delay_ms": int(env[sweep.DELAY_MS_ENV]),
                        "armed_at_ms": 1234,
                        "outcome": "completed",
                    }) + "\n",
                    encoding="utf-8",
                )
                return subprocess.CompletedProcess(
                    cmd,
                    0,
                    stdout="test casting::hit_one ... ok\ntest casting::miss_one ... ok\n",
                    stderr="",
                )

            with (
                patch.object(sweep.subprocess, "run", side_effect=fake_run),
                patch.dict(os.environ, {"GITHUB_STEP_SUMMARY": str(step_summary)}),
                patch("sys.stdout", new_callable=io.StringIO),
            ):
                rc = sweep.main([
                    "--mode", "pr",
                    "--changed-files", "crates/iptv-app/tests/app/casting.rs",
                    "--operation", "cast",
                    "--delay-ms", "250",
                    "--log-dir", str(log_root),
                    "--json-out", str(json_out),
                    "--skip-build",
                ])

            self.assertEqual(rc, 0)
            report = json.loads(json_out.read_text(encoding="utf-8"))
            self.assertEqual(report["summary"]["scenarios_passed_covered"], 1)
            self.assertEqual(report["summary"]["scenarios_not_covered"], 1)
            self.assertEqual(report["summary"]["scenarios_failed"], 0)
            summary_text = step_summary.read_text(encoding="utf-8")
            self.assertIn("passed (covered)", summary_text)
            self.assertIn("not covered (0 hits)", summary_text)

    def test_report_only_returns_zero_on_failure_while_default_returns_one(self):
        def fake_fail(cmd, cwd=None, env=None, capture_output=True, text=True):
            return subprocess.CompletedProcess(
                cmd,
                101,
                stdout="test casting::racy_case ... FAILED\n",
                stderr="",
            )

        with tempfile.TemporaryDirectory() as tmp:
            for report_only, expected_rc in ((True, 0), (False, 1)):
                args = [
                    "--mode", "nightly",
                    "--operation", "cast",
                    "--delay-ms", "250",
                    "--log-dir", tmp,
                    "--skip-build",
                ]
                if report_only:
                    args.append("--report-only")
                with (
                    patch.object(sweep.subprocess, "run", side_effect=fake_fail),
                    patch("sys.stdout", new_callable=io.StringIO),
                ):
                    self.assertEqual(sweep.main(args), expected_rc)

    def test_plan_only_with_base_ref_on_synthetic_git_repo(self):
        with tempfile.TemporaryDirectory() as tmp:
            repo = Path(tmp)
            env = {
                "PATH": os.environ["PATH"],
                "HOME": str(repo),
                "GIT_CONFIG_NOSYSTEM": "1",
                "GIT_AUTHOR_NAME": "Synthetic",
                "GIT_AUTHOR_EMAIL": "synthetic@example.test",
                "GIT_COMMITTER_NAME": "Synthetic",
                "GIT_COMMITTER_EMAIL": "synthetic@example.test",
            }
            subprocess.run(["git", "-C", str(repo), "init", "--quiet"], env=env, check=True)
            target_file = repo / "crates/iptv-app/src/stores/cast.rs"
            target_file.parent.mkdir(parents=True)
            target_file.write_text("// base\n", encoding="utf-8")
            subprocess.run(["git", "-C", str(repo), "add", "."], env=env, check=True)
            subprocess.run(["git", "-C", str(repo), "commit", "--quiet", "-m", "base"], env=env, check=True)
            base_sha = subprocess.run(
                ["git", "-C", str(repo), "rev-parse", "HEAD"],
                env=env,
                check=True,
                capture_output=True,
                text=True,
            ).stdout.strip()
            target_file.write_text("// changed\n", encoding="utf-8")
            subprocess.run(["git", "-C", str(repo), "commit", "--quiet", "-am", "change"], env=env, check=True)

            changed = sweep.changed_files_from_git(base_sha, root=repo)
            self.assertEqual(changed, ["crates/iptv-app/src/stores/cast.rs"])


class WorkflowContract(unittest.TestCase):
    def setUp(self):
        self.workflow = (ROOT / ".github/workflows/boundary-delay-sweep.yml").read_text(encoding="utf-8")

    def test_triggers_permissions_and_report_only_isolation(self):
        self.assertIn("schedule:", self.workflow)
        self.assertIn("cron:", self.workflow)
        self.assertIn("workflow_dispatch:", self.workflow)
        for field in ("operation:", "delay_ms:", "filter:"):
            self.assertIn(field, self.workflow)
        self.assertIn("pull_request:", self.workflow)
        self.assertIn("permissions: {}", self.workflow)
        self.assertIn("contents: read", self.workflow)
        self.assertNotIn("write", self.workflow)
        self.assertIn("continue-on-error: true", self.workflow)
        self.assertIn("--report-only", self.workflow)
        # Must stay strictly outside the required Validation merge gate.
        validation = (ROOT / ".github/workflows/validation.yml").read_text(encoding="utf-8")
        self.assertNotIn("boundary-delay-sweep", validation)

    def test_reuses_setup_and_uploads_artifacts_always_for_seven_days(self):
        self.assertIn("uses: ./.github/actions/setup", self.workflow)
        self.assertIn("uses: actions/upload-artifact@ea165f8d65b6e75b540449e92b4886f43607fa02", self.workflow)
        self.assertIn("if: always()", self.workflow)
        self.assertIn("retention-days: 7", self.workflow)
        # Inputs are passed through env, never interpolated directly in shell run blocks.
        for run_block in re.findall(r"run: \|\n((?:          .*\n)+)", self.workflow):
            self.assertNotIn("${{", run_block)

    def test_known_operations_match_rust_seam_definitions_and_workflow_options(self):
        def strip_rust_comments(text: str) -> str:
            out = []
            i = 0
            n = len(text)
            block_depth = 0
            in_str = False
            while i < n:
                ch = text[i]
                nxt = text[i + 1] if i + 1 < n else ""
                if block_depth > 0:
                    if ch == "/" and nxt == "*":
                        block_depth += 1
                        i += 2
                    elif ch == "*" and nxt == "/":
                        block_depth -= 1
                        i += 2
                    else:
                        if ch == "\n":
                            out.append("\n")
                        i += 1
                    continue
                if in_str:
                    out.append(ch)
                    if ch == "\\" and i + 1 < n:
                        out.append(nxt)
                        i += 2
                        continue
                    if ch == '"':
                        in_str = False
                    i += 1
                    continue
                if ch == "/" and nxt == "/":
                    while i < n and text[i] != "\n":
                        i += 1
                    continue
                if ch == "/" and nxt == "*":
                    block_depth = 1
                    i += 2
                    continue
                if ch == '"':
                    in_str = True
                out.append(ch)
                i += 1
            return "".join(out)

        pattern = re.compile(
            r'(?:boundary_delay::wait(?:_cancellable)?|wait_boundary_delay)\(\s*"([a-z0-9_]+)"'
        )
        # Negative check: commented-out hooks must not be counted.
        commented = (
            '// boundary_delay::wait("ghost_line", "p").await;\n'
            '/* boundary_delay::wait("ghost_block", "p").await; */\n'
            'boundary_delay::wait("real_seam", "p").await;\n'
        )
        self.assertEqual(pattern.findall(strip_rust_comments(commented)), ["real_seam"])

        rust_seams = set()
        for file in sorted((ROOT / "crates").rglob("*.rs")):
            if file.name in ("boundary_delay.rs", "dns_delay.rs"):
                continue
            code = strip_rust_comments(file.read_text(encoding="utf-8"))
            rust_seams.update(pattern.findall(code))
        dns_code = strip_rust_comments(
            (ROOT / "crates/iptv-net/src/dns_delay.rs").read_text(encoding="utf-8")
        )
        if re.search(r'"dns"', dns_code):
            rust_seams.add("dns")
        self.assertEqual(
            set(sweep.KNOWN_OPERATIONS),
            rust_seams,
            "boundary-delay-sweep.py KNOWN_OPERATIONS drifted from Rust seam names",
        )
        self.assertEqual(set(sweep.DEFAULT_NIGHTLY_OPERATIONS), rust_seams)
        options_block = self.workflow.split("options:\n", 1)[1].split("      delay_ms:", 1)[0]
        workflow_ops = set(re.findall(r"^\s+-\s+([a-z0-9_]+)\s*$", options_block, re.M)) - {"all"}
        self.assertEqual(workflow_ops, rust_seams)


if __name__ == "__main__":
    unittest.main()
