#!/usr/bin/env python3
"""Repeat changed Rust tests in supported suites with varied concurrency.

Selects added or modified Rust test functions in the supported `iptv-app`,
`iptv-runtime`, `iptv-sync` and `iptv-net` suites between `--base REF` and `HEAD`, builds
each affected test target once, and runs the selected tests repeatedly while
varying `--test-threads`. Fails closed on zero matches, build failures, test
failures, or timeouts.
"""
from __future__ import annotations

import argparse
from functools import cache
from dataclasses import dataclass
from pathlib import Path
import re
import subprocess
import sys

from rust_test_source import mask_rust

ROOT = Path(__file__).resolve().parents[2]
CONCURRENCY_CYCLE = (1, 4, 2, 8)
DEFAULT_RUNS = 10
DEFAULT_TIMEOUT_SECONDS = 300.0
DEFAULT_MAX_TESTS = 50
GIT_TIMEOUT_SECONDS = 60.0

HUNK_RE = re.compile(r"^@@ -\d+(?:,\d+)? \+(\d+)(?:,(\d+))? @@")
TEST_RESULT_RE = re.compile(
    r"^test result:\s+(ok|FAILED)\.\s+(\d+)\s+passed;\s+(\d+)\s+failed;\s+(\d+)\s+ignored;",
    re.MULTILINE,
)
MOD_RE = re.compile(r"\bmod\s+([A-Za-z_][A-Za-z0-9_]*)\s*\{")
MOD_DECL_RE = re.compile(r"\bmod\s+([A-Za-z_][A-Za-z0-9_]*)\s*;")
MASKED_PATH_ATTR_RE = re.compile(r"^#\s*\[\s*path\s*=\s*@\s*\]$")
PATH_ATTR_RE = re.compile(r'^#\s*\[\s*path\s*=\s*"([^"]+)"\s*\]$')
FN_RE = re.compile(r"\b(?:async\s+)?fn\s+([A-Za-z_][A-Za-z0-9_]*)\s*(?:<[^>]*>)?\s*\(")
TEST_ATTR_RE = re.compile(
    r"^#\s*\[\s*(?:[A-Za-z_][A-Za-z0-9_]*::)*test(?:\s*\([^]]*\))?\s*\]$"
)
IGNORE_ATTR_RE = re.compile(r"^#\s*\[\s*ignore(?:\s*=\s*.*)?\s*\]$")


@dataclass(frozen=True, order=True)
class Suite:
    package: str
    target_flag: str
    target_name: str | None
    features: tuple[str, ...]

    @property
    def label(self) -> str:
        if self.target_name:
            return f"{self.package}:{self.target_name}"
        return f"{self.package}:lib"

    def cargo_prefix(self, cargo: str) -> list[str]:
        cmd = [cargo, "test", "--locked", "-p", self.package]
        if self.features:
            cmd.extend(["--features", ",".join(self.features)])
        cmd.append(self.target_flag)
        if self.target_name:
            cmd.append(self.target_name)
        return cmd


@dataclass(frozen=True)
class TestFn:
    path: str
    filter_name: str
    start_line: int
    end_line: int
    ignored: bool


@dataclass(frozen=True)
class Selection:
    by_suite: dict[Suite, list[str]]
    ignored_tests: list[str]
    unsupported_files: list[str]
    omitted_by_cap: int


