#!/usr/bin/env python3
"""Prebuilt Linux package smoke images on ghcr.io.

Each `tools/ci/Dockerfile.<name>-smoke` is published as
`ghcr.io/teng-lin/patina-smoke:<name>-<hash>`, where the hash covers the
Dockerfile and every file it copies. Package checks pull that tag, so a run
downloads no distribution packages; the image already holds Patina's runtime
dependencies. A missing tag (a pull request that changes a Dockerfile, or the
window before the publish workflow pushes it) falls back to a local build.

  ref <name>       print the image reference
  prepare <name>   pull the reference, or build it locally; print the reference
  publish <name>   rebuild from fresh base images and push (smoke-images.yml);
                   with --if-missing, only when the tag is not published yet
  names            print the image names
"""
import argparse
import hashlib
import json
from pathlib import Path
import re
import shlex
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
CONTEXT = ROOT / "tools/ci"
REPOSITORY = "ghcr.io/teng-lin/patina-smoke"
SOURCE = "https://github.com/teng-lin/patina-iptv"
# Bump to republish every image under new tags without editing a Dockerfile.
SCHEME = "1"


def dockerfile(name: str, context: Path = CONTEXT) -> Path:
    path = context / f"Dockerfile.{name}-smoke"
    if not path.is_file():
        raise SystemExit(f"Unknown smoke image {name!r}; expected {path}")
    return path


def names(context: Path = CONTEXT) -> list[str]:
    return sorted(path.name.removeprefix("Dockerfile.").removesuffix("-smoke")
                  for path in context.glob("Dockerfile.*-smoke"))


def copied_sources(text: str) -> list[str]:
    """Context paths named by COPY/ADD instructions, in order."""
    sources = []
    for line in text.replace("\\\n", " ").splitlines():
        parts = line.split(None, 1)
        if len(parts) < 2 or parts[0].upper() not in ("COPY", "ADD"):
            continue
        rest = parts[1]
        words = shlex.split(rest, comments=True)
        flags = [word for word in words if word.startswith("--")]
        arguments = [word for word in words if not word.startswith("--")]
        if any(flag.startswith("--from") for flag in flags):
            continue
        if arguments and arguments[0].startswith("["):
            # JSON form: COPY ["source", "destination"]
            arguments = json.loads(rest[rest.index("["):])
        for source in arguments[:-1]:
            if "://" in source or any(character in source for character in "*?["):
                raise SystemExit(f"Smoke images may copy only plain context files, not {source!r}")
            # Docker reads absolute sources from the context root too.
            sources.append(source.lstrip("/"))
    return sources


def digest(name: str, context: Path = CONTEXT) -> str:
    path = dockerfile(name, context)
    text = path.read_text()
    hasher = hashlib.sha256(f"scheme {SCHEME}\n".encode())
    hasher.update(path.read_bytes())
    for source in copied_sources(text):
        file = context / source
        if not file.is_file():
            raise SystemExit(f"{path.name} copies {source}, which is not a file in {context}")
        # Git tracks only the executable bit, which Docker keeps on COPY.
        executable = bool(file.stat().st_mode & 0o111)
        hasher.update(f"\0{source}\0{int(executable)}\0".encode())
        hasher.update(file.read_bytes())
    return hasher.hexdigest()[:16]


def ref(name: str, context: Path = CONTEXT) -> str:
    return f"{REPOSITORY}:{name}-{digest(name, context)}"


def run(command: list[str], quiet: bool = False) -> bool:
    # Docker's progress goes to stderr so stdout carries only the reference.
    output = subprocess.DEVNULL if quiet else sys.stderr
    return subprocess.run(command, stdout=output, stderr=output if quiet else None).returncode == 0


def build(name: str, image: str, *, pull: bool) -> None:
    command = ["docker", "build", "--tag", image, "--label", f"org.opencontainers.image.source={SOURCE}",
               "--file", str(dockerfile(name)), str(CONTEXT)]
    if pull:
        command[2:2] = ["--pull", "--no-cache"]
    if re.search(r"(?m)^ARG APT_MIRRORS\b", dockerfile(name).read_text()):
        # Ubuntu images install through the runner's apt mirrors (apt-mirrors.sh).
        mirrors = subprocess.run(["sh", str(CONTEXT / "apt-mirrors.sh"), "list"], capture_output=True,
                                 text=True, check=True).stdout
        command[2:2] = ["--build-arg", f"APT_MIRRORS={mirrors}"]
    if not run(command):
        raise SystemExit(f"Could not build the {name} smoke image")


def prepare(name: str) -> str:
    image = ref(name)
    if run(["docker", "pull", "--quiet", image]):
        return image
    if run(["docker", "image", "inspect", image], quiet=True):
        print(f"::warning title=Smoke image not pulled::{image} could not be pulled; using the local copy.",
              file=sys.stderr)
        return image
    print(f"::warning title=Smoke image not prebuilt::{image} could not be pulled; building it locally, "
          "which downloads distribution packages. The Linux smoke images workflow publishes it from master.",
          file=sys.stderr)
    build(name, image, pull=False)
    return image


def publish(name: str, if_missing: bool = False) -> str:
    image = ref(name)
    if if_missing and run(["docker", "manifest", "inspect", image], quiet=True):
        print(f"{image} is already published", file=sys.stderr)
        return image
    build(name, image, pull=True)
    if not run(["docker", "push", image]):
        raise SystemExit(f"Could not push {image}")
    return image


def main(argv: list[str] | None = None) -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("action", choices=("ref", "prepare", "publish", "names"))
    parser.add_argument("name", nargs="?")
    parser.add_argument("--if-missing", action="store_true", help="publish: skip a tag that already exists")
    args = parser.parse_args(argv)
    if args.action == "names":
        print("\n".join(names()))
        return
    if not args.name:
        parser.error(f"{args.action} needs an image name: {', '.join(names())}")
    if args.action == "publish":
        print(publish(args.name, args.if_missing))
    else:
        print({"ref": ref, "prepare": prepare}[args.action](args.name))


if __name__ == "__main__":
    main()
