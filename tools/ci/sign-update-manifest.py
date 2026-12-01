#!/usr/bin/env python3
"""Build, sign, check and adopt the signed release manifest (tools/ci/update_manifest.py).

The release workflow calls each step from its own job:

  stage DIST TAG SIGNING_DIR CHANGELOG OUT --repository R --commit SHA [--released DATE]
      `manifest` job (contents: read): write OUT/update.json from the exact
      packages in DIST, and print `sign=true|false` for $GITHUB_OUTPUT:
      false only when no key is committed and the run is no rehearsal.
  sign MANIFEST TAG --minisign BIN [--throwaway DIR]
      `sign-manifest` job, the only one given the key (UPDATE_MANIFEST_KEY,
      read from the environment, never from arguments). Writes
      MANIFEST.minisig, then checks it with this verifier AND with the pinned
      `minisign -V`. A rehearsal passes --throwaway: a fresh key is made in
      DIR and its public half is written beside the signature.
  adopt DIST MANIFEST_DIR TAG SIGNING_DIR --repository R --commit SHA [--rehearsal-key PUB]
      `publish` job: verify the signature, check the manifest against the
      packages in DIST, and copy both files into DIST before SHA256SUMS.
  on-master COMMIT
      `sign-manifest`, before the key is used: fail unless COMMIT is on
      origin/master, so a v* tag on an unmerged commit cannot get a release
      signed. (A tag ruleset limiting who creates v* tags is the owner's
      control: a tagged commit's own workflow could drop this step.)
  install-minisign DEST
      Download the pinned minisign release for this runner and check its SHA-256.
"""
import argparse
import datetime
import hashlib
import http.client
import io
import json
import os
from pathlib import Path
import platform
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import time
import tomllib
import urllib.error
import urllib.request
import zipfile

import update_manifest as manifest

MINISIGN = {
    # https://github.com/jedisct1/minisign/releases/tag/0.12
    ("Linux", "x86_64"): ("minisign-0.12-linux.tar.gz",
                          "9a599b48ba6eb7b1e80f12f36b94ceca7c00b7a5173c95c3efc88d9822957e73",
                          "minisign-linux/x86_64/minisign"),
    ("Darwin", "arm64"): ("minisign-0.12-macos.zip",
                          "89000b19535765f9cffc65a65d64a820f433ef6db8020667f7570e06bf6aac63", "minisign"),
}
MINISIGN_RELEASE = "https://github.com/jedisct1/minisign/releases/download/0.12/"
KEY_VARIABLE = "UPDATE_MANIFEST_KEY"
REHEARSAL_KEY = "rehearsal-update-manifest.pub"


def release_tag(tag):
    """A rehearsal publishes under a throwaway tag, but its packages and
    manifest carry the workspace version, as a release of it would."""
    if os.environ.get("REHEARSAL") == "true":
        version = tomllib.loads((manifest.ROOT / "Cargo.toml").read_text())["workspace"]["package"]["version"]
        return f"v{version}"
    return tag


def signed_states(directory):
    def signed(platform_name):
        record = json.loads((Path(directory) / f"{platform_name}.json").read_text())
        if record.get("platform") != platform_name or not isinstance(record.get("signed"), bool):
            raise SystemExit(f"malformed signing record for {platform_name}")
        return record["signed"]
    return signed


def stage(arguments):
    released = arguments.released or datetime.datetime.now(datetime.timezone.utc).date().isoformat()
    tag = release_tag(arguments.tag)
    text = manifest.summary(Path(arguments.changelog).read_text(), tag.removeprefix("v"))
    value = manifest.manifest(Path(arguments.dist), arguments.repository, tag, arguments.commit,
                              signed_states(arguments.signing), released, text)
    out = Path(arguments.out)
    out.mkdir(parents=True, exist_ok=True)
    (out / manifest.MANIFEST).write_bytes(manifest.encode(value))
    rehearsal = os.environ.get("REHEARSAL") == "true"
    print(f"sign={'true' if rehearsal or manifest.read_keys(arguments.keys) else 'false'}")


