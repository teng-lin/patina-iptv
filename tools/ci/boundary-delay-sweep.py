#!/usr/bin/env python3
"""Boundary delay sweep runner for headless iptv-app integration scenarios.

Runs selected `iptv-app --test app` scenario modules with the boundary-delay
environment variables (`IPTV_TEST_BOUNDARY_DELAY_MS`,
`IPTV_TEST_BOUNDARY_DELAY_OPERATION`, `IPTV_TEST_BOUNDARY_DELAY_LOG`), parses
the per-scenario JSONL hit logs written by `crates/iptv-runtime/src/boundary_delay.rs`,
and classifies every executed scenario as:

  - `passed (covered)`      -- test passed and recorded >= 1 matching seam hit
  - `not covered (0 hits)`  -- test passed with 0 recorded hits (never a pass!)
  - `failed`                -- test failed or the test binary exited non-zero
"""
from __future__ import annotations

import argparse
from dataclasses import dataclass
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]
APP_TEST_FEATURES = "iptv-runtime/test-support,iptv-app/test-support"
DEFAULT_DELAY_MS = 250

# Environment variables consumed by crates/iptv-runtime/src/boundary_delay.rs.
DELAY_MS_ENV = "IPTV_TEST_BOUNDARY_DELAY_MS"
OPERATION_SELECTOR_ENV = "IPTV_TEST_BOUNDARY_DELAY_OPERATION"
PHASE_SELECTOR_ENV = "IPTV_TEST_BOUNDARY_DELAY_PHASE"
LOG_ENV = "IPTV_TEST_BOUNDARY_DELAY_LOG"

KNOWN_OPERATIONS = (
    "source_preparation",
    "cast",
    "store_results",
    "file_picks",
    "import_publication",
    "dns",
    "playback_retirement",
    "live_viewing_capacity",
    "recording_startup",
)

# All wired seams run in the default nightly sweep.
DEFAULT_NIGHTLY_OPERATIONS = KNOWN_OPERATIONS

# Scenario modules in crates/iptv-app/tests/app/ exercised per operation.
NIGHTLY_SWEEP_TARGETS: dict[str, tuple[str, ...]] = {
    "source_preparation": (
        "casting",
        "ipad_windows",
        "multiview_menu",
        "multiview_by_device",
        "multiview_heard",
        "tv_player",
        "pip_control",
        "recordings",
        "recordings_transport",
        "vod_library",
    ),
    "cast": (
        "casting",
    ),
    "store_results": (
        "store_latency",
        "cold_start",
        "library_management",
        "library_refresh",
        "foundation_repair",
        "backup_restore",
        "vod_library",
    ),
    "file_picks": (
        "backup_restore",
        "cov_sources",
        "cov_sources_assign",
        "library_management",
        "foundation_repair",
    ),
    "import_publication": (
        "cold_start",
        "cold_start_slow_provider",
        "library_refresh",
        "library_cached_epg",
        "guide_check_recovery",
        "foundation_repair",
    ),
    "dns": (
        "foundation_repair",
        "phone_windows",
        "stalker_cancel",
    ),
    "playback_retirement": ("cov_nav", "guide_player_windows",),
    "live_viewing_capacity": ("cov_nav", "guide_player_windows",),
    "recording_startup": ("desktop_workflows",),
}

# Helper and source-scanning modules under crates/iptv-app/tests/app/ that do
# not run headless app scenarios.
NON_SCENARIO_APP_MODULES = frozenset({
    "android_keep_rules",
    "architecture",
    "browse_fixture",
    "catalog_lint",
    "headless",
    "isolated",
    "main",
    "performance",
    "personalization",
    "support",
    "type_drift",
})


@dataclass(frozen=True)
class MappingRule:
    """Explicit mapping from shared source paths to affected modules & seams."""

    prefixes: tuple[str, ...]
    modules: tuple[str, ...]
    operations: tuple[str, ...]


