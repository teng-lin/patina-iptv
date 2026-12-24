#!/usr/bin/env python3
"""Wave 40 lightweight repeatable qualification runner for local mixed candidates.

Runs the existing platform script tests and inventory/rollout policy checks in
one command without replacing mixed/run.sh, without device access, and without
introducing a second status registry (host status is read directly from
mixed/retirement-inventory.json via mixed/rollout.py).

Fails closed on:
  - Missing expected test or check scripts.
  - Test scripts that execute 0 tests or exit non-zero.
  - Unlisted mixed/**/*_test.py files not wired into the qualification list.
  - Inventory, parity, or preflight verification failures.

Explicitly distinguishes tested local fixtures/contracts from unrun or
unsupported actual host release/device gates so unrun platforms are never
reported as passing.
"""
from __future__ import annotations

import argparse
from dataclasses import dataclass
import json
from pathlib import Path
import platform
import re
import signal
import subprocess
import sys
from typing import Any

sys.path.insert(0, str(Path(__file__).resolve().parent))
import rollout

REPO_ROOT = Path(__file__).resolve().parents[1]
RAN_TESTS_RE = re.compile(r"Ran (\d+) tests? in ")


@dataclass(frozen=True)
class TestSuiteSpec:
    path: str
    scope: str
    platforms: tuple[str, ...]


@dataclass(frozen=True)
class CommandCheckSpec:
    id: str
    path: str
    args: tuple[str, ...]
    scope: str
    platforms: tuple[str, ...]


# Existing unittest suites under mixed/. All must exist and execute >= 1 test.
TEST_SUITES: tuple[TestSuiteSpec, ...] = (
    TestSuiteSpec("mixed/parity_test.py", "policy-fixture", ("linux", "macos", "windows")),
    TestSuiteSpec(
        "mixed/retirement_test.py",
        "policy-fixture",
        ("linux", "macos", "windows", "android", "ios"),
    ),
    TestSuiteSpec(
        "mixed/rollout_test.py",
        "policy-fixture",
        ("linux", "macos", "windows", "android", "ios"),
    ),
    TestSuiteSpec("mixed/build_desktop_test.py", "script-fixture", ("linux", "macos", "windows")),
    TestSuiteSpec("mixed/row_bench_test.py", "script-fixture", ("linux", "macos", "windows")),
    TestSuiteSpec("mixed/macos/package_test.py", "script-fixture", ("macos",)),
    TestSuiteSpec("mixed/macos/rollback_check_test.py", "script-fixture", ("macos",)),
    TestSuiteSpec("mixed/linux/package_check_test.py", "script-fixture", ("linux",)),
    TestSuiteSpec("mixed/linux/interaction_check_test.py", "script-fixture", ("linux",)),
    TestSuiteSpec("mixed/linux/rollback_check_test.py", "script-fixture", ("linux",)),
    TestSuiteSpec("mixed/windows/preflight_test.py", "script-fixture", ("windows",)),
    TestSuiteSpec("mixed/android/build_android_test.py", "script-fixture", ("android",)),
    TestSuiteSpec("mixed/android/build_host_apk_test.py", "script-fixture", ("android",)),
    TestSuiteSpec("mixed/android/build_guides_test.py", "script-fixture", ("android",)),
    TestSuiteSpec("mixed/android/rollback_check_test.py", "script-fixture", ("android",)),
    TestSuiteSpec("mixed/android/vpn_check_test.py", "script-fixture", ("android",)),
    TestSuiteSpec("mixed/ios/build_ios_test.py", "script-fixture", ("ios",)),
)

# Fast, device-free live repo checks.
LIVE_CHECKS: tuple[CommandCheckSpec, ...] = (
    CommandCheckSpec(
        "parity-inventory",
        "mixed/parity.py",
        (),
        "live-policy-check",
        ("linux", "macos", "windows"),
    ),
    CommandCheckSpec(
        "retirement-inventory",
        "mixed/retirement.py",
        (),
        "live-policy-check",
        ("linux", "macos", "windows", "android", "ios"),
    ),
    CommandCheckSpec(
        "rollout-eligibility",
        "mixed/rollout.py",
        (),
        "live-policy-check",
        ("linux", "macos", "windows", "android", "ios"),
    ),
    CommandCheckSpec(
        "windows-portable-contracts",
        "mixed/windows/preflight.py",
        ("contracts",),
        "portable-contract-check",
        ("windows",),
    ),
    CommandCheckSpec(
        "ios-preflight-cli-syntax",
        "mixed/ios/preflight.py",
        ("--help",),
        "cli-syntax-check",
        ("ios",),
    ),
    CommandCheckSpec(
        "macos-package-cli-syntax",
        "mixed/macos/package.py",
        ("--help",),
        "cli-syntax-check",
        ("macos",),
    ),
)

