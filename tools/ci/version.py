"""Validate tag/version agreement and stamp generated package metadata."""
import json
import os
import re
from pathlib import Path
import tomllib

VERSION_RE = re.compile(
    r"(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(?:-(alpha|beta)\.([1-9][0-9]*))?"
)


def parse_version(version):
    """Return the core and a SemVer-orderable stage (alpha, beta, stable)."""
    match = VERSION_RE.fullmatch(version or "")
    if not match:
        raise ValueError("Android distribution requires MAJOR.MINOR.PATCH[-alpha.N|-beta.N]")
    major, minor, patch = int(match[1]), int(match[2]), int(match[3])
    kind = {"alpha": 0, "beta": 1, None: 2}[match[4]]
    return major, minor, patch, kind, int(match[5] or "0")


def release_stage(version):
    major, minor, patch, kind, number = parse_version(version)
    expanded = (major, minor, patch) >= (0, 3, 0)
    if (minor > 99 or patch > 999 or (kind == 0 and number > (99 if expanded else 1))
            or (kind == 1 and number > 98)):
        raise ValueError("workspace version exceeds Android version-code allocation")
    if expanded:
        stage = number - 1 if kind == 0 else 100 + number if kind == 1 else 199
    else:
        stage = 0 if kind == 0 else number if kind == 1 else 99
    return major, minor, patch, expanded, stage


def android_version_code(version):
    # Preserve every code before 0.3.0 and the published 0.3.0-alpha.1.
    # Starting at that version, reserve 200 ordered stages per core version.
    major, minor, patch, expanded, stage = release_stage(version)
    train = major * 100_000 + minor * 1_000 + patch
    code = 10_300_000 + (train - 3_000) * 200 + stage if expanded else 10_000_000 + train * 100 + stage
    if code > 2_100_000_000:
        raise ValueError("workspace version exceeds Android version-code allocation")
    return code


def sparkle_version(version):
    # Sparkle ignores the SemVer suffix, so use the same ordered stage in a
    # fourth numeric component, preserving the previous published values.
    android_version_code(version)
    major, minor, patch, _, stage = release_stage(version)
    return f"{major}.{minor}.{patch}.{stage}"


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