def public_file(directory, key_id, public):
    path = Path(directory) / "minisign.pub"
    path.write_text("untrusted comment: Patina update manifest key\n"
                    + manifest.public_key_line(key_id, public) + "\n")
    return path


def sign(arguments):
    path = Path(arguments.manifest)
    data = path.read_bytes()
    if len(data) > manifest.MAX_MANIFEST:
        raise SystemExit(f"update.json is larger than the {manifest.MAX_MANIFEST} bytes the app reads")
    value = manifest.validate(json.loads(data))
    if value["tag"] != release_tag(arguments.tag):
        raise SystemExit(f"update.json names {value['tag']}, but this run releases {arguments.tag}")
    if arguments.throwaway:
        key_id, seed = os.urandom(8), os.urandom(32)
        keys = [(key_id, manifest.ed25519_public(seed))]
        (Path(arguments.throwaway) / REHEARSAL_KEY).write_text(
            manifest.public_key_line(key_id, keys[0][1]) + "\n")
    else:
        secret = os.environ.get(KEY_VARIABLE, "")
        if not secret.strip():
            raise SystemExit(f"{KEY_VARIABLE} is not set: the update-signing environment holds it")
        key_id, seed = manifest.parse_secret_key(secret)
        keys = manifest.read_keys(arguments.keys)
        if key_id not in {listed for listed, _ in keys}:
            raise SystemExit(f"{KEY_VARIABLE} is not one of the keys in {arguments.keys}")
    signature = manifest.sign(data, key_id, seed, manifest.trusted_comment(value["version"]))
    manifest.check_signed(data, signature, keys)
    target = path.with_name(manifest.SIGNATURE)
    target.write_text(signature)
    # The reference implementation must accept what this signer wrote.
    with tempfile.TemporaryDirectory() as directory:
        public = public_file(directory, key_id, dict(keys)[key_id])
        result = subprocess.run([arguments.minisign, "-V", "-q", "-p", str(public), "-m", str(path), "-x", str(target)],
                                capture_output=True, text=True)
    if result.returncode != 0:
        target.unlink()
        raise SystemExit(f"minisign -V refused the signature: {result.stderr.strip()}")
    print(f"signed {path.name} for {value['tag']} with key {key_id.hex()}")


def adopt(arguments):
    dist, source = Path(arguments.dist), Path(arguments.manifest_dir)
    keys = manifest.read_keys(arguments.keys)
    if arguments.rehearsal_key:
        keys = [manifest.parse_public_key(Path(arguments.rehearsal_key).read_text().strip())]
    present = [(source / name).exists() for name in (manifest.MANIFEST, manifest.SIGNATURE)]
    if not keys:
        if present[1]:
            raise SystemExit("no update manifest key is committed, but update.json was signed")
        print("no update manifest key is committed: publishing without update.json")
        return
    if not all(present):
        raise SystemExit("an update manifest key is committed: the release needs update.json and its signature")
    data = (source / manifest.MANIFEST).read_bytes()
    signature = (source / manifest.SIGNATURE).read_text()
    try:
        value = manifest.check_signed(data, signature, keys)
    except (ValueError, manifest.SignatureError) as error:
        raise SystemExit(f"update.json is not correctly signed: {error}") from None
    expected = manifest.manifest(dist, arguments.repository, release_tag(arguments.tag), arguments.commit,
                                 signed_states(arguments.signing), value["released"], value["summary"])
    if value != expected:
        raise SystemExit("update.json does not describe the packages being published")
    for name in (manifest.MANIFEST, manifest.SIGNATURE):
        if (dist / name).exists():
            raise SystemExit(f"{dist}/{name} already exists")
        shutil.copyfile(source / name, dist / name)
    print(f"adopted the signed update.json for {arguments.tag}")


def on_master(arguments):
    commit = arguments.commit
    if not re.fullmatch(r"[0-9a-f]{40}", commit):
        raise SystemExit(f"{commit!r} is not a full commit SHA")
    result = subprocess.run(["git", "merge-base", "--is-ancestor", commit, "refs/remotes/origin/master"],
                            capture_output=True, text=True)
    if result.returncode != 0:
        # 1: not an ancestor; anything else: unknown commit or no origin/master.
        raise SystemExit(f"{commit} is not on origin/master: the update manifest is only signed for "
                         f"merged commits ({result.stderr.strip() or 'not an ancestor'})")
    print(f"{commit} is on origin/master")


