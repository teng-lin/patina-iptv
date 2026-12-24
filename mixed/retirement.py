#!/usr/bin/env python3
"""Fail-closed release gate for retiring Rust Settings view.rs and editors.rs.

Verifies:
1. Every unretired host/package/test entry keeps its Rust Settings renderer
   (view.rs, editors.rs, settings_view::layer export and shell/app.rs wiring).
2. A ready TSX entry records compilation, release packaging and device checks
   and links to existing evidence. Reviewers verify the evidence itself.
3. Discovered hosts, packaging scripts and Rust App examples are inventoried.
"""
from __future__ import annotations

import argparse
import json
import re
from pathlib import Path
import sys

VALID_KINDS = {"platform-release", "pilot-build", "test-host", "tooling"}
VALID_RENDERERS = {"rust-native", "tsx-embedded"}
VALID_COMPILE = {"rust-native", "tsx-verified", "tsx-unverified"}
VALID_ARTIFACT = {"rust-native", "tsx-unverified", "tsx-debug-only", "tsx-release-verified"}
VALID_RUNTIME = {"rust-native", "tsx-unverified", "tsx-headless-only", "tsx-device-verified"}

REPO_ROOT = Path(__file__).resolve().parents[1]
DEFAULT_INVENTORY = Path(__file__).resolve().parent / "retirement-inventory.json"


def _discover_required_paths(repo_root: Path) -> set[str]:
    required: set[str] = set()
    hosts_dir = repo_root / "hosts"
    if hosts_dir.is_dir():
        for child in sorted(hosts_dir.iterdir()):
            if not child.is_dir():
                continue
            for marker in ("Cargo.toml", "settings.gradle.kts", "settings.gradle"):
                if (child / marker).is_file():
                    required.add((child / marker).relative_to(repo_root).as_posix())
                    break
    for rel in ("crates/iptv-app/src/main.rs",):
        if (repo_root / rel).is_file():
            required.add(rel)
    for manifest in sorted((repo_root / "mixed").rglob("nsh.json")):
        required.add(manifest.relative_to(repo_root).as_posix())
    for pkg_dir in (repo_root / "tools", repo_root / "tools" / "ci"):
        if pkg_dir.is_dir():
            for pat in ("package-*.sh", "package-*.ps1"):
                for p in sorted(pkg_dir.glob(pat)):
                    required.add(p.relative_to(repo_root).as_posix())
    examples_dir = repo_root / "crates/iptv-app/examples"
    if examples_dir.is_dir():
        for p in sorted(examples_dir.glob("*.rs")):
            text = p.read_text(encoding="utf-8")
            if "iptv_app::App" in text or "AppSource::Rust" in text:
                required.add(p.relative_to(repo_root).as_posix())
    return required


