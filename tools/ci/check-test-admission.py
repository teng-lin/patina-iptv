#!/usr/bin/env python3
"""Diff-aware admission gate for changed Rust tests and CI helper tests.

Scans lines added between --base REF and --head REF (default HEAD) in Rust test
code, failing on reliably identifiable stability violations and warning on
ambiguous patterns that require manual review (docs/test-stability.md).
"""

import argparse
import ast
from dataclasses import dataclass
import json
from pathlib import Path
import re
import subprocess
import sys

from rust_test_source import mask_rust

ROOT = Path(__file__).resolve().parents[2]
SKIP_PREFIXES = (
    "crates/iptv-app/tests/app/architecture.rs",
    "crates/iptv-app/tests/app/architecture/",
    "crates/iptv-app/tests/app/catalog_lint.rs",
    "crates/iptv-app/tests/app/catalog_lint/",
)
TEST_DIRS = {"test", "tests", "fakes", "test_support", "testing"}

HUNK_RE = re.compile(r"^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@")
DURATION_RE = re.compile(
    r"\b(?:std::time::)?Duration::from_(secs|millis|micros|nanos)\(\s*([0-9][0-9_]*)\s*\)"
)
DURATION_SCALE_NS = {
    "secs": 1_000_000_000,
    "millis": 1_000_000,
    "micros": 1_000,
    "nanos": 1,
}
REAL_IO_RE = re.compile(
    r"\b(?:TcpListener|UdpSocket|TcpStream|spawn_blocking|pace_socket_clock)\b"
)
MUTABLE_STATIC_RE = re.compile(
    r"\b(?:Mutex|RwLock|Once|OnceLock|OnceCell|LazyLock|LazyCell|Lazy|Cell|RefCell|UnsafeCell|Condvar|Atomic\w+)\b"
)
ZERO_RE = re.compile(
    r"^(?:0(?:u\w+|i\w+)?|false|None|&?\[\]|(?:Vec|HashMap|HashSet)::new\(\))$"
)
RETRY_IDENT_RE = re.compile(r"\b(?:retr(?:y|ies)|attempts?)\b", re.I)


@dataclass(frozen=True)
class Finding:
    severity: str  # "error" or "warning"
    rule: str
    path: str
    line: int
    message: str


@dataclass(frozen=True)
class Hunk:
    removed_lines: tuple[str, ...]
    added_lines: tuple[tuple[int, str], ...]


@dataclass(frozen=True)
class FnSpan:
    name: str
    attr_start: int
    body_start: int
    body_end: int
    is_test: bool
    paused: bool


def line_starts(text: str) -> list[int]:
    starts = [0]
    for m in re.finditer("\n", text):
        starts.append(m.end())
    return starts


def offset_to_line(text: str, offset: int) -> int:
    return text.count("\n", 0, offset) + 1


def find_matching(code: str, open_idx: int, open_ch: str, close_ch: str) -> int:
    """Return index of matching close_ch, or len(code) if unbalanced."""
    depth = 0
    for i in range(open_idx, len(code)):
        ch = code[i]
        if ch == open_ch:
            depth += 1
        elif ch == close_ch:
            depth -= 1
            if depth == 0:
                return i
    return len(code)


def split_args(code: str, open_paren: int) -> tuple[list[tuple[int, int]], int]:
    """Split comma-separated arguments inside `(...)`, returning spans and close index."""
    close = find_matching(code, open_paren, "(", ")")
    args: list[tuple[int, int]] = []
    depth = 0
    start = open_paren + 1
    for i in range(open_paren + 1, min(close, len(code))):
        ch = code[i]
        if ch in "([{":
            depth += 1
        elif ch in ")]}" and depth:
            depth -= 1
        elif ch == "," and depth == 0:
            args.append((start, i))
            start = i + 1
    if start < close and code[start:close].strip():
        args.append((start, close))
    return args, close


def split_top_level(expr: str) -> list[str]:
    parts: list[str] = []
    depth = 0
    start = 0
    for i, ch in enumerate(expr):
        if ch == "(":
            depth += 1
        elif ch == ")" and depth:
            depth -= 1
        elif ch == "," and depth == 0:
            if chunk := expr[start:i].strip():
                parts.append(chunk)
            start = i + 1
    if tail := expr[start:].strip():
        parts.append(tail)
    return parts


