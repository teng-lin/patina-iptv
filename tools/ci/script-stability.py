#!/usr/bin/env python3
"""Script-level test-stability checks (docs/test-stability.md).

Two groups of rules, each a shape that broke CI before:

- The Python CI tool tests (`tools/ci/test-*.py`), read with `ast`, so text in
  a string (a fixture script, a URL in sample data) never matches:
  - `sleep-then-assert`: a `time.sleep(...)` statement followed directly by an
    assertion, outside a loop. Wait for the condition with a deadline instead.
  - `real-git-history`: a git command that reads history (`show`, `log`,
    `rev-parse`, `diff`, `cat-file`, `merge-base`, `rev-list`) of a revision
    other than the checked-out one (a hash, `^`, `~`, `..`, `origin/`,
    `rev:path`) in the real repository: no `-C` elsewhere, and `cwd` left out
    or a `ROOT`. The helpers job checks out with `filter: blob:none`, so an old
    blob is fetched over the network (#1240), and a shallow checkout has no
    old commit. Build a fixture repository instead.
  - `network-without-timeout`: `subprocess.run`/`check_output`/`check_call`/
    `call`/`Popen` of `gh`, `curl`, `wget` or a git `fetch`, `clone`, `pull`,
    `push` or `ls-remote` without a `timeout`.
  - `unbounded-wait`: `.wait()` or `.communicate()` without a `timeout`, unless
    the statement before it kills the process (a killed process is reaped).
- Packaging scripts (`tools/*.sh`, `tools/ci/*.sh|py|ps1`), category 10:
  - `dmg-srcfolder`: `hdiutil create -srcfolder`, which mounts the new volume
    browsable and fails with "Resource busy" when anything holds it (#1244).
  - `attach-without-bounded-release`: an `hdiutil attach` or `mount` in a
    script that never releases through `verify-macos-dmg.py --detach`, the
    bounded detach-and-wait.
  - `retry-loop-around-mount`: a loop whose body runs `hdiutil attach|detach|
    eject`, `mount`, `umount` or `diskutil unmount|eject`: a retry hides the
    holder instead of naming it.

What it cannot see: a helper that runs git or sleeps for the test (a call is
read only where it is written), commands built from variables, and Python
helpers that read history for the test (`validation-plan.py`'s
`version_bump_only` with no `cwd` reads the real repository). Reviewers still
check those.

Today's cases are listed in tools/ci/script-stability.tsv; the list only
shrinks. Run `python3 tools/ci/script-stability.py` to see the findings.
"""
import ast
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
LIST = ROOT / "tools/ci/script-stability.tsv"
SELF = "tools/ci/script-stability.py"
HISTORY_VERBS = {"show", "log", "rev-parse", "diff", "cat-file", "merge-base", "rev-list"}
NETWORK_GIT = {"fetch", "clone", "pull", "push", "ls-remote"}
NETWORK_TOOLS = {"gh", "curl", "wget"}
SUBPROCESS = {"run", "check_output", "check_call", "call", "Popen"}


def _strings(node):
    """The leading string literals of a list or tuple argument (an argv)."""
    if not isinstance(node, (ast.List, ast.Tuple)):
        return []
    out = []
    for element in node.elts:
        if isinstance(element, ast.Constant) and isinstance(element.value, str):
            out.append(element.value)
        else:
            out.append(None)
    return out


def _is_subprocess_call(node):
    function = node.func
    return (isinstance(function, ast.Attribute) and function.attr in SUBPROCESS
            and isinstance(function.value, ast.Name) and function.value.id == "subprocess")


def _keyword(node, name):
    return next((keyword.value for keyword in node.keywords if keyword.arg == name), None)


def _root_name(node):
    """Whether `node` names the repository root (ROOT, v.ROOT, REPO_ROOT, str(ROOT))."""
    if isinstance(node, ast.Call) and node.args:
        return _root_name(node.args[0])
    name = node.attr if isinstance(node, ast.Attribute) else node.id if isinstance(node, ast.Name) else ""
    return name.upper().endswith("ROOT")


def _real_repository(call, argv_node):
    """The git command runs in the real repository: no `-C` elsewhere, and `cwd` left out or a root."""
    elements = argv_node.elts
    for at, element in enumerate(elements[:-1]):
        if isinstance(element, ast.Constant) and element.value == "-C":
            return _root_name(elements[at + 1])
    cwd = _keyword(call, "cwd")
    return cwd is None or _root_name(cwd)


# A revision other than the checked-out one: a hash, a parent or ancestor, a remote branch, a range or `rev:path`.
OLD_REVISION = re.compile(r"^[0-9a-f]{7,40}\b|[\^~]|\.\.|^origin/|^(?!HEAD:)[^/:\s]+:")


def _assertion(statement):
    if isinstance(statement, ast.Assert):
        return True
    return (isinstance(statement, ast.Expr) and isinstance(statement.value, ast.Call)
            and isinstance(statement.value.func, ast.Attribute) and statement.value.func.attr.startswith("assert"))


def _sleep(statement):
    return (isinstance(statement, ast.Expr) and isinstance(statement.value, ast.Call)
            and isinstance(statement.value.func, ast.Attribute) and statement.value.func.attr == "sleep"
            and isinstance(statement.value.func.value, ast.Name) and statement.value.func.value.id == "time")


