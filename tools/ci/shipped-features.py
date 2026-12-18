#!/usr/bin/env python3
"""No release build turns on a test-only feature.

The work ledger (`iptv_import::work_ledger`) hooks production code, gated on
the `work-ledger` feature, which only test builds enable (through each
crate's `test-support`). This check has two parts.

1. The release recipe. It reads `.github/workflows/release.yml`, the
   workflows it calls (except the validation gate, `TEST_GATES`), their
   composite actions, and the shell and PowerShell scripts those run, one
   script leading to the next. In them it finds every `cargo build`,
   `cargo rustc`, `cargo install` and `nsh package` command and fails when:
   - it builds a package this file does not know (`SHIPPED`, `TOOLS`);
   - a shipped package is built with `--features`, `-F`, `--all-features`
     or `--no-default-features`, or with an argument list it cannot read;
   - a shipped package is built for a target, or `nsh package` for a
     platform, that this file does not know;
   - any command names a forbidden feature (`FORBIDDEN_FEATURES`).
   Python helpers are not read; in the release path they build nothing but
   the test plan (check-plan.py), which has its own tests.
2. The feature graph. For every shipped package and every target the recipe
   builds it for, `cargo tree -e normal,features` with the features the
   recipe uses (nsh.json's for the app) must not show a forbidden feature or
   the `iptv-test-headless` harness. The Tizen modules, which their own
   build scripts make outside the release workflows, are queried as well.

Each run also queries a test build (the app with `test-support`) the same
way and requires the ledger there, so a query that went blind fails too.
The parsing is tested by tools/ci/test-shipped-features.py.
"""
from dataclasses import dataclass, field
import json
from pathlib import Path
import re
import shlex
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
# Test-only features no release build may turn on; extend as new ones appear.
FORBIDDEN_FEATURES = ("work-ledger", "test-support")
FORBIDDEN_PACKAGES = ("iptv-test-headless",)

RELEASE_WORKFLOW = ".github/workflows/release.yml"
# Workflows release.yml calls that ship nothing; their builds are tests.
TEST_GATES = {
    ".github/workflows/validation.yml": "the test gate: it runs the test tiers, and the candidate it "
                                       "builds is unsigned-candidate.yml, which release.yml calls too",
}

ANDROID_TARGETS = ("aarch64-linux-android", "armv7-linux-androideabi")
# The packages release builds ship, with the targets each is built for when
# a command names none (a variable target) or reaches it through
# `nsh package`. Literal `--target` values found in the recipe must be here.
SHIPPED = {
    "iptv-app": (
        "x86_64-unknown-linux-gnu",
        "aarch64-apple-darwin",
        "x86_64-apple-darwin",
        "x86_64-pc-windows-msvc",
        "aarch64-apple-ios",
        *ANDROID_TARGETS,
    ),
    "iptv-tunnel": (
        "x86_64-unknown-linux-gnu",
        "aarch64-apple-darwin",
        "x86_64-pc-windows-msvc",
        *ANDROID_TARGETS,
    ),
}
# `nsh package --target <platform>`: the Rust targets each platform builds.
NSH_PLATFORMS = {
    "linux": ("x86_64-unknown-linux-gnu",),
    "macos": ("aarch64-apple-darwin", "x86_64-apple-darwin"),
    "ios": ("aarch64-apple-ios",),
    "android": ANDROID_TARGETS,
}
# Built during a release but in no artifact, each with why.
TOOLS = {
    "nsh-cli": "the NSH packager, built from the pinned NSH checkout; it runs on the runner",
    "$TOOL_NAME": "cargo-about and cargo-cyclonedx (.github/actions/cargo-tool), for notices and the SBOM",
}
WASM = "wasm32-unknown-unknown"
# Shipped outside the release workflows, by their own build scripts.
EXTRA_QUERIES = (
    (f"iptv-web on {WASM} (hosts/tizen/build.sh)", ["-p", "iptv-web", "--target", WASM]),
    (f"hosts/tizen-nsh on {WASM} (hosts/tizen-nsh/build.sh)",
     ["--manifest-path", "hosts/tizen-nsh/Cargo.toml", "--target", WASM]),
)
FEATURE_FLAGS = ("--features", "-F", "--all-features", "--no-default-features")

BUILD = re.compile(r'(?:\bcargo\b"?|\bcargo\}"|"\$\{?IPTV_REAL_CARGO[^"]*")\s+(?:"\+\$\w+"\s+)?'
                   r'(build|rustc|install)\b|\$\{?(?:nsh|NSH)\}?"?\s+package\b|\bcargo\s+@(\w+)')