# What actual host release/device gates are NOT executed by this lightweight runner.
UNRUN_HOST_GATES: dict[str, tuple[str, str]] = {
    "linux": (
        "Linux",
        "release-signed package, physical IME, assistive technology, live VPN, and full mixed/run.sh headless suite",
    ),
    "macos": (
        "Darwin",
        "Apple Silicon signed/notarized .app bundle, VoiceOver, IME, and multi-window macOS runtime",
    ),
    "windows": (
        "Windows",
        "Windows native startup/WM_CLOSE, DLL load probe, Inno install/upgrade/rollback, physical IME, and Narrator/NVDA",
    ),
    "android": (
        "Android",
        "physical Android tablet APK launch, touch/IME/rotation runtime, and shipping release packaging",
    ),
    "ios": (
        "iOS",
        "mixed/ios/preflight_test.py (offline Cargo graph), iOS/iPadOS embedding and device QA",
    ),
}


def _discover_mixed_tests(repo_root: Path) -> set[str]:
    mixed_dir = repo_root / "mixed"
    if not mixed_dir.is_dir():
        return set()
    found: set[str] = set()
    for path in sorted(mixed_dir.rglob("*_test.py")):
        rel = path.relative_to(repo_root).as_posix()
        # The iOS graph suite needs the pinned sibling and a populated Cargo cache.
        if rel in ("mixed/qualify_test.py", "mixed/ios/preflight_test.py"):
            continue
        found.add(rel)
    return found


def _full_output(proc: subprocess.CompletedProcess[str]) -> str:
    return "\n".join(part.rstrip() for part in (proc.stdout, proc.stderr) if part.strip())


def _exit_status(returncode: int) -> str:
    if returncode >= 0:
        return f"exit code {returncode}"
    try:
        name = signal.Signals(-returncode).name
    except ValueError:
        name = f"signal {-returncode}"
    return f"killed by {name}"


def _failure_summary(path: str, proc: subprocess.CompletedProcess[str]) -> str:
    lines = _full_output(proc).splitlines()
    return f"{path}: {lines[-1] if lines else 'no output'} ({_exit_status(proc.returncode)})"


def _run_test_suite(repo_root: Path, spec: TestSuiteSpec) -> dict[str, Any]:
    target = repo_root / spec.path
    if not target.is_file():
        return {
            "path": spec.path,
            "scope": spec.scope,
            "platforms": list(spec.platforms),
            "status": "missing",
            "tests_run": 0,
            "error": f"missing test suite: {spec.path}",
        }
    proc = subprocess.run(
        [sys.executable, str(target)],
        cwd=str(repo_root),
        capture_output=True,
        text=True,
        # Undecodable output must not crash the runner or hide the failure.
        errors="backslashreplace",
        check=False,
    )
    combined = f"{proc.stdout}\n{proc.stderr}"
    match = RAN_TESTS_RE.search(combined)
    tests_run = int(match.group(1)) if match else 0
    if tests_run <= 0 and proc.returncode in (0, 5):
        return {
            "path": spec.path,
            "scope": spec.scope,
            "platforms": list(spec.platforms),
            "status": "zero-tests",
            "tests_run": 0,
            "returncode": proc.returncode,
            "error": f"{spec.path} executed 0 tests",
            "output": _full_output(proc),
        }
    if proc.returncode != 0:
        return {
            "path": spec.path,
            "scope": spec.scope,
            "platforms": list(spec.platforms),
            "status": "failed",
            "tests_run": tests_run,
            "returncode": proc.returncode,
            "error": _failure_summary(spec.path, proc),
            "output": _full_output(proc),
        }
    return {
        "path": spec.path,
        "scope": spec.scope,
        "platforms": list(spec.platforms),
        "status": "passed",
        "tests_run": tests_run,
    }


def _run_live_check(repo_root: Path, spec: CommandCheckSpec) -> dict[str, Any]:
    target = repo_root / spec.path
    if not target.is_file():
        return {
            "id": spec.id,
            "path": spec.path,
            "scope": spec.scope,
            "platforms": list(spec.platforms),
            "status": "missing",
            "error": f"missing check script: {spec.path}",
        }
    proc = subprocess.run(
        [sys.executable, str(target), *spec.args],
        cwd=str(repo_root),
        capture_output=True,
        text=True,
        # Undecodable output must not crash the runner or hide the failure.
        errors="backslashreplace",
        check=False,
    )
    if proc.returncode != 0:
        return {
            "id": spec.id,
            "path": spec.path,
            "scope": spec.scope,
            "platforms": list(spec.platforms),
            "status": "failed",
            "returncode": proc.returncode,
            "error": _failure_summary(spec.path, proc),
            "output": _full_output(proc),
        }
    return {
        "id": spec.id,
        "path": spec.path,
        "scope": spec.scope,
        "platforms": list(spec.platforms),
        "status": "passed",
    }


