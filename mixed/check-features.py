#!/usr/bin/env python3
"""Check the desktop TSX feature tiers using locked, offline normal Cargo edges.

The shipped-feature auditor already checks release recipes and parses Cargo's
feature graph. This local guard reuses it for the opt-in desktop variants,
including the mixed-pilot test-support positive control. No build is run.
"""
import argparse
from functools import partial
import importlib.util
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location("shipped_features", ROOT / "tools/ci/shipped-features.py")
shipped = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(shipped)

TARGETS = {
    "x86_64-unknown-linux-gnu": "nsh-platform-linux",
    "aarch64-apple-darwin": "nsh-platform-macos",
    "x86_64-apple-darwin": "nsh-platform-macos",
    "x86_64-pc-windows-msvc": "nsh-platform-windows",
}
APP_FEATURES = {
    "default": set(),
    "mixed-ui": {"mixed-ui"},
    "mixed-screens": {"mixed-ui", "mixed-screens"},
    "mixed-pilot": {"mixed-ui", "mixed-screens", "mixed-pilot", "test-support", "work-ledger"},
}
GUARDED_APP_FEATURES = set().union(*APP_FEATURES.values())

# The fixture flags intentionally activated by iptv-app/test-support and its
# normal dependencies. New fixture flags must not appear even in mixed-pilot
# without an explicit change to this contract.
PILOT_FIXTURES = {
    "iptv-app/test-support",
    "iptv-app/work-ledger",
    "iptv-cast/test-support",
    "iptv-net/test-support",
    "iptv-net/work-ledger",
    "iptv-player-mpv/test-support",
    "iptv-runtime/test-support",
    "iptv-runtime/work-ledger",
    "iptv-store-sqlite/test-support",
    *(f"{package}/{feature}" for package, feature in shipped.CONTROL_REQUIRES),
}
# Headless/dev agents belong to tooling and dev edges, even in a pilot build.
NSH_TEST_PACKAGES = {"nsh-testing", "nsh-dev"}


def graph_problems(packages, target, tier):
    platform = TARGETS[target]
    problems = []
    for package in ("iptv-app", "iptv-runtime", "iptv-import", "nsh-core", platform):
        if package not in packages:
            problems.append(f"missing normal dependency graph node {package}")

    actual_app = packages.get("iptv-app", set()) & GUARDED_APP_FEATURES
    expected_app = APP_FEATURES[tier]
    for feature in sorted(expected_app - actual_app):
        problems.append(f"missing iptv-app/{feature}")
    for feature in sorted(actual_app - expected_app):
        problems.append(f"unexpected iptv-app/{feature}")

    expected_fixtures = PILOT_FIXTURES if tier == "mixed-pilot" else set()
    actual_fixtures = set(shipped.problems(packages))
    for fixture in sorted(actual_fixtures - expected_fixtures):
        problems.append(f"unexpected fixture {fixture}")
    for fixture in sorted(expected_fixtures - actual_fixtures):
        problems.append(f"missing pilot control {fixture}")
    for package in sorted(NSH_TEST_PACKAGES & packages.keys()):
        problems.append(f"unexpected fixture package {package}")

    expect_js = tier != "default"
    for package, feature, expected in (
        (platform, "js", expect_js),
        ("nsh-engine", "js-core", expect_js),
        ("nsh-core", "declarations", tier == "mixed-pilot"),
    ):
        enabled = feature in packages.get(package, set())
        if enabled != expected:
            state = "missing" if expected else "unexpected"
            problems.append(f"{state} {package}/{feature}")
    if ("nsh-js" in packages) != expect_js:
        state = "missing" if expect_js else "unexpected"
        problems.append(f"{state} normal package nsh-js")
    for other in sorted((set(TARGETS.values()) - {platform}) & packages.keys()):
        problems.append(f"unexpected desktop backend {other}")
    return problems


def check(targets=tuple(TARGETS), *, tiers=tuple(APP_FEATURES), offline=True, runner=partial(subprocess.run, timeout=60), out=sys.stdout):
    failed = False
    for target in targets:
        for tier in tiers:
            arguments = ["-p", "iptv-app", "--target", target]
            if offline:
                arguments.insert(0, "--offline")
            if tier != "default":
                arguments.extend(["--features", tier])
            try:
                packages = shipped.enabled(shipped.tree(arguments, root=ROOT, runner=runner))
            except (SystemExit, OSError, subprocess.TimeoutExpired) as error:
                print(f"error: {target} {tier}: {error}", file=out)
                failed = True
                continue
            problems = graph_problems(packages, target, tier)
            if problems:
                failed = True
                for problem in problems:
                    print(f"error: {target} {tier}: {problem}", file=out)
            else:
                flags = ", ".join(sorted(packages["iptv-app"])) or "none"
                fixtures = len(shipped.problems(packages))
                print(f"ok: {target} {tier} (app features: {flags}, fixture flags: {fixtures})", file=out)
    return int(failed)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--target", action="append", choices=tuple(TARGETS),
        help="Check this desktop target (repeatable, defaults to all four desktop targets).",
    )
    parser.add_argument("--tier", choices=tuple(APP_FEATURES), action="append")
    parser.add_argument("--online", action="store_true", help="Allow fetching locked dependencies")
    args = parser.parse_args(argv)
    return check(args.target or tuple(TARGETS), tiers=args.tier or tuple(APP_FEATURES), offline=not args.online)


if __name__ == "__main__":
    raise SystemExit(main())
