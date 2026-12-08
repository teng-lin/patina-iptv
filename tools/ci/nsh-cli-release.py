#!/usr/bin/env python3
"""Reuse a pinned CI tool from an immutable bootstrap release."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shlex
import subprocess
import tempfile
from urllib.request import urlopen


REPOSITORY = "teng-lin/patina-iptv"
SIGNER = f"{REPOSITORY}/.github/workflows/nsh-cli-releases.yml"
PLATFORMS = {"Linux-X64": "linux-x64", "macOS-ARM64": "macos-arm64", "Windows-X64": "windows-x64"}
KINDS = {'cargo-about', 'nsh-cli', 'nsh-android-arm64-v8a', 'nsh-android-armeabi-v7a', 'nsh-android-x86_64'}
ARTIFACT = re.compile(
    r"patina-(cargo-about|nsh-cli|nsh-android-(?:arm64-v8a|armeabi-v7a|x86_64))-release-"
    r"(Linux-X64|macOS-ARM64|Windows-X64)-([a-f0-9]{64})")
CARGO_ABOUT_LICENSE = "https://raw.githubusercontent.com/EmbarkStudios/cargo-about/8dd595a270e21c52badb21adcf0f95dce3f0c808/LICENSE-APACHE"
ASSET_LIMIT = 256 * 1024 * 1024
MANIFEST = "nsh-cli.json"
LICENSE = "LICENSE-APACHE"
ASSETS = {"nsh": ASSET_LIMIT, MANIFEST: 4096, LICENSE: 64 * 1024}
RUNTIME = "runtime.tar.gz"
FIELDS = "tagName,isDraft,isImmutable,isPrerelease,assets"
# A master Validation run can stage tools and still fail or be cancelled in an
# unrelated lane. Each artifact's own staging job must have succeeded.
CONCLUSIONS = {"success", "failure", "cancelled"}
STAGED_TITLE = "Staged CI tool for publication"
STAGED_MESSAGE = re.compile(r"artifact ([1-9][0-9]*) (\S+)")


def gh(*args):
    return subprocess.run(["gh", *args, "--repo", REPOSITORY], capture_output=True, text=True, timeout=90)


def error_details(error):
    details = type(error).__name__
    if isinstance(error, subprocess.CalledProcessError):
        command = error.cmd if isinstance(error.cmd, str) else shlex.join(error.cmd)
        details += f": {command}; exit code {error.returncode}; stderr: {error.stderr or '(empty)'}"
    for name in ("GH_TOKEN", "GITHUB_TOKEN"):
        if token := os.environ.get(name):
            details = details.replace(token, "***")
    # Keep multiline stderr inside one Actions annotation, including literal %.
    return details.replace("%", "%25").replace("\r", "%0D").replace("\n", "%0A")


def lookup(tag):
    result = gh("release", "view", tag, "--json", FIELDS)
    if result.returncode and "release not found" in result.stderr.lower():
        return None
    result.check_returncode()
    return json.loads(result.stdout)


def tag_for(platform, key, kind='nsh-cli'):
    if kind not in KINDS or not re.fullmatch(r"[a-f0-9]{64}", key):
        raise ValueError("Invalid CI tool build key")
    if ((kind == "cargo-about" and platform != "Windows-X64")
            or (kind.startswith("nsh-android-") and platform != "Linux-X64")
            or (kind == "nsh-cli" and platform == "Windows-X64")):
        raise ValueError("Unsupported platform for this CI tool")
    return f"ci-{kind}-{PLATFORMS[platform]}-{key}"


def payload(tag):
    if tag.startswith("ci-nsh-android-"):
        return RUNTIME
    return "cargo-about.exe" if tag.startswith("ci-cargo-about-") else "nsh"


def asset_limits(tag):
    return {payload(tag): ASSET_LIMIT, MANIFEST: ASSETS[MANIFEST], LICENSE: ASSETS[LICENSE]}


def asset_digests(release, tag, *, draft=False):
    if (not release or release["tagName"] != tag or release["isDraft"] is not draft
            or not release["isPrerelease"] or (not draft and not release["isImmutable"])):
        raise ValueError("CI tool release metadata does not match the expected immutable release")
    digests = {}
    limits = asset_limits(tag)
    for asset in release["assets"]:
        name, digest = asset["name"], asset.get("digest") or ""
        if name not in limits or name in digests:
            raise ValueError("CI tool asset metadata is invalid")
        if draft and asset["state"] == "starter":
            digests[name] = None
            continue
        if (asset["state"] != "uploaded" or not 0 < asset["size"] <= limits[name]
                or not re.fullmatch(r"sha256:[a-f0-9]{64}", digest)):
            raise ValueError("CI tool asset metadata is invalid")
        digests[name] = digest
    if not draft and digests.keys() != limits.keys():
        raise ValueError("CI tool release is missing an executable or manifest")
    return digests


def digest_file(path):
    with path.open("rb") as data:
        return "sha256:" + hashlib.file_digest(data, "sha256").hexdigest()


def restore(platform, key, path, kind='nsh-cli'):
    if platform not in PLATFORMS or (kind == "nsh-cli" and platform == "Windows-X64"):
        return False
    tag = tag_for(platform, key, kind)
    executable = payload(tag)
    release = lookup(tag)
    if not release or release["isDraft"]:
        return False
    expected = asset_digests(release, tag)
    path.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=path.parent) as directory:
        gh("release", "download", tag, "--pattern", executable, "--pattern", MANIFEST, "--pattern", LICENSE,
           "--dir", directory).check_returncode()
        directory = Path(directory)
        downloaded = directory / executable
        manifest = directory / MANIFEST
        if {name: digest_file(directory / name) for name in expected} != expected:
            raise ValueError("CI tool release checksum mismatch")
        if json.loads(manifest.read_text()) != {"tag": tag, "digest": expected[executable]}:
            raise ValueError("CI tool manifest does not match the expected build key and executable")
        gh("attestation", "verify", str(manifest), "--signer-workflow", SIGNER,
           "--source-ref", "refs/heads/master", "--deny-self-hosted-runners").check_returncode()
        downloaded.chmod(0o755)
        downloaded.replace(path)
    print(f"Restored CI tool from immutable release {tag}")
    return True


def publish(tag, directory, commit):
    expected = {name: digest_file(directory / name) for name in asset_limits(tag)}
    release = lookup(tag)
    if release and not release["isDraft"]:
        asset_digests(release, tag)
        return
    if not release:
        gh("release", "create", tag, "--draft", "--prerelease", "--latest=false", "--target", commit,
           "--title", tag, "--notes", "Pinned bootstrap tool for Patina CI.").check_returncode()
        release = lookup(tag)
    existing = asset_digests(release, tag, draft=True)
    changed = [name for name in expected if existing.get(name) != expected[name]]
    if changed:
        options = ["--clobber"] if any(name in existing for name in changed) else []
        gh("release", "upload", tag, *options, *(str(directory / name) for name in changed)).check_returncode()
        release = lookup(tag)
    if asset_digests(release, tag, draft=True) != expected:
        raise ValueError("Draft CI tool release bytes differ from the staged build")
    gh("release", "edit", tag, "--draft=false", "--latest=false").check_returncode()
    if asset_digests(lookup(tag), tag) != expected:
        raise ValueError("Published CI tool release bytes differ from the staged build")
    print(f"Published immutable CI tool release {tag}")


def trusted_run():
    if (os.environ.get("GITHUB_REPOSITORY") != REPOSITORY
            or os.environ.get("GITHUB_REF") != "refs/heads/master" or os.environ.get("GITHUB_EVENT_NAME") != "workflow_run"):
        raise ValueError("CI tool publication requires a trusted master Validation run")
    run = json.loads(Path(os.environ["GITHUB_EVENT_PATH"]).read_text())["workflow_run"]
    if (run["event"] != "push" or run["head_branch"] != "master" or run["path"] != ".github/workflows/validation.yml"
            or run["status"] != "completed" or run["conclusion"] not in CONCLUSIONS
            or run["head_repository"]["full_name"] != REPOSITORY
            or not re.fullmatch(r"[a-f0-9]{40}", run["head_sha"])):
        raise ValueError("CI tool publication requires a trusted master Validation run")
    return run


def trusted_commit():
    return trusted_run()["head_sha"]


def announce(pairs):
    """Record which job staged an artifact, so publication can require its success."""
    if len(pairs) % 2:
        raise ValueError("Expected artifact id and name pairs")
    for artifact_id, name in zip(pairs[::2], pairs[1::2]):
        if not artifact_id:
            continue
        if not re.fullmatch(r"[1-9][0-9]*", artifact_id) or not ARTIFACT.fullmatch(name):
            raise ValueError("Invalid staged CI tool artifact")
        print(f"::notice title={STAGED_TITLE}::artifact {artifact_id} {name}")


def api_lines(endpoint, jq):
    listing = subprocess.run(["gh", "api", "--paginate", endpoint, "--jq", jq],
                             capture_output=True, text=True, timeout=90)
    listing.check_returncode()
    return [json.loads(line) for line in listing.stdout.splitlines()]


def announced_by_successful_jobs(run_id):
    """Map artifact ids to names announced by jobs of this run that succeeded.

    Every attempt counts: a job carried over from an earlier attempt still
    produced its artifact, and a re-run job that overwrote an artifact gave it
    a new id that only its own announcement names.
    """
    announced = {}
    jobs = api_lines(f"repos/{REPOSITORY}/actions/runs/{run_id}/jobs?filter=all&per_page=100",
                     ".jobs[] | [.id, .run_id, .status, .conclusion, .check_run_url] | @json")
    for job_id, job_run, status, conclusion, check_run_url in jobs:
        if job_run != run_id or status != "completed" or conclusion != "success":
            continue
        if type(job_id) is not int or check_run_url != f"https://api.github.com/repos/{REPOSITORY}/check-runs/{job_id}":
            raise ValueError("Invalid Validation job metadata")
        for level, title, message in api_lines(f"repos/{REPOSITORY}/check-runs/{job_id}/annotations?per_page=100",
                                               ".[] | [.annotation_level, .title, .message] | @json"):
            match = STAGED_MESSAGE.fullmatch(message or "")
            if level == "notice" and title == STAGED_TITLE and match and ARTIFACT.fullmatch(match[2]):
                announced[int(match[1])] = match[2]
    return announced


def select(root):
    """Choose the staged artifacts and a destination that always names each one.

    Only artifacts announced by a staging job that succeeded are chosen.
    download-artifact extracts a lone matched artifact straight into its path,
    which would drop the artifact name that carries the tool kind and build key.
    """
    run_id = trusted_run()["id"]
    if type(run_id) is not int:
        raise ValueError("Invalid Validation run id")
    listing = api_lines(f"repos/{REPOSITORY}/actions/runs/{run_id}/artifacts?per_page=100",
                        ".artifacts[] | select(.expired | not) | [.id, .name, .workflow_run.id] | @json")
    candidates = [(artifact_id, name) for artifact_id, name, artifact_run in listing
                  if type(artifact_id) is int and artifact_run == run_id and ARTIFACT.fullmatch(name)]
    announced = announced_by_successful_jobs(run_id) if candidates else {}
    latest = {}
    for artifact_id, name in candidates:
        if announced.get(artifact_id) != name:
            print(f"Not publishing {name} (artifact {artifact_id}): no successful job in this run staged it")
            continue
        latest[name] = max(artifact_id, latest.get(name, 0))
    if len(latest) == 1:
        root = root / next(iter(latest))
    return ",".join(str(artifact_id) for _, artifact_id in sorted(latest.items())), root


def staged(root):
    if not root.exists():
        return
    for artifact in sorted(root.iterdir()):
        match = ARTIFACT.fullmatch(artifact.name)
        if not match or not artifact.is_dir():
            raise ValueError(f"Invalid staged CI tool artifact: {artifact.name}")
        kind, platform, key = match.groups()
        yield tag_for(platform, key, kind), artifact


def upstream_license(commit):
    with urlopen(f"https://raw.githubusercontent.com/{REPOSITORY}/{commit}/nsh.rev", timeout=30) as data:
        revision = data.read(42).decode().strip()
    if not re.fullmatch(r"[a-f0-9]{40}", revision):
        raise ValueError("Invalid NSH revision for the staged CLI")
    return read_license(f"https://raw.githubusercontent.com/longbridge/nsh/{revision}/{LICENSE}")


def read_license(url):
    with urlopen(url, timeout=30) as data:
        license_data = data.read(ASSETS[LICENSE] + 1)
    if not 0 < len(license_data) <= ASSETS[LICENSE]:
        raise ValueError("Invalid NSH license size")
    return license_data


def prepare(root):
    commit = trusted_commit()
    artifacts = []
    for tag, directory in staged(root):
        release = lookup(tag)
        if release and not release["isDraft"]:
            asset_digests(release, tag)
            continue
        artifacts.append((tag, directory))
    if not artifacts:
        return False
    licenses = {}
    for tag, directory in artifacts:
        source = "cargo-about" if tag.startswith("ci-cargo-about-") else "nsh"
        if source not in licenses:
            licenses[source] = read_license(CARGO_ABOUT_LICENSE) if source == "cargo-about" else upstream_license(commit)
        binary = directory / payload(tag)
        if not binary.is_file():
            raise ValueError(f"Invalid staged CI tool executable for {tag}: missing {binary.name}")
        size = binary.stat().st_size
        if not 0 < size <= ASSET_LIMIT:
            raise ValueError(
                f"Invalid staged CI tool executable for {tag}: {binary.name} size {size} bytes (limit {ASSET_LIMIT})"
            )
        (directory / LICENSE).write_bytes(licenses[source])
        (directory / MANIFEST).write_text(json.dumps({"tag": tag, "digest": digest_file(binary)}, sort_keys=True) + "\n")
    return True


def publish_staged(root):
    commit = trusted_commit()
    failures = []
    for tag, directory in staged(root):
        if not (directory / MANIFEST).is_file():
            continue
        try:
            publish(tag, directory, commit)
        except (OSError, ValueError, KeyError, subprocess.SubprocessError) as error:
            print(f"::error::Could not publish {tag} ({error_details(error)})")
            failures.append(tag)
    if failures:
        raise RuntimeError(f"Tool releases still pending: {', '.join(failures)}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    check = commands.add_parser("check")
    check.add_argument("platform")
    check.add_argument("key")
    download = commands.add_parser("restore")
    download.add_argument("platform")
    download.add_argument("key")
    download.add_argument("path", type=Path)
    download.add_argument("--kind", choices=KINDS, default='nsh-cli')
    for command in ("select", "prepare", "publish"):
        commands.add_parser(command).add_argument("root", type=Path)
    commands.add_parser("announce").add_argument("pairs", nargs="*")
    options = parser.parse_args()
    if options.command == "announce":
        announce(options.pairs)
        return
    if options.command == "select":
        ids, path = select(options.root)
        with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
            print(f"ids={ids}", file=output)
            print(f"path={path}", file=output)
        return
    if options.command == "check":
        tag = tag_for(options.platform, options.key)
        release = lookup(tag)
        ready = release is not None and not release["isDraft"] and bool(asset_digests(release, tag))
        with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
            print(f"ready={str(ready).lower()}", file=output)
        return
    if options.command == "publish":
        publish_staged(options.root)
        return
    if options.command == "prepare":
        available = prepare(options.root)
        with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
            print(f"available={str(available).lower()}", file=output)
        return
    restored = False
    try:
        restored = restore(options.platform, options.key, options.path, options.kind)
    except (OSError, ValueError, KeyError, subprocess.SubprocessError) as error:
        print(f"::warning::CI tool release restore failed ({error_details(error)}); trying the cache")
    with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
        print(f"restored={str(restored).lower()}", file=output)


if __name__ == "__main__":
    main()