# Explicit mapping from shared code paths to affected scenario modules + seams.
CHANGED_FILE_RULES: tuple[MappingRule, ...] = (
    MappingRule(
        prefixes=(
            "crates/iptv-app/src/stores/cast.rs",
            "crates/iptv-app/src/shell/ports/cast.rs",
            "crates/iptv-app/src/root/cast.rs",
            "crates/iptv-app/src/screens/airplay.rs",
            "crates/iptv-app/src/screens/cast_pairing.rs",
            "crates/iptv-app/src/host/native/casting.rs",
            "crates/iptv-app/src/host/native/casting/",
            "crates/iptv-app/src/host/native/apple_airplay.rs",
            "crates/iptv-app/src/host/native/apple_airplay/",
            "crates/iptv-runtime/src/cast.rs",
            "crates/iptv-runtime/src/cast/",
        ),
        modules=("casting",),
        operations=("cast",),
    ),
    MappingRule(
        prefixes=(
            "crates/iptv-app/src/stores/cast.rs",
            "crates/iptv-app/src/shell/ports/cast.rs",
            "crates/iptv-app/src/root/cast.rs",
            "crates/iptv-app/src/screens/airplay.rs",
            "crates/iptv-app/src/screens/cast_pairing.rs",
            "crates/iptv-app/src/host/native/casting.rs",
            "crates/iptv-app/src/host/native/casting/",
            "crates/iptv-app/src/host/native/apple_airplay.rs",
            "crates/iptv-app/src/host/native/apple_airplay/",
            "crates/iptv-runtime/src/cast.rs",
            "crates/iptv-runtime/src/cast/",
        ),
        modules=("casting", "ipad_windows", "multiview_menu"),
        operations=("source_preparation",),
    ),
    MappingRule(
        prefixes=(
            "crates/iptv-runtime/src/recordings/shared.rs",
            "crates/iptv-runtime/src/playback.rs",
            "crates/iptv-runtime/src/playback/",
            "crates/iptv-runtime/src/opening.rs",
            "crates/iptv-runtime/src/opening/",
            "crates/iptv-app/src/playback/",
        ),
        modules=(
            "casting",
            "ipad_windows",
            "multiview_menu",
            "multiview_by_device",
            "multiview_heard",
            "tv_player",
            "pip_control",
            "recordings",
            "recordings_transport",
        ),
        operations=("source_preparation",),
    ),
    MappingRule(
        prefixes=("crates/iptv-runtime/src/boundary_delay.rs",),
        modules=("boundary_delay", "casting"),
        operations=("cast",),
    ),
    MappingRule(
        prefixes=("crates/iptv-runtime/src/boundary_delay.rs",),
        modules=("boundary_delay", "casting", "ipad_windows", "multiview_menu"),
        operations=("source_preparation",),
    ),
    MappingRule(
        prefixes=(
            "crates/iptv-runtime/src/store_service/",
            "crates/iptv-runtime/src/storage.rs",
            "crates/iptv-runtime/src/store_host.rs",
            "crates/iptv-runtime/src/stored.rs",
            "crates/iptv-runtime/src/data.rs",
            "crates/iptv-runtime/src/data/",
        ),
        modules=(
            "store_latency",
            "cold_start",
            "library_management",
            "library_refresh",
            "foundation_repair",
            "backup_restore",
            "vod_library",
        ),
        operations=("store_results", "source_preparation"),
    ),
    MappingRule(
        prefixes=(
            "crates/iptv-runtime/src/vod.rs",
            "crates/iptv-runtime/src/vod/",
            "crates/iptv-import/src/on_demand.rs",
        ),
        modules=("vod_library",),
        operations=("store_results", "source_preparation"),
    ),
    MappingRule(
        prefixes=(
            "crates/iptv-runtime/src/picked_files.rs",
            "crates/iptv-runtime/src/file_host.rs",
            "crates/iptv-runtime/src/file_host/",
            "crates/iptv-app/src/host/playlist_files.rs",
            "crates/iptv-app/src/host/playlist_files/",
            "crates/iptv-app/src/host/backup_documents.rs",
        ),
        modules=(
            "backup_restore",
            "cov_sources",
            "cov_sources_assign",
            "library_management",
            "foundation_repair",
        ),
        operations=("file_picks",),
    ),
    MappingRule(
        prefixes=(
            "crates/iptv-import/src/",
            "crates/iptv-runtime/src/imports.rs",
            "crates/iptv-runtime/src/imports/",
            "crates/iptv-runtime/src/import_state.rs",
            "crates/iptv-runtime/src/data/progress.rs",
            "crates/iptv-runtime/src/data/refresh_scheduler.rs",
            "crates/iptv-runtime/src/data/combined.rs",
            "crates/iptv-runtime/src/data/admission.rs",
            "crates/iptv-runtime/src/data/library.rs",
            "crates/iptv-runtime/src/publish.rs",
            "crates/iptv-runtime/src/publish/",
            "crates/iptv-runtime/src/guides.rs",
            "crates/iptv-runtime/src/guide_checks.rs",
            "crates/iptv-runtime/src/guide_checks/",
            "crates/iptv-runtime/src/guide_repair.rs",
            "crates/iptv-runtime/src/guide_repair/",
            "crates/iptv-runtime/src/library.rs",
            "crates/iptv-runtime/src/library/",
        ),
        modules=(
            "cold_start",
            "cold_start_slow_provider",
            "library_refresh",
            "library_cached_epg",
            "guide_check_recovery",
            "foundation_repair",
        ),
        operations=("import_publication", "source_preparation"),
    ),
    MappingRule(
        prefixes=(
            "crates/iptv-net/src/dns_delay.rs",
            "crates/iptv-net/src/public_resolver.rs",
        ),
        modules=(
            "boundary_delay",
            "foundation_repair",
            "phone_windows",
            "stalker_cancel",
        ),
        operations=("dns",),
    ),
    MappingRule(
        prefixes=(
            "crates/iptv-net/src/",
            "crates/iptv-runtime/src/network.rs",
            "crates/iptv-runtime/src/native/network.rs",
        ),
        modules=(
            "foundation_repair",
            "phone_windows",
            "stalker_cancel",
        ),
        operations=("dns",),
    ),
    MappingRule(
        prefixes=(
            "crates/iptv-net/src/client.rs",
            "crates/iptv-net/src/cross_origin.rs",
            "crates/iptv-net/src/redirect.rs",
            "crates/iptv-net/src/tls.rs",
            "crates/iptv-net/src/body.rs",
            "crates/iptv-net/src/file.rs",
            "crates/iptv-runtime/src/network.rs",
            "crates/iptv-runtime/src/native/network.rs",
        ),
        modules=(
            "cold_start_slow_provider",
            "foundation_repair",
            "phone_windows",
            "stalker_cancel",
        ),
        operations=("source_preparation",),
    ),
    MappingRule(
        prefixes=(
            "crates/iptv-net/src/live.rs",
            "crates/iptv-net/src/live/",
            "crates/iptv-net/src/playback.rs",
            "crates/iptv-net/src/playback/",
            "crates/iptv-net/src/recording.rs",
            "crates/iptv-net/src/recording/",
            "crates/iptv-net/src/recording_file.rs",
        ),
        modules=(
            "casting",
            "ipad_windows",
            "multiview_menu",
            "tv_player",
            "recordings",
            "recordings_transport",
        ),
        operations=("source_preparation",),
    ),
    MappingRule(
        prefixes=("crates/iptv-app/src/shell/",),
        modules=("casting",),
        operations=("cast",),
    ),
    MappingRule(
        prefixes=("crates/iptv-app/src/shell/",),
        modules=("casting", "ipad_windows", "multiview_menu", "tv_player", "cold_start"),
        operations=("source_preparation",),
    ),
    MappingRule(
        prefixes=(
            "crates/iptv-runtime/src/recordings/shared.rs",
            "crates/iptv-app/src/playback/multiview.rs",
            "crates/iptv-app/src/root/live_tune.rs",
        ),
        modules=NIGHTLY_SWEEP_TARGETS["playback_retirement"],
        operations=("playback_retirement", "live_viewing_capacity",),
    ),
    MappingRule(
        prefixes=(
            "crates/iptv-runtime/src/recordings.rs",
            "crates/iptv-runtime/src/recordings/host.rs",
            "crates/iptv-app/src/shell/desktop.rs",
        ),
        modules=NIGHTLY_SWEEP_TARGETS["recording_startup"],
        operations=("recording_startup",),
    ),
)

