#!/usr/bin/env python3
"""Sign and adopt appcast.xml, the Sparkle feed for macOS in-app updates.

The appcast is made entirely from the release's update.json and its DMG, so
it can never describe another version or other bytes than the signed manifest
(tools/ci/sign-update-manifest.py). Two EdDSA signatures, as Sparkle 2.10.1
checks them: `sparkle:edSignature` over the DMG, and the feed's own
`<!-- sparkle-signatures: -->` block over the XML before it (the app sets
SURequireSignedFeed). The key is Sparkle's, never the update manifest key.

  sign MANIFEST DIST OUT [--throwaway]
      `sign-manifest` job, the only one given the key (SPARKLE_ED_KEY, read
      from the environment). Checks the DMG in DIST against MANIFEST, writes
      OUT/appcast.xml and verifies it. A rehearsal passes --throwaway: a fresh
      key is made in memory and its public half is written to
      OUT/rehearsal-sparkle-key.txt.
  adopt DIST MANIFEST_DIR [--rehearsal-key FILE]
      `publish` job: verify the appcast against the committed public key (or
      the rehearsal's) and the DMG and update.json in DIST, then copy it into
      DIST before SHA256SUMS.

Without a committed key (tools/ci/sparkle-public-key.txt) and outside a
rehearsal, both commands do nothing: the app carries no Sparkle then. Nor
do they for a release without a macOS package.
"""
import argparse
import base64
import datetime
import email.utils
import json
import os
from pathlib import Path
import re
import shutil
import sys
from xml.sax.saxutils import escape, quoteattr
import xml.etree.ElementTree as ElementTree

import update_manifest as manifest


def _sparkle_version(version):
    import importlib.util
    spec = importlib.util.spec_from_file_location("release_version", Path(__file__).with_name("version.py"))
    versioning = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(versioning)
    return versioning.sparkle_version(version)

KEY_VARIABLE = "SPARKLE_ED_KEY"
KEY_FILE = Path(__file__).with_name("sparkle-public-key.txt")
REHEARSAL_KEY = "rehearsal-sparkle-key.txt"
APPCAST = "appcast.xml"
SPARKLE = "http://www.andymatuschak.org/xml-namespaces/sparkle"
MARK = b"<!-- sparkle-signatures:"


def committed_key(path=None):
    path = path or KEY_FILE
    lines = [line.strip() for line in path.read_text(encoding="utf-8").splitlines()
             if line.strip() and not line.strip().startswith("#")]
    if len(lines) > 1:
        raise ValueError(f"{path.name} must hold one public key")
    return public_key(lines[0]) if lines else None


def public_key(text):
    data = base64.b64decode(text.strip(), validate=True)
    if len(data) != 32:
        raise ValueError("a Sparkle public key is 32 bytes of base64")
    return data


def secret_seed(text):
    """The base64 private key as `generate_keys -x` exports it: the 32-byte
    seed, or the older 64-byte seed and public key."""
    try:
        data = base64.b64decode(text.strip(), validate=True)
    except ValueError:
        raise ValueError(f"{KEY_VARIABLE} is not base64") from None
    if len(data) == 64 and manifest.ed25519_public(data[:32]) == data[32:]:
        return data[:32]
    if len(data) != 32:
        raise ValueError(f"{KEY_VARIABLE} must be a 32-byte Ed25519 seed")
    return data


def macos_package(value):
    found = [package for package in value["packages"] if package["platform"] == "macos"]
    return found[0] if found else None


def render(value, signature):
    """The appcast for the validated manifest `value`, byte for byte."""
    package = macos_package(value)
    released = datetime.datetime.fromisoformat(value["released"]).replace(tzinfo=datetime.timezone.utc)
    version = value["version"]
    build_version = _sparkle_version(version)
    return "".join([
        '<?xml version="1.0" encoding="utf-8"?>\n',
        f'<rss version="2.0" xmlns:sparkle="{SPARKLE}">\n',
        "  <channel>\n",
        "    <title>Patina</title>\n",
        "    <item>\n",
        f"      <title>Patina {version}</title>\n",
        f"      <pubDate>{email.utils.format_datetime(released)}</pubDate>\n",
        f"      <sparkle:version>{build_version}</sparkle:version>\n",
        f"      <sparkle:shortVersionString>{version}</sparkle:shortVersionString>\n",
        f"      <sparkle:minimumSystemVersion>{package['minimum']['macos']}</sparkle:minimumSystemVersion>\n",
        f"      <link>{escape(value['notes'])}</link>\n",
        f'      <description sparkle:format="plain-text">{escape(value["summary"])}</description>\n',
        f'      <enclosure url={quoteattr(package["url"])} length="{package["length"]}" '
        f'type="application/octet-stream" sparkle:edSignature="{signature}"/>\n',
        "    </item>\n",
        "  </channel>\n",
        "</rss>\n",
    ]).encode()


