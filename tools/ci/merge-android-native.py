#!/usr/bin/env python3
"""Stage the two Android native artifacts from this candidate run for Gradle."""
import argparse
import hashlib
import os
from pathlib import Path
import shutil
import struct
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]
ABIS = {"arm64-v8a": (2, 183, 64), "armeabi-v7a": (1, 40, 52)}
RENDERERS = ("mixed-screens", "rust")


def expected_renderer(env=None):
    source = os.environ if env is None else env
    raw = source.get("PATINA_ANDROID_RENDERER")
    renderer = "mixed-screens" if raw is None else raw
    if renderer not in RENDERERS:
        raise ValueError(
            f"unsupported PATINA_ANDROID_RENDERER={renderer!r} (expected one of {RENDERERS})"
        )
    return renderer


def assets(path, renderer):
    if not (path / "app.json").is_file():
        raise ValueError(f"missing app.json in {path}")
    bundle = path / "bundle.nshc"
    if renderer == "mixed-screens":
        if not bundle.is_file() or bundle.stat().st_size == 0:
            raise ValueError(f"missing or empty bundle.nshc in {path} for mixed-screens")
    elif bundle.exists():
        raise ValueError(f"unexpected bundle.nshc in {path} for rust renderer")
    checksums = {}
    for file in sorted(path.rglob("*")):
        if file.is_file():
            with file.open("rb") as content:
                checksums[file.relative_to(path)] = hashlib.file_digest(content, "sha256").digest()
    return checksums


def verify_renderer(shard, abi, renderer):
    stamp = shard / "renderer"
    if not stamp.is_file():
        raise ValueError(f"missing renderer stamp in {abi} shard ({stamp})")
    actual = stamp.read_text(encoding="utf-8").strip()
    if actual != renderer:
        raise ValueError(
            f"{abi} shard renderer stamp {actual!r} does not match expected {renderer!r}"
        )


def verify_abi(path, abi):
    elf_class, machine, size = ABIS[abi]
    with path.open("rb") as content:
        header = content.read(size)
    if (len(header) != size or header[:7] != b"\x7fELF" + bytes([elf_class, 1, 1])
            or struct.unpack_from("<HH", header, 16) != (3, machine)):
        raise ValueError(f"{path} is not a shared library for {abi}")


def merge(inputs, output, commit, renderer=None):
    selected = expected_renderer() if renderer is None else renderer
    if selected not in RENDERERS:
        raise ValueError(
            f"unsupported renderer {selected!r} (expected one of {RENDERERS})"
        )
    shards = {abi: inputs / f"android-native-{abi}" for abi in ABIS}
    libraries = ["libnsh.so"]
    if any((shard / "jniLibs" / abi / "libiptv_tunnel.so").exists() for abi, shard in shards.items()):
        libraries.extend(["libiptv_tunnel.so", "libc++_shared.so"])
    for abi, shard in shards.items():
        if (shard / "commit.txt").read_text().strip() != commit:
            raise ValueError(f"{abi} was built from a different commit")
        verify_renderer(shard, abi, selected)
        for library in libraries:
            verify_abi(shard / "jniLibs" / abi / library, abi)

    arm64_assets = shards["arm64-v8a"] / "assets/nsh"
    if assets(arm64_assets, selected) != assets(shards["armeabi-v7a"] / "assets/nsh", selected):
        raise ValueError("the ARM64 and ARMv7 builds produced different NSH assets")

    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output.parent) as temporary:
        staged = Path(temporary) / "nsh"
        shutil.copytree(arm64_assets, staged / "assets/nsh")
        for abi, shard in shards.items():
            shutil.copytree(shard / "jniLibs" / abi, staged / "jniLibs" / abi)
        (staged / "renderer").write_text(f"{selected}\n", encoding="utf-8")
        staged.rename(output)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("inputs", type=Path)
    args = parser.parse_args()
    commit = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
    try:
        merge(args.inputs, ROOT / "hosts/android/app/build/nsh", commit, expected_renderer())
    except (OSError, ValueError) as error:
        parser.exit(1, f"cannot assemble Android native artifacts: {error}\n")


if __name__ == "__main__":
    main()
