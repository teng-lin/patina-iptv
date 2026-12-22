"""Reproduce the library from the exact crates.io archive in the original lock."""
import argparse
import hashlib
import io
from pathlib import Path
import re
import tarfile

SHA256 = "a2b2f82b477350ddd3c2142b164bc845471aa531e2952e34e6b1743d98395e38"
ROOT = Path(__file__).resolve().parent


def library(data):
    if hashlib.sha256(data).hexdigest() != SHA256:
        raise ValueError("expected the published meow-dns 0.31.2 archive")
    with tarfile.open(fileobj=io.BytesIO(data), mode="r:gz") as archive:
        for entry in archive:
            name = entry.name.removeprefix("meow-dns-0.31.2/")
            if name == "Cargo.toml":
                manifest = archive.extractfile(entry).read().decode()
                manifest = manifest[manifest.index("[package]"):]
                manifest = re.sub(r"(?ms)^\[\[test\]\].*?(?=^\[dependencies\.)", "", manifest)
                manifest = re.sub(r"(?ms)^\[dev-dependencies\..*?(?=^\[target\.)", "", manifest)
                yield name, manifest.replace(
                    '[dependencies.maxminddb]\nversion = "0.27"',
                    '[dependencies.maxminddb]\nversion = "=0.33.0"',
                ).encode()
            elif name.startswith("src/") and name.endswith(".rs") and not name.endswith("_tests.rs"):
                source = archive.extractfile(entry).read()
                # In this archive each inline test suite is at EOF. client.rs
                # also declares a separate test module between library items.
                source = source.split(b"\n#[cfg(test)]\nmod tests {", 1)[0]
                source = source.replace(
                    b'#[cfg(test)]\n#[path = "proxy_udp_tests.rs"]\nmod proxy_udp_tests;\n\n', b""
                )
                yield name, source.rstrip() + b"\n"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    files = dict(library(args.archive.read_bytes()))
    if args.check:
        actual = {p.relative_to(ROOT).as_posix() for p in (ROOT / "src").rglob("*.rs")}
        if actual != files.keys() - {"Cargo.toml"}:
            raise SystemExit("unexpected source file set")
    for name, content in files.items():
        path = ROOT / name
        if args.check:
            if path.read_bytes() != content:
                raise SystemExit(f"{name} differs from the pinned import")
        else:
            path.parent.mkdir(exist_ok=True)
            path.write_bytes(content)


if __name__ == "__main__":
    main()
