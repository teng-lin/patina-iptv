#!/usr/bin/env python3
"""Bump workspace and package versions without resolving dependency updates (Python 3.11+)."""
import argparse
import importlib.util
import json
from pathlib import Path
import re
import tomllib


# Import the release contract by path: this script is also loaded directly
# by prepare-release.py and synthetic workspace tests.
VERSION_SPEC = importlib.util.spec_from_file_location("release_version", Path(__file__).parent / "ci/version.py")
versioning = importlib.util.module_from_spec(VERSION_SPEC)
VERSION_SPEC.loader.exec_module(versioning)

parse_version = versioning.parse_version


def bump(root, requested, dry_run=False):
    manifest = root / "Cargo.toml"
    original = manifest.read_text()
    workspace = tomllib.loads(original)["workspace"]
    current = workspace["package"]["version"]
    major, minor, patch, kind, number = parse_version(current)
    is_stable = kind == 2
    if requested == "beta":
        if is_stable:
            version = f"{major}.{minor + 1}.0-beta.1"
        else:
            version = f"{major}.{minor}.{patch}-beta.{number + 1 if kind == 1 else 1}"
    elif requested in ("major", "minor", "patch"):
        numbers = [major, minor, patch]
        index = ("major", "minor", "patch").index(requested)
        if is_stable or index < 2:
            numbers[index] += 1
            numbers[index + 1:] = [0] * (2 - index)
        version = ".".join(map(str, numbers))
    else:
        version = requested
    if parse_version(version) <= parse_version(current):
        raise ValueError(f"New version must be greater than {current}")
    try:
        versioning.android_version_code(version)
    except ValueError as error:
        raise ValueError(f"Version {version} exceeds release version-code allocation") from error

    names = set()
    for member in workspace["members"]:
        package = tomllib.loads((root / member / "Cargo.toml").read_text())["package"]
        if package.get("version") == {"workspace": True}:
            names.add(package["name"])
    changes = {}
    locks = [
        ("Cargo.lock", names, names),
        # Match UNPACKAGED_MEMBERS in check-package-lock.py. The tunnel is
        # a separate native library built from the workspace lock.
        ("tools/ci/package.Cargo.lock", names, names - {"iptv-test-headless", "iptv-tunnel"}),
    ]
    if (root / "tools/ci/android-screens.Cargo.lock").is_file():
        locks.append((
            "tools/ci/android-screens.Cargo.lock",
            names,
            names - {"iptv-test-headless", "iptv-tunnel"},
        ))
    # Each standalone workspace names a subset of Patina crates. Keep its
    # own package version independent while updating those local crates.
    for relative in ("fuzz/Cargo.lock", "experiments/meow-rs/Cargo.lock", "mixed/android/Cargo.lock"):
        if (root / relative).is_file():
            locks.append((relative, names, set()))

    for relative, local_names, required in locks:
        lock = root / relative
        blocks = lock.read_text().split("[[package]]")
        found = set()
        for index, block in enumerate(blocks[1:], 1):
            package = tomllib.loads(block)
            if package["name"] in local_names and "source" not in package:
                if package["version"] != current:
                    raise ValueError(f"{relative} version is out of sync: {package['name']}")
                blocks[index] = block.replace(f'version = "{current}"', f'version = "{version}"', 1)
                found.add(package["name"])
        if not found or not required <= found:
            raise ValueError(f"Workspace packages missing from {relative}; regenerate it first")
        changes[lock] = "[[package]]".join(blocks)
    updated, count = re.subn(
        r'(\[workspace\.package\]\s*\nversion = ")[^"]+(")',
        lambda match: match[1] + version + match[2], original,
    )
    if count != 1:
        raise ValueError("Could not locate workspace.package.version")
    config_path = root / "crates/iptv-app/nsh.json"
    config = json.loads(config_path.read_text())
    config["version"] = version
    changes[manifest] = updated
    changes[config_path] = json.dumps(config, indent=2) + "\n"
    relative = "mixed/android/screens/nsh.json"
    android_screens_config_path = root / relative
    if android_screens_config_path.is_file():
        screens_config = json.loads(android_screens_config_path.read_text())
        if screens_config.get("version") != current:
            raise ValueError(f"{relative} version is out of sync")
        screens_config["version"] = version
        changes[android_screens_config_path] = json.dumps(screens_config, indent=2) + "\n"
    if not dry_run:
        for path, content in changes.items():
            path.write_text(content)
    return current, version


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("version", help="patch, minor, major, beta, or an explicit MAJOR.MINOR.PATCH[-alpha.N|-beta.N]")
    parser.add_argument("--dry-run", action="store_true", help="validate and preview without writing")
    args = parser.parse_args()
    try:
        old, new = bump(Path(__file__).resolve().parents[1], args.version, args.dry_run)
    except (ValueError, OSError, KeyError) as error:
        parser.exit(1, f"error: {error}\n")
    print(f"{'Would bump' if args.dry_run else 'Bumped'} {old} -> {new}")
    print("Review and commit the changes. A release also needs its CHANGELOG.md section: "
          "tools/prepare-release.py lists its pull requests (docs/release.md, Release notes).")


if __name__ == "__main__":
    main()