def classify_path(rel_path: str) -> tuple[Suite | None, bool, str | None]:
    """Return (suite, is_test_file, unsupported_reason) for a repo-relative path."""
    if not rel_path.endswith(".rs"):
        return None, False, f"non-Rust file: {rel_path}"

    parts = Path(rel_path).parts
    if len(parts) < 4 or parts[0] != "crates":
        return None, False, f"outside crates/: {rel_path}"

    crate = parts[1]
    area = parts[2]
    if crate == "iptv-app":
        if area == "tests" and len(parts) >= 4 and parts[3] == "app":
            return Suite("iptv-app", "--test", "app", ("test-support",)), True, None
        if area == "src":
            return Suite("iptv-app", "--lib", None, ("test-support",)), False, None
        return None, False, f"unsupported iptv-app scope: {rel_path}"

    if crate == "iptv-runtime":
        if area == "tests" and len(parts) >= 4 and parts[3] == "it":
            return Suite("iptv-runtime", "--test", "it", ("test-support",)), True, None
        if area == "src":
            return Suite("iptv-runtime", "--lib", None, ("test-support",)), False, None
        return None, False, f"unsupported iptv-runtime scope: {rel_path}"

    if crate == "iptv-sync" and area == "src":
        # The loopback transport tests are absent from the portable default build.
        return Suite("iptv-sync", "--lib", None, ("native",)), False, None

    if crate == "iptv-net":
        if area == "tests" and len(parts) >= 4 and parts[3] == "it":
            return Suite("iptv-net", "--test", "it", ("test-support",)), True, None
        if area == "src":
            return Suite("iptv-net", "--lib", None, ()), False, None
        return None, False, f"unsupported iptv-net scope: {rel_path}"

    return None, False, f"unsupported crate ({crate}): {rel_path}"


def file_module_prefix(rel_path: str) -> list[str]:
    """Derive the Rust module path segments from a supported file's path."""
    parts = list(Path(rel_path).parts)
    if parts[2] == "tests":
        # crates/<pkg>/tests/<target>/<sub...>.rs
        rel = parts[4:]
    else:
        # crates/<pkg>/src/<sub...>.rs
        rel = parts[3:]
    if not rel:
        return []
    stem = Path(rel[-1]).stem
    prefix = rel[:-1]
    if stem not in ("main", "lib", "mod"):
        prefix.append(stem)
    return prefix


def _scan_mod_declarations(source: str) -> list[tuple[list[str], str, str | None]]:
    """Return (inline_mod_prefix, mod_name, explicit_path) for external `mod name;` items."""
    raw_lines = source.splitlines()
    masked_lines = mask_rust(source).splitlines()
    decls: list[tuple[list[str], str, str | None]] = []
    brace_depth = 0
    mod_stack: list[tuple[str, int]] = []
    pending_path: str | None = None

    for raw_line, masked_line in zip(raw_lines, masked_lines):
        masked_stripped = masked_line.strip()
        if masked_stripped.startswith("#["):
            if MASKED_PATH_ATTR_RE.match(masked_stripped):
                match = PATH_ATTR_RE.match(raw_line.strip())
                if match:
                    pending_path = match.group(1)
        elif masked_stripped:
            decl_match = MOD_DECL_RE.search(masked_stripped)
            mod_match = MOD_RE.search(masked_stripped)
            if decl_match is not None:
                decls.append(([m for m, _ in mod_stack], decl_match.group(1), pending_path))
                pending_path = None
            elif mod_match is not None:
                mod_stack.append((mod_match.group(1), brace_depth + 1))
                pending_path = None
            elif not masked_stripped.startswith(("pub ", "pub(", "unsafe ")):
                pending_path = None

        for ch in masked_line:
            if ch == "{":
                brace_depth += 1
            elif ch == "}":
                brace_depth = max(0, brace_depth - 1)
                while mod_stack and brace_depth < mod_stack[-1][1]:
                    mod_stack.pop()

    return decls


def _integration_index(repo_root: Path, harness_dir: Path):
    """Index module owners once per harness, including explicit sibling aliases."""
    explicit_by_target: dict[Path, list[tuple[Path, list[str]]]] = {}
    plain_by_target: dict[Path, list[tuple[Path, list[str]]]] = {}

    for rs_file in sorted(harness_dir.rglob("*.rs")):
        rs_resolved = rs_file.resolve()
        if not rs_resolved.is_file() or not rs_resolved.is_relative_to(repo_root):
            continue
        source = rs_resolved.read_text(encoding="utf-8")
        for inline_mods, mod_name, explicit_path in _scan_mod_declarations(source):
            tail = [*inline_mods, mod_name]
            if explicit_path is not None:
                dest = (rs_resolved.parent / explicit_path).resolve()
                if dest.is_relative_to(repo_root):
                    explicit_by_target.setdefault(dest, []).append((rs_resolved, tail))
            else:
                base_dir = (
                    rs_resolved.parent
                    if rs_resolved.stem in ("main", "lib", "mod")
                    else rs_resolved.parent / rs_resolved.stem
                )
                for seg in inline_mods:
                    base_dir = base_dir / seg
                for candidate in (base_dir / f"{mod_name}.rs", base_dir / mod_name / "mod.rs"):
                    if candidate.is_file():
                        resolved_candidate = candidate.resolve()
                        if resolved_candidate.is_relative_to(repo_root):
                            plain_by_target.setdefault(resolved_candidate, []).append(
                                (rs_resolved, tail)
                            )

    return explicit_by_target, plain_by_target


