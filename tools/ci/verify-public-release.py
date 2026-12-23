#!/usr/bin/env python3
"""Verify the published bytes and their candidate-bound provenance without building."""
import argparse
import importlib.util
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile

import update_manifest

SPEC = importlib.util.spec_from_file_location("publish_release", Path(__file__).with_name("publish-release.py"))
release = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(release)


# The release build and this verifier use the same numeric version-code policy.
VERSION_SPEC = importlib.util.spec_from_file_location("release_version", Path(__file__).with_name("version.py"))
versioning = importlib.util.module_from_spec(VERSION_SPEC)
VERSION_SPEC.loader.exec_module(versioning)

APPCAST_SPEC = importlib.util.spec_from_file_location("sparkle_appcast", Path(__file__).with_name("sparkle-appcast.py"))
appcast = importlib.util.module_from_spec(APPCAST_SPEC)
APPCAST_SPEC.loader.exec_module(appcast)


def release_commit(directory, repository, tag, publisher, ref):
    if ref == f"refs/tags/{tag}":
        return publisher
    # A manual promotion attests with the current master workflow. Its verified
    # manifest names the older tagged commit that supplied the package bytes.
    manifest = json.loads((directory / "candidate-manifest.json").read_text())
    if (ref != "refs/heads/master" or manifest.get("repository") != repository
            or manifest.get("tag") != tag or manifest.get("publisher") != {"sha": publisher, "ref": ref}
            or not re.fullmatch(r"[0-9a-f]{40}", manifest.get("sha", ""))):
        raise ValueError("release identity does not match the verified promotion manifest")
    return manifest["sha"]


def package_record(directory, repository, tag, commit, signing_directory):
    """Describe only supported viewer downloads from a verified public release."""
    version = tag.removeprefix("v")
    if tag != f"v{version}":
        raise ValueError("expected a versioned release tag")
    versioning.android_version_code(version)
    packages = update_manifest.packages(
        directory, repository, tag, lambda platform: release.platform_signed(signing_directory, platform))
    return {"schema": 1, "source": "github-release", "version": version, "tag": tag, "commit": commit,
            "notes": f"https://github.com/{repository}/releases/tag/{tag}", "packages": packages}


def check_manifest(directory, repository, tag, commit, signing_directory, keys):
    """With a committed key, the public update.json must be signed by it and
    describe exactly the public packages; without one, there is none."""
    files = [directory / name for name in (update_manifest.MANIFEST, update_manifest.SIGNATURE)]
    if not keys:
        if any(path.exists() for path in files):
            raise ValueError("update.json was published, but no update manifest key is committed")
        return None
    if not all(path.is_file() for path in files):
        raise ValueError("the release lacks update.json or its signature")
    data = files[0].read_bytes()
    value = update_manifest.check_signed(data, files[1].read_text(), keys)
    expected = {**package_record(directory, repository, tag, commit, signing_directory),
                "purpose": update_manifest.PURPOSE, "released": value["released"], "summary": value["summary"]}
    if value != expected:
        raise ValueError("the public update.json does not describe the public packages")
    return value


def verify(directory, repository, commit, ref, runner=subprocess.run):
    release.verify_checksums(directory)
    release.provenance.verify(directory, repository, commit, ref, runner)


def check_retained(directory, expected):
    def inventory(source):
        return {path.name: release.digest(path) for path in [*release.assets(source), *release.signatures(source)]}

    if inventory(directory) != inventory(expected):
        raise ValueError("published assets do not match the retained release inputs")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("tag")
    parser.add_argument("commit")
    parser.add_argument("ref")
    parser.add_argument("--update-record", type=Path)
    parser.add_argument("--signing-directory", type=Path)
    parser.add_argument("--expected-directory", type=Path)
    args = parser.parse_args()
    if bool(args.update_record) != bool(args.signing_directory):
        parser.error("--update-record and --signing-directory must be used together")
    repository = os.environ["GH_REPO"]
    if args.expected_directory and (not args.update_record or release.release_state(args.tag) != "public"):
        raise ValueError("recovery verification requires a public release and signing records")
    with tempfile.TemporaryDirectory(prefix="patina-public-assets-") as temporary:
        directory = Path(temporary)
        subprocess.run(["gh", "release", "download", args.tag, "--repo", repository,
                        "--dir", str(directory)], check=True)
        if args.expected_directory:
            check_retained(directory, args.expected_directory)
        verify(directory, repository, args.commit, args.ref)
        if args.update_record:
            # Only for the release just published: those up to v0.2.2 lack the file.
            release.check_permanent_apk(directory)
            commit = release_commit(directory, repository, args.tag, args.commit, args.ref)
            record = package_record(directory, repository, args.tag, commit, args.signing_directory)
            value = check_manifest(directory, repository, args.tag, commit, args.signing_directory,
                                   update_manifest.read_keys())
            appcast.check_public(directory, value, appcast.committed_key())
            args.update_record.write_text(json.dumps(record, indent=2) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