def cfg_is_test_only(condition: str) -> bool:
    """Match crate_stability/shared_test_hooks: true only for test-only cfg gates."""
    cond = re.sub(r"\s+", "", condition)
    if cond in ("test", 'feature="test-support"'):
        return True
    for prefix, is_all in (("all(", True), ("any(", False)):
        if cond.startswith(prefix) and cond.endswith(")"):
            parts = split_top_level(cond[len(prefix) : -1])
            if not parts:
                return False
            return any(cfg_is_test_only(p) for p in parts) if is_all else all(cfg_is_test_only(p) for p in parts)
    return False


def is_skipped_path(rel_path: str) -> bool:
    return any(rel_path == p or rel_path.startswith(p) for p in SKIP_PREFIXES)


def is_test_path(rel_path: str) -> bool:
    parts = rel_path.split("/")
    # Skip leading "crates/<crate>" when checking components.
    check = parts[2:] if len(parts) > 2 and parts[0] == "crates" else parts
    for part in check:
        stem = part[:-3] if part.endswith(".rs") else part
        if stem in TEST_DIRS or stem.endswith(("_tests", "_test")) or stem.startswith("test_"):
            return True
    return False


def item_end(code: str, start: int) -> int:
    """Find the end offset of a Rust item starting after its attributes."""
    pos = start
    while pos < len(code):
        m = re.match(r"\s*(?:#\[)", code[pos:])
        if m:
            bracket = pos + m.end() - 1
            pos = find_matching(code, bracket, "[", "]") + 1
            continue
        break
    head = code[pos : pos + 160]
    ends_semi = bool(
        re.match(
            r"\s*(?:pub(?:\s*\([^)]*\))?\s+)?(?:static|const|use|type|let|mod\s+\w+\s*;)\b",
            head,
        )
    )
    depth = 0
    i = pos
    while i < len(code):
        ch = code[i]
        if ch in "([":
            depth += 1
        elif ch in ")]" and depth:
            depth -= 1
        elif ch == ";" and depth == 0:
            return i + 1
        elif ch == "{" and depth == 0:
            end = find_matching(code, i, "{", "}") + 1
            if not ends_semi:
                return end
            i = end
            continue
        i += 1
    return len(code)


def test_regions(rel_path: str, raw: str, masked: str) -> list[tuple[int, int]]:
    """Return byte-offset ranges of `masked` that belong to test-only Rust code."""
    if is_test_path(rel_path):
        return [(0, len(masked))]
    # Inner attribute `#![cfg(test)]` makes the whole file test-only.
    for m in re.finditer(r"#!\s*\[\s*cfg\s*\(", raw):
        if m.start() < len(masked) and masked[m.start()] != "#":
            continue
        open_p = m.end() - 1
        close_p = find_matching(raw, open_p, "(", ")")
        if cfg_is_test_only(raw[open_p + 1 : close_p]):
            return [(0, len(masked))]

    regions: list[tuple[int, int]] = []
    for m in re.finditer(r"#\s*\[\s*cfg\s*\(", raw):
        if m.start() < len(masked) and masked[m.start()] != "#":
            continue
        open_b = raw.find("[", m.start())
        close_b = find_matching(raw, open_b, "[", "]")
        open_p = raw.find("(", m.start())
        close_p = find_matching(raw, open_p, "(", ")")
        if cfg_is_test_only(raw[open_p + 1 : close_p]):
            end = item_end(masked, close_b + 1)
            regions.append((m.start(), end))
    for m in re.finditer(r"#\s*\[\s*(?:tokio::)?test\b", masked):
        open_b = masked.find("[", m.start())
        close_b = find_matching(masked, open_b, "[", "]")
        end = item_end(masked, close_b + 1)
        regions.append((m.start(), end))
    return regions


def in_regions(offset: int, regions: list[tuple[int, int]]) -> bool:
    return any(lo <= offset < hi for lo, hi in regions)


