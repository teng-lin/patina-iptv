#!/usr/bin/env python3
"""Repeat changed Rust tests in supported suites with varied concurrency.

Selects added or modified Rust test functions in the supported `iptv-app`,
`iptv-runtime`, `iptv-sync`, and `iptv-net` suites between `--base REF` and `HEAD`, builds
each affected test target once, and runs the selected tests repeatedly while
varying `--test-threads`. Fails closed on zero matches, build failures, test
failures, or timeouts.
"""
from __future__ import annotations

import argparse
from dataclasses import dataclass, replace
import os
from pathlib import Path
import re
import signal
import subprocess
import sys
import time
import tomllib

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
# `mod $name {` in a macro stands for one module per call of that macro.
MOD_RE = re.compile(r"\bmod\s+(\$?[A-Za-z_][A-Za-z0-9_]*)\s*\{")
MACRO_RE = re.compile(r"\bmacro_rules!\s+([A-Za-z_][A-Za-z0-9_]*)\s*\{\s*\(([^)]*)\)\s*=>")
MOD_DECL_RE = re.compile(r"\bmod\s+([A-Za-z_][A-Za-z0-9_]*)\s*;")
USE_RE = re.compile(r"^(?:pub(?:\([^)]*\))?\s+)?use\b")
FN_RE = re.compile(r"\b(?:async\s+)?fn\s+([A-Za-z_][A-Za-z0-9_]*)\s*(?:<[^>]*>)?\s*\(")
TEST_ATTR_RE = re.compile(
    r"^#\s*\[\s*(?:[A-Za-z_][A-Za-z0-9_]*::)*test(?:\s*\([^]]*\))?\s*\]$",
    re.DOTALL,
)
IGNORE_ATTR_RE = re.compile(r"^#\s*\[\s*ignore(?:\s*=\s*.*)?\s*\]$", re.DOTALL)
PATH_ATTR_RE = re.compile(r'^#\s*\[\s*path\s*=\s*"([^"]+)"\s*\]$', re.DOTALL)
OUTER_CFG_RE = re.compile(r"^#\s*\[\s*cfg\s*\((.*)\)\s*\]$", re.DOTALL)
INNER_CFG_RE = re.compile(r"^#!\s*\[\s*cfg\s*\((.*)\)\s*\]$", re.DOTALL)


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
class TargetEnv:
    target_os: str
    target_family: str
    features: frozenset[str]
    is_test: bool = True


def _expand_crate_features(repo: Path | None, package: str, initial: tuple[str, ...]) -> frozenset[str]:
    """Expand default and transitive same-crate Cargo features from `crates/<package>/Cargo.toml`."""
    active = set(initial)
    manifest = repo / "crates" / package / "Cargo.toml" if repo is not None else None
    features_table: dict[str, list[str]] = {}
    if manifest is not None and manifest.is_file():
        try:
            data = tomllib.loads(manifest.read_text(encoding="utf-8"))
            raw = data.get("features", {})
            if isinstance(raw, dict):
                features_table = {
                    k: [item for item in v if isinstance(item, str)]
                    for k, v in raw.items()
                    if isinstance(k, str) and isinstance(v, list)
                }
        except (OSError, tomllib.TOMLDecodeError):
            features_table = {}

    if "default" in features_table:
        active.add("default")
    elif package == "iptv-runtime":
        # Fallback when Cargo.toml is absent in minimal synthetic test repos.
        active.add("native")

    queue = list(active)
    while queue:
        feat = queue.pop()
        for dep in features_table.get(feat, ()):
            if "/" in dep or dep.startswith("dep:"):
                continue
            if dep not in active:
                active.add(dep)
                queue.append(dep)
    active.discard("default")
    return frozenset(active)


