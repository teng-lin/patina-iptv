#!/usr/bin/env python3
"""Check iOS Settings TSX prerequisites against the locked iptv-app feature graph."""

import argparse
from pathlib import Path
import subprocess
import sys


ROOT = Path(__file__).resolve().parents[2]
NSH = (ROOT.parent / "nsh-patina").resolve()
TARGETS = ("aarch64-apple-ios-sim", "aarch64-apple-ios")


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
        "--target", target, "--package", "iptv-app", "--edges", "normal",
        "--prefix", "none", "--format", "{p}|{f}",
    ]
    if selection:
        command.extend(["--features", selection])
    resolved = {}
    for row in output(command, ROOT).splitlines():
        identity, _, features = row.removesuffix(" (*)").partition("|")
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
    return resolved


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
        "--features", default="", help="Cargo feature selection. Default uses the app defaults."
    )
    args = parser.parse_args()
    try:
        revision = pinned_revision()
        features = resolved_features(args.target, args.features)
    except subprocess.CalledProcessError as error:
        print(f"Could not check the iOS graph. {error.stderr.strip()}", file=sys.stderr)
        return 2
    except (OSError, ValueError, subprocess.TimeoutExpired) as error:
        print(f"Could not check the iOS graph. {error}", file=sys.stderr)
        return 2

    required = (("iptv-app", "mixed-ui"), ("nsh-platform-ios", "js"), ("nsh-engine", "js-core"))
    problems = [
        f"missing {name}/{feature}" for name, feature in required if feature not in features[name]
    ]
    if "test-support" in features["iptv-app"]:
        problems.append("iptv-app/test-support replaces the Keychain broker")
    if problems:
        print(f"{args.target}: " + ", ".join(problems), file=sys.stderr)
        return 1

    print(f"{args.target}: feature preflight passed at NSH {revision}")
    print("Resolved iptv-app/mixed-ui, nsh-platform-ios/js and nsh-engine/js-core.")
    print("Startup, packaging and runtime behavior still need verification.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