def parse_functions(raw: str, masked: str) -> list[FnSpan]:
    """Locate `fn` items with their attribute starts, bodies, and paused-clock status."""
    fns: list[FnSpan] = []
    for m in re.finditer(r"\bfn\s+(\w+)\s*(?:<[^>]*>)?\s*\(", masked):
        open_p = m.end() - 1
        close_p = find_matching(masked, open_p, "(", ")")
        brace = masked.find("{", close_p + 1)
        semi = masked.find(";", close_p + 1)
        if brace == -1 or (semi != -1 and semi < brace):
            continue
        body_end = find_matching(masked, brace, "{", "}") + 1
        # Walk backwards to the previous statement/block boundary without a fixed
        # character cutoff so long doc comments between #[tokio::test(start_paused = true)]
        # and async fn do not truncate the attribute list.
        boundary = max(
            masked.rfind("}", 0, m.start()),
            masked.rfind(";", 0, m.start()),
            masked.rfind("{", 0, m.start()),
        )
        prefix = masked[boundary + 1 : m.start()]
        attr_start = m.start() - len(prefix)
        is_test = bool(re.search(r"#\s*\[\s*(?:[\w:]+::)?test\b", prefix))
        body_masked = masked[brace:body_end]
        paused = bool(
            re.search(r"#\s*\[[^\]]*\bstart_paused\s*=\s*true\b", prefix)
            or re.search(r"::pause\s*\(", body_masked)
        )
        fns.append(FnSpan(m[1], attr_start, brace, body_end, is_test, paused))
    return fns


def enclosing_fn(fns: list[FnSpan], offset: int) -> FnSpan | None:
    hits = [fn for fn in fns if fn.body_start <= offset < fn.body_end]
    return min(hits, key=lambda fn: fn.body_end - fn.body_start) if hits else None


def imports_std_sleep(masked: str) -> bool:
    for m in re.finditer(r"(?<![.\w:])\buse\b([^;]*);", masked):
        stmt = m[1]
        if all(re.search(rf"\b{tok}\b", stmt) for tok in ("std", "thread", "sleep")):
            return True
    return False


def closure_ignores_param(arg: str) -> bool:
    """True when `arg` is a closure `|p| body` whose first parameter is never read."""
    m = re.match(r"\s*(?:move\s+)?\|([^|]*)\|(.*)$", arg, re.S)
    if not m:
        return False
    params, body = m[1].strip(), m[2]
    if not params:
        return False
    first = params.split(",", 1)[0].split(":", 1)[0].strip()
    tokens = [t for t in first.split() if t not in ("mut", "ref")]
    if not tokens:
        return False
    name = tokens[-1]
    if name == "_":
        return True
    if not re.fullmatch(r"[A-Za-z_]\w*", name):
        return False
    return not bool(re.search(rf"(?<!\.)\b{re.escape(name)}\b", body))


def closure_is_literal_true(arg: str) -> bool:
    m = re.match(r"\s*(?:move\s+)?\|[^|]*\|\s*(?:\{\s*)?true(?:\s*\})?\s*$", arg, re.S)
    return bool(m)


def lines_in_span(text: str, start: int, end: int) -> set[int]:
    lo = offset_to_line(text, start)
    hi = offset_to_line(text, max(start, end - 1))
    return set(range(lo, hi + 1))


def classify_negative_assert(macro: str, args: list[str]) -> str | None:
    if macro == "assert_ne":
        return "assert_ne! inequality"
    if macro == "assert_eq":
        if len(args) < 2:
            return None
        left, right = args[0], args[1]
        if ZERO_RE.fullmatch(left) or ZERO_RE.fullmatch(right):
            return "assert_eq! against zero/false/None/empty"
        return None
    expr = args[0]
    if expr.startswith("!"):
        return "negated assert!(!...)"
    if "!=" in expr:
        return "assert! inequality"
    if ".is_empty()" in expr:
        return "assert!(...is_empty())"
    if ".is_none()" in expr or ".is_err()" in expr:
        return "assert!(...is_none()/is_err())"
    if "==" in expr:
        left, right = expr.split("==", 1)
        if ZERO_RE.fullmatch(left) or ZERO_RE.fullmatch(right):
            return "assert!(... == zero/false/None/empty)"
    return None


