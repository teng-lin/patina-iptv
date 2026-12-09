#!/usr/bin/env python3
"""Fetch checksum-pinned NSH CLI and Android runtime archives from a GitHub release.

When `nsh.rev` matches the `commit` recorded in `tools/ci/nsh-release.json`,
CI and local bootstrap download and verify the pinned release archive instead
of building `nsh-cli` or `xtask android` from source. When `nsh.rev` points to
an unreleased commit (or a custom fork with no matching release), this tool
reports unavailable so callers fall back to the source-build path.
"""
import argparse
import hashlib
import http.client
import json
import os
from pathlib import Path
import platform as py_platform
import re
import shutil
import stat
import sys
import tarfile
import tempfile
import urllib.error
import urllib.request
import zipfile


ROOT = Path(__file__).resolve().parents[2]
MANIFEST_PATH = Path(__file__).with_name("nsh-release.json")
REPO_RE = re.compile(r"^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$")
TAG_RE = re.compile(r"^[A-Za-z0-9._+-]+$")
COMMIT_RE = re.compile(r"^[0-9a-f]{40}$")
SHA256_RE = re.compile(r"^[0-9a-f]{64}$")
ASSET_NAME_RE = re.compile(r"^[A-Za-z0-9._-]+$")
ABIS = {"arm64-v8a", "armeabi-v7a", "x86_64"}
ARCHIVE_LIMIT = 512 * 1024 * 1024
MEMBER_LIMIT = 256 * 1024 * 1024
DOWNLOAD_TIMEOUT = 120

PLATFORM_ALIASES = {
    "linux-x64": "linux-x86_64",
    "linux-x86_64": "linux-x86_64",
    "linux-amd64": "linux-x86_64",
    "linux-arm64": "linux-arm64",
    "linux-aarch64": "linux-arm64",
    "macos-arm64": "macos-arm64",
    "macos-aarch64": "macos-arm64",
    "darwin-arm64": "macos-arm64",
    "darwin-aarch64": "macos-arm64",
    "macos-x64": "macos-x86_64",
    "macos-x86_64": "macos-x86_64",
    "darwin-x86_64": "macos-x86_64",
    "windows-x64": "windows-x86_64",
    "windows-x86_64": "windows-x86_64",
    "windows-amd64": "windows-x86_64",
    "windows-arm64": "windows-arm64",
    "windows-aarch64": "windows-arm64",
}


class ChecksumError(ValueError):
    """Raised when a downloaded archive does not match its pinned SHA-256."""


def normalize_platform(value=None):
    if value:
        key = value.strip().lower()
    else:
        system = py_platform.system().lower()
        machine = py_platform.machine().lower()
        key = f"{system}-{machine}"
    if key not in PLATFORM_ALIASES:
        raise ValueError(f"Unsupported NSH CLI platform: {value or key}")
    return PLATFORM_ALIASES[key]


def read_nsh_rev(root=ROOT):
    text = (Path(root) / "nsh.rev").read_text(encoding="utf-8")
    if not re.fullmatch(r"[0-9a-f]{40}\n", text):
        raise ValueError("nsh.rev must hold one full 40-character commit SHA and a newline")
    return text.strip()


def _strip_leading_dot_slash(name):
    return re.sub(r"^(?:\./)+", "", name)


def _has_dot_segments(value):
    return any(part in {"", ".", ".."} for part in value.split("/"))


def load_manifest(path=MANIFEST_PATH):
    path = Path(path)
    if not path.is_file():
        return None
    data = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(data, dict):
        raise ValueError("NSH release manifest must be a JSON object")
    repo = data.get("repository")
    if not isinstance(repo, str) or not REPO_RE.fullmatch(repo) or _has_dot_segments(repo):
        raise ValueError("Invalid repository in NSH release manifest")
    commit = data.get("commit")
    if commit is None:
        return None
    if not isinstance(commit, str) or not COMMIT_RE.fullmatch(commit):
        raise ValueError("Invalid commit in NSH release manifest")
    tag = data.get("tag")
    if not isinstance(tag, str) or not TAG_RE.fullmatch(tag) or ".." in tag:
        raise ValueError("Invalid tag in NSH release manifest")
    assets = data.get("assets")
    if not isinstance(assets, dict):
        raise ValueError("Invalid assets section in NSH release manifest")
    cli = assets.get("cli", {})
    if not isinstance(cli, dict):
        raise ValueError("Invalid cli assets section in NSH release manifest")
    for plat, entry in cli.items():
        if plat not in PLATFORM_ALIASES.values():
            raise ValueError(f"Unsupported platform in manifest: {plat}")
        _validate_asset(entry, require_member=True)
    if "android" in assets and assets["android"] is not None:
        _validate_asset(assets["android"], require_member=False)
    return data