TEST_LINE_RE = re.compile(r"^test\s+(\S+)\s+\.\.\.\s+(ok|FAILED|ignored)\b")
APP_TEST_FILE_RE = re.compile(r"^crates/iptv-app/tests/app/([a-zA-Z0-9_]+)\.rs$")


@dataclass(frozen=True)
class SweepTarget:
    """One invocation of `iptv-app --test app` for a module, seam, and delay."""

    module: str
    filter_expr: str
    operation: str
    delay_ms: int
    phase: str | None = None

    def slug(self) -> str:
        safe_filter = re.sub(r"[^a-zA-Z0-9_.-]+", "_", self.filter_expr).strip("_") or "all"
        parts = [self.operation, f"{self.delay_ms}ms", safe_filter]
        if self.phase:
            parts.insert(1, re.sub(r"[^a-zA-Z0-9_.-]+", "_", self.phase))
        return "-".join(parts)

    def to_dict(self) -> dict:
        data = {
            "module": self.module,
            "filter": self.filter_expr,
            "operation": self.operation,
            "delay_ms": self.delay_ms,
        }
        if self.phase:
            data["phase"] = self.phase
        return data


def normalize_repo_path(path: str) -> str:
    cleaned = path.strip().replace("\\", "/")
    while cleaned.startswith("./"):
        cleaned = cleaned[2:]
    return cleaned