def analyze_file(rel_path: str, raw: str, hunks: list[Hunk]) -> list[Finding]:
    """Analyze newly added lines in one Rust file and return sorted findings."""
    if is_skipped_path(rel_path):
        return []
    masked = mask_rust(raw)
    regions = test_regions(rel_path, raw, masked)
    if not regions:
        return []

    added_lines = {ln for hunk in hunks for ln, _ in hunk.added_lines}
    if not added_lines:
        return []

    fns = parse_functions(raw, masked)
    std_sleep = imports_std_sleep(masked)
    findings: list[Finding] = []
    seen: set[tuple[str, str, int]] = set()

    def add(severity: str, rule: str, line: int, message: str) -> None:
        key = (severity, rule, line)
        if key not in seen:
            seen.add(key)
            findings.append(Finding(severity, rule, rel_path, line, message))

    def is_paused(offset: int) -> bool:
        fn = enclosing_fn(fns, offset)
        return fn.paused if fn else False

    def touches_added(start: int, end: int) -> bool:
        return bool(lines_in_span(masked, start, end) & added_lines)

    # --- HARD FAIL RULES (reliably identifiable new violations) ---

    # 1. Direct observer locks: `.observe(... .lock( ...)`
    for m in re.finditer(r"\.\s*observe\s*\(", masked):
        if not in_regions(m.start(), regions):
            continue
        close = find_matching(masked, m.end() - 1, "(", ")")
        if touches_added(m.start(), close + 1) and re.search(r"\.\s*lock\s*\(", masked[m.end() : close]):
            add(
                "error",
                "direct-observer-lock",
                offset_to_line(masked, m.start()),
                "direct `.lock()` inside `.observe(...)`; record batch state with `recorded::Recorded`",
            )

    # 2. Arbitrary synchronization sleeps
    for m in re.finditer(r"(?<![.\w])(?:(?:std::)?thread::|tokio::time::)?sleep\s*\(", masked):
        if not in_regions(m.start(), regions):
            continue
        # Skip `fn sleep(` declarations.
        before = masked[max(0, m.start() - 12) : m.start()]
        if re.search(r"\bfn\s+$", before):
            continue
        line = offset_to_line(masked, m.start())
        if line not in added_lines:
            continue
        text = m[0]
        real_thread = "thread::" in text or (text.startswith("sleep") and std_sleep)
        # A scheduler adapter may return a timer future to its caller.
        # Constructing the future does not itself wait for synchronization.
        if not real_thread and re.search(r"\breturn\s+Box::pin\(\s*$", masked[max(0, m.start()-60):m.start()]):
            add("warning", "timer-future", line, "verify the returned timer models the scheduler")
            continue
        if real_thread or not is_paused(m.start()):
            add(
                "error",
                "sync-sleep",
                line,
                "synchronization `sleep(...)` in test; wait on a latch/post-condition or use a paused clock",
            )

    # 3. Uncontrolled Headless starts
    for m in re.finditer(r"\bHeadless::(?:start|start_with_text_engine)\s*(?:::|<|\()", masked):
        if in_regions(m.start(), regions):
            line = offset_to_line(masked, m.start())
            if line in added_lines:
                add(
                    "error",
                    "uncontrolled-headless-start",
                    line,
                    "uncontrolled `Headless::start*`; use `Headless::start_controlled`",
                )

    # 4. Fixed `.idle(...)` waits
    for m in re.finditer(r"\.\s*idle\s*\(", masked):
        if in_regions(m.start(), regions):
            line = offset_to_line(masked, m.start())
            if line in added_lines:
                add(
                    "error",
                    "fixed-idle-wait",
                    line,
                    "fixed `.idle(...)` wait; wait on the post-condition or use `assert_quiet`",
                )

    # 5. Unconditional 4-arg observer waits: `.wait(a, b, c, |_| true)` / `.run_until(a, b, c, |_| true)`
    for m in re.finditer(r"\.\s*(?:wait|run_until)\s*\(", masked):
        if not in_regions(m.start(), regions):
            continue
        args, close = split_args(masked, m.end() - 1)
        if len(args) == 4 and touches_added(m.start(), close + 1):
            pred = masked[args[3][0] : args[3][1]]
            if closure_is_literal_true(pred):
                add(
                    "error",
                    "unconditional-observer-wait",
                    offset_to_line(masked, m.start()),
                    "observer wait with literal `true` predicate; wait for the expected recorded state",
                )

    # 6. Timed writer lock (`occupy_writer`)
    for m in re.finditer(r"(?<![.\w])\boccupy_writer\s*\(", masked):
        if in_regions(m.start(), regions):
            line = offset_to_line(masked, m.start())
            if line in added_lines:
                add(
                    "error",
                    "timed-writer",
                    line,
                    "`occupy_writer(...)` uses a timed hold; use `hold_writer()` latch instead",
                )

    # 7. Edge-triggered `notify_waiters()`
    for m in re.finditer(r"\.\s*notify_waiters\s*\(", masked):
        if in_regions(m.start(), regions):
            line = offset_to_line(masked, m.start())
            if line in added_lines:
                add(
                    "error",
                    "notify-waiters",
                    line,
                    "`.notify_waiters()` can lose wakeups; use `tokio::sync::watch` or `notify_one()`",
                )

    # 8. Unscaled deadlines: `Instant::now() + Duration::from_*` and `timeout(Duration::from_*, ...)`
    for m in re.finditer(
        r"\b(?:std::time::)?Instant::now\s*\(\s*\)\s*\+\s*(?:std::time::)?Duration::from_\w+",
        masked,
    ):
        if in_regions(m.start(), regions) and not is_paused(m.start()):
            if touches_added(m.start(), m.end()):
                add(
                    "error",
                    "unscaled-deadline",
                    offset_to_line(masked, m.start()),
                    "unscaled `Instant::now() + Duration::from_*`; scale with `scaled_duration(...)`",
                )
    for m in re.finditer(
        r"(?<![.\w])(?:tokio::time::)?timeout\s*\(\s*(?:std::time::)?Duration::from_\w+",
        masked,
    ):
        before = masked[max(0, m.start() - 12) : m.start()]
        if re.search(r"\bfn\s+$", before):
            continue
        if in_regions(m.start(), regions) and not is_paused(m.start()):
            if touches_added(m.start(), m.end()):
                add(
                    "error",
                    "unscaled-deadline",
                    offset_to_line(masked, m.start()),
                    "unscaled `timeout(Duration::from_*, ...)`; scale with `scaled_duration(...)`",
                )

    # 9. Unscaled blocking waits on std primitives (even on a paused Tokio clock)
    for m in re.finditer(
        r"\.\s*(?:recv_timeout|wait_entered|flush_files|flush)\s*\(\s*(?:std::time::)?Duration::from_\w+",
        masked,
    ):
        if in_regions(m.start(), regions) and touches_added(m.start(), m.end()):
            add(
                "error",
                "unscaled-blocking-wait",
                offset_to_line(masked, m.start()),
                "unscaled literal `Duration` in blocking wait; scale with `scaled_duration(...)`",
            )

    # 10. Screen-ignoring `wait_until(what, timeout, |_| ...)`
    for m in re.finditer(r"\.\s*wait_until\s*\(", masked):
        if not in_regions(m.start(), regions):
            continue
        args, close = split_args(masked, m.end() - 1)
        if len(args) == 3 and touches_added(m.start(), close + 1):
            pred = masked[args[2][0] : args[2][1]]
            if closure_ignores_param(pred):
                add(
                    "error",
                    "screen-ignoring-wait-until",
                    offset_to_line(masked, m.start()),
                    "`wait_until` predicate ignores `Screen`; use `wait_outside` for non-UI state",
                )

    # 11. Real-time elapsed upper bound: `assert!(...elapsed() < ...)`
    for m in re.finditer(r"\b(?:debug_)?assert!\s*\(", masked):
        if not in_regions(m.start(), regions) or is_paused(m.start()):
            continue
        close = find_matching(masked, m.end() - 1, "(", ")")
        if not touches_added(m.start(), close + 1):
            continue
        cond = masked[m.end() : close]
        if re.search(r"(?<!::)\b(?:elapsed|duration_since)\b", cond) and re.search(r"(?<!:)<", cond):
            add(
                "warning",
                "elapsed-upper-bound",
                offset_to_line(masked, m.start()),
                "real-time `.elapsed() < ...` upper bound flakes under load; pause clock or assert a state",
            )

    # 12. Paused Tokio clock combined with real sockets / blocking pool
    for fn in fns:
        if not fn.paused or not in_regions(fn.body_start, regions):
            continue
        body = masked[fn.body_start : fn.body_end]
        for io_m in REAL_IO_RE.finditer(body):
            abs_off = fn.body_start + io_m.start()
            io_line = offset_to_line(masked, abs_off)
            if io_line in added_lines or touches_added(fn.attr_start, fn.body_start):
                add(
                    "error",
                    "paused-real-io",
                    io_line,
                    f"`{io_m[0]}` inside paused-clock test `{fn.name}`; virtual time outruns real I/O",
                )

    # 13. Manual `.unix_ms()` arithmetic in app scenarios
    if rel_path.startswith("crates/iptv-app/tests/app/"):
        for m in re.finditer(r"\.\s*unix_ms\s*\(", masked):
            line = offset_to_line(masked, m.start())
            if line in added_lines:
                add(
                    "error",
                    "manual-unix-ms",
                    line,
                    "manual `.unix_ms()` read in scenario; use `fast_forward_to` or `run_until_past`",
                )

    # --- WARNING RULES (ambiguous patterns for review) ---

    # W1. Ambiguous negative assertions
    for m in re.finditer(r"\b(assert(?:_eq|_ne)?)\s*!\s*\(", masked):
        if not in_regions(m.start(), regions):
            continue
        args_spans, close = split_args(masked, m.end() - 1)
        if not args_spans or not touches_added(m.start(), close + 1):
            continue
        compact_args = [re.sub(r"\s+", "", masked[a:b]) for a, b in args_spans]
        if kind := classify_negative_assert(m[1], compact_args):
            add(
                "warning",
                "ambiguous-negative-assertion",
                offset_to_line(masked, m.start()),
                f"{kind}: verify the action settled/acknowledged before asserting absence",
            )

    # W2. Timeout increases in modified hunks
    masked_lines = masked.splitlines()
    starts = line_starts(masked)
    for hunk in hunks:
        if not hunk.removed_lines or not hunk.added_lines:
            continue
        rem_ns = [
            int(m[2].replace("_", "")) * DURATION_SCALE_NS[m[1]]
            for line in hunk.removed_lines
            for m in DURATION_RE.finditer(mask_rust(line))
        ]
        if not rem_ns:
            continue
        prev_max = max(rem_ns)
        for ln, _ in hunk.added_lines:
            if ln - 1 >= len(starts) or ln - 1 >= len(masked_lines):
                continue
            if not in_regions(starts[ln - 1], regions):
                continue
            for m in DURATION_RE.finditer(masked_lines[ln - 1]):
                val_ns = int(m[2].replace("_", "")) * DURATION_SCALE_NS[m[1]]
                if val_ns > prev_max:
                    add(
                        "warning",
                        "timeout-increase",
                        ln,
                        f"duration literal increased ({m[0]}); verify this is not masking a race",
                    )

    # W3. `#[ignore]` or retry loops
    for m in re.finditer(r"#\s*\[\s*ignore\b", masked):
        if in_regions(m.start(), regions) and offset_to_line(masked, m.start()) in added_lines:
            add(
                "warning",
                "retry-or-ignore",
                offset_to_line(masked, m.start()),
                "`#[ignore]` added in test code; never mask flakes by ignoring tests",
            )
    for m in re.finditer(r"\b(?:for|while)\b([^{;]*)\{", masked):
        if not in_regions(m.start(), regions):
            continue
        body_end = find_matching(masked, m.end() - 1, "{", "}")
        if touches_added(m.start(), body_end + 1) and RETRY_IDENT_RE.search(masked[m.start() : body_end]):
            add(
                "warning",
                "retry-or-ignore",
                offset_to_line(masked, m.start()),
                "retry-like loop in test code; verify it does not mask a race",
            )

    # W4. Polling loops (yield_now / park_timeout / try_recv / clock-moving wait loop)
    for m in re.finditer(r"\b(?:while|loop|for)\b([^{;]*)\{", masked):
        if not in_regions(m.start(), regions):
            continue
        body_start = m.end() - 1
        body_end = find_matching(masked, body_start, "{", "}")
        if not touches_added(m.start(), body_end + 1):
            continue
        head = masked[m.start() : body_start]
        body = masked[body_start:body_end]
        if re.search(r"\b(?:yield_now|park_timeout)\s*\(|\.\s*try_recv\s*\(", body):
            add(
                "warning",
                "polling-loop",
                offset_to_line(masked, m.start()),
                "polling loop (`yield_now`/`park_timeout`/`try_recv`); prefer event-driven waits or latches",
            )
        elif re.search(r"\.\s*(?:run_for|fast_forward)\s*\(", body) and (
            re.search(r"\b(?:break|return)\b", body)
            or (head.lstrip().startswith("while") and ("(" in head or "!" in head))
        ):
            add(
                "warning",
                "polling-loop",
                offset_to_line(masked, m.start()),
                "conditional loop advancing app clock (`run_for`/`fast_forward`); use `wait_outside` + explicit timer jump",
            )

    # W5. Immediate async/external reads (`.settle()`, `open_database`, `player_has_source`, `player_opens`, `.try_recv()`)
    for m in re.finditer(
        r"\.\s*settle\s*\(|\bopen_database\s*\(|\bplayer_(?:has_source|opens)\s*\(|\.\s*try_recv\s*\(",
        masked,
    ):
        if in_regions(m.start(), regions):
            line = offset_to_line(masked, m.start())
            if line in added_lines:
                add(
                    "warning",
                    "async-read",
                    line,
                    f"immediate async/external read (`{m[0].strip()}`); verify worker/observer completion first",
                )

    # W6. Process-wide mutable globals (`static` / `thread_local!`) in test code
    for m in re.finditer(r"(?<!')\bstatic\s+(mut\s+)?([A-Z][A-Z0-9_]*)\s*:([^;]*);", masked):
        if not in_regions(m.start(), regions) or not touches_added(m.start(), m.end()):
            continue
        is_mut, name, decl = bool(m[1]), m[2], m[3]
        ty = decl.split("=", 1)[0]
        compact_ty = re.sub(r"\s+", "", ty)
        if compact_ty in ("Mutex<()>", "std::sync::Mutex<()>"):
            continue
        if is_mut or MUTABLE_STATIC_RE.search(decl):
            add(
                "error" if is_mut else "warning",
                "process-global",
                offset_to_line(masked, m.start()),
                f"mutable test static `{name}`; verify process isolation (`isolated!()`) or serialization",
            )
    for m in re.finditer(r"\bthread_local\s*!", masked):
        if in_regions(m.start(), regions) and offset_to_line(masked, m.start()) in added_lines:
            add(
                "warning",
                "process-global",
                offset_to_line(masked, m.start()),
                "`thread_local!` in test code; verify helper threads or sibling tests cannot race on it",
            )

    findings.sort(key=lambda f: (0 if f.severity == "error" else 1, f.line, f.rule))
    return findings