def python_findings(path, source):
    """[(rule, line, function, evidence)] in one Python test file."""
    tree = ast.parse(source)
    lines = source.split("\n")
    found = []
    functions = {}
    for node in ast.walk(tree):
        if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef)):
            for child in ast.walk(node):
                functions.setdefault(id(child), node.name)

    def add(rule, node):
        found.append((rule, node.lineno, functions.get(id(node), "-"), lines[node.lineno - 1].strip()))

    loops = set()
    for node in ast.walk(tree):
        if isinstance(node, (ast.For, ast.While, ast.AsyncFor)):
            loops.update(id(child) for child in ast.walk(node))
    for node in ast.walk(tree):
        for field in ("body", "orelse", "finalbody"):
            block = getattr(node, field, None)
            if not isinstance(block, list):
                continue
            for statement, after in zip(block, block[1:]):
                if _sleep(statement) and _assertion(after) and id(statement) not in loops:
                    add("sleep-then-assert", statement)
        if isinstance(node, ast.Call) and _is_subprocess_call(node) and node.args:
            argv = _strings(node.args[0])
            if not argv or argv[0] is None:
                continue
            words = [word for word in argv[1:] if word is not None and not word.startswith("-")]
            if (argv[0] == "git" and words and words[0] in HISTORY_VERBS and _real_repository(node, node.args[0])
                    and any(OLD_REVISION.search(word) for word in words[1:])):
                add("real-git-history", node)
            network = argv[0] in NETWORK_TOOLS or (argv[0] == "git" and words and words[0] in NETWORK_GIT)
            if network and _keyword(node, "timeout") is None:
                add("network-without-timeout", node)
    for node in ast.walk(tree):
        block = getattr(node, "body", None)
        if not isinstance(block, list):
            continue
        for at, statement in enumerate(block):
            call = statement.value if isinstance(statement, (ast.Expr, ast.Assign)) else None
            if not (isinstance(call, ast.Call) and isinstance(call.func, ast.Attribute)
                    and call.func.attr in ("wait", "communicate") and not call.args
                    and _keyword(call, "timeout") is None):
                continue
            if isinstance(call.func.value, ast.Name) and call.func.value.id in ("event", "condition", "barrier"):
                continue
            before = ast.unparse(block[at - 1]) if at else ""
            if not re.search(r"\.kill\(|\.terminate\(|os\.kill\(|killpg\(|SIGKILL", before):
                add("unbounded-wait", statement)
    return found


def script_findings(path, text):
    """[(rule, line, "-", evidence)] in one packaging script."""
    code = [(number, line) for number, line in enumerate(text.split("\n"), 1) if not line.lstrip().startswith("#")]
    found = []
    for number, line in code:
        if re.search(r"hdiutil[\"',\s]+create\b", line) and "-srcfolder" in line:
            found.append(("dmg-srcfolder", number, "-", line.strip()))
    if not path.endswith("verify-macos-dmg.py") and "verify-macos-dmg.py --detach" not in text:
        for number, line in code:
            if re.search(r"hdiutil[\"',\s]+attach\b|(?:^|[\s;&|(])mount\s+-|Mount-DiskImage", line):
                found.append(("attach-without-bounded-release", number, "-", line.strip()))
    lines = text.split("\n")
    mount_command = re.compile(r"hdiutil[\"',\s]+(?:attach|detach|eject)\b|(?:^|[\s;&|(\"'])u?mount[\"']?(?:\s+-|\s+[\"/$]|,)"
                               r"|diskutil[\"',\s]+(?:unmount|eject)")
    for number, line in code:
        if re.match(r"\s*(?:for|while|until)\b", line):
            indent = len(line) - len(line.lstrip())
            # The loop's own line is part of it: `until hdiutil detach "$m"; do`
            # and `while ! umount "$m"` retry in the condition, not the body.
            body = [line.split("#", 1)[0]]
            for following in lines[number:]:
                if following.strip() and len(following) - len(following.lstrip()) <= indent \
                        and not following.lstrip().startswith(("do", "done", "}")):
                    break
                body.append(following.split("#", 1)[0])
                if following.strip() == "done":
                    break
            if any(mount_command.search(text) for text in body):
                found.append(("retry-loop-around-mount", number, "-", line.strip()))
    return found


def tracked(root=ROOT):
    return subprocess.check_output(["git", "ls-files"], cwd=root, text=True, timeout=60).split()


def findings(root=ROOT):
    """{"path::function rule": count} for the repository at `root`."""
    counts = {}
    for path in tracked(root):
        if path == SELF:
            continue  # its docstring and rule text quote the commands it looks for
        if re.fullmatch(r"tools/ci/test-[\w-]+\.py", path):
            rows = python_findings(path, (root / path).read_text(encoding="utf-8"))
        elif re.fullmatch(r"tools/(?:ci/)?[\w.-]+\.(?:sh|py|ps1)", path):
            rows = script_findings(path, (root / path).read_text(encoding="utf-8", errors="replace"))
        else:
            continue
        for rule, _, function, _ in rows:
            key = f"{path}::{function} {rule}"
            counts[key] = counts.get(key, 0) + 1
    return counts


def listed(path=LIST):
    counts = {}
    for line in path.read_text(encoding="utf-8").splitlines():
        if line.strip() and not line.startswith("#"):
            key, count = line.rsplit("\t", 1)
            counts[key] = int(count)
    return counts


def problems(found, allowed):
    """New cases and increases fail; a listed case that shrank or is gone must leave the list."""
    out = [f"new: {key} ({count})" for key, count in sorted(found.items()) if count > allowed.get(key, 0)]
    out += [f"stale row, remove or lower it: {key} (listed {count}, found {found.get(key, 0)})"
            for key, count in sorted(allowed.items()) if found.get(key, 0) < count]
    return out


def main():
    found = findings()
    for key, count in sorted(found.items()):
        print(f"{key}\t{count}")
    trouble = problems(found, listed())
    for problem in trouble:
        print(f"error: {problem}", file=sys.stderr)
    return 1 if trouble else 0


if __name__ == "__main__":
    sys.exit(main())