def resolve_integration_module_prefix(repo: Path, rel_path: str, index_for_harness) -> list[str]:
    """Resolve the Rust module path for a file, honoring `#[path = "..."]` in integration harnesses."""
    default_prefix = file_module_prefix(rel_path)
    parts = Path(rel_path).parts
    if len(parts) < 5 or parts[2] != "tests":
        return default_prefix

    repo_root = repo.resolve()
    harness_dir = (repo / parts[0] / parts[1] / parts[2] / parts[3]).resolve()
    target_file = (repo / rel_path).resolve()
    if not harness_dir.is_relative_to(repo_root) or not target_file.is_relative_to(repo_root):
        raise ValueError(f"path escapes repository root: {rel_path}")
    if not harness_dir.is_dir():
        return default_prefix

    explicit_by_target, plain_by_target = index_for_harness(repo_root, harness_dir)

    def _resolve_file(file_path: Path, visiting: frozenset[Path]) -> list[str]:
        if file_path in visiting:
            raise ValueError(f"cyclic #[path] module mapping for {rel_path}")
        explicit = explicit_by_target.get(file_path, [])
        if not explicit:
            return file_module_prefix(file_path.relative_to(repo_root).as_posix())
        next_visiting = visiting | {file_path}
        candidates: set[tuple[str, ...]] = set()
        for owner_path, tail in [*explicit, *plain_by_target.get(file_path, [])]:
            owner_prefix = _resolve_file(owner_path, next_visiting)
            candidates.add(tuple([*owner_prefix, *tail]))
        if len(candidates) != 1:
            rendered = ", ".join("::".join(c) for c in sorted(candidates))
            raise ValueError(f"ambiguous #[path] module mapping for {rel_path}: {rendered}")
        return list(next(iter(candidates)))

    return _resolve_file(target_file, frozenset())


def parse_rust_tests(
    rel_path: str, source: str, module_prefix: list[str] | None = None
) -> list[TestFn]:
    """Locate test functions and their line spans in a Rust source file."""
    cleaned = mask_rust(source)
    lines = cleaned.splitlines()
    base_prefix = file_module_prefix(rel_path) if module_prefix is None else module_prefix

    tests: list[TestFn] = []
    brace_depth = 0
    # Stack of (mod_name, depth_inside_mod)
    mod_stack: list[tuple[str, int]] = []
    # Pending attributes before an item: (first_attr_line, is_test, is_ignored)
    pending_attr_line: int | None = None
    pending_is_test = False
    pending_is_ignored = False
    # Active test function being closed: (filter_name, start_line, ignored, target_depth)
    active_test: tuple[str, int, bool, int] | None = None
    awaiting_body: tuple[str, int, bool, int] | None = None

    for line_no, raw_line in enumerate(lines, 1):
        stripped = raw_line.strip()

        if active_test is None and awaiting_body is None:
            if stripped.startswith("#["):
                if pending_attr_line is None:
                    pending_attr_line = line_no
                if TEST_ATTR_RE.match(stripped):
                    pending_is_test = True
                elif IGNORE_ATTR_RE.match(stripped):
                    pending_is_ignored = True
            elif stripped:
                mod_match = MOD_RE.search(stripped)
                fn_match = FN_RE.search(stripped) if pending_is_test else None
                if fn_match is not None:
                    fn_name = fn_match.group(1)
                    segments = [*base_prefix, *(m for m, _ in mod_stack), fn_name]
                    filter_name = "::".join(segments)
                    start_line = pending_attr_line or line_no
                    awaiting_body = (filter_name, start_line, pending_is_ignored, brace_depth)
                    pending_attr_line = None
                    pending_is_test = False
                    pending_is_ignored = False
                elif mod_match is not None:
                    mod_stack.append((mod_match.group(1), brace_depth + 1))
                    pending_attr_line = None
                    pending_is_test = False
                    pending_is_ignored = False
                elif not stripped.startswith(("pub ", "pub(", "async ", "unsafe ", "extern ", "const ")):
                    pending_attr_line = None
                    pending_is_test = False
                    pending_is_ignored = False

        for ch in raw_line:
            if ch == "{":
                brace_depth += 1
                if awaiting_body is not None:
                    filter_name, start_line, ignored, outer_depth = awaiting_body
                    active_test = (filter_name, start_line, ignored, outer_depth)
                    awaiting_body = None
            elif ch == "}":
                brace_depth = max(0, brace_depth - 1)
                if active_test is not None and brace_depth == active_test[3]:
                    filter_name, start_line, ignored, _ = active_test
                    tests.append(TestFn(rel_path, filter_name, start_line, line_no, ignored))
                    active_test = None
                while mod_stack and brace_depth < mod_stack[-1][1]:
                    mod_stack.pop()
            elif ch == ";" and awaiting_body is not None:
                awaiting_body = None

    return tests


