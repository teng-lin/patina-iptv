#!/usr/bin/env python3
"""Check the iOS TSX feature tiers against the locked iptv-app dependency graph."""

import argparse
from pathlib import Path
import runpy
import subprocess
import sys


ROOT = Path(__file__).resolve().parents[2]
NSH = (ROOT.parent / "nsh-patina").resolve()
TARGETS = ("aarch64-apple-ios-sim", "aarch64-apple-ios")
SHIPPED_FEATURES = runpy.run_path(ROOT / "tools/ci/shipped-features.py")


def output(args, directory):
    result = subprocess.run(
        args, cwd=directory, text=True, capture_output=True, timeout=45, check=True
    )
    return result.stdout.strip()


def pinned_revision():
    expected = (ROOT / "nsh.rev").read_text().strip()
    actual = output(["git", "rev-parse", "HEAD"], NSH)
    if actual != expected:
        raise ValueError(f"NSH checkout is at {actual}, expected {expected}")
    if output(["git", "status", "--porcelain", "--untracked-files=no"], NSH):
        raise ValueError("NSH checkout has tracked changes")
    return actual


def resolved_features(target, selection):
    paths = {
        "iptv-app": ROOT / "crates/iptv-app",
        "nsh-platform-ios": NSH / "crates/nsh-platform-ios",
        "nsh-engine": NSH / "crates/nsh-engine",
    }
    # Normal edges omit the test harness. For example, the dev graph can
    # introduce nsh-engine features that are absent from the app binary.
    command = [
        "cargo", "tree", "--locked", "--offline", "--color", "never",
        "--target", target, "--package", "iptv-app", "--edges", "normal,features",
        "--prefix", "none", "--format", "{p}|{f}",
    ]
    if selection:
        command.extend(["--features", selection])
    resolved = {}
    graph = output(command, ROOT)
    for row in graph.splitlines():
        identity, separator, features = row.removesuffix(" (*)").partition("|")
        if not separator:
            continue  # Feature-edge rows have no package source.
        name, _, _ = identity.partition(" ")
        if name not in paths:
            continue
        # Cargo preserves the spelling of a symlinked sibling checkout.
        _, separator, source = identity.partition(" (")
        if not separator or not source.endswith(")") or Path(source[:-1]).resolve() != paths[name].resolve():
            raise ValueError(f"Cargo did not resolve {name} from {paths[name]}")
        enabled = frozenset(filter(None, features.split(",")))
        if name in resolved and resolved[name] != enabled:
            raise ValueError(f"Cargo resolved conflicting feature sets for {name}")
        resolved[name] = enabled
    if missing := paths.keys() - resolved.keys():
        raise ValueError(f"Cargo did not report {', '.join(sorted(missing))} for {target}")
    return SHIPPED_FEATURES["enabled"](graph)


def app_feature_problems(features, *, screens=False):
    problems = []
    if "mixed-ui" not in features:
        problems.append("missing iptv-app/mixed-ui")
    if screens and "mixed-screens" not in features:
        problems.append("missing iptv-app/mixed-screens")
    if not screens and "mixed-screens" in features:
        problems.append("unexpected iptv-app/mixed-screens")
    if "mixed-pilot" in features:
        problems.append("unexpected iptv-app/mixed-pilot")
    return problems


def fixture_problems(packages):
    problems = SHIPPED_FEATURES["problems"](packages)
    problems.extend(f"package {name}" for name in sorted({"nsh-testing", "nsh-dev"} & packages.keys()))
    return problems


def main():
    parser = argparse.ArgumentParser(
        description=__doc__,
        epilog=(
            "Try --features mixed-ui,nsh-platform-ios/js. "
            "A pass checks dependencies only. It does not compile, package or launch iOS."
        ),
    )
    parser.add_argument("--target", choices=TARGETS, default=TARGETS[0])
    parser.add_argument(
        "--features", help="Override the Cargo feature selection for this check."
    )
    parser.add_argument("--screens", action="store_true", help="Check the MobileScreens feature tier.")
    args = parser.parse_args()
    selection = args.features
    if selection is None:
        selection = "mixed-screens,nsh-platform-ios/js" if args.screens else ""
    try:
        revision = pinned_revision()
        features = resolved_features(args.target, selection)
    except subprocess.CalledProcessError as error:
        print(f"Could not check the iOS graph. {error.stderr.strip()}", file=sys.stderr)
        return 2
    except (OSError, ValueError, subprocess.TimeoutExpired) as error:
        print(f"Could not check the iOS graph. {error}", file=sys.stderr)
        return 2

    problems = app_feature_problems(features["iptv-app"], screens=args.screens)
    required = (("nsh-platform-ios", "js"), ("nsh-engine", "js-core"))
    problems.extend(
        f"missing {name}/{feature}" for name, feature in required if feature not in features[name]
    )
    for fixture in fixture_problems(features):
        if fixture == "iptv-app/test-support":
            problems.append("iptv-app/test-support replaces the Keychain broker")
        else:
            problems.append(f"unexpected fixture {fixture}")
    if problems:
        print(f"{args.target}: " + ", ".join(problems), file=sys.stderr)
        return 1

    print(f"{args.target}: feature preflight passed at NSH {revision}")
    print("Resolved iptv-app/mixed-ui, nsh-platform-ios/js and nsh-engine/js-core.")
    if args.screens:
        print("Resolved iptv-app/mixed-screens for MobileScreens.")
    print("Startup, packaging and runtime behavior still need verification.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