def host_target_env(suite: Suite, repo: Path | None = None) -> TargetEnv:
    """Build the active target environment for `suite` on the current host."""
    if sys.platform.startswith("linux"):
        target_os, target_family = "linux", "unix"
    elif sys.platform == "darwin":
        target_os, target_family = "macos", "unix"
    elif sys.platform in ("win32", "cygwin"):
        target_os, target_family = "windows", "windows"
    else:
        target_os, target_family = sys.platform, "unix" if os.name == "posix" else sys.platform
    features = _expand_crate_features(repo, suite.package, suite.features)
    return TargetEnv(target_os=target_os, target_family=target_family, features=features)


def _split_top_level_csv(expr: str) -> list[str]:
    parts: list[str] = []
    depth = 0
    in_str = False
    escape = False
    start = 0
    for idx, ch in enumerate(expr):
        if in_str:
            if escape:
                escape = False
            elif ch == "\\":
                escape = True
            elif ch == '"':
                in_str = False
        else:
            if ch == '"':
                in_str = True
            elif ch == "(":
                depth += 1
            elif ch == ")":
                depth = max(0, depth - 1)
            elif ch == "," and depth == 0:
                part = expr[start:idx].strip()
                if part:
                    parts.append(part)
                start = idx + 1
    tail = expr[start:].strip()
    if tail:
        parts.append(tail)
    return parts


def eval_cfg(expr: str, env: TargetEnv) -> bool | None:
    """Evaluate a Rust `cfg(...)` predicate against `env`.

    Returns `True`/`False` when decidable for `env`, or `None` for unknown
    predicates (treated conservatively as potentially active).
    """
    text = expr.strip()
    if not text:
        return None

    for fn_name in ("all", "any", "not"):
        match = re.match(rf"^{fn_name}\s*\((.*)\)$", text, re.DOTALL)
        if match:
            inner = match.group(1)
            args = _split_top_level_csv(inner)
            if fn_name == "not":
                if len(args) != 1:
                    return None
                val = eval_cfg(args[0], env)
                return None if val is None else not val
            vals = [eval_cfg(arg, env) for arg in args]
            if fn_name == "all":
                if any(v is False for v in vals):
                    return False
                if all(v is True for v in vals):
                    return True
                return None
            if any(v is True for v in vals):
                return True
            if all(v is False for v in vals):
                return False
            return None

    kv = re.match(r'^([A-Za-z_][A-Za-z0-9_]*)\s*=\s*"([^"]*)"$', text)
    if kv:
        key, val = kv.group(1), kv.group(2)
        if key == "target_os":
            return env.target_os == val
        if key == "target_family":
            return env.target_family == val
        if key == "feature":
            return val in env.features
        return None

    if text == "unix":
        return env.target_family == "unix"
    if text == "windows":
        return env.target_family == "windows"
    if text == "macos":
        return env.target_os == "macos"
    if text == "test":
        return env.is_test
    return None


def cfg_allows(cfgs: list[str], env: TargetEnv | None) -> bool:
    """Return False only if some `cfg(...)` predicate is proven inactive for `env`."""
    if env is None:
        return True
    return all(eval_cfg(expr, env) is not False for expr in cfgs)


@dataclass(frozen=True)
class TestFn:
    path: str
    filter_name: str
    start_line: int
    end_line: int
    ignored: bool
    active_for_target: bool = True


@dataclass(frozen=True)
class Selection:
    by_suite: dict[Suite, list[str]]
    ignored_tests: list[str]
    unsupported_files: list[str]
    omitted_by_cap: int
    inactive_target_tests: tuple[str, ...] = ()


def classify_path(
    rel_path: str,
    app_features: tuple[str, ...] = ("test-support",),
) -> tuple[Suite | None, bool, str | None]:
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
            return Suite("iptv-app", "--test", "app", app_features), True, None
        if area == "src":
            return Suite("iptv-app", "--lib", None, app_features), False, None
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
    """Derive the fallback Rust module path segments from a supported file's path."""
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