def run_qualification(
    repo_root: Path = REPO_ROOT,
    host_os: str | None = None,
) -> dict[str, Any]:
    current_os = host_os or platform.system()
    expected_tests = {s.path for s in TEST_SUITES}
    discovered_tests = _discover_mixed_tests(repo_root)
    unlisted_tests = sorted(discovered_tests - expected_tests)

    suite_results = [_run_test_suite(repo_root, spec) for spec in TEST_SUITES]
    live_results = [_run_live_check(repo_root, spec) for spec in LIVE_CHECKS]

    inventory_path = repo_root / "mixed" / "retirement-inventory.json"
    rollout_report = rollout.evaluate_all(repo_root, inventory_path)

    host_summaries: list[dict[str, Any]] = []
    for plat in rollout_report["platforms"]:
        name = plat["platform"]
        required_os, unrun_reason = UNRUN_HOST_GATES[name]
        tested_fixtures = [
            r["path"] for r in suite_results if r["status"] == "passed" and name in r["platforms"]
        ] + [
            r["id"] for r in live_results if r["status"] == "passed" and name in r["platforms"]
        ]
        # Never claim an actual host release/device gate passed from local fixtures.
        if name == "ios" or current_os != required_os:
            host_gate_status = "unsupported-on-host"
        else:
            host_gate_status = "unrun"
        host_summaries.append(
            {
                "platform": name,
                "group": plat.get("group"),
                "tested_fixtures": tested_fixtures,
                "actual_host_gate_status": host_gate_status,
                "unrun_host_gates": unrun_reason,
                "release_switch_eligible": plat["eligible"],
                "recommendation": plat["recommendation"],
                "release_host": plat.get("release_host"),
                "pilot_build": plat.get("pilot_build"),
            }
        )

    errors: list[str] = []
    for rel in unlisted_tests:
        errors.append(f"unlisted mixed test suite not wired into mixed/qualify.py: {rel}")
    for r in suite_results:
        if r["status"] != "passed":
            errors.append(r["error"])
    for r in live_results:
        if r["status"] != "passed":
            errors.append(r["error"])
    if not rollout_report["ok"]:
        errors.append("rollout inventory evaluation failed")

    return {
        "ok": len(errors) == 0,
        "host_os": current_os,
        "total_tests_run": sum(r["tests_run"] for r in suite_results),
        "test_suites": suite_results,
        "live_checks": live_results,
        "unlisted_tests": unlisted_tests,
        "global_rust_renderer_deletable": rollout_report["global_rust_renderer_deletable"],
        "hosts": host_summaries,
        "errors": errors,
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Lightweight repeatable local qualification runner for mixed/ (Wave 40)."
    )
    parser.add_argument(
        "--repo-root",
        type=Path,
        default=REPO_ROOT,
        help="Repository root to qualify (defaults to this checkout).",
    )
    parser.add_argument(
        "--json",
        action="store_true",
        help="Emit machine-readable JSON.",
    )
    args = parser.parse_args(argv)

    result = run_qualification(args.repo_root.resolve())
    if args.json:
        print(json.dumps(result, indent=2))
    else:
        print(
            f"Mixed qualification (ok={result['ok']}, host_os={result['host_os']}, "
            f"tests_run={result['total_tests_run']}, "
            f"global_rust_renderer_deletable={result['global_rust_renderer_deletable']}):"
        )
        print("  Tested local suites:")
        for r in result["test_suites"]:
            print(f"    [{r['status']}] {r['path']} ({r['tests_run']} tests, {r['scope']})")
        print("  Live policy & portable contract checks:")
        for r in result["live_checks"]:
            print(f"    [{r['status']}] {r['id']} ({r['path']}, {r['scope']})")
        print("  Host evidence summary (from mixed/retirement-inventory.json via rollout.py):")
        for h in result["hosts"]:
            print(
                f"    {h['platform']} ({h['group']}): "
                f"actual_host_gate={h['actual_host_gate_status']} "
                f"release_switch_eligible={h['release_switch_eligible']} "
                f"recommendation={h['recommendation']}"
            )
            print(f"      tested_fixtures: {', '.join(h['tested_fixtures']) or 'none'}")
            print(f"      unrun_host_gates: {h['unrun_host_gates']}")
        # Keep the report ahead of the failure details when CI merges both streams.
        sys.stdout.flush()
        for r in result["test_suites"] + result["live_checks"]:
            if r.get("output"):
                print(f"----- output of {r['path']} ({r['status']}, {_exit_status(r['returncode'])}) -----", file=sys.stderr)
                print(r["output"], file=sys.stderr)
                print(f"----- end of {r['path']} -----", file=sys.stderr)
        if result["errors"]:
            for err in result["errors"]:
                print(f"FAIL: {err}", file=sys.stderr)

    return 0 if result["ok"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