def _validate_asset(entry, *, require_member):
    if not isinstance(entry, dict):
        raise ValueError("Invalid asset entry in NSH release manifest")
    name = entry.get("name")
    sha256 = entry.get("sha256")
    if not isinstance(name, str) or not ASSET_NAME_RE.fullmatch(name) or name in {".", ".."} or ".." in name:
        raise ValueError(f"Invalid asset name: {name!r}")
    if not isinstance(sha256, str) or not SHA256_RE.fullmatch(sha256):
        raise ValueError(f"Invalid asset sha256 for {name}")
    if require_member:
        member = entry.get("member")
        if not isinstance(member, str) or not member or member.startswith("/") or ".." in Path(member).parts:
            raise ValueError(f"Invalid archive member for {name}: {member!r}")


def release_disabled(env=None):
    env = os.environ if env is None else env
    return env.get("IPTV_NSH_RELEASE_DISABLE") == "1" or env.get("IPTV_ALLOW_NSH_DRIFT") == "1"


def asset_url(manifest, asset_name):
    return f"https://github.com/{manifest['repository']}/releases/download/{manifest['tag']}/{asset_name}"


def download_verified(url, expected_sha256, destination):
    request = urllib.request.Request(url, headers={"User-Agent": "patina-iptv-nsh-release"})
    hasher = hashlib.sha256()
    total = 0
    with urllib.request.urlopen(request, timeout=DOWNLOAD_TIMEOUT) as response, destination.open("wb") as out:
        while True:
            chunk = response.read(1024 * 1024)
            if not chunk:
                break
            total += len(chunk)
            if total > ARCHIVE_LIMIT:
                raise ValueError(f"Downloaded archive exceeds size limit ({ARCHIVE_LIMIT} bytes)")
            hasher.update(chunk)
            out.write(chunk)
    actual = hasher.hexdigest()
    if actual != expected_sha256:
        raise ChecksumError(
            f"SHA-256 mismatch for {url}: expected {expected_sha256}, got {actual}"
        )


def _extract_tar_member(archive_path, member_name, destination):
    with tarfile.open(archive_path, "r:gz") as tar:
        matched = [m for m in tar.getmembers() if _strip_leading_dot_slash(m.name) == member_name]
        if len(matched) != 1:
            raise ValueError(f"Expected exactly one {member_name} in {archive_path.name}, found {len(matched)}")
        member = matched[0]
        if not member.isfile() or not 0 < member.size <= MEMBER_LIMIT:
            raise ValueError(f"Invalid archive member {member_name} in {archive_path.name}")
        stream = tar.extractfile(member)
        if stream is None:
            raise ValueError(f"Could not read {member_name} from {archive_path.name}")
        with stream, destination.open("wb") as out:
            shutil.copyfileobj(stream, out)


def _extract_zip_member(archive_path, member_name, destination):
    with zipfile.ZipFile(archive_path, "r") as zf:
        matched = [info for info in zf.infolist() if _strip_leading_dot_slash(info.filename) == member_name]
        if len(matched) != 1:
            raise ValueError(f"Expected exactly one {member_name} in {archive_path.name}, found {len(matched)}")
        info = matched[0]
        mode = (info.external_attr >> 16) & 0o170000
        if info.is_dir() or mode == stat.S_IFLNK or not 0 < info.file_size <= MEMBER_LIMIT:
            raise ValueError(f"Invalid zip member {member_name} in {archive_path.name}")
        with zf.open(info, "r") as stream, destination.open("wb") as out:
            shutil.copyfileobj(stream, out)