def suite_root_file(repo: Path, suite: Suite) -> Path | None:
    """Return the root source file for `suite`, if present in `repo`."""
    crate_dir = repo / "crates" / suite.package
    if suite.target_flag == "--test" and suite.target_name:
        candidates = (
            crate_dir / "tests" / suite.target_name / "main.rs",
            crate_dir / "tests" / f"{suite.target_name}.rs",
        )
    else:
        candidates = (crate_dir / "src" / "lib.rs",)
    for candidate in candidates:
        if candidate.is_file():
            return candidate
    return None


def _iter_source_lines(source: str) -> list[tuple[int, str, str]]:
    """Return 1-based `(line_no, raw_line, masked_line)` tuples."""
    raw_lines = source.splitlines()
    masked_lines = mask_rust(source).splitlines()
    return [(idx, raw_lines[idx - 1], masked_lines[idx - 1]) for idx in range(1, len(masked_lines) + 1)]


def _consume_attribute(
    raw_stripped: str,
    masked_stripped: str,
    pending_buf: tuple[list[str], list[str], int] | None,
) -> tuple[tuple[str, str] | None, tuple[list[str], list[str], int] | None]:
    """Accumulate single- or multi-line Rust attributes using masked bracket depth."""
    if pending_buf is not None:
        raw_parts, masked_parts, depth = pending_buf
        raw_parts.append(raw_stripped)
        masked_parts.append(masked_stripped)
        depth += masked_stripped.count("[") - masked_stripped.count("]")
        if depth <= 0:
            return ("\n".join(raw_parts), "\n".join(masked_parts)), None
        return None, (raw_parts, masked_parts, depth)

    if masked_stripped.startswith(("#[", "#![")):
        depth = masked_stripped.count("[") - masked_stripped.count("]")
        if depth <= 0:
            return (raw_stripped, masked_stripped), None
        return None, ([raw_stripped], [masked_stripped], depth)
    return None, None


def _scan_mod_declarations(
    source: str,
) -> tuple[list[str], list[tuple[list[str], list[str], str, str | None, list[str]]]]:
    """Return `(file_cfgs, decls)` for external `mod name;` items in `source`.

    Each entry in `decls` is `(inline_mod_prefix, inline_cfgs, mod_name, explicit_path, decl_cfgs)`.
    """
    file_cfgs: list[str] = []
    decls: list[tuple[list[str], list[str], str, str | None, list[str]]] = []
    brace_depth = 0
    # Stack of (mod_name, depth_inside_mod, cfgs)
    mod_stack: list[tuple[str, int, list[str]]] = []
    pending_path: str | None = None
    pending_cfgs: list[str] = []
    attr_buf: tuple[list[str], list[str], int] | None = None

    for _, raw_line, masked_line in _iter_source_lines(source):
        raw_stripped = raw_line.strip()
        masked_stripped = masked_line.strip()

        if attr_buf is not None or masked_stripped.startswith(("#[", "#![")):
            completed, attr_buf = _consume_attribute(raw_stripped, masked_stripped, attr_buf)
            if completed is not None:
                raw_attr, masked_attr = completed
                if masked_attr.startswith("#!"):
                    inner_cfg = INNER_CFG_RE.match(raw_attr)
                    if inner_cfg:
                        file_cfgs.append(inner_cfg.group(1))
                else:
                    path_m = PATH_ATTR_RE.match(raw_attr)
                    if path_m:
                        pending_path = path_m.group(1)
                    cfg_m = OUTER_CFG_RE.match(raw_attr)
                    if cfg_m:
                        pending_cfgs.append(cfg_m.group(1))
        elif masked_stripped:
            decl_match = MOD_DECL_RE.search(masked_stripped)
            mod_match = MOD_RE.search(masked_stripped)
            if decl_match is not None:
                inline_prefix = [m for m, _, _ in mod_stack]
                inline_cfgs = [c for _, _, cfgs in mod_stack for c in cfgs]
                decls.append(
                    (inline_prefix, inline_cfgs, decl_match.group(1), pending_path, list(pending_cfgs))
                )
                pending_path = None
                pending_cfgs.clear()
            elif mod_match is not None:
                mod_stack.append((mod_match.group(1), brace_depth + 1, list(pending_cfgs)))
                pending_path = None
                pending_cfgs.clear()
            elif USE_RE.match(masked_stripped) or not masked_stripped.startswith(("pub ", "pub(", "unsafe ")):
                # A re-export consumes its attributes, just like a module declaration.
                pending_path = None
                pending_cfgs.clear()

        for ch in masked_line:
            if ch == "{":
                brace_depth += 1
            elif ch == "}":
                brace_depth = max(0, brace_depth - 1)
                while mod_stack and brace_depth < mod_stack[-1][1]:
                    mod_stack.pop()

    return file_cfgs, decls