def _run_git(repo: Path, args: list[str]) -> str:
    proc = subprocess.run(
        ["git", *args],
        cwd=repo,
        shell=False,
        text=True,
        capture_output=True,
        timeout=GIT_TIMEOUT_SECONDS,
    )
    if proc.returncode != 0:
        detail = (proc.stderr or proc.stdout).strip()
        raise RuntimeError(f"git {' '.join(args)} failed: {detail}")
    return proc.stdout


def parse_diff_hunks(diff_text: str) -> dict[str, list[tuple[int, int]]]:
    """Map repo-relative file path -> list of inclusive 1-based changed line spans."""
    changed: dict[str, list[tuple[int, int]]] = {}
    current_file: str | None = None
    for line in diff_text.splitlines():
        if line.startswith("+++ b/"):
            current_file = line[6:]
            changed.setdefault(current_file, [])
        elif line.startswith("+++ "):
            current_file = None
        elif current_file is not None and line.startswith("@@ "):
            match = HUNK_RE.match(line)
            if not match:
                continue
            start = int(match.group(1))
            count = 1 if match.group(2) is None else int(match.group(2))
            if count == 0:
                # Pure deletion hunk: mark the adjacent line so edits inside a test still match.
                if start > 0:
                    changed[current_file].append((start, start))
            else:
                changed[current_file].append((start, start + count - 1))
    return changed


def _overlaps(span_a: tuple[int, int], span_b: tuple[int, int]) -> bool:
    return span_a[0] <= span_b[1] and span_b[0] <= span_a[1]


