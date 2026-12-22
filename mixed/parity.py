#!/usr/bin/env python3
"""Executable Settings parity inventory verifier (Rust vs TSX mixed pilot).

Parses the live Rust/TSX sources and checks mixed/parity-matrix.json against
actual source definitions and mixed/run.sh workflows without running Cargo.
"""
from __future__ import annotations

import argparse
import json
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[1]
DEFAULT_MATRIX = Path(__file__).resolve().parent / "parity-matrix.json"


def _extract_enum_variants(source: str, enum_name: str) -> list[str]:
    match = re.search(rf"\benum\s+{re.escape(enum_name)}\s*\{{", source)
    if not match:
        raise ValueError(f"enum {enum_name} not found")
    i = match.end()
    depth = 1
    body_start = i
    while i < len(source) and depth > 0:
        ch = source[i]
        if ch == "{":
            depth += 1
        elif ch == "}":
            depth -= 1
        i += 1
    body = source[body_start : i - 1]
    variants: list[str] = []
    # Strip line comments and attributes, then read top-level variant identifiers.
    lines = [re.sub(r"//.*", "", line).strip() for line in body.splitlines()]
    brace_depth = 0
    paren_depth = 0
    for line in lines:
        if not line or line.startswith("#["):
            continue
        if brace_depth == 0 and paren_depth == 0:
            m = re.match(r"^([A-Z][A-Za-z0-9_]*)\b", line)
            if m:
                variants.append(m.group(1))
        brace_depth += line.count("{") - line.count("}")
        paren_depth += line.count("(") - line.count(")")
    return variants


def _extract_pages(settings_screen_src: str) -> list[str]:
    match = re.search(r"const\s+PAGES:\s*&\[Page\]\s*=\s*&\[", settings_screen_src)
    if not match:
        raise ValueError("const PAGES not found in settings_screen.rs")
    end = settings_screen_src.find("];", match.end())
    if end == -1:
        raise ValueError("unterminated PAGES array in settings_screen.rs")
    block = settings_screen_src[match.end() : end]
    return re.findall(r'key:\s*"([a-z0-9_]+)"', block)


def _extract_pilot_forms(pilot_src: str) -> set[str]:
    return set(re.findall(r'\bf\.form\s*=\s*"([a-z0-9-]+)"\.into\(\)', pilot_src))


def _extract_max_surfaces(multiview_src: str) -> int:
    match = re.search(r"pub\s+const\s+MAX_SURFACES:\s*usize\s*=\s*(\d+);", multiview_src)
    if not match:
        raise ValueError("MAX_SURFACES not found in iptv-core/src/multiview.rs")
    return int(match.group(1))


def _extract_run_sh_arrays(run_sh: str) -> tuple[set[str], set[str]]:
    def parse_array(name: str) -> set[str]:
        m = re.search(rf"^{name}=\((.*?)\n\)", run_sh, re.MULTILINE | re.DOTALL)
        if not m:
            raise ValueError(f"{name}=(...) array not found in mixed/run.sh")
        items: set[str] = set()
        for line in m.group(1).splitlines():
            tok = line.strip()
            if tok and not tok.startswith("#") and "::" in tok:
                items.add(tok)
        return items

    rust_settings = parse_array("settings")
    mixed_workflows = parse_array("desktop") | rust_settings
    return rust_settings, mixed_workflows


def _test_fn_exists(repo_root: Path, workflow: str) -> bool:
    if "::" not in workflow:
        return False
    module, fn_name = workflow.split("::", 1)
    test_file = repo_root / "crates/iptv-app/tests/app" / f"{module}.rs"
    if not test_file.is_file():
        return False
    src = test_file.read_text(encoding="utf-8")
    return re.search(rf"\bfn\s+{re.escape(fn_name)}\s*\(", src) is not None