def default_operations_for_module(module: str) -> tuple[str, ...]:
    if module == "boundary_delay":
        return KNOWN_OPERATIONS
    ops = [op for op in KNOWN_OPERATIONS if module in NIGHTLY_SWEEP_TARGETS.get(op, ())]
    return tuple(ops) if ops else ("source_preparation",)


def _matches_prefix(path: str, prefix: str) -> bool:
    if prefix.endswith("/"):
        return path.startswith(prefix)
    return path == prefix


def map_changed_files(
    changed_files: list[str],
    allowed_operations: tuple[str, ...] | None = None,
) -> list[tuple[str, str]]:
    """Map changed repository paths to deduplicated `(module, operation)` pairs."""
    pairs: list[tuple[str, str]] = []
    seen: set[tuple[str, str]] = set()

    def add(module: str, operation: str) -> None:
        if allowed_operations is not None and operation not in allowed_operations:
            return
        key = (module, operation)
        if key not in seen:
            seen.add(key)
            pairs.append(key)

    for raw_path in changed_files:
        path = normalize_repo_path(raw_path)
        if not path:
            continue

        match = APP_TEST_FILE_RE.match(path)
        if match:
            module = match.group(1)
            if module not in NON_SCENARIO_APP_MODULES:
                for op in default_operations_for_module(module):
                    add(module, op)
            continue

        for rule in CHANGED_FILE_RULES:
            if any(_matches_prefix(path, prefix) for prefix in rule.prefixes):
                for op in rule.operations:
                    for module in rule.modules:
                        add(module, op)

    return pairs


def changed_files_from_git(base_ref: str, root: Path = ROOT) -> list[str]:
    """Return paths changed between `base_ref` and HEAD."""
    for diff_spec in (f"{base_ref}...HEAD", f"{base_ref}..HEAD"):
        proc = subprocess.run(
            ["git", "-C", str(root), "diff", "--name-only", diff_spec],
            capture_output=True,
            text=True,
        )
        if proc.returncode == 0:
            return [line.strip() for line in proc.stdout.splitlines() if line.strip()]
    raise RuntimeError(f"git diff against base ref {base_ref!r} failed: {proc.stderr.strip()}")


def parse_delay_list(raw: str) -> list[int]:
    values: list[int] = []
    for part in raw.split(","):
        part = part.strip()
        if not part:
            continue
        if not part.isdigit():
            raise ValueError(f"invalid delay_ms value: {part!r} (expected non-negative integer)")
        value = int(part)
        if value not in values:
            values.append(value)
    if not values:
        raise ValueError("at least one delay_ms value is required")
    return values


def parse_operations(raw: str | None, mode: str) -> tuple[str, ...]:
    if not raw or raw.strip().lower() == "all":
        return DEFAULT_NIGHTLY_OPERATIONS if mode == "nightly" else KNOWN_OPERATIONS
    ops: list[str] = []
    for part in raw.split(","):
        op = part.strip()
        if not op:
            continue
        if op not in KNOWN_OPERATIONS:
            known = ", ".join(KNOWN_OPERATIONS)
            raise ValueError(f"unknown operation {op!r}; expected one of: all, {known}")
        if op not in ops:
            ops.append(op)
    if not ops:
        raise ValueError("at least one operation is required")
    return tuple(ops)


def build_targets(
    mode: str,
    delays_ms: list[int],
    operations: tuple[str, ...],
    changed_files: list[str] | None = None,
    filter_expr: str | None = None,
    phase: str | None = None,
) -> list[SweepTarget]:
    """Construct the ordered list of SweepTarget invocations."""
    targets: list[SweepTarget] = []
    clean_filter = filter_expr.strip() if filter_expr else ""

    if mode == "pr":
        pairs = map_changed_files(changed_files or [], allowed_operations=operations)
        if clean_filter:
            pairs = [
                (mod, op)
                for mod, op in pairs
                if mod == clean_filter or clean_filter.startswith(f"{mod}::")
            ]
        for delay_ms in delays_ms:
            for mod, op in pairs:
                expr = clean_filter if clean_filter else f"{mod}::"
                targets.append(
                    SweepTarget(
                        module=mod,
                        filter_expr=expr,
                        operation=op,
                        delay_ms=delay_ms,
                        phase=phase,
                    )
                )
        return targets

    if mode == "nightly":
        for delay_ms in delays_ms:
            for op in operations:
                if clean_filter:
                    mod = clean_filter.split("::", 1)[0]
                    targets.append(
                        SweepTarget(
                            module=mod,
                            filter_expr=clean_filter,
                            operation=op,
                            delay_ms=delay_ms,
                            phase=phase,
                        )
                    )
                else:
                    for mod in NIGHTLY_SWEEP_TARGETS.get(op, ()):
                        targets.append(
                            SweepTarget(
                                module=mod,
                                filter_expr=f"{mod}::",
                                operation=op,
                                delay_ms=delay_ms,
                                phase=phase,
                            )
                        )
        return targets

    raise ValueError(f"unsupported mode: {mode!r}")