def _resolve_child_mod_file(
    current_file: Path,
    is_root_file: bool,
    inline_prefix: list[str],
    mod_name: str,
    explicit_path: str | None,
) -> Path | None:
    """Resolve an external `mod` declaration to its target `.rs` file."""
    is_dir_owner = is_root_file or current_file.name in ("lib.rs", "main.rs", "mod.rs")
    base_dir = current_file.parent if is_dir_owner else current_file.parent / current_file.stem
    nested_dir = base_dir.joinpath(*inline_prefix) if inline_prefix else base_dir

    if explicit_path is not None:
        candidates = (
            [nested_dir / explicit_path, current_file.parent / explicit_path]
            if inline_prefix
            else [current_file.parent / explicit_path, base_dir / explicit_path]
        )
        for cand in candidates:
            if cand.is_file():
                return cand.resolve()
        return None

    for cand in (nested_dir / f"{mod_name}.rs", nested_dir / mod_name / "mod.rs"):
        if cand.is_file():
            return cand.resolve()
    return None


def resolve_suite_modules(
    repo: Path,
    suite: Suite,
    env: TargetEnv | None,
) -> dict[str, list[tuple[list[str], bool]]] | None:
    """Walk `mod` and `#[path]` declarations from `suite`'s root file.

    Returns a mapping from repo-relative POSIX path -> list of `(module_prefix, active_for_target)`,
    or `None` when the suite root file is absent (e.g. minimal synthetic test repos).
    """
    root_file = suite_root_file(repo, suite)
    if root_file is None:
        return None

    repo_resolved = repo.resolve()
    mounts: dict[str, list[tuple[list[str], bool]]] = {}
    visited: set[tuple[Path, tuple[str, ...], bool]] = set()

    def walk(file_path: Path, prefix: list[str], active: bool, is_root: bool) -> None:
        resolved = file_path.resolve()
        key = (resolved, tuple(prefix), active)
        if key in visited:
            return
        visited.add(key)

        try:
            source = resolved.read_text(encoding="utf-8")
        except OSError:
            return

        file_cfgs, decls = _scan_mod_declarations(source)
        file_active = active and cfg_allows(file_cfgs, env)

        try:
            rel_posix = resolved.relative_to(repo_resolved).as_posix()
        except ValueError:
            rel_posix = None
        if rel_posix is not None:
            entry = (list(prefix), file_active)
            existing = mounts.setdefault(rel_posix, [])
            if entry not in existing:
                existing.append(entry)

        for inline_prefix, inline_cfgs, mod_name, explicit_path, decl_cfgs in decls:
            child_file = _resolve_child_mod_file(
                resolved, is_root, inline_prefix, mod_name, explicit_path
            )
            if child_file is None:
                continue
            child_active = (
                file_active
                and cfg_allows(inline_cfgs, env)
                and cfg_allows(decl_cfgs, env)
            )
            walk(child_file, [*prefix, *inline_prefix, mod_name], child_active, False)

    walk(root_file, [], True, True)
    return mounts


