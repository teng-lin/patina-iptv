#!/usr/bin/env python3
"""Report direct Rust assertion candidates in the app scenarios as TSV.

Use --root for a checkout or archived repo and --output for a file. Candidate
counts never fail the audit. Inspect the owner and completion signal manually.
Counter names include positive controls. "previous" uses the last semicolon
fragment, so it cannot prove a wait covered an action. @ masks literals.
This lexical pass skips architecture and catalog lint, does not expand macros,
and can miss wrappers, non-parenthesized calls and complex Rust syntax.
"""

import argparse
import csv
import re
import sys
from pathlib import Path

APP = Path("crates/iptv-app/tests/app")
HEADER = ("file", "line", "function", "shape", "previous", "expression", "previous_statement")
LITERAL = re.compile(r"""//[^\n]*|/\*|(?:br|r|cr)(#*)"|(?:b|c)?"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\\n])'""", re.S)
DELIMITER = re.compile(r"[\[\](){},]")
COUNTER = re.compile(
    r"\b\w*(?:opens|requests|calls|counts?|publishes|rejections|attempts|hits|writes|events|submissions|dispatches|starts|reads|polls|retries|loads)\b"
    r"|\.load\((?:[\w:]*Ordering::|Acquire|SeqCst|Relaxed)"
)
ZERO = re.compile(r"0(?:u\w+|i\w+)?|false|None|&?\[\]|(?:Vec|HashMap|HashSet)::new\(\)")
VARIABLE = re.compile(r"[&*]?[a-zA-Z_]\w*(?:\.\w+)*(?:\[\d+\])?")
PREVIOUS = {
    "settle": r"\.settle\(\)",
    "quiet": r"\.assert_quiet\(",
    "clock": r"\.(?:fast_forward|run_for|idle)\(",
    "wait": r"\.(?:wait\w*|run_until)\(",
    "input": r"\.(?:press\w*|back|hover|wheel|dispatch\w*|tap\w*|submit|clear|long_press|type_text|remote\w*|drag\w*)\(",
}


def mask(source):
    """Keep offsets and newlines while hiding strings and nested comments."""
    parts = []
    pos = 0
    while match := LITERAL.search(source, pos):
        start, end = match.span()
        if match[0] == "/*":
            depth = 1
            for token in re.finditer(r"/\*|\*/", source[end:]):
                depth += 1 if token[0] == "/*" else -1
                if depth == 0:
                    end += token.end()
                    break
        elif match[1] is not None:
            tail = '"' + match[1]
            end = source.index(tail, end) + len(tail)
        blank = re.sub(r"[^\n]", " ", source[start:end])
        if not match[0].startswith("/"):
            blank = "@" + blank[1:]
        parts.extend((source[pos:start], blank))
        pos = end
    return "".join(parts) + source[pos:]


def arguments(code, start):
    depth = 0
    for token in DELIMITER.finditer(code, start):
        if token[0] in "([{":
            depth += 1
        elif token[0] in ")]}" and depth:
            depth -= 1
        elif depth == 0:
            yield re.sub(r"\s+", "", code[start : token.start()])
            if token[0] != ",":
                return
            start = token.end()


def equality(left, right):
    if ZERO.fullmatch(left):
        left, right = right, left
    zero = ZERO.fullmatch(right)
    if zero and (".len()" in left or "[" in right or "::new()" in right):
        return "empty"
    if COUNTER.search(left) or COUNTER.search(right):
        if zero:
            return "counter-zero"
        if any(VARIABLE.fullmatch(side) and side != "true" for side in (left, right)):
            return "counter-same?"
        return "counter-other"
    if zero:
        return "zero-false-none"


def classify(macro, args):
    if macro == "assert_ne":
        return "inequality"
    if macro == "assert_eq":
        return equality(*args[:2]) if len(args) >= 2 else None
    expr = args[0]
    if expr.startswith("!"):
        return "negated"
    if "!=" in expr:
        return "inequality"
    if ".is_empty()" in expr and "!" not in expr:
        return "empty"
    if ".is_none()" in expr or ".is_err()" in expr:
        return "none-or-error"
    if "==" in expr:
        return equality(*expr.split("==", 1))
    if COUNTER.search(expr) and "<" in expr:
        return "counter-upper"


def scan(source):
    code = mask(source)
    # Nested fn here() markers should not take ownership of the rest of a test.
    stack, ends = [], {}
    for brace in re.finditer("[{}]", code):
        if brace[0] == "{":
            stack.append(brace.start())
        elif stack:
            ends[stack.pop()] = brace.start()
    functions = [(m, ends.get(code.find("{", m.end()), -1)) for m in re.finditer(r"\bfn\s+(\w+)\s*[<(]", code)]
    for match in re.finditer(r"\b(assert(?:_eq|_ne)?)\s*!\s*\(", code):
        args = list(arguments(code, match.end()))
        if not args or not (kind := classify(match[1], args)):
            continue
        offset = match.start()
        fn = next((m for m, end in reversed(functions) if m.start() < offset < end), None)
        before = code[fn.end() if fn else 0 : offset].rsplit(";", 2)
        recent = before[-2].strip() if len(before) > 1 else ""
        tag = next((name for name, pattern in PREVIOUS.items() if re.search(pattern, recent)), "other")
        expression = ", ".join(args[: 1 if match[1] == "assert" else 2])
        yield code.count("\n", 0, offset) + 1, fn[1] if fn else "?", kind, tag, expression, " ".join(recent.split())[-125:]


def report(app, stream):
    writer = csv.writer(stream, delimiter="\t", lineterminator="\n")
    writer.writerow(HEADER)
    for path in sorted(app.rglob("*.rs")):
        name = path.relative_to(app).as_posix()
        if name in ("architecture.rs", "catalog_lint.rs") or name.startswith(("architecture/", "catalog_lint/")):
            continue
        for row in scan(path.read_text(encoding="utf-8")):
            writer.writerow((name, *row))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[2])
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    app = args.root / APP
    if not app.is_dir():
        parser.error(f"missing app scenarios: {app}")
    if args.output:
        with args.output.open("w", encoding="utf-8", newline="") as stream:
            report(app, stream)
    else:
        report(app, sys.stdout)


if __name__ == "__main__":
    main()
