#!/usr/bin/env python3
"""Pinned Sparkle bundling, before app signing. No private keys are used.

Sparkle goes into the app once a public EdDSA key is committed in
sparkle-public-key.txt (the owner's step, docs/release.md); until then the
bundle is left alone and the update panel offers the DMG link. The feed is
the appcast.xml asset of the latest GitHub release, signed by the release
workflow (tools/ci/sparkle-appcast.py).

PATINA_SPARKLE_ARCHIVE names an already downloaded upstream archive; without
it the pinned archive is downloaded into target/sparkle. For a local test
build only, PATINA_SPARKLE_PUBLIC_KEY and PATINA_SPARKLE_FEED replace the
committed key and the feed: they must be set together.
"""
import argparse
import base64
import hashlib
import os
from pathlib import Path
import plistlib
import shutil
import subprocess
import tarfile
import tempfile
import urllib.request
from urllib.parse import urlsplit

VERSION = "2.10.1"
SHA256 = "1a856d2a9edb8e628de88121d7be04cf0e2167f8641650b78fca00b14244cf27"
URL = f"https://github.com/sparkle-project/Sparkle/releases/download/{VERSION}/Sparkle-{VERSION}.tar.xz"
FEED = "https://github.com/teng-lin/patina-iptv/releases/latest/download/appcast.xml"
ROOT = Path(__file__).resolve().parents[2]
KEY_FILE = Path(__file__).with_name("sparkle-public-key.txt")
OVERRIDES = ("PATINA_SPARKLE_FEED", "PATINA_SPARKLE_PUBLIC_KEY")


def committed_key(path=KEY_FILE):
    """The one public key line, or None while the owner has committed none."""
    lines = [line.strip() for line in path.read_text(encoding="utf-8").splitlines()
             if line.strip() and not line.strip().startswith("#")]
    if len(lines) > 1:
        raise ValueError(f"{path.name} must hold one public key")
    return lines[0] if lines else None


def public_key(text):
    try:
        decoded = base64.b64decode(text, validate=True)
    except ValueError as error:
        raise ValueError("Sparkle public key must be a base64 Ed25519 public key") from error
    if len(decoded) != 32:
        raise ValueError("Sparkle public key must contain 32 bytes")
    return text


def configuration(environment, key_file=KEY_FILE):
    """(archive or None, feed, key), or None when Sparkle stays out."""
    overrides = [environment.get(name, "") for name in OVERRIDES]
    if any(overrides) and not all(overrides):
        raise ValueError("set PATINA_SPARKLE_FEED and PATINA_SPARKLE_PUBLIC_KEY together")
    feed, key = overrides if all(overrides) else (FEED, committed_key(key_file))
    if key is None:
        return None
    url = urlsplit(feed)
    if (url.scheme != "https" or not url.hostname or url.username is not None
            or url.password is not None or "#" in feed):
        raise ValueError("Sparkle feed must be an HTTPS URL without credentials or fragment")
    archive = environment.get("PATINA_SPARKLE_ARCHIVE")
    return (Path(archive) if archive else None), feed, public_key(key)


def download(destination):
    """The pinned upstream archive, fetched once and checked by configure()."""
    if not destination.exists():
        destination.parent.mkdir(parents=True, exist_ok=True)
        partial = destination.with_suffix(".partial")
        with urllib.request.urlopen(URL, timeout=300) as response, open(partial, "wb") as out:
            shutil.copyfileobj(response, out)
        partial.replace(destination)
    return destination


def configure(app, environment, key_file=KEY_FILE):
    config = configuration(environment, key_file)
    if config is None:
        return False
    archive, feed, key = config
    archive = archive or download(ROOT / "target/sparkle" / f"Sparkle-{VERSION}.tar.xz")
    if hashlib.sha256(archive.read_bytes()).hexdigest() != SHA256:
        raise ValueError("Sparkle archive checksum differs from pinned upstream release")
    path = app / "Contents/Info.plist"
    info = plistlib.loads(path.read_bytes())
    version = info.get("CFBundleShortVersionString")
    if not isinstance(version, str) or not version:
        raise ValueError("the app has no CFBundleShortVersionString")
    # The hash pins the complete upstream archive, including its symlinks.
    # Extract only the framework and license, never upstream sample apps/tools.
    with tempfile.TemporaryDirectory(prefix="patina-sparkle-") as directory:
        root = Path(directory)
        with tarfile.open(archive, "r:xz") as source:
            members = [member for member in source.getmembers()
                       if member.name.removeprefix("./").startswith("Sparkle.framework/")
                       or member.name.removeprefix("./") == "LICENSE"]
            source.extractall(root, members=members, filter="data")
        framework = root / "Sparkle.framework"
        info_framework = plistlib.loads((framework / "Resources/Info.plist").read_bytes())
        if (info_framework.get("CFBundleIdentifier") != "org.sparkle-project.Sparkle"
                or info_framework.get("CFBundleShortVersionString") != VERSION):
            raise ValueError("Sparkle framework identity/version differs from pin")
        # Upstream's own signature, checked before tools/bundle-macos.py
        # re-signs the framework and its helpers with the app's identity.
        subprocess.run(["codesign", "--verify", "--deep", "--strict", str(framework)], check=True)
        destination = app / "Contents/Frameworks/Sparkle.framework"
        if destination.exists():
            raise ValueError("refusing to replace an existing Sparkle framework")
        destination.parent.mkdir(parents=True, exist_ok=True)
        shutil.copytree(framework, destination, symlinks=True)
        notices = app / "Contents/Resources/notices/sparkle"
        notices.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(root / "LICENSE", notices / "LICENSE")
        (notices / "SOURCE.txt").write_text(
            f"Sparkle {VERSION}\nhttps://github.com/sparkle-project/Sparkle/releases/tag/{VERSION}\n"
            f"Archive SHA256: {SHA256}\n", encoding="utf-8")
    # Sparkle compares the appcast's sparkle:version with CFBundleVersion using
    # SUStandardVersionComparator, which ignores everything after '-'. Encode
    # the ordered 4-part build version while keeping SemVer in CFBundleShortVersionString.
    import importlib.util
    spec = importlib.util.spec_from_file_location("release_version", Path(__file__).with_name("version.py"))
    versioning = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(versioning)
    bundle_version = versioning.sparkle_version(version)
    info.update(CFBundleVersion=bundle_version, PatinaSparkleEnabled=True, SUFeedURL=feed, SUPublicEDKey=key,
                SURequireSignedFeed=True, SUVerifyUpdateBeforeExtraction=True,
                SUEnableAutomaticChecks=False, SUAllowsAutomaticUpdates=False,
                SUAutomaticallyUpdate=False, SUEnableJavaScript=False)
    path.write_bytes(plistlib.dumps(info))
    return True


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("app", type=Path)
    args = parser.parse_args()
    try:
        enabled = configure(args.app, os.environ)
    except (ValueError, OSError, subprocess.CalledProcessError, tarfile.TarError) as error:
        parser.exit(1, f"Cannot configure Sparkle: {error}\n")
    print("Sparkle configured: in-app updates from the signed appcast" if enabled
          else "No Sparkle key committed: the update panel offers the DMG link")


if __name__ == "__main__":
    main()