def parse_cargo_test_output(output: str) -> list[tuple[str, str]]:
    """Extract `(scenario_name, raw_status)` pairs from `cargo test` output."""
    results: list[tuple[str, str]] = []
    for line in output.splitlines():
        match = TEST_LINE_RE.match(line.strip())
        if match:
            results.append((match.group(1), match.group(2)))
    return results


def load_hit_logs(
    log_dir: Path,
    operation: str | None = None,
    phase: str | None = None,
) -> tuple[list[dict], int]:
    """Load JSONL hit records from `log_dir`. Returns `(records, malformed_lines)`."""
    records: list[dict] = []
    malformed = 0
    if not log_dir.exists():
        return records, malformed

    paths = sorted(log_dir.glob("*.jsonl")) if log_dir.is_dir() else [log_dir]
    for path in paths:
        if not path.is_file():
            continue
        for raw_line in path.read_text(encoding="utf-8", errors="replace").splitlines():
            line = raw_line.strip()
            if not line:
                continue
            try:
                record = json.loads(line)
            except json.JSONDecodeError:
                malformed += 1
                continue
            if not isinstance(record, dict):
                malformed += 1
                continue
            if operation and operation != "*" and record.get("operation") != operation:
                continue
            if phase and phase != "*" and record.get("phase") != phase:
                continue
            records.append(record)
    return records, malformed


def classify_target_run(
    target: SweepTarget,
    returncode: int,
    stdout: str,
    stderr: str,
    log_dir: Path,
    duration_s: float = 0.0,
) -> dict:
    """Classify each scenario and roll up target status from output + hit logs."""
    executed = parse_cargo_test_output(stdout + "\n" + stderr)
    hits, malformed_lines = load_hit_logs(log_dir, operation=target.operation, phase=target.phase)

    hits_by_scenario: dict[str, list[dict]] = {}
    unattributed_hits: list[dict] = []
    for record in hits:
        scenario = record.get("scenario")
        if isinstance(scenario, str) and scenario:
            hits_by_scenario.setdefault(scenario, []).append(record)
        else:
            unattributed_hits.append(record)

    scenarios: list[dict] = []
    passed_covered = 0
    not_covered = 0
    failed = 0
    ignored = 0

    for scenario_name, raw_status in executed:
        scenario_hits = hits_by_scenario.get(scenario_name, [])
        completed = sum(1 for r in scenario_hits if r.get("outcome") == "completed")
        cancelled = sum(1 for r in scenario_hits if r.get("outcome") == "cancelled")
        phases = sorted({str(r["phase"]) for r in scenario_hits if "phase" in r})
        surfaces = sorted({int(r["surface"]) for r in scenario_hits if isinstance(r.get("surface"), int)})

        if raw_status == "ignored":
            ignored += 1
            status = "ignored"
            label = "ignored"
            covered = False
        elif raw_status == "FAILED":
            failed += 1
            status = "failed"
            label = "failed"
            covered = len(scenario_hits) > 0
        elif len(scenario_hits) > 0:
            passed_covered += 1
            status = "passed"
            label = "passed (covered)"
            covered = True
        else:
            not_covered += 1
            status = "not_covered"
            label = "not covered (0 hits)"
            covered = False

        scenarios.append({
            "scenario": scenario_name,
            "status": status,
            "label": label,
            "covered": covered,
            "hits": len(scenario_hits),
            "completed_hits": completed,
            "cancelled_hits": cancelled,
            "phases": phases,
            "surfaces": surfaces,
        })

    total_hits = len(hits)
    completed_hits = sum(1 for r in hits if r.get("outcome") == "completed")
    cancelled_hits = sum(1 for r in hits if r.get("outcome") == "cancelled")

    # Never report a targeted seam run with zero hits as a pass.
    if returncode != 0 or failed > 0:
        target_status = "failed"
        target_label = "failed"
    elif total_hits == 0 or (passed_covered == 0 and not_covered > 0):
        target_status = "not_covered"
        target_label = "not covered (0 hits)"
    else:
        target_status = "passed"
        target_label = "passed (covered)"

    result = target.to_dict()
    result.update({
        "status": target_status,
        "label": target_label,
        "returncode": returncode,
        "duration_s": round(duration_s, 3),
        "log_dir": str(log_dir),
        "total_hits": total_hits,
        "completed_hits": completed_hits,
        "cancelled_hits": cancelled_hits,
        "unattributed_hits": len(unattributed_hits),
        "malformed_log_lines": malformed_lines,
        "counts": {
            "executed": passed_covered + not_covered + failed,
            "passed_covered": passed_covered,
            "not_covered": not_covered,
            "failed": failed,
            "ignored": ignored,
        },
        "scenarios": scenarios,
    })
    return result