def parse_unified_diff(diff_text: str) -> dict[str, list[Hunk]]:
    """Parse `git diff -U0` into per-file hunks of removed text and (line, text) additions."""
    files: dict[str, list[Hunk]] = {}
    current_path: str | None = None
    removed: list[str] = []
    added: list[tuple[int, str]] = []
    new_line = 0
    in_hunk = False

    def flush_hunk() -> None:
        nonlocal removed, added, in_hunk
        if current_path and in_hunk and (removed or added):
            files.setdefault(current_path, []).append(Hunk(tuple(removed), tuple(added)))
        removed = []
        added = []
        in_hunk = False

    for line in diff_text.splitlines():
        if line.startswith("diff --git "):
            flush_hunk()
            current_path = None
        elif line.startswith("+++ "):
            target = line[4:].strip()
            current_path = target[2:] if target.startswith("b/") else None
        elif m := HUNK_RE.match(line):
            flush_hunk()
            new_line = int(m[3])
            in_hunk = True
        elif in_hunk:
            if line.startswith("+") and not line.startswith("+++"):
                added.append((new_line, line[1:]))
                new_line += 1
            elif line.startswith("-") and not line.startswith("---"):
                removed.append(line[1:])
            elif line.startswith(" "):
                new_line += 1
    flush_hunk()
    return files


