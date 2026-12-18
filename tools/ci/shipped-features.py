#!/usr/bin/env python3
"""No shipped build turns on a test-only feature.

The work ledger (`iptv_import::work_ledger`) hooks production code, gated on
the `work-ledger` feature, which only test builds enable (through each
crate's `test-support`). This resolves the feature graph of every build the
release workflows ship, with `cargo tree -e normal,features` for its target
and with its own feature flags, and fails if `work-ledger`, a `test-support`
feature or the `iptv-test-headless` harness appears.

Each run also queries a test build (the app with `test-support`) the same
way and requires the ledger there, so a query that went blind fails too.
The parsing is tested by tools/ci/test-shipped-features.py.
"""
import json
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
FORBIDDEN_FEATURES = ("work-ledger", "test-support")
FORBIDDEN_PACKAGES = ("iptv-test-headless",)

# The targets each package ships for (unsigned-candidate.yml, release.yml):
# the app through `nsh package` (tools/ci/package-linux.sh, package-macos.sh,
# prepare-ios.sh, sync-host.sh --release ABIs, build-windows.ps1), the VPN
# engine through `cargo build --release -p iptv-tunnel`, the Tizen core
# through hosts/tizen/build.sh and the Tizen NSH module through
# hosts/tizen-nsh/build.sh.
APP_TARGETS = (
    "x86_64-unknown-linux-gnu",
    "aarch64-apple-darwin",
    "x86_64-apple-darwin",
    "x86_64-pc-windows-msvc",
    "aarch64-apple-ios",
    "aarch64-linux-android",
    "armv7-linux-androideabi",
)
TUNNEL_TARGETS = ("x86_64-unknown-linux-gnu", "aarch64-apple-darwin", "x86_64-pc-windows-msvc")
WASM = "wasm32-unknown-unknown"


def app_features(root=ROOT):
    """The features `nsh package` builds the app with (nsh.json)."""
    return json.loads((root / "crates/iptv-app/nsh.json").read_text(encoding="utf-8"))["features"]


def builds(root=ROOT):
    """(name, cargo tree arguments) for every shipped build."""
    features = app_features(root)
    feature_args = ["--features", ",".join(features)] if features else []
    found = [(f"iptv-app on {target}", ["-p", "iptv-app", "--target", target, *feature_args])
             for target in APP_TARGETS]
    found += [(f"iptv-tunnel on {target}", ["-p", "iptv-tunnel", "--target", target])
              for target in TUNNEL_TARGETS]
    found.append((f"iptv-web on {WASM}", ["-p", "iptv-web", "--target", WASM]))
    found.append((f"hosts/tizen-nsh on {WASM}",
                  ["--manifest-path", "hosts/tizen-nsh/Cargo.toml", "--target", WASM]))
    return found


# A test build: the positive control.
CONTROL = ("iptv-app with test-support", ["-p", "iptv-app", "--target", APP_TARGETS[0],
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