def _macro_modules(source: str) -> list[tuple[int, dict[str, list[str]]]]:
    """Each macro's first line, and the names its calls pass per `$name:ident`."""
    masked = "\n".join(line for _, _, line in _iter_source_lines(source))
    macros: list[tuple[int, dict[str, list[str]]]] = []
    for macro in MACRO_RE.finditer(masked):
        calls = re.findall(rf"^\s*{macro.group(1)}!\s*\(([^;]*)\)\s*;", masked, re.MULTILINE)
        modules: dict[str, list[str]] = {}
        for index, parameter in enumerate(macro.group(2).split(",")):
            name, _, kind = parameter.strip().partition(":")
            if kind == "ident" and name.startswith("$"):
                modules[name] = [
                    args.split(",")[index].strip() for args in calls if args.count(",") >= index
                ]
        macros.append((masked.count("\n", 0, macro.start()) + 1, modules))
    return macros


def _expand_macro_modules(tests: list[TestFn], source: str) -> list[TestFn]:
    """Give a test inside `mod $name` the name it has in each generated module."""
    if not any("$" in test.filter_name for test in tests):
        return tests
    macros = _macro_modules(source)
    expanded: list[TestFn] = []
    for test in tests:
        parameter = next((s for s in test.filter_name.split("::") if s.startswith("$")), None)
        if parameter is None:
            expanded.append(test)
            continue
        # The macro around the test. Another one may use the same parameter name.
        enclosing = [modules for line, modules in macros if line <= test.start_line]
        for name in enclosing[-1].get(parameter, ()) if enclosing else ():
            expanded.append(replace(test, filter_name=test.filter_name.replace(parameter, name)))
    return expanded


def parse_rust_tests(
    rel_path: str,
    source: str,
    base_prefix: list[str] | None = None,
    target_env: TargetEnv | None = None,
) -> list[TestFn]:
    """Locate test functions and their line spans in a Rust source file."""
    resolved_prefix = file_module_prefix(rel_path) if base_prefix is None else list(base_prefix)

    tests: list[TestFn] = []
    brace_depth = 0
    file_active = True
    # Stack of (mod_name, depth_inside_mod, active_for_target)
    mod_stack: list[tuple[str, int, bool]] = []
    # Pending attributes before an item
    pending_attr_line: int | None = None
    pending_is_test = False
    pending_is_ignored = False
    pending_cfgs: list[str] = []
    attr_buf: tuple[list[str], list[str], int] | None = None
    # Active test function being closed: (filter_name, start_line, ignored, active, target_depth)
    active_test: tuple[str, int, bool, bool, int] | None = None
    awaiting_body: tuple[str, int, bool, bool, int] | None = None

    for line_no, raw_line, masked_line in _iter_source_lines(source):
        raw_stripped = raw_line.strip()
        masked_stripped = masked_line.strip()

        if active_test is None and awaiting_body is None:
            if attr_buf is not None or masked_stripped.startswith(("#[", "#![")):
                if pending_attr_line is None and masked_stripped.startswith("#["):
                    pending_attr_line = line_no
                completed, attr_buf = _consume_attribute(raw_stripped, masked_stripped, attr_buf)
                if completed is not None:
                    raw_attr, masked_attr = completed
                    if masked_attr.startswith("#!"):
                        inner_cfg = INNER_CFG_RE.match(raw_attr)
                        if inner_cfg and not cfg_allows([inner_cfg.group(1)], target_env):
                            file_active = False
                    else:
                        if TEST_ATTR_RE.match(masked_attr):
                            pending_is_test = True
                        elif IGNORE_ATTR_RE.match(masked_attr):
                            pending_is_ignored = True
                        cfg_m = OUTER_CFG_RE.match(raw_attr)
                        if cfg_m:
                            pending_cfgs.append(cfg_m.group(1))
            elif masked_stripped:
                mod_match = MOD_RE.search(masked_stripped)
                fn_match = FN_RE.search(masked_stripped) if pending_is_test else None
                if fn_match is not None:
                    fn_name = fn_match.group(1)
                    segments = [*resolved_prefix, *(m for m, _, _ in mod_stack), fn_name]
                    filter_name = "::".join(segments)
                    start_line = pending_attr_line or line_no
                    enclosing_active = file_active and all(a for _, _, a in mod_stack)
                    fn_active = enclosing_active and cfg_allows(pending_cfgs, target_env)
                    awaiting_body = (
                        filter_name,
                        start_line,
                        pending_is_ignored,
                        fn_active,
                        brace_depth,
                    )
                    pending_attr_line = None
                    pending_is_test = False
                    pending_is_ignored = False
                    pending_cfgs.clear()
                elif mod_match is not None:
                    mod_active = cfg_allows(pending_cfgs, target_env)
                    mod_stack.append((mod_match.group(1), brace_depth + 1, mod_active))
                    pending_attr_line = None
                    pending_is_test = False
                    pending_is_ignored = False
                    pending_cfgs.clear()
                elif USE_RE.match(masked_stripped) or not masked_stripped.startswith(
                    ("pub ", "pub(", "async ", "unsafe ", "extern ", "const ")
                ):
                    pending_attr_line = None
                    pending_is_test = False
                    pending_is_ignored = False
                    pending_cfgs.clear()

        for ch in masked_line:
            if ch == "{":
                brace_depth += 1
                if awaiting_body is not None:
                    filter_name, start_line, ignored, fn_active, outer_depth = awaiting_body
                    active_test = (filter_name, start_line, ignored, fn_active, outer_depth)
                    awaiting_body = None
            elif ch == "}":
                brace_depth = max(0, brace_depth - 1)
                if active_test is not None and brace_depth == active_test[4]:
                    filter_name, start_line, ignored, fn_active, _ = active_test
                    tests.append(
                        TestFn(rel_path, filter_name, start_line, line_no, ignored, fn_active)
                    )
                    active_test = None
                while mod_stack and brace_depth < mod_stack[-1][1]:
                    mod_stack.pop()
            elif ch == ";" and awaiting_body is not None:
                awaiting_body = None

    return _expand_macro_modules(tests, source)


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