def select_changed_tests(repo: Path, base: str, max_tests: int, part: str | None = None) -> Selection:
    if not base or base.startswith("-"):
        raise ValueError(f"invalid --base ref: {base!r}")

    base = _run_git(repo, ["rev-parse", "--verify", "--end-of-options", f"{base}^{{commit}}"]).strip()
    name_status = _run_git(
        repo,
        ["diff", "--name-status", "--no-renames", "--no-color", "--no-ext-diff", base, "HEAD", "--", "*.rs"],
    )
    diff_text = _run_git(
        repo,
        [
            "diff",
            "--unified=0", "--dst-prefix=b/",
            "--no-renames",
            "--no-color",
            "--no-ext-diff",
            "--diff-filter=AM",
            base,
            "HEAD",
            "--", "*.rs",
        ],
    )
    hunks_by_file = parse_diff_hunks(diff_text)

    unsupported: list[str] = []
    ignored_tests: list[str] = []
    selected_pairs: list[tuple[Suite, str]] = []

    index_for_harness = cache(_integration_index)
    for row in name_status.splitlines():
        if not row.strip():
            continue
        cols = row.split("\t")
        status = cols[0]
        rel_path = cols[-1]
        if status.startswith("D"):
            unsupported.append(f"deleted file: {rel_path}")
            continue
        suite, _, reason = classify_path(rel_path)
        if suite is None:
            unsupported.append(reason or f"unsupported: {rel_path}")
            continue
        lane = "app" if suite.package == "iptv-app" and suite.target_name == "app" else "core"
        if part and lane != part:
            continue
        spans = hunks_by_file.get(rel_path, [])
        if not spans:
            continue
        full_path = repo / rel_path
        if not full_path.is_file():
            continue
        if not full_path.resolve().is_relative_to(repo.resolve()):
            raise ValueError(f"path escapes repository root: {rel_path}")
        source = full_path.read_text(encoding="utf-8")
        module_prefix = resolve_integration_module_prefix(repo, rel_path, index_for_harness)
        for test_fn in parse_rust_tests(rel_path, source, module_prefix=module_prefix):
            if any(_overlaps(span, (test_fn.start_line, test_fn.end_line)) for span in spans):
                if test_fn.ignored:
                    ignored_tests.append(f"{suite.label}::{test_fn.filter_name}")
                else:
                    selected_pairs.append((suite, test_fn.filter_name))

    unique_sorted = sorted(set(selected_pairs))
    omitted = 0
    if len(unique_sorted) > max_tests:
        omitted = len(unique_sorted) - max_tests
        unique_sorted = unique_sorted[:max_tests]

    by_suite: dict[Suite, list[str]] = {}
    for suite, filter_name in unique_sorted:
        by_suite.setdefault(suite, []).append(filter_name)

    return Selection(
        by_suite=by_suite,
        ignored_tests=sorted(set(ignored_tests)),
        unsupported_files=sorted(set(unsupported)),
        omitted_by_cap=omitted,
    )


def concurrency_schedule(runs: int) -> list[int]:
    return [CONCURRENCY_CYCLE[idx % len(CONCURRENCY_CYCLE)] for idx in range(runs)]


def parse_passed_count(output: str) -> tuple[int, int]:
    """Return (total_passed, total_failed) parsed from cargo test output."""
    passed = 0
    failed = 0
    for match in TEST_RESULT_RE.finditer(output):
        passed += int(match.group(2))
        failed += int(match.group(3))
    return passed, failed