# A command quoted in a message, not run.
MESSAGE = re.compile(r'^\s*(?:echo|Write-Host|Write-Output|record_missing|printf)\b|"Run: ')
SCRIPT = re.compile(r'((?:tools|hosts)/[\w./-]+\.(?:sh|ps1))')
CALLED_WORKFLOW = re.compile(r'uses:\s*\./(\.github/workflows/[\w.-]+\.ya?ml)')
ACTION = re.compile(r'uses:\s*\./(\.github/actions/[\w-]+)')


@dataclass
class Command:
    """A build command the release recipe runs."""
    where: str
    text: str
    packages: list = field(default_factory=list)
    feature_flags: list = field(default_factory=list)
    targets: list = field(default_factory=list)
    unreadable: bool = False


def release_files(root=ROOT):
    """The workflows, actions and scripts the release recipe runs, in order
    found, and the workflows release.yml calls."""
    found, todo, called = [], [RELEASE_WORKFLOW], set()
    while todo:
        name = todo.pop(0)
        if name in found or not (root / name).is_file():
            continue
        found.append(name)
        text = (root / name).read_text(encoding="utf-8")
        for workflow in CALLED_WORKFLOW.findall(text):
            called.add(workflow)
            if workflow not in TEST_GATES:
                todo.append(workflow)
        todo += [f"{action}/action.yml" for action in ACTION.findall(text)]
        todo += SCRIPT.findall(text)
    return found, called


def _array(text, name):
    """The string literals a PowerShell `$name = @(..)` / `$name += ..` holds."""
    values = []
    for line in text.splitlines():
        assigned = re.search(rf"\${name}\s*\+?=\s*(.*)", line)
        if assigned:
            values += re.findall(r"'([^']*)'", assigned[1])
    return values


def _tokens(segment):
    segment = re.split(r"\s(?:&&|\|\||;|\|)\s|\)\s*$|\s\d?>&-", segment)[0]
    try:
        return shlex.split(segment)
    except ValueError:
        return segment.split()


def parse(where, line, text=""):
    """The command in `line` (of a file whose whole text is `text`), or None."""
    if MESSAGE.search(line):
        return None
    found = BUILD.search(line)
    if not found:
        return None
    command = Command(where, line.strip())
    if found[2]:  # PowerShell `cargo @args`
        tokens = _array(text, found[2])
        command.unreadable = not tokens
    else:
        tokens = _tokens(line[found.start():])
    nsh = found[0].endswith("package") and not found[1]
    if nsh:
        command.packages.append("iptv-app")
    elif found[1] and found[1].lower() == "install":
        command.packages.append(tokens[2] if len(tokens) > 2 else "?")
    manifest = None
    for at, token in enumerate(tokens):
        value = tokens[at + 1] if at + 1 < len(tokens) else ""
        if token in ("-p", "--package"):
            command.packages.append(value)
        elif token.startswith("--package="):
            command.packages.append(token.split("=", 1)[1])
        elif token == "--manifest-path":
            manifest = value
        elif token == "--target":
            command.targets.append(value)
        elif token in ("--features", "-F"):
            command.feature_flags.append(f"{token} {value}")
        elif token.startswith(("--features=", "-F=")) or token in FEATURE_FLAGS[2:]:
            command.feature_flags.append(token)
        elif "[@]" in token or token.startswith("@"):
            command.unreadable = True
    if manifest and not command.packages:
        command.packages.append(manifest)
    if nsh:
        command.targets = [f"nsh:{target}" for target in command.targets]
    return command


def build_commands(root=ROOT):
    commands = []
    for name in release_files(root)[0]:
        text = (root / name).read_text(encoding="utf-8")
        joined = re.sub(r"\\\n\s*", " ", text)
        for number, line in enumerate(joined.splitlines(), 1):
            if line.lstrip().startswith("#"):
                continue
            command = parse(f"{name}:{number}", line, joined)
            if command:
                commands.append(command)
    return commands


