#!/usr/bin/env python3
"""Wave 38 platform-specific staged rollout and rollback eligibility checker.

Consumes mixed/retirement-inventory.json directly (no second status registry),
verifies inventory integrity via mixed/retirement.py, distinguishes pilot builds
from actual release hosts, and fails closed unless a target platform has:
  1. Valid release-host compilation, release-artifact, and device-runtime evidence.
  2. An intact Rust Settings renderer rollback target in the repository.
  3. Tested rollback + isolated package fallback evidence for that platform.

Unrelated platforms do not block a single host's staged switch recommendation,
while deleting Rust Settings view.rs/editors.rs remains gated globally by
mixed/retirement.py --require-ready.
"""
from __future__ import annotations

import argparse
from dataclasses import dataclass
import json
from pathlib import Path
import sys
from typing import Any

sys.path.insert(0, str(Path(__file__).resolve().parent))
import retirement

REPO_ROOT = Path(__file__).resolve().parents[1]
DEFAULT_INVENTORY = retirement.DEFAULT_INVENTORY


@dataclass(frozen=True)
class PlatformSpec:
    name: str
    group: str
    release_entry_id: str
    pilot_entry_id: str | None


# Declarative mapping to existing entries in mixed/retirement-inventory.json.
# Statuses and evidence live solely in retirement-inventory.json.
PLATFORMS: tuple[PlatformSpec, ...] = (
    PlatformSpec("linux", "desktop", "linux-default-binary", "linux-embedded-pilot"),
    PlatformSpec("macos", "desktop", "macos-package", "macos-embedded-pilot"),
    PlatformSpec("windows", "desktop", "windows-package", "windows-embedded-pilot"),
    PlatformSpec("android", "mobile", "android-host", "android-tablet-pilot"),
    PlatformSpec("ios", "mobile", "ios-host", None),
)
PLATFORM_BY_NAME: dict[str, PlatformSpec] = {p.name: p for p in PLATFORMS}


def _summarize_entry(entry: dict[str, Any] | None) -> dict[str, Any] | None:
    if entry is None:
        return None
    return {
        "id": entry["id"],
        "kind": entry["kind"],
        "settings_renderer": entry["settings_renderer"],
        "compile_status": entry["compile_status"],
        "artifact_status": entry["artifact_status"],
        "runtime_status": entry["runtime_status"],
        "retirement_ready": entry["retirement_ready"],
        "evidence_paths": list(entry.get("evidence_paths") or []),
        "blocking_evidence": list(entry.get("blocking_evidence") or []),
    }


def _check_rust_rollback_target(repo_root: Path, data: dict[str, Any]) -> list[str]:
    """Verify the native Rust Settings renderer still exists as a rollback target."""
    blockers: list[str] = []
    renderer_files = data.get("rust_renderer_files") or []
    renderer_exports = data.get("rust_renderer_exports") or []
    if not renderer_files:
        blockers.append("rollback target missing: rust_renderer_files is empty in inventory")
    if not renderer_exports:
        blockers.append("rollback target missing: rust_renderer_exports is empty in inventory")
    for rel in renderer_files:
        if not (repo_root / rel).is_file():
            blockers.append(f"rollback target missing: Rust Settings renderer file {rel}")
    for exp in renderer_exports:
        rel = exp.get("path", "")
        sub = exp.get("substring", "")
        target = repo_root / rel
        if not rel or not target.is_file() or sub not in target.read_text(encoding="utf-8"):
            blockers.append(f"rollback target missing: Rust Settings export {sub!r} in {rel}")
    return blockers