def verify(repo_root: Path, matrix_path: Path) -> list[str]:
    errors: list[str] = []
    matrix = json.loads(matrix_path.read_text(encoding="utf-8"))

    settings_screen_src = (
        repo_root / "crates/iptv-app/src/stores/settings_screen.rs"
    ).read_text(encoding="utf-8")
    model_src = (
        repo_root / "crates/iptv-app/src/screens/settings_view/model.rs"
    ).read_text(encoding="utf-8")
    pilot_src = (
        repo_root / "crates/iptv-app/src/screens/settings_view/model/contract.rs"
    ).read_text(encoding="utf-8")
    mixed_view_src = (
        repo_root / "crates/iptv-app/src/screens/settings_view/mixed.rs"
    ).read_text(encoding="utf-8")
    shell_mixed_src = (
        repo_root / "crates/iptv-app/src/shell/mixed.rs"
    ).read_text(encoding="utf-8")
    lab_tsx_src = (repo_root / "mixed/Lab.tsx").read_text(encoding="utf-8")
    settings_tsx_src = (repo_root / "mixed/Settings.tsx").read_text(encoding="utf-8")
    multiview_src = (
        repo_root / "crates/iptv-core/src/multiview.rs"
    ).read_text(encoding="utf-8")
    run_sh_src = (repo_root / "mixed/run.sh").read_text(encoding="utf-8")

    # 1. Pages: exact 1:1 match with PAGES in settings_screen.rs.
    source_pages = _extract_pages(settings_screen_src)
    matrix_pages = [p["key"] for p in matrix["pages"]]
    if len(matrix_pages) != len(set(matrix_pages)):
        errors.append(f"duplicate page keys in matrix: {matrix_pages}")
    if set(matrix_pages) != set(source_pages):
        missing = sorted(set(source_pages) - set(matrix_pages))
        extra = sorted(set(matrix_pages) - set(source_pages))
        errors.append(f"pages mismatch vs PAGES: missing={missing} extra={extra}")

    # 2. EditorKind: exact 1:1 match with settings_screen.rs.
    source_editors = _extract_enum_variants(settings_screen_src, "EditorKind")
    matrix_editor_kinds = [
        e["editor_kind"] for e in matrix["editors"] if e.get("editor_kind") is not None
    ]
    if set(matrix_editor_kinds) != set(source_editors):
        missing = sorted(set(source_editors) - set(matrix_editor_kinds))
        extra = sorted(set(matrix_editor_kinds) - set(source_editors))
        errors.append(f"EditorKind mismatch: missing={missing} extra={extra}")

    # 3. Pilot forms: exact 1:1 match with f.form = "..." in contract.rs + TSX / native routing.
    source_forms = _extract_pilot_forms(pilot_src)
    matrix_forms = {
        e["pilot_form"] for e in matrix["editors"] if e.get("pilot_form") is not None
    }
    if matrix_forms != source_forms:
        missing = sorted(source_forms - matrix_forms)
        extra = sorted(matrix_forms - source_forms)
        errors.append(f"contract.rs form mismatch: missing={missing} extra={extra}")

    for editor in matrix["editors"]:
        eid = editor["id"]
        renderer = editor["renderer"]
        if renderer == "tsx":
            tsx_rel = editor.get("tsx_file")
            form = editor.get("pilot_form")
            if not tsx_rel or not (repo_root / tsx_rel).is_file():
                errors.append(f"editor {eid}: missing tsx_file {tsx_rel!r}")
                continue
            tsx_src = (repo_root / tsx_rel).read_text(encoding="utf-8")
            # For text/vpn-link, Lab.tsx/Vpn.tsx route via editorFor / vpn- fallback;
            # verify either the literal form string or the delegated module symbol exists.
            if form == "text":
                if "editorFor" not in tsx_src and "TextEditor" not in tsx_src:
                    errors.append(f"editor {eid}: {tsx_rel} does not define text editor")
            elif form == "vpn-link":
                if "vpn-link-input" not in tsx_src:
                    errors.append(f"editor {eid}: {tsx_rel} does not handle vpn-link")
            elif f'"{form}"' not in tsx_src:
                errors.append(f'editor {eid}: form "{form}" not referenced in {tsx_rel}')
        elif renderer == "native-device-dialog":
            kind = editor.get("editor_kind")
            if not kind or f"EditorKind::{kind}" not in mixed_view_src:
                errors.append(
                    f"editor {eid}: native-device-dialog EditorKind::{kind} not routed in settings_view/mixed.rs"
                )
        else:
            errors.append(f"editor {eid}: unknown renderer {renderer!r}")

    # 4. Actions: exact 1:1 match with model.rs::Action, contract.rs::Edit, BlockedVpnAction.
    for key, (src, enum_name) in {
        "model": (model_src, "Action"),
        "edit": (pilot_src, "Edit"),
        "blocked_vpn": (pilot_src, "BlockedVpnAction"),
    }.items():
        actual = set(_extract_enum_variants(src, enum_name))
        declared = set(matrix["actions"][key])
        if actual != declared:
            errors.append(
                f"actions.{key} mismatch vs {enum_name}: "
                f"missing={sorted(actual - declared)} extra={sorted(declared - actual)}"
            )

    # 5. Window slots: match MAX_SURFACES, shell/mixed.rs props, and mixed/Lab.tsx props/testIDs.
    max_surfaces = _extract_max_surfaces(multiview_src)
    slots = matrix["window_slots"]
    if [s["surface"] for s in slots] != list(range(max_surfaces)):
        errors.append(
            f"window_slots surfaces {[s['surface'] for s in slots]} != 0..{max_surfaces}"
        )
    for slot in slots:
        surface = slot["surface"]
        rprop = slot["rust_prop"]
        tprop = slot["tsx_prop"]
        tid = slot["test_id"]
        if f"pub {rprop}:" not in shell_mixed_src:
            errors.append(f"window_slot {surface}: pub {rprop} missing in shell/mixed.rs")
        has_prop = f"{tprop}={{" in lab_tsx_src
        has_frame = f"SettingsBridge.frame({surface})" in lab_tsx_src
        has_tid = (
            f'testID="{tid}"' in lab_tsx_src
            or f'"{tid}"' in settings_tsx_src
            or (surface >= 2 and "`tsx-peer-${surface}`" in settings_tsx_src)
        )
        if not (has_prop and has_frame and has_tid):
            errors.append(
                f"window_slot {surface}: {tprop} / frame({surface}) / testID={tid} missing in mixed/Lab.tsx or mixed/Settings.tsx"
            )

    # 6. Workflows: every referenced Rust & mixed workflow must exist in tests/app and mixed/run.sh.
    rust_run_sh, mixed_run_sh = _extract_run_sh_arrays(run_sh_src)
    for page in matrix["pages"]:
        pkey = page["key"]
        if not page["mixed_workflows"] and not page["known_gaps"]:
            errors.append(f"page {pkey}: neither mixed_workflows nor known_gaps recorded")
        for wf in page["rust_workflows"]:
            if not _test_fn_exists(repo_root, wf):
                errors.append(f"page {pkey}: rust_workflow {wf} not found in tests/app")
            if wf not in rust_run_sh:
                errors.append(f"page {pkey}: rust_workflow {wf} not listed in mixed/run.sh settings=()")
        for wf in page["mixed_workflows"]:
            if not _test_fn_exists(repo_root, wf):
                errors.append(f"page {pkey}: mixed_workflow {wf} not found in tests/app")
            if wf not in mixed_run_sh:
                errors.append(f"page {pkey}: mixed_workflow {wf} not listed in mixed/run.sh desktop=()")

    for editor in matrix["editors"]:
        for wf in editor["workflows"]:
            if not _test_fn_exists(repo_root, wf):
                errors.append(f"editor {editor['id']}: workflow {wf} not found in tests/app")
            if wf not in mixed_run_sh:
                errors.append(f"editor {editor['id']}: workflow {wf} not listed in mixed/run.sh")

    for slot in slots:
        wf = slot["workflow"]
        if not _test_fn_exists(repo_root, wf):
            errors.append(f"window_slot {slot['surface']}: workflow {wf} not found in tests/app")
        if wf not in mixed_run_sh:
            errors.append(f"window_slot {slot['surface']}: workflow {wf} not listed in mixed/run.sh")

    return errors


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=ROOT)
    parser.add_argument("--matrix", type=Path, default=DEFAULT_MATRIX)
    parser.add_argument("--summary", action="store_true", help="Print compact parity summary")
    args = parser.parse_args(argv)

    errors = verify(args.root, args.matrix)
    if errors:
        for err in errors:
            print(f"FAIL: {err}", file=sys.stderr)
        return 1

    matrix = json.loads(args.matrix.read_text(encoding="utf-8"))
    if args.summary:
        tsx_editors = sum(1 for e in matrix["editors"] if e["renderer"] == "tsx")
        native_editors = sum(1 for e in matrix["editors"] if e["renderer"] == "native-device-dialog")
        print(
            f"Settings parity OK: {len(matrix['pages'])} pages, "
            f"{tsx_editors} TSX editors/overlays + {native_editors} native device dialogs, "
            f"{len(matrix['window_slots'])} desktop window slots, "
            f"{len(matrix['gated_and_gaps'])} gap/gate categories."
        )
    else:
        print("OK")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
