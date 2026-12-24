"""Linux development gallery. Only pinned, reviewed code can reach the engine."""
from contextlib import contextmanager, suppress
import fcntl
import hashlib
import io
import json
import os
from pathlib import Path
import re
import ssl
import stat
import sys
import tempfile
import urllib.error
import urllib.request
import zipfile

# Keep the full artifact pinned, but restrict discovery, restore and direct loads.
ENABLED_GUIDES = frozenset({"lab.cinema", "lab.uhf"})

# Enable in source only after the public prerelease assets have been verified.
RELEASE_ENABLED = False
RELEASE = "https://github.com/teng-lin/patina-plugins/releases/download/guides-v0.1.0-alpha.1/"
URL = "https://nightly.link/teng-lin/patina-plugins/actions/runs/51495918708/guide-packages.zip"
ARTIFACT = "b6506ba11040b4cea3c9738021f3d707d7f4bace3782b45ead2402d24f7794b2"
MAX_BYTES = 2 * 1024 * 1024


def checked(raw, digest):
    if hashlib.sha256(raw).hexdigest() != digest:
        raise ValueError("unexpected gallery content")
    return raw


def release_package(item):
    name = item["file"]
    size = item["bytes"]
    # Leave time for the pinned mirror within the host's 30-second deadline.
    try:
        response = urllib.request.urlopen(RELEASE + name, timeout=6)
    except urllib.error.HTTPError as error:
        error.close()
        if error.code in (404, 408, 410, 429) or 500 <= error.code < 600:
            return None
        raise
    except urllib.error.URLError as error:
        if isinstance(error.reason, ssl.SSLError):
            raise
        return None
    except (TimeoutError, ConnectionError):
        return None

    # Once a response opens, any read or integrity failure is terminal.
    with response:
        package = response.read(size + 1)
    if len(package) != size:
        raise ValueError("unexpected gallery asset size")
    return package


def merged_package(item):
    with urllib.request.urlopen(URL, timeout=20) as response:
        data = checked(response.read(MAX_BYTES + 1), ARTIFACT)
    with zipfile.ZipFile(io.BytesIO(data)) as outer:
        return outer.read(item["file"])


def checked_code(stream, digest):
    # Match the native worker's size and UTF-8 checks before publication.
    code = stream.read(MAX_BYTES + 1)
    if not 0 < len(code) <= MAX_BYTES:
        raise ValueError("invalid gallery module size")
    checked(code, digest)
    code.decode("utf-8")
    return code


def download(item):
    if not re.fullmatch(r"[a-z0-9-]+\.zip", item["file"]) or not 0 < item["bytes"] <= MAX_BYTES:
        raise ValueError("invalid gallery asset")
    package = release_package(item) if RELEASE_ENABLED else None
    if package is None:
        package = merged_package(item)
    checked(package, item["archiveSha256"])
    with zipfile.ZipFile(io.BytesIO(package)) as archive:
        if json.loads(archive.read("manifest.json")) != {k: item[k] for k in ("id", "sha256", "api")}:
            raise ValueError("invalid manifest")
        with archive.open("Plugin.js") as stream:
            return checked_code(stream, item["sha256"])


def cached(path, digest):
    try:
        fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
        with os.fdopen(fd, "rb") as stream:
            if not stat.S_ISREG(os.fstat(fd).st_mode):
                return None
            return checked_code(stream, digest)
    except (OSError, ValueError):
        return None


def pins(item):
    # Only the embedded catalog can authorize the earlier version. Never
    # discover versions by scanning local files or reading cache metadata.
    hashes = [item["sha256"]]
    if "previousSha256" in item:
        hashes.append(item["previousSha256"])
    if item["api"] != 5 or any(not re.fullmatch("[0-9a-f]{64}", h) for h in hashes):
        raise ValueError("invalid gallery pin")
    return hashes


def lookup(root, hashes):
    # Publication of the current pin is the commit point, even if a killed
    # worker left the earlier file behind.
    for digest in hashes:
        code = cached(root / (digest + ".js"), digest)
        if code is not None:
            return code, digest != hashes[0]
    return None, False


def check_folder(folder):
    try:
        info = folder.lstat()
    except FileNotFoundError:
        return
    if not stat.S_ISDIR(info.st_mode) or info.st_uid != os.getuid() or info.st_mode & 0o022:
        raise ValueError("unsafe gallery folder")


@contextmanager
def locked(root):
    # Linux launches a separate worker per chunk. Serialize cache operations,
    # but release the directory lock during network I/O.
    fd = os.open(root, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        fcntl.flock(fd, fcntl.LOCK_EX)
        yield
    finally:
        os.close(fd)


def installed(root, hashes):
    if not root.exists():
        return None, False
    # Read both paths under one lock so an update cannot move between
    # the current and previous checks and look like an empty cache.
    with locked(root):
        return lookup(root, hashes)


def serve(request, catalog, root):
    match = re.fullmatch(r"Gallery-(?:(cached|remove|update)-)?([a-z-]+)\.js", request)
    if not match:
        raise ValueError("unknown request")
    action, key = match.groups()
    check_folder(root.parent)
    check_folder(root)
    items = {item["id"][4:]: item for item in catalog["plugins"]
             if item["id"] in ENABLED_GUIDES}
    versions = {k: pins(v) for k, v in items.items()}
    hashes = [h for group in versions.values() for h in group]
    if len(set(hashes)) != len(hashes):
        raise ValueError("ambiguous gallery pin")
    if key == "index" and action is None:
        rows = []
        for k, item in items.items():
            code, update = installed(root, versions[k])
            rows.append({"id": k, "title": item["name"].replace("-News", " + Pressroom"),
                         "installed": code is not None, "updateAvailable": update})
        return b"export const entries = " + json.dumps(rows).encode() + b";"

    item = items[key]
    hashes = versions[key]
    if action == "remove":
        # Remove the fallback first so an interrupted removal cannot downgrade.
        if root.exists():
            with locked(root):
                for digest in reversed(hashes):
                    (root / (digest + ".js")).unlink(missing_ok=True)
        return b"export const removed = true;"

    code, update = installed(root, hashes)
    if action == "update":
        if not update:
            raise ValueError("no verified update available")
    elif code is not None:
        return code
    elif action == "cached":
        raise ValueError("local package unavailable")

    code = download(item)
    root.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
    check_folder(root.parent)
    root.mkdir(mode=0o700, exist_ok=True)
    check_folder(root)
    with tempfile.TemporaryDirectory(dir=root) as folder:
        temp = Path(folder) / "download"
        temp.write_bytes(code)
        temp.chmod(0o600)
        with locked(root):
            if update and not lookup(root, hashes)[1]:
                raise ValueError("installation changed during update")
            temp.replace(root / (hashes[0] + ".js"))
            if update:
                # Publication succeeded. A leftover previous pin is harmless
                # and Remove cleans up both versions.
                with suppress(OSError):
                    (root / (hashes[1] + ".js")).unlink()
    return code


if __name__ == "__main__":
    data = Path(os.environ.get("XDG_DATA_HOME") or Path.home() / ".local/share")
    sys.stdout.buffer.write(serve(sys.argv[1], json.loads(sys.argv[2]), data / "iptv-rs/guide-gallery"))