def resolve_cli_asset(platform_name, revision, *, manifest_path=MANIFEST_PATH, env=None):
    if release_disabled(env):
        return None, None
    manifest = load_manifest(manifest_path)
    if not manifest or manifest["commit"] != revision:
        return None, None
    asset = manifest["assets"].get("cli", {}).get(platform_name)
    if not asset:
        return None, None
    return manifest, asset


def resolve_android_asset(revision, *, manifest_path=MANIFEST_PATH, env=None):
    if release_disabled(env):
        return None, None
    manifest = load_manifest(manifest_path)
    if not manifest or manifest["commit"] != revision:
        return None, None
    asset = manifest["assets"].get("android")
    if not asset:
        return None, None
    return manifest, asset


def fetch_cli(dest, platform_name, revision, *, manifest_path=MANIFEST_PATH, env=None):
    manifest, asset = resolve_cli_asset(platform_name, revision, manifest_path=manifest_path, env=env)
    if not manifest or not asset:
        return False
    dest = Path(dest)
    dest.parent.mkdir(parents=True, exist_ok=True)
    url = asset_url(manifest, asset["name"])
    with tempfile.TemporaryDirectory(dir=dest.parent) as tmp:
        tmp_dir = Path(tmp)
        archive = tmp_dir / asset["name"]
        staged = tmp_dir / dest.name
        download_verified(url, asset["sha256"], archive)
        if asset["name"].endswith(".tar.gz"):
            _extract_tar_member(archive, asset["member"], staged)
        elif asset["name"].endswith(".zip"):
            _extract_zip_member(archive, asset["member"], staged)
        else:
            raise ValueError(f"Unsupported archive format: {asset['name']}")
        if os.name != "nt":
            staged.chmod(0o755)
        staged.replace(dest)
    return True


def extract_android_archive(archive_path, dest_root, abis):
    requested = []
    for abi in abis:
        if abi not in ABIS:
            raise ValueError(f"Unsupported Android ABI: {abi}")
        if abi not in requested:
            requested.append(abi)
    if not requested:
        raise ValueError("At least one Android ABI must be requested")
    wanted = {
        "nsh/runtime/android/release/classes.dex": "classes.dex",
        **{f"nsh/runtime/android/release/lib/{abi}/libnsh.so": f"lib/{abi}/libnsh.so" for abi in requested},
    }
    dest_root = Path(dest_root)
    dest_root.mkdir(parents=True, exist_ok=True)
    with tarfile.open(archive_path, "r:gz") as tar, tempfile.TemporaryDirectory(dir=dest_root) as tmp:
        staged = Path(tmp)
        found = set()
        for member in tar.getmembers():
            normalized = _strip_leading_dot_slash(member.name)
            target_rel = wanted.get(normalized)
            if target_rel is None:
                continue
            if target_rel in found:
                raise ValueError(f"Duplicate archive member {normalized} in {archive_path.name}")
            if not member.isfile() or not 0 < member.size <= MEMBER_LIMIT:
                raise ValueError(f"Invalid archive member {normalized} in {archive_path.name}")
            out_path = staged / target_rel
            out_path.parent.mkdir(parents=True, exist_ok=True)
            stream = tar.extractfile(member)
            if stream is None:
                raise ValueError(f"Could not read {normalized} from {archive_path.name}")
            with stream, out_path.open("wb") as out:
                shutil.copyfileobj(stream, out)
            found.add(target_rel)
        missing = sorted(set(wanted.values()) - found)
        if missing:
            raise ValueError(f"NSH Android release archive missing: {', '.join(missing)}")
        for target_rel in wanted.values():
            final_path = dest_root / target_rel
            final_path.parent.mkdir(parents=True, exist_ok=True)
            (staged / target_rel).replace(final_path)