def git_output(root: Path, *args: str) -> str:
    result = subprocess.run(
        ["git", "-C", str(root), *args],
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        timeout=60,
        text=True,
    )
    if result.returncode != 0:
        raise RuntimeError(f"git {' '.join(args)} failed: {result.stderr.strip()}")
    return result.stdout


def check_process_deadlines(path, source, hunks):
    """Require a finite timeout on new synchronous subprocess calls in Python CI tests."""
    changed = {line for hunk in hunks for line, _ in hunk.added_lines}
    for call in ast.walk(ast.parse(source, filename=path)):
        if not isinstance(call, ast.Call) or not isinstance(call.func, ast.Attribute):
            continue
        if not isinstance(call.func.value, ast.Name) or call.func.value.id != "subprocess":
            continue
        if call.func.attr not in {"run", "call", "check_call", "check_output"}:
            continue
        if changed.isdisjoint(range(call.lineno, call.end_lineno + 1)):
            continue
        kwargs = {kw.arg: kw.value for kw in call.keywords}
        deadline = kwargs.get("timeout")
        if deadline is not None and not (isinstance(deadline, ast.Constant) and deadline.value is None):
            continue
        yield Finding("warning" if None in kwargs else "error", "process-deadline", path, call.lineno,
                      "set a timeout on blocking subprocess calls in CI tests")