def verify(repo_root: Path, inventory_path: Path) -> list[str]:
    errors: list[str] = []
    data = json.loads(inventory_path.read_text(encoding="utf-8"))
    entries = data.get("entries")
    if not isinstance(entries, list) or not entries:
        return ["inventory has no entries"]

    seen_ids: set[str] = set()
    covered_paths: set[str] = set()
    has_native_host = False

    for entry in entries:
        eid = entry.get("id", "<missing>")
        if not isinstance(eid, str) or not eid.strip() or eid == "<missing>":
            errors.append("each host must have an id")
            continue
        if eid in seen_ids:
            errors.append(f"duplicate entry id: {eid}")
        seen_ids.add(eid)

        if entry.get("kind") not in VALID_KINDS:
            errors.append(f"{eid}: invalid kind {entry.get('kind')!r}")
        renderer = entry.get("settings_renderer")
        compile_st = entry.get("compile_status")
        artifact_st = entry.get("artifact_status")
        runtime_st = entry.get("runtime_status")
        ready = entry.get("retirement_ready")

        if renderer not in VALID_RENDERERS:
            errors.append(f"{eid}: invalid settings_renderer {renderer!r}")
        if compile_st not in VALID_COMPILE:
            errors.append(f"{eid}: invalid compile_status {compile_st!r}")
        if artifact_st not in VALID_ARTIFACT:
            errors.append(f"{eid}: invalid artifact_status {artifact_st!r}")
        if runtime_st not in VALID_RUNTIME:
            errors.append(f"{eid}: invalid runtime_status {runtime_st!r}")
        if not isinstance(ready, bool):
            errors.append(f"{eid}: retirement_ready must be bool")

        entry_paths = entry.get("entry_paths") or []
        if not entry_paths:
            errors.append(f"{eid}: entry_paths must be non-empty")
        for rel in entry_paths:
            covered_paths.add(rel)
            if not (repo_root / rel).is_file():
                errors.append(f"{eid}: missing entry_path {rel}")

        for check in entry.get("marker_checks") or []:
            rel = check["path"]
            sub = check["substring"]
            target = repo_root / rel
            if not target.is_file():
                errors.append(f"{eid}: marker file missing: {rel}")
            elif sub not in target.read_text(encoding="utf-8"):
                errors.append(f"{eid}: marker {sub!r} not found in {rel}")

        for stage, status in (("compile", compile_st), ("artifact", artifact_st), ("runtime", runtime_st)):
            if (renderer == "rust-native") != (status == "rust-native"):
                errors.append(f"{eid}: inconsistent {stage} status for {renderer}")

        if renderer == "rust-native":
            has_native_host = True
            if ready:
                errors.append(
                    f"{eid}: still-native host cannot claim retirement_ready=true"
                )
            if not entry.get("blocking_evidence"):
                errors.append(
                    f"{eid}: still-native host must list blocking_evidence"
                )
        elif renderer == "tsx-embedded":
            ev_paths = entry.get("evidence_paths") or []
            for ev in ev_paths:
                if not (repo_root / ev).is_file():
                    errors.append(f"{eid}: missing evidence_path {ev}")
            if ready:
                if compile_st != "tsx-verified":
                    errors.append(
                        f"{eid}: retirement_ready=true requires compile_status='tsx-verified', got {compile_st!r}"
                    )
                if artifact_st != "tsx-release-verified":
                    errors.append(
                        f"{eid}: retirement_ready=true requires artifact_status='tsx-release-verified', got {artifact_st!r}"
                    )
                if runtime_st != "tsx-device-verified":
                    errors.append(
                        f"{eid}: retirement_ready=true requires runtime_status='tsx-device-verified', got {runtime_st!r}"
                    )
                if entry.get("blocking_evidence"):
                    errors.append(
                        f"{eid}: retirement_ready=true must have empty blocking_evidence"
                    )
                if not ev_paths:
                    errors.append(
                        f"{eid}: retirement_ready=true requires non-empty evidence_paths"
                    )
            else:
                if not entry.get("blocking_evidence"):
                    errors.append(
                        f"{eid}: retirement_ready=false must list blocking_evidence"
                    )

    # Audit former test/tool consumers too. They cannot shelter new callers
    # from the scan below, or take the place of a shipping host.
    independent = data.get("non_consumers", [])
    if not isinstance(independent, list):
        return [*errors, "non_consumers must be a list"]
    for row in independent:
        if not isinstance(row, dict):
            errors.append("invalid non-consumer record")
            continue
        eid = row.get("id")
        if not isinstance(eid, str) or not eid.strip() or eid in seen_ids:
            errors.append(f"duplicate or missing non-consumer id: {eid}")
            continue
        seen_ids.add(eid)
        if row.get("kind") not in ("test-host", "tooling"):
            errors.append(f"{eid}: only tests and tools may be non-consumers")
        if not isinstance(row.get("reason"), str) or not row["reason"].strip():
            errors.append(f"{eid}: explain why this does not mount Settings")
        for field in ("entry_paths", "evidence_paths", "marker_checks"):
            if not isinstance(row.get(field), list) or not row[field]:
                errors.append(f"{eid}: missing {field}")
                continue
            for item in row[field]:
                marker = field == "marker_checks"
                rel = item.get("path") if marker and isinstance(item, dict) else item
                if (not isinstance(rel, str) or Path(rel).is_absolute() or ".." in Path(rel).parts
                        or not (repo_root / rel).is_file()):
                    errors.append(f"{eid}: invalid {field} path {rel}")
                elif marker:
                    sub = item.get("substring") if isinstance(item, dict) else None
                    if not isinstance(sub, str) or not sub.strip() or sub not in (repo_root / rel).read_text(encoding="utf-8"):
                        errors.append(f"{eid}: missing independence marker in {rel}")
                elif field == "entry_paths":
                    covered_paths.add(rel)

    # Preserve rollback until all hosts qualify, even after the last native switch.
    if has_native_host or any(not e.get("retirement_ready") for e in entries):
        reason = "still-native host" if has_native_host else "unretired TSX host"
        renderer_files = data.get("rust_renderer_files") or []
        renderer_exports = data.get("rust_renderer_exports") or []
        if not renderer_files:
            errors.append(
                f"{reason} requires non-empty rust_renderer_files in inventory"
            )
        if not renderer_exports:
            errors.append(
                f"{reason} requires non-empty rust_renderer_exports in inventory"
            )
        for rel in renderer_files:
            if not (repo_root / rel).is_file():
                errors.append(
                    f"{reason} requires Rust Settings renderer file, missing: {rel}"
                )
        for exp in renderer_exports:
            rel = exp["path"]
            sub = exp["substring"]
            target = repo_root / rel
            if not target.is_file() or sub not in target.read_text(encoding="utf-8"):
                errors.append(
                    f"{reason} requires Rust Settings export {sub!r} in {rel}"
                )

    # Track direct calls even when their original host has been retired. The
    # shell wiring is removed with the renderer itself. This is a lexical
    # check for qualified calls, not a resolver for aliases or macros.
    pending = {path for entry in entries if not entry.get("retirement_ready")
               for path in entry.get("entry_paths") or []}
    call = re.compile(r"\bsettings_view\s*::\s*layer\s*\(")
    for pattern in ("crates/*/src/**/*.rs", "crates/*/examples/**/*.rs",
                    "crates/*/tests/**/*.rs", "hosts/*/src/**/*.rs"):
        for source in sorted(repo_root.glob(pattern)):
            rel = source.relative_to(repo_root).as_posix()
            if rel in pending or rel == "crates/iptv-app/src/shell/app.rs":
                continue
            if call.search(source.read_text(encoding="utf-8")):
                errors.append(f"direct Rust Settings caller requires an unretired inventory entry: {rel}")

    # Rule 3: Fail closed on untracked hosts, packaging scripts, or Rust App examples.
    discovered = _discover_required_paths(repo_root)
    for missing in sorted(discovered - covered_paths):
        errors.append(f"untracked host/package/example missing from inventory: {missing}")

    return errors