def select_changed_tests(
    repo: Path,
    base: str,
    max_tests: int,
    part: str | None = None,
    target_env_override: TargetEnv | None = None,
    app_features: tuple[str, ...] = ("test-support",),
) -> Selection:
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
    inactive_target_tests: list[str] = []
    selected_pairs: list[tuple[Suite, str]] = []
    suite_mounts_cache: dict[Suite, dict[str, list[tuple[list[str], bool]]] | None] = {}

    for row in name_status.splitlines():
        if not row.strip():
            continue
        cols = row.split("\t")
        status = cols[0]
        rel_path = cols[-1]
        if status.startswith("D"):
            unsupported.append(f"deleted file: {rel_path}")
            continue
        suite, _, reason = classify_path(rel_path, app_features)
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
        source = full_path.read_text(encoding="utf-8")
        env = target_env_override if target_env_override is not None else host_target_env(suite, repo)

        if suite not in suite_mounts_cache:
            suite_mounts_cache[suite] = resolve_suite_modules(repo, suite, env)
        mounts_map = suite_mounts_cache[suite]
        rel_posix = Path(rel_path).as_posix()
        if mounts_map is not None:
            file_mounts = mounts_map.get(rel_posix)
            if file_mounts is None:
                # File is not mounted in the crate/harness module tree at all.
                unsupported.append(f"unmounted Rust file: {rel_path}")
                continue
            active_prefixes = sorted({"::".join(prefix) for prefix, active in file_mounts if active})
            if len(active_prefixes) > 1:
                raise RuntimeError(
                    f"ambiguous module path mapping for {rel_path}: {', '.join(active_prefixes)}"
                )
        else:
            file_mounts = [(file_module_prefix(rel_path), True)]

        for mount_prefix, mount_active in file_mounts:
            for test_fn in parse_rust_tests(rel_path, source, base_prefix=mount_prefix, target_env=env):
                if not any(_overlaps(span, (test_fn.start_line, test_fn.end_line)) for span in spans):
                    continue
                if not (mount_active and test_fn.active_for_target):
                    inactive_target_tests.append(f"{suite.label}::{test_fn.filter_name}")
                elif test_fn.ignored:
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
        inactive_target_tests=tuple(sorted(set(inactive_target_tests))),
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