def run_admission(root: Path, base: str, head: str = "HEAD") -> tuple[list[Finding], int]:
    base, head = (git_output(root, "rev-parse", "--verify", "--end-of-options", ref + "^{commit}").strip()
                  for ref in (base, head))
    diff_text = git_output(
        root,
        "diff",
        "-U0",
        "--no-color", "--dst-prefix=b/",
        "--diff-filter=AMR",
        base,
        head,
        "--",
        "*.rs", "tools/ci/test-*.py",
    )
    hunks_by_file = parse_unified_diff(diff_text)
    all_findings: list[Finding] = []
    scanned = 0
    for rel_path, hunks in sorted(hunks_by_file.items()):
        if is_skipped_path(rel_path):
            continue
        raw = git_output(root, "show", f"{head}:{rel_path}")
        scanned += 1
        check = check_process_deadlines if rel_path.endswith(".py") else analyze_file
        all_findings.extend(check(rel_path, raw, hunks))
    return all_findings, scanned


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", required=True, help="base git ref to diff against")
    parser.add_argument("--head", default="HEAD", help="head git ref (default: HEAD)")
    parser.add_argument("--root", type=Path, default=ROOT, help="repository root")
    parser.add_argument("--format", choices=("text", "json"), default="text")
    args = parser.parse_args(argv)

    try:
        findings, scanned = run_admission(args.root, args.base, args.head)
    except (RuntimeError, subprocess.TimeoutExpired, SyntaxError) as exc:
        print(f"test-admission: {exc}", file=sys.stderr)
        return 2

    errors = [f for f in findings if f.severity == "error"]
    warnings = [f for f in findings if f.severity == "warning"]

    if args.format == "json":
        payload = {
            "files_scanned": scanned,
            "errors": [f.__dict__ for f in errors],
            "warnings": [f.__dict__ for f in warnings],
        }
        print(json.dumps(payload, indent=2))
    else:
        for f in findings:
            print(f"{f.severity} [{f.rule}] {f.path}:{f.line}: {f.message}")
        print(
            f"test-admission: {len(errors)} error(s), {len(warnings)} warning(s) "
            f"across {scanned} changed file(s)"
        )
    return 1 if errors else 0


if __name__ == "__main__":
    raise SystemExit(main())