def sign_feed(body, seed):
    signature = base64.b64encode(manifest.ed25519_sign(seed, body)).decode()
    return body + MARK + f"\nedSignature: {signature}\nlength: {len(body)}\n-->\n".encode()


def check(feed, key, value, dmg):
    """Refuse an appcast that Sparkle would refuse, or that describes other
    bytes or another release than `value` (update.json) and `dmg`."""
    index = feed.rfind(MARK)
    if index < 0:
        raise ValueError("the appcast is not signed")
    body, block = feed[:index], feed[index:].decode()
    match = re.fullmatch(r"<!-- sparkle-signatures:\nedSignature: ([A-Za-z0-9+/=]+)\nlength: ([0-9]+)\n-->\n", block)
    if match is None or int(match[2]) != len(body):
        raise ValueError("unreadable appcast signature block")
    if not manifest.ed25519_verify(key, body, base64.b64decode(match[1])):
        raise ValueError("the appcast signature does not verify")
    item = ElementTree.fromstring(body).find("channel/item/enclosure")
    signature = item.get(f"{{{SPARKLE}}}edSignature", "") if item is not None else ""
    if not manifest.ed25519_verify(key, dmg.read_bytes(), base64.b64decode(signature)):
        raise ValueError("the DMG signature does not verify")
    if body != render(value, signature):
        raise ValueError("the appcast does not describe this release's update.json")


def manifest_value(path):
    return manifest.validate(json.loads(Path(path).read_bytes()))


def matching_dmg(value, directory):
    package = macos_package(value)
    path = Path(directory) / package["url"].rsplit("/", 1)[1]
    if path.stat().st_size != package["length"] or manifest.digest(path) != package["sha256"]:
        raise ValueError(f"{path.name} differs from update.json")
    return path


def check_public(directory, value, key):
    """The published release: with a key and a macOS package, appcast.xml
    must verify against `value` (its checked update.json); otherwise it must
    be absent. `value` is None when the release has no update.json."""
    path = Path(directory) / APPCAST
    if key is None or value is None or macos_package(value) is None:
        if path.exists():
            raise ValueError("appcast.xml was published without a Sparkle key, update.json or macOS package")
        return False
    if not path.is_file():
        raise ValueError("the release lacks appcast.xml")
    check(path.read_bytes(), key, value, matching_dmg(value, directory))
    return True


def sign(arguments):
    value = manifest_value(arguments.manifest)
    if macos_package(value) is None:
        print("No macOS package in this release: no appcast")
        return
    dmg = matching_dmg(value, arguments.dist)
    out = Path(arguments.out)
    if arguments.throwaway:
        seed = os.urandom(32)
        public = manifest.ed25519_public(seed)
        (out / REHEARSAL_KEY).write_text(base64.b64encode(public).decode() + "\n")
    else:
        public = committed_key()
        if public is None:
            print("No Sparkle key committed: no appcast")
            return
        seed = secret_seed(os.environ.get(KEY_VARIABLE, ""))
        if manifest.ed25519_public(seed) != public:
            raise ValueError(f"{KEY_VARIABLE} is not the private half of {KEY_FILE.name}")
    signature = base64.b64encode(manifest.ed25519_sign(seed, dmg.read_bytes())).decode()
    feed = sign_feed(render(value, signature), seed)
    check(feed, public, value, dmg)
    (out / APPCAST).write_bytes(feed)
    print(f"Signed {APPCAST} for Patina {value['version']}")


def adopt(arguments):
    dist, source = Path(arguments.dist), Path(arguments.manifest_dir)
    key = public_key(Path(arguments.rehearsal_key).read_text()) if arguments.rehearsal_key else committed_key()
    if key is None:
        if (source / APPCAST).exists():
            raise ValueError("an appcast was signed, but no Sparkle key is committed")
        print("No Sparkle key committed: no appcast")
        return
    value = manifest_value(dist / "update.json")
    if macos_package(value) is None:
        if (source / APPCAST).exists():
            raise ValueError("an appcast was signed for a release without a macOS package")
        print("No macOS package in this release: no appcast")
        return
    dmg = matching_dmg(value, dist)
    feed = (source / APPCAST).read_bytes()
    check(feed, key, value, dmg)
    shutil.copyfile(source / APPCAST, dist / APPCAST)
    print(f"Adopted {APPCAST} for Patina {value['version']}")


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(required=True)
    command = commands.add_parser("sign")
    for name in ("manifest", "dist", "out"):
        command.add_argument(name)
    command.add_argument("--throwaway", action="store_true")
    command.set_defaults(run=sign)
    command = commands.add_parser("adopt")
    command.add_argument("dist")
    command.add_argument("manifest_dir")
    command.add_argument("--rehearsal-key")
    command.set_defaults(run=adopt)
    arguments = parser.parse_args(argv)
    try:
        arguments.run(arguments)
    except (ValueError, OSError, ElementTree.ParseError) as error:
        sys.exit(f"sparkle-appcast: {error}")


if __name__ == "__main__":
    main()