def _terminate_process_tree(proc: subprocess.Popen[str]) -> None:
    """Terminate and reap `proc` together with any descendant processes."""
    if os.name == "posix":
        try:
            os.killpg(proc.pid, signal.SIGTERM)
        except ProcessLookupError:
            pass
        grace_deadline = time.monotonic() + 1.0
        while time.monotonic() < grace_deadline:
            try:
                os.killpg(proc.pid, 0)
            except ProcessLookupError:
                break
            time.sleep(0.025)
        else:
            # Always SIGKILL any surviving members of the process group (e.g. a
            # grandchild that ignored SIGTERM after the direct child exited).
            try:
                os.killpg(proc.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
    elif os.name == "nt":
        try:
            subprocess.run(
                ["taskkill", "/PID", str(proc.pid), "/T", "/F"],
                shell=False,
                capture_output=True,
                check=False,
                timeout=5.0,
            )
        except (subprocess.TimeoutExpired, OSError):
            pass
        if proc.poll() is None:
            proc.kill()
    else:
        proc.kill()

    for stream in (proc.stdout, proc.stderr):
        if stream is not None:
            try:
                stream.close()
            except OSError:
                pass
    try:
        proc.wait(timeout=2.0)
    except subprocess.TimeoutExpired:
        if os.name == "posix":
            try:
                os.killpg(proc.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
        else:
            proc.kill()
        try:
            proc.wait(timeout=2.0)
        except subprocess.TimeoutExpired:
            pass


def _run_with_timeout(
    cmd: list[str],
    cwd: Path,
    timeout: float,
) -> subprocess.CompletedProcess[str]:
    """Run `cmd` in its own process group/tree and terminate all descendants on timeout."""
    kwargs: dict[str, object] = {}
    if os.name == "posix":
        kwargs["start_new_session"] = True
    elif os.name == "nt":
        kwargs["creationflags"] = getattr(subprocess, "CREATE_NEW_PROCESS_GROUP", 0)

    proc = subprocess.Popen(
        cmd,
        cwd=cwd,
        shell=False,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        **kwargs,
    )
    try:
        stdout, stderr = proc.communicate(timeout=timeout)
    except subprocess.TimeoutExpired:
        _terminate_process_tree(proc)
        raise
    return subprocess.CompletedProcess(cmd, proc.returncode, stdout, stderr)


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
    if selection.inactive_target_tests:
        print("Inactive-target tests skipped:")
        for item in selection.inactive_target_tests:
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
            build = _run_with_timeout(build_cmd, repo, timeout)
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
                proc = _run_with_timeout(cmd, repo, timeout)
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
    parser.add_argument(
        "--app-features",
        default="test-support",
        help="Comma-separated Cargo features for iptv-app suites (default: test-support)",
    )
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
            app_features = tuple(
                feat.strip() for feat in args.app_features.split(",") if feat.strip()
            )
            selection = select_changed_tests(
                args.repo,
                args.base,
                args.max_tests,
                args.part,
                app_features=app_features,
            )
    except (ValueError, RuntimeError) as exc:
        print(f"FAIL CLOSED: {exc}", file=sys.stderr)
        return 1
    return run_plan(args.repo, selection, args.runs, args.timeout, args.dry_run, args.cargo)


if __name__ == "__main__":
    raise SystemExit(main())
