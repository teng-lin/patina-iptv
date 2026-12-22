# Temporary meow-dns dependency patch

Patina uses meow-proxy 0.31.2 for the VPN engine. Its meow-dns dependency
requires maxminddb 0.27, which is affected by [RUSTSEC-2026-0712](https://rustsec.org/advisories/RUSTSEC-2026-0712.html).
The patched version is outside that requirement.

The library comes from the [published 0.31.2 archive](https://crates.io/api/v1/crates/meow-dns/0.31.2/download).
The importer checks the original Cargo.lock SHA-256 before reading the archive.
It omits upstream test suites, test targets and development dependencies.
The only change to runtime dependencies pins maxminddb to =0.33.0 with mmap.
The MIT [license](https://github.com/meow-rs/meow-rs/blob/8563fc98ca955051ac690f85bf7922bc256e7444/LICENSE)
comes from the upstream source revision.

Run the following from the workspace root to verify the library and manifest.
Omit --check to reproduce them.

    python3 vendor/meow-dns/import.py --check ~/.cargo/registry/cache/*/meow-dns-0.31.2.crate

When a published meow stack allows a patched maxminddb, remove this directory,
the workspace patch and exclusion, and the notice and validation-plan references.
Regenerate the workspace lock, run cargo deny and run the tunnel tests.
