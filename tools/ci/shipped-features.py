#!/usr/bin/env python3
"""No release build turns on a test-only feature.

Two test-only features change production code, and only test builds enable
them (through each crate's `test-support`): the work ledger
(`iptv_import::work_ledger`, feature `work-ledger`) hooks it, and
`iptv-runtime`'s `test-pin-cost` hashes parental PINs at 1,000 PBKDF2 rounds
instead of the shipped 210,000. This check has two parts.

1. The release recipe. It reads `.github/workflows/release.yml`, the
   workflows it calls (except the validation gate, `TEST_GATES`), their
   composite actions, and the shell and PowerShell scripts those run, one
   script leading to the next. In them it finds every cargo `build`, `b`,
   `rustc`, `install`, `run` and `r` command and every `nsh package`. Cargo
   is `cargo` or any `$...CARGO...` variable, with or without a `+toolchain`
   and flags before the subcommand. It fails when:
   - it builds a package this file does not know (`SHIPPED`, `TOOLS`);
   - a shipped package is built with `--features`, `-F`, `--all-features`
     or `--no-default-features`, or with an argument it cannot read (a
     `$VAR` or array that is not the value of a known option);
   - a shipped package is built for a target, or `nsh package` for a
     platform, that this file does not know;
   - any command names a forbidden feature (`FORBIDDEN_FEATURES`).
   Python helpers are not read; in the release path they build nothing but
   the test plan (the check plan), which has its own tests. Workflows that
   ship artifacts outside the release (`OTHER_ARTIFACTS`) are named with why
   they need no check.
2. The feature graph. For every shipped package and every target the recipe
   builds it for, `cargo tree -e normal,features` with the features the
   recipe uses (nsh.json's for the app) must not show a forbidden feature or
   the `iptv-test-headless` harness. The Tizen modules, which their own
   build scripts make outside the release workflows, are queried as well.

Each run also queries a test build (the app with `test-support`) the same
way and requires both features there (`CONTROL_REQUIRES`), so a query that
went blind to either fails too.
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
FORBIDDEN_FEATURES = ("work-ledger", "test-pin-cost", "test-support")
FORBIDDEN_PACKAGES = ("iptv-test-headless",)

RELEASE_WORKFLOW = ".github/workflows/release.yml"
# Workflows release.yml calls that ship nothing; their builds are tests.
TEST_GATES = {
    ".github/workflows/validation.yml": "the test gate: it runs the test tiers, and the candidate it "
                                       "builds is unsigned-candidate.yml, which release.yml calls too",
}

# Workflows that publish artifacts outside the release, each with why no
# check is needed.
OTHER_ARTIFACTS = {
    ".github/workflows/mpv-runtime.yml": "publishes the prebuilt libmpv runtime; it builds no iptv crate",
    ".github/workflows/nsh-cli-releases.yml": "publishes nsh-cli binaries, the packager; it builds no iptv crate",
}

ANDROID_TARGETS = ("aarch64-linux-android", "armv7-linux-androideabi")
ANDROID_SCREENS_NSH_JSON = "mixed/android/screens/nsh.json"
ANDROID_SCREENS_PACKAGE = "patina-android-mixed-screens"
ANDROID_SCREENS_RUNNER_FEATURES = ("js", "svg")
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
    ANDROID_SCREENS_PACKAGE: ANDROID_TARGETS,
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
    "xtask": "NSH's build tool (.github/actions/android, run in the NSH checkout); it builds NSH's Android "
             "runtime, which holds no iptv crate",
}
WASM = "wasm32-unknown-unknown"
# Shipped outside the release workflows, by their own build scripts.
EXTRA_QUERIES = (
    *((f"iptv-app Screens on {target}", ["-p", "iptv-app", "--target", target, "--features", "mixed-screens"])
      for target in ("x86_64-unknown-linux-gnu", "aarch64-apple-darwin", "x86_64-pc-windows-msvc")),
    ("iptv-app device Screens on aarch64-apple-ios",
     ["-p", "iptv-app", "--target", "aarch64-apple-ios", "--features", "mixed-screens,nsh-platform-ios/js"]),
    (f"iptv-web on {WASM} (hosts/tizen/build.sh)", ["-p", "iptv-web", "--target", WASM]),
    (f"hosts/tizen-nsh on {WASM} (hosts/tizen-nsh/build.sh)",
     ["--manifest-path", "hosts/tizen-nsh/Cargo.toml", "--target", WASM]),
)
FEATURE_FLAGS = ("--features", "-F", "--all-features", "--no-default-features")

# Where a cargo command may start: `cargo`, or a variable naming cargo.
CARGO = re.compile(r'"?(?<![\w/-])(?:cargo\b|\$\{?[A-Za-z_]*(?i:cargo)\w*(?::-[^}"\s]*)?\}?)(?![\w.-])')
NSH = re.compile(r'"?\$\{?(?:nsh|NSH)\}?"?\s+package\b')
BUILD_SUBCOMMANDS = {"build": "build", "b": "build", "rustc": "rustc", "install": "install",
                     "run": "run", "r": "run"}
# Cargo options before the subcommand that take a value.
GLOBAL_VALUE_OPTIONS = ("--config", "-Z", "-C", "--color")
# Options whose value may be a variable: it is read (target) or does not
# change what is built (paths, versions, ABIs, icons).
VALUE_OPTIONS = ("-p", "--package", "--manifest-path", "--target", "--features", "-F", "--version", "--root",
                 "--bin", "--example", "-o", "--out-dir", "--target-dir", "--artifact-dir", "--abi", "--icon",
                 "--profile", "-j", "--jobs", "--config", "--color", "--git", "--branch", "--tag", "--rev",
                 "--path", "--registry", "--index", *GLOBAL_VALUE_OPTIONS)
# A command quoted in a message, not run.
# It is read per command of a chain: `echo hi && cargo build --all-features` builds.
MESSAGE = re.compile(r'^\s*(?:echo|Write-Host|Write-Output|record_missing|printf)\b')
MESSAGE_ANYWHERE = re.compile(r'"Run: ')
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


def _crawl(root=ROOT):
    """(files found in order, workflows release.yml calls, local actions with no metadata file)."""
    found, todo, called, missing = [], [RELEASE_WORKFLOW], set(), []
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
        for action in ACTION.findall(text):
            # GitHub reads action.yml or action.yaml.
            metadata = [f"{action}/{file}" for file in ("action.yml", "action.yaml") if (root / action / file).is_file()]
            if not metadata and action not in missing:
                missing.append(action)
            todo += metadata[:1]
        todo += SCRIPT.findall(text)
    return found, called, missing


def release_files(root=ROOT):
    """The workflows, actions and scripts the release recipe runs, in order
    found, and the workflows release.yml calls."""
    return _crawl(root)[:2]


def _array(text, name):
    """The string literals a PowerShell `$name = @(..)` / `$name += ..` holds, or None when an
    assignment holds anything else (a double-quoted string, a variable): it cannot be read whole."""
    values = []
    for line in text.splitlines():
        # PowerShell variable names are case-insensitive: `$BuildArgs` is `$buildArgs`.
        assigned = re.search(rf"\${name}\s*\+?=\s*(.*)", line, re.IGNORECASE)
        if assigned:
            if re.sub(r"'[^']*'", "", assigned[1]).strip(" \t@(),{};"):
                return None
            values += re.findall(r"'([^']*)'", assigned[1])
    return values


# Shell words that start a new command inside a chain (`if a; then b; fi`).
CHAIN_WORDS = ("then", "do", "else", "elif")


def split_chain(line):
    """The commands a line chains: `;`, `&&`, `||`, `|`, a background `&` and the words of
    `if`/`for`/`while` (`then`, `do`, `else`, `elif`) split it, with or without spaces around
    them (`a --all-features; fi`). A separator inside quotes or after a backslash does not, and
    neither does the `&` of a redirection (`2>&1`, `&>`). The pieces keep their original text."""
    pieces, start, quote, at = [], 0, None, 0
    while at < len(line):
        char = line[at]
        cut = 0  # the length of the separator that ends a piece at `at`
        if quote:
            if char == "\\" and quote == '"':
                at += 1
            elif char == quote:
                quote = None
        elif char == "\\":
            at += 1
        elif char in "'\"":
            quote = char
        elif char in ";|&":
            both = line[at:at + 2]
            if both in ("&&", "||"):
                cut = 2
            elif char == "&" and (line[at - 1:at] in (">", "<") or line[at + 1:at + 2] == ">"):
                cut = 0  # `2>&1`, `&>file`
            else:
                cut = 1
        elif char.isalpha() and (at == 0 or line[at - 1].isspace()):
            word = re.match(r"[A-Za-z]+", line[at:])[0]
            if word in CHAIN_WORDS and (at + len(word) == len(line) or line[at + len(word)].isspace()):
                pieces.append(line[start:at])
                start = at + len(word)
                at = start - 1
        at += cut or 1
        if cut:
            pieces.append(line[start:at - cut])
            start = at
    pieces.append(line[start:])
    return [piece for piece in pieces if piece.strip()]


def _tokens(segment):
    segment = re.split(r"\)\s*$|\s\d?>&-", segment)[0]
    try:
        return shlex.split(segment)
    except ValueError:
        return segment.split()


def _cargo_tokens(tokens):
    """(subcommand, the arguments after it) for cargo `tokens` (the first is
    cargo itself), or None if it runs no build subcommand."""
    at = 1
    if at < len(tokens) and tokens[at].startswith("+"):
        at += 1
    while at < len(tokens) and tokens[at].startswith("-"):
        at += 2 if tokens[at] in GLOBAL_VALUE_OPTIONS else 1
    if at < len(tokens) and tokens[at] in BUILD_SUBCOMMANDS:
        return BUILD_SUBCOMMANDS[tokens[at]], tokens[at + 1:]
    return None


def _command(where, line, text):
    """(Command, its arguments) for the first build command in `line`."""
    for found in CARGO.finditer(line):
        tokens = _tokens(line[found.start():])
        array = re.fullmatch(r"@(\w+)", tokens[1]) if len(tokens) > 1 else None
        if array:  # PowerShell `cargo @args`
            tokens = [tokens[0], *(_array(text, array[1]) or [])]
            if len(tokens) == 1:
                command = Command(where, line.strip(), unreadable=True)
                return command, None, []
        parsed = _cargo_tokens(tokens)
        if parsed:
            return Command(where, line.strip()), parsed[0], parsed[1]
    found = NSH.search(line)
    if found:
        return Command(where, line.strip(), packages=["iptv-app"]), "nsh", _tokens(line[found.end():])
    return None, None, []


# Options cargo also takes attached: `-Fx`, `-px`, `--target=x`.
ATTACHED = re.compile(r"(?P<option>--(?:package|manifest-path|target|features)=|-[Fp]=|-[Fp](?=[^=\s]))(?P<value>.*)")


def parse(where, line, text=""):
    """The build commands in `line` (of a file whose whole text is `text`) as one Command, or None.

    A line that chains commands (`&&`, `||`, `;`, `|`) has each one read; their packages,
    flags and targets are put together so `drift` sees every one.
    """
    if MESSAGE_ANYWHERE.search(line):
        return None
    found = [command for segment in split_chain(line)
             if not MESSAGE.search(segment) and (command := _parse_one(where, segment, text))]
    if len(found) <= 1:
        return found[0] if found else None
    merged = Command(where, line.strip())
    for command in found:
        merged.packages += command.packages
        merged.feature_flags += command.feature_flags
        merged.targets += command.targets
        merged.unreadable = merged.unreadable or command.unreadable
    return merged


def _parse_one(where, line, text):
    command, subcommand, arguments = _command(where, line, text)
    if command is None or subcommand is None:
        return command
    if subcommand == "run" and "--" in arguments:
        arguments = arguments[:arguments.index("--")]
    split = []
    for token in arguments:
        attached = ATTACHED.fullmatch(token)
        split += [attached["option"].rstrip("="), attached["value"]] if attached else [token]
    arguments = split
    manifest, at = None, 0
    while at < len(arguments):
        token = arguments[at]
        value = arguments[at + 1] if at + 1 < len(arguments) else ""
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
        elif "$" in token or token.startswith("@"):
            command.unreadable = True
        elif subcommand == "install" and not token.startswith("-"):
            command.packages.append(token)
        if token in VALUE_OPTIONS:
            at += 1
        at += 1
    if subcommand == "install" and not command.packages:
        # `cargo install "$TOOL_NAME" …`: the crate is the first argument.
        first = next((token for token in arguments if not token.startswith("-")), "?")
        command.packages.append(first)
    if manifest and not command.packages:
        command.packages.append(manifest)
    if subcommand == "nsh":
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
    """The features `nsh package` builds the Rust app with (crates/iptv-app/nsh.json)."""
    return json.loads((root / "crates/iptv-app/nsh.json").read_text(encoding="utf-8"))["features"]


def android_screens_bridge(root=ROOT):
    """(manifest path relative to `root`, features) for Android mixed-screens from its nsh.json."""
    nsh_path = root / ANDROID_SCREENS_NSH_JSON
    data = json.loads(nsh_path.read_text(encoding="utf-8"))
    rust_dir = data.get("rust")
    if not isinstance(rust_dir, str) or not rust_dir:
        raise SystemExit(f"{ANDROID_SCREENS_NSH_JSON} is missing a non-empty 'rust' bridge path")
    manifest = (nsh_path.parent / rust_dir / "Cargo.toml").resolve().relative_to(root.resolve())
    features = data.get("features", [])
    if not isinstance(features, list) or not all(isinstance(f, str) for f in features):
        raise SystemExit(f"{ANDROID_SCREENS_NSH_JSON} has invalid 'features'")
    return manifest.as_posix(), features


def android_screens_runner_builds(runner_dir):
    """(name, cargo tree arguments) for a generated Android screens NSH runner workspace."""
    runner = Path(runner_dir)
    manifest = runner / "android" / "Cargo.toml"
    if not manifest.is_file():
        raise SystemExit(f"Android screens runner manifest not found: {manifest}")
    features = ",".join(ANDROID_SCREENS_RUNNER_FEATURES)
    return [
        (
            f"{ANDROID_SCREENS_PACKAGE} runner ({manifest}) on {target}",
            ["--manifest-path", str(manifest), "--no-default-features", "--features", features,
             "--target", target],
        )
        for target in ANDROID_TARGETS
    ]


def builds(root=ROOT, android_screens_runner=None):
    """(name, cargo tree arguments) for every shipped build."""
    features = app_features(root)
    screens_manifest, screens_features = android_screens_bridge(root)
    feature_args = {
        "iptv-app": ["--features", ",".join(features)] if features else [],
        ANDROID_SCREENS_PACKAGE: ["--features", ",".join(screens_features)] if screens_features else [],
    }
    found = []
    for package, targets in SHIPPED.items():
        for target in targets:
            if package == ANDROID_SCREENS_PACKAGE:
                args = ["--manifest-path", screens_manifest, "--target", target, *feature_args[package]]
            else:
                args = ["-p", package, "--target", target, *feature_args.get(package, [])]
            found.append((f"{package} on {target}", args))
    if android_screens_runner is not None:
        found.extend(android_screens_runner_builds(android_screens_runner))
    return [*found, *EXTRA_QUERIES]


def controls(root=ROOT):
    """Positive controls: test builds that must expose each forbidden feature."""
    screens_manifest, _ = android_screens_bridge(root)
    return (
        ("iptv-app with test-support",
         ["-p", "iptv-app", "--target", SHIPPED["iptv-app"][0], "--features", "iptv-app/test-support"]),
        (f"{ANDROID_SCREENS_PACKAGE} with test-support",
         ["--manifest-path", screens_manifest, "--target", ANDROID_TARGETS[0],
          "--features", "iptv-app/test-support"]),
    )


# Back-compat alias for callers/tests inspecting the primary control.
CONTROL = ("iptv-app with test-support", ["-p", "iptv-app", "--target", SHIPPED["iptv-app"][0],
                                          "--features", "iptv-app/test-support"])
# What each control must show, so the query can see each forbidden feature.
CONTROL_REQUIRES = (("iptv-import", "work-ledger"), ("iptv-runtime", "test-pin-cost"))
# Features that Android mixed-screens shipped graphs must actually enable.
ANDROID_SCREENS_REQUIRES = (("iptv-app", "mixed-screens"),)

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


def check(root=ROOT, runner=subprocess.run, out=sys.stdout, android_screens_runner=None):
    commands = build_commands(root)
    uncovered = drift(commands)
    uncovered += [f"the release uses ./{action}, which has no action.yml or action.yaml to read"
                  for action in _crawl(root)[2]]
    for problem in uncovered:
        print(f"error: release recipe: {problem}", file=out)
    if uncovered:
        print("Every build a release runs must be known here: add a shipped package or target to "
              "SHIPPED, a build tool to TOOLS with its reason, or drop the test-only flag.", file=out)
        return 1
    print(f"ok: {len(commands)} build commands in the release recipe are covered", file=out)
    for name, arguments in controls(root):
        control = enabled(tree(arguments, root, runner))
        for package, feature in CONTROL_REQUIRES:
            if feature not in control.get(package, set()):
                print(f"error: the query found no {package}/{feature} in a test build ({name}); "
                      "it cannot see that feature, so it proves nothing", file=out)
                return 1
            print(f"ok: the query sees {package}/{feature} in a test build ({name})", file=out)
    failed = 0
    for name, arguments in builds(root, android_screens_runner=android_screens_runner):
        packages = enabled(tree(arguments, root, runner))
        found = problems(packages)
        if name.startswith(ANDROID_SCREENS_PACKAGE):
            missing = [f"{pkg}/{feat}" for pkg, feat in ANDROID_SCREENS_REQUIRES
                       if feat not in packages.get(pkg, set())]
            if missing:
                failed = 1
                print(f"error: {name} is missing expected production features: {', '.join(missing)}",
                      file=out)
                continue
        if found:
            failed = 1
            print(f"error: {name} turns on test-only features: {', '.join(found)}", file=out)
        else:
            print(f"ok: {name}", file=out)
    if failed:
        print("A shipped build must never enable the work ledger, the PIN test cost or test support; find the "
              "normal dependency that turns it on with `cargo tree -e features -i <crate>`.",
              file=out)
    return failed


def main(argv=None):
    args = list(sys.argv[1:] if argv is None else argv)
    android_screens_runner = None
    while args:
        flag = args.pop(0)
        if flag == "--android-screens-runner" and args:
            android_screens_runner = args.pop(0)
        else:
            print(f"usage: {sys.argv[0]} [--android-screens-runner <dir>]", file=sys.stderr)
            return 2
    return check(android_screens_runner=android_screens_runner)


if __name__ == "__main__":
    sys.exit(main())