def build_cargo_command(
    target: SweepTarget,
    test_threads: int | None = None,
) -> list[str]:
    cmd = [
        "cargo",
        "test",
        "--locked",
        "-p",
        "iptv-app",
        "--features",
        APP_TEST_FEATURES,
        "--test",
        "app",
        "--",
        target.filter_expr,
        "--format=pretty",
    ]
    if test_threads is not None:
        cmd.append(f"--test-threads={test_threads}")
    return cmd


def build_target_env(
    target: SweepTarget,
    log_dir: Path,
    base_env: dict[str, str] | None = None,
) -> dict[str, str]:
    env = dict(os.environ if base_env is None else base_env)
    # Remove any inherited delay selectors so each target runs cleanly.
    for key in (
        "IPTV_TEST_BOUNDARY_DELAY",
        "IPTV_TEST_BOUNDARY_DELAY_SCENARIO",
        "IPTV_TEST_BOUNDARY_DELAY_SURFACE",
        "IPTV_TEST_BOUNDARY_DELAY_OCCURRENCE",
        PHASE_SELECTOR_ENV,
    ):
        env.pop(key, None)
    env[DELAY_MS_ENV] = str(target.delay_ms)
    env[OPERATION_SELECTOR_ENV] = target.operation
    env[LOG_ENV] = str(log_dir)
    if target.phase:
        env[PHASE_SELECTOR_ENV] = target.phase
    return env


def summarize_results(
    mode: str,
    target_results: list[dict],
    changed_files: list[str] | None = None,
) -> dict:
    summary = {
        "targets_total": len(target_results),
        "targets_passed": sum(1 for t in target_results if t["status"] == "passed"),
        "targets_not_covered": sum(1 for t in target_results if t["status"] == "not_covered"),
        "targets_failed": sum(1 for t in target_results if t["status"] == "failed"),
        "scenarios_executed": sum(t["counts"]["executed"] for t in target_results),
        "scenarios_passed_covered": sum(t["counts"]["passed_covered"] for t in target_results),
        "scenarios_not_covered": sum(t["counts"]["not_covered"] for t in target_results),
        "scenarios_failed": sum(t["counts"]["failed"] for t in target_results),
        "total_hits": sum(t["total_hits"] for t in target_results),
        "completed_hits": sum(t["completed_hits"] for t in target_results),
        "cancelled_hits": sum(t["cancelled_hits"] for t in target_results),
    }
    return {
        "schema_version": 1,
        "mode": mode,
        "changed_files": list(changed_files or []),
        "summary": summary,
        "targets": target_results,
    }