def drift(commands):
    """What in the release recipe this file does not cover, as messages."""
    problems = []
    for command in commands:
        where = f"{command.where}: `{command.text}`"
        for flag in command.feature_flags:
            if any(re.search(rf"\b{re.escape(name)}\b", flag) for name in FORBIDDEN_FEATURES):
                problems.append(f"{where} turns on a test-only feature ({flag})")
        if not command.packages:
            problems.append(f"{where} builds no package this file can name")
        for package in command.packages:
            if package in TOOLS:
                continue
            if package not in SHIPPED:
                problems.append(f"{where} builds {package}, which is neither in SHIPPED nor in TOOLS")
                continue
            if command.feature_flags:
                problems.append(f"{where} builds shipped {package} with {' '.join(command.feature_flags)}; "
                                "the query below would not use them")
            if command.unreadable:
                problems.append(f"{where} builds shipped {package} with arguments this file cannot read")
            for target in command.targets:
                if target.startswith("nsh:"):
                    platform = target[4:]
                    if platform not in NSH_PLATFORMS:
                        problems.append(f"{where} packages for platform {platform}, which NSH_PLATFORMS "
                                        "does not map to Rust targets")
                elif "$" not in target and target not in SHIPPED[package]:
                    problems.append(f"{where} builds {package} for {target}, which SHIPPED does not list")
    return problems


def app_features(root=ROOT):
    """The features `nsh package` builds the app with (nsh.json)."""
    return json.loads((root / "crates/iptv-app/nsh.json").read_text(encoding="utf-8"))["features"]


def builds(root=ROOT):
    """(name, cargo tree arguments) for every shipped build."""
    features = app_features(root)
    feature_args = {"iptv-app": ["--features", ",".join(features)] if features else []}
    found = [(f"{package} on {target}",
              ["-p", package, "--target", target, *feature_args.get(package, [])])
             for package, targets in SHIPPED.items() for target in targets]
    return [*found, *EXTRA_QUERIES]


# A test build: the positive control.
CONTROL = ("iptv-app with test-support", ["-p", "iptv-app", "--target", SHIPPED["iptv-app"][0],
                                          "--features", "iptv-app/test-support"])

FEATURE_NODE = re.compile(r'^(\S+) feature "([^"]+)"')


def enabled(tree):
    """{package: set of features} from `cargo tree -e normal,features
    --prefix none -f '{p}|{f}'` output."""
    packages = {}
    for line in tree.splitlines():
        line = line.strip().removesuffix("(*)").strip()
        if not line:
            continue
        node = FEATURE_NODE.match(line)
        if node:
            packages.setdefault(node[1], set()).add(node[2])
            continue
        package, _, features = line.partition("|")
        name = package.split(" ", 1)[0]
        packages.setdefault(name, set()).update(
            feature for feature in features.split(",") if feature)
    return packages


def problems(packages):
    """What a shipped build must not have, as sorted messages."""
    found = [f"package {name}" for name in packages if name in FORBIDDEN_PACKAGES]
    found += [f"{name}/{feature}" for name, features in packages.items()
              for feature in features if feature in FORBIDDEN_FEATURES]
    return sorted(found)


def tree(arguments, root=ROOT, runner=subprocess.run):
    result = runner(["cargo", "tree", "--locked", "-e", "normal,features", "--prefix", "none",
                     "-f", "{p}|{f}", *arguments], cwd=root, capture_output=True, text=True)
    if result.returncode != 0:
        raise SystemExit(f"cargo tree {' '.join(arguments)} failed:\n{result.stderr}")
    return result.stdout


def check(root=ROOT, runner=subprocess.run, out=sys.stdout):
    commands = build_commands(root)
    uncovered = drift(commands)
    for problem in uncovered:
        print(f"error: release recipe: {problem}", file=out)
    if uncovered:
        print("Every build a release runs must be known here: add a shipped package or target to "
              "SHIPPED, a build tool to TOOLS with its reason, or drop the test-only flag.", file=out)
        return 1
    print(f"ok: {len(commands)} build commands in the release recipe are covered", file=out)
    name, arguments = CONTROL
    control = enabled(tree(arguments, root, runner))
    if "work-ledger" not in control.get("iptv-import", set()):
        print(f"error: the query found no iptv-import/work-ledger in a test build ({name}); "
              "it cannot see the ledger, so it proves nothing", file=out)
        return 1
    print(f"ok: the query sees iptv-import/work-ledger in a test build ({name})", file=out)
    failed = 0
    for name, arguments in builds(root):
        found = problems(enabled(tree(arguments, root, runner)))
        if found:
            failed = 1
            print(f"error: {name} turns on test-only features: {', '.join(found)}", file=out)
        else:
            print(f"ok: {name}", file=out)
    if failed:
        print("A shipped build must never enable the work ledger or test support; find the "
              "normal dependency that turns it on with `cargo tree -e features -i <crate>`.",
              file=out)
    return failed


if __name__ == "__main__":
    sys.exit(check())