def run_plan(
    repo: Path,
    selection: Selection,
    runs: int,
    timeout: float,
    dry_run: bool,
    cargo: str,
) -> int:
    if selection.unsupported_files:
        print("Unsupported / skipped scopes:")
        for item in selection.unsupported_files:
            print(f"  - {item}")
    if selection.ignored_tests:
        print("Ignored tests skipped:")
        for item in selection.ignored_tests:
            print(f"  - {item}")
    if selection.omitted_by_cap:
        print(
            f"Note: capped selection; omitted {selection.omitted_by_cap} additional test(s) "
            "for bounded runtime."
        )

    if not selection.by_suite:
        print("No changed runnable test functions in supported suites; nothing to repeat.")
        return 0

    schedule = concurrency_schedule(runs)
    for suite, tests in selection.by_suite.items():
        build_cmd = [*suite.cargo_prefix(cargo), "--no-run"]
        print(f"Suite {suite.label}: {len(tests)} test(s), {runs} run(s), threads={schedule}")
        for name in tests:
            print(f"  * {name}")
        if dry_run:
            print(f"  [dry-run] build: {' '.join(build_cmd)}")
            for run_idx, threads in enumerate(schedule, 1):
                cmd = [
                    *suite.cargo_prefix(cargo),
                    "--",
                    "--exact",
                    f"--test-threads={threads}",
                    *tests,
                ]
                print(f"  [dry-run] run {run_idx}/{runs}: {' '.join(cmd)}")
            continue

        try:
            build = subprocess.run(
                build_cmd,
                cwd=repo,
                shell=False,
                text=True,
                capture_output=True,
                timeout=timeout,
            )
        except subprocess.TimeoutExpired:
            print(
                f"FAIL CLOSED: build timed out after {timeout:.0f}s for {suite.label}",
                file=sys.stderr,
            )
            return 1
        if build.returncode != 0:
            print(
                f"FAIL CLOSED: build failed (exit {build.returncode}) for {suite.label}",
                file=sys.stderr,
            )
            if build.stderr:
                print(build.stderr.rstrip(), file=sys.stderr)
            return 1

        for run_idx, threads in enumerate(schedule, 1):
            cmd = [
                *suite.cargo_prefix(cargo),
                "--",
                "--exact",
                f"--test-threads={threads}",
                *tests,
            ]
            try:
                proc = subprocess.run(
                    cmd,
                    cwd=repo,
                    shell=False,
                    text=True,
                    capture_output=True,
                    timeout=timeout,
                )
            except subprocess.TimeoutExpired:
                print(
                    f"FAIL CLOSED: run {run_idx}/{runs} (--test-threads={threads}) timed out "
                    f"after {timeout:.0f}s for {suite.label}",
                    file=sys.stderr,
                )
                return 1
            combined = (proc.stdout or "") + "\n" + (proc.stderr or "")
            passed, failed = parse_passed_count(combined)
            if proc.returncode != 0 or failed > 0:
                print(
                    f"FAIL CLOSED: run {run_idx}/{runs} (--test-threads={threads}) failed "
                    f"(exit {proc.returncode}, passed={passed}, failed={failed}) for {suite.label}",
                    file=sys.stderr,
                )
                if combined.strip():
                    print(combined.strip(), file=sys.stderr)
                return 1
            if passed < len(tests):
                print(
                    f"FAIL CLOSED: run {run_idx}/{runs} (--test-threads={threads}) matched "
                    f"{passed} test(s), expected at least {len(tests)} for {suite.label}",
                    file=sys.stderr,
                )
                return 1
            print(f"  ok: run {run_idx}/{runs} (--test-threads={threads}, passed={passed})")

    return 0


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description=__doc__)
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument("--socket-controls", action="store_true", help="Repeat the weekly socket controls")
    source.add_argument("--base", help="Git base ref/commit to diff against HEAD")
    parser.add_argument("--part", choices=("core", "app"), help="Select one Linux host job")
    parser.add_argument("--runs", type=int, default=DEFAULT_RUNS, help="Repetitions per suite (default: 10)")
    parser.add_argument("--dry-run", action="store_true", help="Print selected tests and commands without running cargo")
    parser.add_argument("--timeout", type=float, default=DEFAULT_TIMEOUT_SECONDS, help="Timeout per build/run in seconds")
    parser.add_argument("--max-tests", type=int, default=DEFAULT_MAX_TESTS, help="Maximum selected tests across suites")
    parser.add_argument("--repo", type=Path, default=ROOT, help="Repository root (default: this checkout)")
    parser.add_argument("--cargo", default="cargo", help="Cargo executable name or path")
    return parser


def main(argv: list[str] | None = None) -> int:
    args = build_parser().parse_args(argv)
    if args.runs < 1:
        print("FAIL CLOSED: --runs must be >= 1", file=sys.stderr)
        return 2
    if args.timeout <= 0:
        print("FAIL CLOSED: --timeout must be > 0", file=sys.stderr)
        return 2
    if args.max_tests < 1:
        print("FAIL CLOSED: --max-tests must be >= 1", file=sys.stderr)
        return 2
    try:
        if args.socket_controls:
            net = Suite("iptv-net", "--lib", None, ())
            selection = Selection({net: [
                "live::tests::socket_traces_check_progress_and_stall",
                "live::tests::partial_progress_resets_the_write_idle_deadline",
            ]}, [], [], 0)
        else:
            selection = select_changed_tests(args.repo, args.base, args.max_tests, args.part)
    except (ValueError, RuntimeError) as exc:
        print(f"FAIL CLOSED: {exc}", file=sys.stderr)
        return 1
    return run_plan(args.repo, selection, args.runs, args.timeout, args.dry_run, args.cargo)


if __name__ == "__main__":
    raise SystemExit(main())
