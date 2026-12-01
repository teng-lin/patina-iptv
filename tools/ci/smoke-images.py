#!/usr/bin/env python3
"""The Linux package smoke images (tools/ci/Dockerfile.*-smoke), prebuilt on ghcr.io.

Usage:
  smoke-images.py prepare NAME...   tag patina-NAME-smoke for check-linux-packages.sh
  smoke-images.py publish NAME...   build and push (the Smoke images workflow, master only)
  smoke-images.py reference NAME    print the published reference for this checkout
  smoke-images.py depends FORMAT    print the rpm or pacman package's dependencies

NAME is appimage, rpm or pacman. Each image is tagged with a digest of
everything that decides its contents: its Dockerfile, the files it copies and,
for rpm and pacman, the dependencies package-linux.sh declares, which the image
installs ahead of time. A package job therefore pulls an image that matches its
checkout and installs the package without contacting any distribution mirror.
When no image matches (a change to one of those inputs that master has not
published yet) or ghcr.io cannot be reached, `prepare` builds the image in the
job from the distribution's mirrors, as before.
"""
import hashlib
import os
from pathlib import Path
import re
import shlex
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
CONTEXT = ROOT / "tools/ci"
IMAGES = ("appimage", "rpm", "pacman")
# Images that install the package itself; NAME is also its package format.
PACKAGED = ("rpm", "pacman")
# Pulls and pushes are bounded; a stalled registry falls back to a local build.
PULL_SECONDS = 300


def dockerfile(name):
    return CONTEXT / f"Dockerfile.{name}-smoke"


def depends(package_format):
    """The --depends values package-linux.sh gives fpm for this format."""
    script = (CONTEXT / "package-linux.sh").read_text()
    match = re.search(r"^\s*" + re.escape(package_format) + r"\) deps=\((.*)\); extension=", script, re.MULTILINE)
    if match is None:
        raise SystemExit(f"package-linux.sh declares no {package_format} dependencies")
    words = shlex.split(match[1])
    values = [words[i + 1] for i, word in enumerate(words) if word == "--depends"]
    if not values:
        raise SystemExit(f"package-linux.sh declares no {package_format} dependencies")
    return values


def copied(name):
    """The build context files the Dockerfile copies into the image."""
    sources = []
    for line in dockerfile(name).read_text().splitlines():
        words = line.split()
        if words[:1] == ["COPY"]:
            sources += [CONTEXT / source for source in words[1:-1] if not source.startswith("--")]
    return sorted(sources)


def build_args(name):
    if name in PACKAGED:
        return {"DEPENDS": "\n".join(depends(name))}
    # Only where the image is built: the runner's mirrors and kernel.org's.
    mirrors = subprocess.run(["sh", str(CONTEXT / "apt-mirrors.sh"), "list"], check=True, capture_output=True,
                             text=True).stdout
    return {"APT_MIRRORS": mirrors}


def digest(name):
    contents = hashlib.sha256()
    for path in (dockerfile(name), *copied(name)):
        data = path.read_bytes()
        contents.update(f"{path.relative_to(ROOT).as_posix()}\0{len(data)}\0".encode() + data)
    if name in PACKAGED:
        contents.update(("\0".join(depends(name))).encode())
    return contents.hexdigest()[:20]


def repository():
    return os.environ.get("PATINA_SMOKE_REGISTRY") or f"ghcr.io/{os.environ.get('GITHUB_REPOSITORY', 'teng-lin/patina-iptv').lower()}"


def reference(name):
    return f"{repository()}/smoke-{name}:{digest(name)}"


def local(name):
    return f"patina-{name}-smoke"


def docker(*arguments, timeout=None):
    return subprocess.run(["docker", *arguments], timeout=timeout)


def build(name, *tags, pull=False, labels=()):
    command = ["build", "-f", str(dockerfile(name))]
    if pull:
        command.append("--pull")
    for key, value in build_args(name).items():
        command += ["--build-arg", f"{key}={value}"]
    for label in labels:
        command += ["--label", label]
    for tag in tags:
        command += ["-t", tag]
    if docker(*command, str(CONTEXT)).returncode != 0:
        raise SystemExit(f"cannot build the {name} smoke image")


def prepare(name):
    published = reference(name)
    try:
        pulled = docker("pull", "--quiet", published, timeout=PULL_SECONDS).returncode == 0
    except subprocess.TimeoutExpired:
        pulled = False
    if pulled and docker("tag", published, local(name)).returncode == 0:
        print(f"Using the prebuilt {name} smoke image {published}")
        return
    print(f"No prebuilt {name} smoke image {published}; building it from the distribution's mirrors")
    build(name, local(name))


def publish(name):
    published = reference(name)
    source = f"https://github.com/{os.environ.get('GITHUB_REPOSITORY', 'teng-lin/patina-iptv')}"
    # A fresh base image each time: the scheduled run picks up distribution updates.
    build(name, published, pull=True, labels=(f"org.opencontainers.image.source={source}",
                                               "org.opencontainers.image.description=Patina Linux package smoke image"))
    if docker("push", published).returncode != 0:
        raise SystemExit(f"cannot push {published}")
    print(f"Published {published}")


def main(arguments):
    if len(arguments) == 2 and arguments[0] == "depends" and arguments[1] in PACKAGED:
        print("\n".join(depends(arguments[1])))
    elif len(arguments) == 2 and arguments[0] == "reference" and arguments[1] in IMAGES:
        print(reference(arguments[1]))
    elif len(arguments) >= 2 and arguments[0] in ("prepare", "publish") and set(arguments[1:]) <= set(IMAGES):
        for name in arguments[1:]:
            (prepare if arguments[0] == "prepare" else publish)(name)
    else:
        raise SystemExit(__doc__)


if __name__ == "__main__":
    main(sys.argv[1:])