def _check_rollback_evidence(
    repo_root: Path,
    platform: str,
    rollback_evidence_path: Path | None,
) -> tuple[bool, list[str]]:
    """Fail closed unless explicit, valid, platform-matching rollback evidence exists."""
    if rollback_evidence_path is None:
        return False, [
            f"{platform}: tested rollback evidence not provided (pass --rollback-evidence)"
        ]
    if not rollback_evidence_path.is_file():
        return False, [
            f"{platform}: rollback evidence file missing: {rollback_evidence_path}"
        ]
    try:
        payload = json.loads(rollback_evidence_path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as exc:
        return False, [f"{platform}: invalid rollback evidence JSON: {exc}"]
    if not isinstance(payload, dict):
        return False, [f"{platform}: rollback evidence must be a JSON object"]

    # Support either a single-platform object or {"platforms": {name: {...}}}.
    if "platforms" in payload:
        platforms_map = payload["platforms"]
        if not isinstance(platforms_map, dict):
            return False, [f"{platform}: rollback evidence 'platforms' must be a JSON object"]
        record = platforms_map.get(platform)
    else:
        record = payload
    if not isinstance(record, dict):
        return False, [f"{platform}: rollback evidence contains no record for platform {platform!r}"]

    blockers: list[str] = []
    if record.get("platform") != platform:
        blockers.append(
            f"{platform}: rollback evidence platform mismatch (expected {platform!r}, got {record.get('platform')!r})"
        )
    if record.get("tested") is not True:
        blockers.append(f"{platform}: rollback evidence must record tested=true")
    if record.get("reverted_to_rust_renderer") is not True:
        blockers.append(
            f"{platform}: rollback evidence must confirm reverted_to_rust_renderer=true"
        )
    if record.get("isolated_package_fallback_verified") is not True:
        blockers.append(
            f"{platform}: rollback evidence must confirm isolated_package_fallback_verified=true"
        )
    ev_paths = record.get("evidence_paths")
    if not isinstance(ev_paths, list) or not ev_paths:
        blockers.append(f"{platform}: rollback evidence must list non-empty evidence_paths")
    else:
        for rel in ev_paths:
            if (
                not isinstance(rel, str)
                or not rel
                or Path(rel).is_absolute()
                or ".." in Path(rel).parts
                or not (repo_root / rel).is_file()
            ):
                blockers.append(f"{platform}: missing or invalid rollback evidence_path {rel!r}")
    return len(blockers) == 0, blockers


def evaluate_platform(
    repo_root: Path,
    inventory_path: Path,
    platform: str,
    rollback_evidence_path: Path | None = None,
) -> dict[str, Any]:
    if platform not in PLATFORM_BY_NAME:
        return {
            "ok": False,
            "platform": platform,
            "eligible": False,
            "recommendation": "blocked",
            "errors": [f"unknown platform: {platform!r}"],
            "blockers": [f"unknown platform: {platform!r}"],
        }
    if not inventory_path.is_file():
        return {
            "ok": False,
            "platform": platform,
            "eligible": False,
            "recommendation": "blocked",
            "errors": [f"missing inventory file: {inventory_path}"],
            "blockers": [f"missing inventory file: {inventory_path}"],
        }
    try:
        inv_errors = retirement.verify(repo_root, inventory_path)
    except (OSError, json.JSONDecodeError, KeyError, TypeError) as exc:
        return {
            "ok": False,
            "platform": platform,
            "eligible": False,
            "recommendation": "blocked",
            "errors": [f"inventory verification failed: {exc}"],
            "blockers": [f"inventory verification failed: {exc}"],
        }
    if inv_errors:
        return {
            "ok": False,
            "platform": platform,
            "eligible": False,
            "recommendation": "blocked",
            "errors": inv_errors,
            "blockers": [f"inventory verification failed: {e}" for e in inv_errors],
        }

    data = json.loads(inventory_path.read_text(encoding="utf-8"))
    by_id = {e["id"]: e for e in data["entries"]}
    spec = PLATFORM_BY_NAME[platform]
    release = by_id.get(spec.release_entry_id)
    pilot = by_id.get(spec.pilot_entry_id) if spec.pilot_entry_id else None

    blockers: list[str] = []
    if release is None:
        blockers.append(
            f"{platform}: missing release host entry {spec.release_entry_id!r} in inventory"
        )
    else:
        if release.get("kind") != "platform-release":
            blockers.append(
                f"{platform}: {spec.release_entry_id} must have kind='platform-release', got {release.get('kind')!r}"
            )
        if release.get("settings_renderer") != "tsx-embedded":
            blockers.append(
                f"{platform}: release host {spec.release_entry_id} still uses settings_renderer={release.get('settings_renderer')!r} (pilot readiness does not substitute for release host)"
            )
        if release.get("compile_status") != "tsx-verified":
            blockers.append(
                f"{platform}: release host {spec.release_entry_id} requires compile_status='tsx-verified', got {release.get('compile_status')!r}"
            )
        if release.get("artifact_status") != "tsx-release-verified":
            blockers.append(
                f"{platform}: release host {spec.release_entry_id} requires artifact_status='tsx-release-verified', got {release.get('artifact_status')!r}"
            )
        if release.get("runtime_status") != "tsx-device-verified":
            blockers.append(
                f"{platform}: release host {spec.release_entry_id} requires runtime_status='tsx-device-verified', got {release.get('runtime_status')!r}"
            )
        if release.get("retirement_ready") is not True:
            blockers.append(
                f"{platform}: release host {spec.release_entry_id} has retirement_ready=false"
            )
        ev_paths = release.get("evidence_paths") or []
        if not ev_paths:
            blockers.append(
                f"{platform}: release host {spec.release_entry_id} has no evidence_paths"
            )
        for ev in ev_paths:
            if not (repo_root / ev).is_file():
                blockers.append(
                    f"{platform}: release host {spec.release_entry_id} missing evidence_path {ev}"
                )
        for note in release.get("blocking_evidence") or []:
            blockers.append(f"{platform}: {note}")

    if spec.pilot_entry_id and pilot is None:
        blockers.append(
            f"{platform}: missing pilot entry {spec.pilot_entry_id!r} in inventory"
        )

    rollback_target_blockers = _check_rust_rollback_target(repo_root, data)
    blockers.extend(rollback_target_blockers)
    rollback_ok, rollback_ev_blockers = _check_rollback_evidence(
        repo_root, platform, rollback_evidence_path
    )
    blockers.extend(rollback_ev_blockers)

    eligible = len(blockers) == 0
    hold = "hold-rust-default"
    if release and release.get("settings_renderer") == "tsx-embedded":
        hold = "hold-release"
    return {
        "ok": True,
        "platform": platform,
        "group": spec.group,
        "eligible": eligible,
        "recommendation": "switch-eligible" if eligible else hold,
        "release_host": _summarize_entry(release),
        "pilot_build": _summarize_entry(pilot),
        "rollback_target_intact": len(rollback_target_blockers) == 0,
        "rollback_tested": rollback_ok,
        "blockers": blockers,
    }


def evaluate_all(
    repo_root: Path,
    inventory_path: Path,
    platforms: list[str] | None = None,
    rollback_evidence_path: Path | None = None,
) -> dict[str, Any]:
    selected = platforms if platforms else [p.name for p in PLATFORMS]
    results = [
        evaluate_platform(repo_root, inventory_path, name, rollback_evidence_path)
        for name in selected
    ]
    all_ok = all(r["ok"] for r in results)
    can_delete_rust = False
    if all_ok:
        can_delete_rust, _ = retirement.can_delete_rust_settings_renderer(
            repo_root, inventory_path
        )
    return {
        "ok": all_ok,
        "inventory": str(inventory_path),
        "global_rust_renderer_deletable": can_delete_rust,
        "platforms": results,
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Platform-specific staged rollout & rollback eligibility checker (Wave 38)."
    )
    parser.add_argument(
        "--inventory",
        type=Path,
        default=DEFAULT_INVENTORY,
        help="Path to mixed/retirement-inventory.json",
    )
    parser.add_argument(
        "--platform",
        action="append",
        choices=[p.name for p in PLATFORMS],
        help="Evaluate only the named platform(s) (repeatable; defaults to all).",
    )
    parser.add_argument(
        "--rollback-evidence",
        type=Path,
        default=None,
        help="Path to tested rollback evidence JSON for the target platform(s).",
    )
    parser.add_argument(
        "--require-eligible",
        action="store_true",
        help="Exit non-zero unless every selected platform is switch-eligible.",
    )
    parser.add_argument(
        "--json",
        action="store_true",
        help="Emit machine-readable JSON.",
    )
    args = parser.parse_args(argv)

    report = evaluate_all(
        REPO_ROOT,
        args.inventory,
        platforms=args.platform,
        rollback_evidence_path=args.rollback_evidence,
    )
    if args.json:
        print(json.dumps(report, indent=2))
    else:
        print(
            f"Staged rollout check (ok={report['ok']}, "
            f"global_rust_renderer_deletable={report['global_rust_renderer_deletable']}):"
        )
        for p in report["platforms"]:
            rel = p.get("release_host") or {}
            pil = p.get("pilot_build")
            pilot_desc = (
                f"{pil['id']} ({pil['settings_renderer']}: compile={pil['compile_status']}, "
                f"artifact={pil['artifact_status']}, runtime={pil['runtime_status']})"
                if pil
                else "none"
            )
            print(
                f"  [{p.get('group', '?')}] {p['platform']}: "
                f"recommendation={p['recommendation']} eligible={p['eligible']} "
                f"rollback_target_intact={p.get('rollback_target_intact')} "
                f"rollback_tested={p.get('rollback_tested')}"
            )
            if rel:
                print(
                    f"    release: {rel['id']} ({rel['settings_renderer']}: "
                    f"compile={rel['compile_status']}, artifact={rel['artifact_status']}, "
                    f"runtime={rel['runtime_status']})"
                )
            print(f"    pilot:   {pilot_desc}")
            for b in p["blockers"]:
                print(f"    BLOCKER: {b}")

    if not report["ok"]:
        return 1
    if args.require_eligible and not all(p["eligible"] for p in report["platforms"]):
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