# A release download redirects to a short-lived signed asset URL; its CDN has
# answered with 5xx, 403 and an expired-token 618 for a moment. Each attempt
# is a fresh request, so GitHub re-resolves the redirect and signs a new URL.
# 404 and 410 mean the asset is gone: no retry.
DOWNLOAD_DELAYS = (5, 15, 45)
PERMANENT_STATUS = frozenset((404, 410))


def download(url, opener=urllib.request.urlopen, sleep=time.sleep):
    """The bytes at url, retrying transient failures with a fresh request."""
    for delay in (*DOWNLOAD_DELAYS, None):
        request = urllib.request.Request(url, headers={"User-Agent": "Patina-release-tools/1"})
        try:
            with opener(request, timeout=60) as response:
                if not response.geturl().startswith("https://"):
                    raise SystemExit(f"{url} redirected away from HTTPS")
                return response.read()
        except urllib.error.HTTPError as error:
            if delay is None or error.code in PERMANENT_STATUS:
                raise
            error.close()
            failure = error
        except (urllib.error.URLError, http.client.HTTPException, ConnectionError, TimeoutError) as error:
            if delay is None:
                raise
            failure = error
        # stdout carries only the installed path.
        print(f"Download of {url} failed ({failure}); retrying in {delay} seconds", file=sys.stderr)
        sleep(delay)
    raise AssertionError("unreachable")


def install_minisign(arguments, fetch=download):
    key = (platform.system(), platform.machine())
    if key not in MINISIGN:
        raise SystemExit(f"no pinned minisign for {key}")
    name, expected, member = MINISIGN[key]
    data = fetch(MINISIGN_RELEASE + name)
    # The pin decides, whichever attempt delivered the bytes: a mismatch is
    # never retried.
    if hashlib.sha256(data).hexdigest() != expected:
        raise SystemExit(f"{name} does not match its pinned SHA-256")
    if name.endswith(".zip"):
        binary = zipfile.ZipFile(io.BytesIO(data)).read(member)
    else:
        with tarfile.open(fileobj=io.BytesIO(data)) as archive:
            binary = archive.extractfile(member).read()
    destination = Path(arguments.dest)
    destination.parent.mkdir(parents=True, exist_ok=True)
    destination.write_bytes(binary)
    destination.chmod(0o755)
    print(destination)


def main(argv):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--keys", default=str(manifest.KEYS), help=argparse.SUPPRESS)
    commands = parser.add_subparsers(dest="command", required=True)
    command = commands.add_parser("stage")
    for name in ("dist", "tag", "signing", "changelog", "out"):
        command.add_argument(name)
    command.add_argument("--repository", required=True)
    command.add_argument("--commit", required=True)
    command.add_argument("--released")
    command.set_defaults(run=stage)
    command = commands.add_parser("sign")
    command.add_argument("manifest")
    command.add_argument("tag")
    command.add_argument("--minisign", required=True)
    command.add_argument("--throwaway")
    command.set_defaults(run=sign)
    command = commands.add_parser("adopt")
    for name in ("dist", "manifest_dir", "tag", "signing"):
        command.add_argument(name)
    command.add_argument("--repository", required=True)
    command.add_argument("--commit", required=True)
    command.add_argument("--rehearsal-key")
    command.set_defaults(run=adopt)
    command = commands.add_parser("on-master")
    command.add_argument("commit")
    command.set_defaults(run=on_master)
    command = commands.add_parser("install-minisign")
    command.add_argument("dest")
    command.set_defaults(run=install_minisign)
    arguments = parser.parse_args(argv)
    try:
        arguments.run(arguments)
    except (ValueError, manifest.SignatureError) as error:
        raise SystemExit(str(error)) from None


if __name__ == "__main__":
    main(sys.argv[1:])
