"""Validate tag/version agreement and stamp generated package metadata."""
import json
import os
import re
from pathlib import Path
import tomllib

VERSION_RE = re.compile(
    r"(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(?:-alpha\.1|-beta\.([1-9][0-9]*))?"
)


def parse_version(version):
    match = VERSION_RE.fullmatch(version or "")
    if not match:
        raise ValueError("Android distribution requires MAJOR.MINOR.PATCH[-alpha.1|-beta.N]")
    major, minor, patch = int(match[1]), int(match[2]), int(match[3])
    # Alpha 1 uses the single free stage before beta 1. Never reuse a published code.
    beta = 0 if version.endswith("-alpha.1") else int(match[4]) if match[4] is not None else None
    return major, minor, patch, beta


def android_version_code(version):
    # Reserve a higher range than the historical 1_000_000 scheme and allocate
    # 1..=98 for -beta.N below 99 (stable), so 0.3.0-beta.1 < 0.3.0-beta.2 < 0.3.0.
    major, minor, patch, beta = parse_version(version)
    stage = 99 if beta is None else beta
    code = 10_000_000 + major * 10_000_000 + minor * 100_000 + patch * 100 + stage
    if minor > 99 or patch > 999 or (beta is not None and beta > 98) or code > 2_100_000_000:
        raise ValueError("workspace version exceeds Android version-code allocation")
    return code


def sparkle_version(version):
    # Sparkle's SUStandardVersionComparator ignores everything after '-', so
    # encode beta.N (1..=98) below 99 (stable) in a 4th numeric component.
    android_version_code(version)
    major, minor, patch, beta = parse_version(version)
    stage = 99 if beta is None else beta
    return f"{major}.{minor}.{patch}.{stage}"


def tizen_widget_version(version):
    # Tizen config.xml requires a numeric x.y.z version (0..=255.0..=255.0..=65535).
    # Encoding patch * 100 + stage keeps beta.1..=98 strictly below stable (99)
    # and above legacy 0.2.2 (2 < 301).
    android_version_code(version)
    major, minor, patch, beta = parse_version(version)
    stage = 99 if beta is None else beta
    z = patch * 100 + stage
    if major > 255 or minor > 255 or z > 65535:
        raise ValueError("workspace version exceeds Tizen widget version allocation")
    return f"{major}.{minor}.{z}"


def main():
    version = tomllib.loads(Path("Cargo.toml").read_text())["workspace"]["package"]["version"]
    ref = os.environ["GITHUB_REF"]
    if ref.startswith("refs/tags/") and ref != f"refs/tags/v{version}":
        raise SystemExit("Release tag must equal v + workspace package version")
    code = android_version_code(version)
    path = Path("crates/iptv-app/nsh.json")
    config = json.loads(path.read_text())
    config["version"] = version
    path.write_text(json.dumps(config, indent=2) + "\n")
    with open(os.environ["GITHUB_ENV"], "a") as env:
        env.write(f"VERSION={version}\nIPTV_ANDROID_VERSION_CODE={code}\n")


if __name__ == "__main__":
    main()
