"""Restore the reviewed TSX snapshot into an empty staging destination."""
import argparse
import hashlib
import json
import lzma
import os
from pathlib import Path
import tempfile

ROOT = Path(__file__).resolve().parents[2]
PROFILES = {"linux": "desktop", "macos": "desktop", "windows": "desktop",
            "android": "android", "ios": "ios"}
MANIFEST_SHA256 = "b02b549ebb9f8f6512a63822580963fd735198c0824b6a932858deece3d53a0b"
LIMIT = 5 * 1024 * 1024


def _read(path):
    if path.is_symlink() or not path.is_file() or path.stat().st_size > LIMIT:
        raise ValueError(f"Invalid rollback file {path}")
    return path.read_bytes()


def verified_files(platform, root=ROOT):
    directory = root / "tools/ci/previous-tsx"
    if directory.is_symlink():
        raise ValueError("Unexpected rollback directory link")
    data = _read(directory / "manifest.json")
    if hashlib.sha256(data).hexdigest() != MANIFEST_SHA256:
        raise ValueError("Unapproved TSX rollback manifest")
    record = json.loads(data)
    if record["nsh"] != (root / "nsh.rev").read_text().strip():
        raise ValueError("Previous TSX snapshot requires a different NSH version")
    profile = PROFILES[platform]
    result = {}
    for ext in (["js"] if profile == "desktop" else ["js", "nshc"]):
        name = f"{profile}.{ext}"
        decoder = lzma.LZMADecompressor(format=lzma.FORMAT_XZ, memlimit=64 * 1024 * 1024)
        payload = decoder.decompress(_read(directory / (name + ".xz")), max_length=LIMIT + 1)
        if (not payload or len(payload) > LIMIT or not decoder.eof or decoder.unused_data
                or hashlib.sha256(payload).hexdigest() != record["files"][name]):
            raise ValueError(f"Invalid verified TSX payload {name}")
        result[ext] = payload
    return result


def restore(platform, output):
    if output.suffix != ".js":
        raise ValueError("Expected an output path ending in .js")
    files = verified_files(platform)
    output.parent.mkdir(parents=True, exist_ok=True)
    # Publish JavaScript last. An interrupted mobile pair is never a valid restore.
    with tempfile.TemporaryDirectory(dir=output.parent) as work:
        staged = {}
        for ext, payload in files.items():
            source = Path(work) / ("bundle." + ext)
            source.write_bytes(payload)
            staged[output.with_suffix("." + ext)] = source
        published = []
        try:
            for target, source in reversed(staged.items()):
                os.link(source, target)
                published.append(target)
        except OSError:
            for target in published:
                target.unlink()
            raise


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=["restore"])
    parser.add_argument("platform", choices=PROFILES)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    try:
        restore(args.platform, args.output)
    except (ValueError, OSError, lzma.LZMAError) as error:
        parser.error(str(error))