def can_delete_rust_settings_renderer(repo_root: Path, inventory_path: Path) -> tuple[bool, list[str]]:
    errors = verify(repo_root, inventory_path)
    if errors:
        return False, errors
    data = json.loads(inventory_path.read_text(encoding="utf-8"))
    blockers = [
        f"{e['id']} ({e['settings_renderer']}: compile={e['compile_status']}, "
        f"artifact={e['artifact_status']}, runtime={e['runtime_status']})"
        for e in data["entries"]
        if not e["retirement_ready"]
    ]
    return len(blockers) == 0, blockers


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Fail-closed release gate for retiring Rust Settings view.rs/editors.rs."
    )
    parser.add_argument(
        "--inventory",
        type=Path,
        default=DEFAULT_INVENTORY,
        help="Path to retirement-inventory.json",
    )
    parser.add_argument(
        "--require-ready",
        action="store_true",
        help="Exit non-zero unless all blockers are cleared and deletion is allowed.",
    )
    parser.add_argument(
        "--json",
        action="store_true",
        help="Emit machine-readable JSON status.",
    )
    args = parser.parse_args(argv)

    errors = verify(REPO_ROOT, args.inventory)
    if errors:
        if args.json:
            print(json.dumps({"ok": False, "can_delete": False, "errors": errors}, indent=2))
        else:
            for err in errors:
                print(f"FAIL: {err}", file=sys.stderr)
        return 1

    can_delete, blockers = can_delete_rust_settings_renderer(REPO_ROOT, args.inventory)
    if args.json:
        print(
            json.dumps(
                {
                    "ok": True,
                    "can_delete": can_delete,
                    "remaining_blockers": len(blockers),
                    "blockers": blockers,
                },
                indent=2,
            )
        )
    else:
        print(
            f"Retirement gate inventory OK ({len(blockers)} remaining blockers; can_delete={can_delete})."
        )
        for b in blockers:
            print(f"  BLOCKED: {b}")

    if args.require_ready and not can_delete:
        if not args.json:
            print(
                "FAIL: --require-ready set but Rust Settings renderer deletion is still blocked.",
                file=sys.stderr,
            )
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