def render_markdown_summary(report: dict) -> str:
    mode = report["mode"]
    summary = report["summary"]
    targets = report["targets"]
    lines = [f"## Boundary Delay Sweep (`{mode}`)", ""]

    if not targets:
        if mode == "pr":
            lines.append("No boundary-delay scenarios affected by changed files.")
        else:
            lines.append("No boundary-delay sweep targets selected.")
        lines.append("")
        return "\n".join(lines)

    lines.extend([
        f"- **Targets:** {summary['targets_total']} total "
        f"({summary['targets_passed']} passed (covered), "
        f"{summary['targets_not_covered']} not covered (0 hits), "
        f"{summary['targets_failed']} failed)",
        f"- **Scenarios:** {summary['scenarios_executed']} executed "
        f"({summary['scenarios_passed_covered']} passed (covered), "
        f"{summary['scenarios_not_covered']} not covered (0 hits), "
        f"{summary['scenarios_failed']} failed)",
        f"- **Seam hits:** {summary['total_hits']} total "
        f"({summary['completed_hits']} completed, {summary['cancelled_hits']} cancelled)",
        "",
        "| Module / Filter | Operation | Delay (ms) | Status | Passed (covered) | Not covered (0 hits) | Failed | Hits | Duration (s) |",
        "| --- | --- | ---: | --- | ---: | ---: | ---: | ---: | ---: |",
    ])

    for target in targets:
        counts = target["counts"]
        lines.append(
            f"| `{target['filter']}` | `{target['operation']}` | {target['delay_ms']} | "
            f"{target['label']} | {counts['passed_covered']} | {counts['not_covered']} | "
            f"{counts['failed']} | {target['total_hits']} | {target['duration_s']:.1f} |"
        )

    failed_scenarios = [
        (t["operation"], t["delay_ms"], s["scenario"])
        for t in targets
        for s in t["scenarios"]
        if s["status"] == "failed"
    ]
    if failed_scenarios:
        lines.extend(["", "### Failed scenarios", ""])
        for op, delay_ms, name in failed_scenarios:
            lines.append(f"- `{name}` (`{op}` @ {delay_ms} ms)")

    uncovered_targets = [t for t in targets if t["status"] == "not_covered"]
    if uncovered_targets:
        lines.extend(["", "### Uncovered targets (0 hits)", ""])
        for target in uncovered_targets:
            lines.append(
                f"- `{target['filter']}` (`{target['operation']}` @ {target['delay_ms']} ms): "
                "0 seam hits recorded (reported as **not covered**, never a pass)"
            )

    lines.append("")
    return "\n".join(lines)


def prebuild_app_harness(root: Path = ROOT) -> int:
    cmd = [
        "cargo",
        "test",
        "--locked",
        "-p",
        "iptv-app",
        "--features",
        APP_TEST_FEATURES,
        "--test",
        "app",
        "--no-run",
    ]
    proc = subprocess.run(cmd, cwd=root)
    return proc.returncode


def run_target(
    target: SweepTarget,
    log_root: Path,
    root: Path = ROOT,
    test_threads: int | None = None,
    dry_run: bool = False,
) -> dict:
    log_dir = log_root / target.slug()
    log_dir.mkdir(parents=True, exist_ok=True)
    if dry_run:
        return classify_target_run(target, 0, "", "", log_dir, duration_s=0.0)

    cmd = build_cargo_command(target, test_threads=test_threads)
    env = build_target_env(target, log_dir)
    started = time.monotonic()
    proc = subprocess.run(cmd, cwd=root, env=env, capture_output=True, text=True)
    duration = time.monotonic() - started
    return classify_target_run(
        target,
        returncode=proc.returncode,
        stdout=proc.stdout,
        stderr=proc.stderr,
        log_dir=log_dir,
        duration_s=duration,
    )