def fetch_android(dest_root, abis, revision, *, manifest_path=MANIFEST_PATH, env=None):
    manifest, asset = resolve_android_asset(revision, manifest_path=manifest_path, env=env)
    if not manifest or not asset:
        return False
    dest_root = Path(dest_root)
    dest_root.mkdir(parents=True, exist_ok=True)
    url = asset_url(manifest, asset["name"])
    with tempfile.TemporaryDirectory(dir=dest_root) as tmp:
        archive = Path(tmp) / asset["name"]
        download_verified(url, asset["sha256"], archive)
        extract_android_archive(archive, dest_root, abis)
    return True


def write_github_output(values):
    output = os.environ.get("GITHUB_OUTPUT")
    if not output:
        return
    with open(output, "a", encoding="utf-8") as handle:
        for key, value in values.items():
            handle.write(f"{key}={value}\n")


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)

    check_cli = sub.add_parser("check-cli")
    check_cli.add_argument("--platform")
    check_cli.add_argument("--nsh-revision")
    check_cli.add_argument("--manifest", type=Path, default=MANIFEST_PATH)
    check_cli.add_argument("--github-output", action="store_true")

    get_cli = sub.add_parser("fetch-cli")
    get_cli.add_argument("destination", type=Path)
    get_cli.add_argument("--platform")
    get_cli.add_argument("--nsh-revision")
    get_cli.add_argument("--manifest", type=Path, default=MANIFEST_PATH)
    get_cli.add_argument("--github-output", action="store_true")

    get_android = sub.add_parser("fetch-android")
    get_android.add_argument("destination", type=Path)
    get_android.add_argument("abis")
    get_android.add_argument("--nsh-revision")
    get_android.add_argument("--manifest", type=Path, default=MANIFEST_PATH)
    get_android.add_argument("--github-output", action="store_true")

    args = parser.parse_args(argv)
    revision = args.nsh_revision or read_nsh_rev()

    if args.command == "check-cli":
        available = False
        if not release_disabled():
            try:
                plat = normalize_platform(args.platform)
                manifest, asset = resolve_cli_asset(plat, revision, manifest_path=args.manifest)
                available = bool(manifest and asset)
            except ValueError as error:
                print(f"warning: could not check pinned NSH CLI release ({error}); falling back", file=sys.stderr)
        if args.github_output:
            write_github_output({"available": "true" if available else "false"})
            return 0
        return 0 if available else 1

    if args.command == "fetch-cli":
        if release_disabled():
            if args.github_output:
                write_github_output({"restored": "false"})
                return 0
            return 1
        try:
            plat = normalize_platform(args.platform)
            restored = fetch_cli(args.destination, plat, revision, manifest_path=args.manifest)
        except ChecksumError as error:
            print(f"error: {error}", file=sys.stderr)
            return 2
        except (
            OSError,
            urllib.error.URLError,
            http.client.HTTPException,
            tarfile.TarError,
            zipfile.BadZipFile,
            ValueError,
        ) as error:
            print(f"warning: could not fetch pinned NSH CLI release ({error}); falling back", file=sys.stderr)
            if args.github_output:
                write_github_output({"restored": "false"})
                return 0
            return 1
        if args.github_output:
            write_github_output({"restored": "true" if restored else "false"})
            return 0
        return 0 if restored else 1

    if args.command == "fetch-android":
        if release_disabled():
            if args.github_output:
                write_github_output({"restored": "false"})
                return 0
            return 1
        abi_list = [a for a in args.abis.split(",") if a]
        try:
            restored = fetch_android(args.destination, abi_list, revision, manifest_path=args.manifest)
        except ChecksumError as error:
            print(f"error: {error}", file=sys.stderr)
            return 2
        except (
            OSError,
            urllib.error.URLError,
            http.client.HTTPException,
            tarfile.TarError,
            ValueError,
        ) as error:
            print(f"warning: could not fetch pinned NSH Android release ({error}); falling back", file=sys.stderr)
            if args.github_output:
                write_github_output({"restored": "false"})
                return 0
            return 1
        if args.github_output:
            write_github_output({"restored": "true" if restored else "false"})
            return 0
        return 0 if restored else 1

    return 2


if __name__ == "__main__":
    raise SystemExit(main())