def write_summary(markdown: str, summary_out: Path | None = None) -> None:
    if summary_out is not None:
        summary_out.parent.mkdir(parents=True, exist_ok=True)
        summary_out.write_text(markdown, encoding="utf-8")
    gh_summary = os.environ.get("GITHUB_STEP_SUMMARY", "").strip()
    if gh_summary:
        with Path(gh_summary).open("a", encoding="utf-8") as handle:
            handle.write(markdown)
            if not markdown.endswith("\n"):
                handle.write("\n")


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Run iptv-app integration scenarios under boundary delays and verify seam hit coverage."
    )
    parser.add_argument(
        "--mode",
        choices=("nightly", "pr"),
        default="nightly",
        help="Sweep mode: 'nightly' sweeps configured seams; 'pr' maps changed files to affected modules.",
    )
    parser.add_argument(
        "--operation",
        "--operations",
        dest="operations",
        default="all",
        help="Comma-separated operation seam(s) or 'all' (default: all).",
    )
    parser.add_argument(
        "--delay-ms",
        default=str(DEFAULT_DELAY_MS),
        help="Delay in milliseconds, or comma-separated list (default: 250).",
    )
    parser.add_argument(
        "--phase",
        default="",
        help="Optional IPTV_TEST_BOUNDARY_DELAY_PHASE filter.",
    )
    parser.add_argument(
        "--filter",
        default="",
        help="Optional module or scenario filter passed to `iptv-app --test app`.",
    )
    parser.add_argument(
        "--changed-files",
        nargs="*",
        default=None,
        help="Explicit list of changed repo-relative paths (for --mode pr).",
    )
    parser.add_argument(
        "--base-ref",
        default="",
        help="Git base ref to diff against HEAD when --changed-files is not given (for --mode pr).",
    )
    parser.add_argument(
        "--log-dir",
        default="",
        help="Directory to store per-target JSONL hit logs (default: temporary directory).",
    )
    parser.add_argument(
        "--json-out",
        default="",
        help="Optional path to write the structured JSON sweep report.",
    )
    parser.add_argument(
        "--summary-out",
        default="",
        help="Optional path to write the Markdown summary (in addition to $GITHUB_STEP_SUMMARY).",
    )
    parser.add_argument(
        "--test-threads",
        type=int,
        default=None,
        help="Optional --test-threads value passed to libtest.",
    )
    parser.add_argument(
        "--plan-only",
        action="store_true",
        help="Print the planned target JSON and exit without building or running tests.",
    )
    parser.add_argument(
        "--dry-run",
        action="store_true",
        help="Do not invoke Cargo; generate empty target reports for pipeline verification.",
    )
    parser.add_argument(
        "--skip-build",
        action="store_true",
        help="Skip the initial `cargo test --no-run` prebuild step.",
    )
    parser.add_argument(
        "--report-only",
        action="store_true",
        help="Always exit 0 after writing reports, even if scenarios fail or are uncovered.",
    )
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    try:
        args = parse_args(argv)
        delays_ms = parse_delay_list(args.delay_ms)
        operations = parse_operations(args.operations, args.mode)
    except ValueError as err:
        print(f"error: {err}", file=sys.stderr)
        return 2

    changed_files: list[str] = []
    if args.mode == "pr":
        if args.changed_files is not None:
            for item in args.changed_files:
                for piece in re.split(r"[\n,]", item):
                    cleaned = normalize_repo_path(piece)
                    if cleaned:
                        changed_files.append(cleaned)
        elif args.base_ref:
            try:
                changed_files = changed_files_from_git(args.base_ref)
            except RuntimeError as err:
                print(f"error: {err}", file=sys.stderr)
                return 2

    phase = args.phase.strip() or None
    targets = build_targets(
        mode=args.mode,
        delays_ms=delays_ms,
        operations=operations,
        changed_files=changed_files,
        filter_expr=args.filter,
        phase=phase,
    )

    if args.plan_only:
        plan_payload = {
            "mode": args.mode,
            "changed_files": changed_files,
            "target_count": len(targets),
            "targets": [t.to_dict() for t in targets],
        }
        print(json.dumps(plan_payload, indent=2))
        if not targets:
            report = summarize_results(args.mode, [], changed_files=changed_files)
            markdown = render_markdown_summary(report)
            write_summary(markdown, Path(args.summary_out) if args.summary_out else None)
            if args.json_out:
                out_path = Path(args.json_out)
                out_path.parent.mkdir(parents=True, exist_ok=True)
                out_path.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
        return 0

    if not targets:
        report = summarize_results(args.mode, [], changed_files=changed_files)
        markdown = render_markdown_summary(report)
        print(markdown)
        write_summary(markdown, Path(args.summary_out) if args.summary_out else None)
        if args.json_out:
            out_path = Path(args.json_out)
            out_path.parent.mkdir(parents=True, exist_ok=True)
            out_path.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
        return 0

    if not args.dry_run and not args.skip_build:
        build_rc = prebuild_app_harness()
        if build_rc != 0:
            print(f"error: failed to build iptv-app test harness (exit {build_rc})", file=sys.stderr)
            return 0 if args.report_only else build_rc

    temp_dir: tempfile.TemporaryDirectory[str] | None = None
    if args.log_dir:
        log_root = Path(args.log_dir)
        log_root.mkdir(parents=True, exist_ok=True)
    else:
        temp_dir = tempfile.TemporaryDirectory(prefix="patina-boundary-delay-")
        log_root = Path(temp_dir.name)

    try:
        results = [
            run_target(
                target,
                log_root=log_root,
                test_threads=args.test_threads,
                dry_run=args.dry_run,
            )
            for target in targets
        ]
    finally:
        if temp_dir is not None:
            temp_dir.cleanup()

    report = summarize_results(args.mode, results, changed_files=changed_files)
    markdown = render_markdown_summary(report)
    print(markdown)
    write_summary(markdown, Path(args.summary_out) if args.summary_out else None)
    if args.json_out:
        out_path = Path(args.json_out)
        out_path.parent.mkdir(parents=True, exist_ok=True)
        out_path.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")

    if args.report_only:
        return 0
    return 1 if report["summary"]["targets_failed"] > 0 else 0


if __name__ == "__main__":
    raise SystemExit(main())
