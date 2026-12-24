"""Linux development gallery. Only pinned, reviewed code can reach the engine."""
from contextlib import contextmanager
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
import time
import urllib.error
import urllib.request
import zipfile

# Keep the full artifact pinned, but restrict discovery, restore and direct loads.
ENABLED_GUIDES = frozenset({"lab.cinema", "lab.uhf"})

# The published guides.json as (tag, bytes, sha256). Set it in source only after
# verifying the public assets. None leaves the check and release downloads off.
CATALOG = None
RELEASES = "https://github.com/teng-lin/patina-plugins/releases/download/"
URL = "https://nightly.link/teng-lin/patina-plugins/actions/runs/51495918708/guide-packages.zip"
ARTIFACT = "b6506ba11040b4cea3c9738021f3d707d7f4bace3782b45ead2402d24f7794b2"
MAX_BYTES = 2 * 1024 * 1024
VERSION = r"[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9a-z]+(?:\.[0-9a-z]+)*)?"
MAX_CATALOG = 64 * 1024
CATALOG_SECONDS = 15


def checked(raw, digest):
    if hashlib.sha256(raw).hexdigest() != digest:
        raise ValueError("unexpected gallery content")
    return raw


def release():
    """The pinned release as (version, base URL), or None. Never contacts it."""
    if CATALOG is None:
        return None
    tag, size, digest = CATALOG
    match = re.fullmatch("guides-v(" + VERSION + ")", tag)
    if not match or not 0 < size <= MAX_CATALOG or not re.fullmatch("[0-9a-f]{64}", digest):
        raise ValueError("invalid catalog pin")
    return match[1], RELEASES + tag + "/"


def check_published(catalog):
    """Confirm that the pinned release publishes exactly the embedded pins.

    The reply can only agree or fail. It never supplies a guide, digest or URL.
    """
    if release() is None:
        raise ValueError("no published catalog")
    tag, size, digest = CATALOG
    deadline = time.monotonic() + CATALOG_SECONDS
    data = b""
    with urllib.request.urlopen(release()[1] + "guides.json", timeout=6) as response:
        # A socket timeout restarts with every packet, so also bound the total.
        while len(data) <= size and (part := response.read1(size + 1 - len(data))):
            data += part
            if time.monotonic() >= deadline:
                raise TimeoutError("gallery catalog took too long")
    published = json.loads(checked(data, digest))

    def enabled(source):
        return [{k: v for k, v in item.items() if k not in ("previousSha256", "previousVersion")}
                for item in source["plugins"] if item["id"] in ENABLED_GUIDES]

    if (published["release"], published["schema"], published["sdk"], enabled(published)) != (
            tag, catalog["schema"], catalog["sdk"], enabled(catalog)):
        raise ValueError("published catalog does not match the embedded pins")


def release_package(item):
    name = item["file"]
    size = item["bytes"]
    # Leave time for the pinned mirror within the host's 30-second deadline.
    try:
        response = urllib.request.urlopen(release()[1] + name, timeout=6)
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
    package = release_package(item) if release() else None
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
    if any(not re.fullmatch(VERSION, item[k]) for k in ("version", "previousVersion") if k in item):
        raise ValueError("invalid gallery version")
    return hashes


def lookup(root, hashes):
    # Publication of the current pin is the commit point, even if a killed
    # worker left the earlier file behind.
    for digest in hashes:
        code = cached(root / (digest + ".js"), digest)
        if code is not None:
            return code, digest != hashes[0]
    return None, False


def index_row(root, key, item, hashes):
    row = {"id": key, "title": item["name"].replace("-News", " + Pressroom"),
           "installed": False, "updateAvailable": False, "rollbackAvailable": False}
    # Versions are labels from the embedded catalog. Digests decide what is what.
    if "version" in item:
        row["version"] = item["version"]
    if not root.exists():
        return row
    # Read both files under one lock so a change cannot land between them.
    with locked(root):
        code, previous = lookup(root, hashes)
        rollback = code is not None and not previous and lookup(root, hashes[1:])[0] is not None
    row.update(installed=code is not None, updateAvailable=previous, rollbackAvailable=rollback)
    label = "previousVersion" if previous else "version"
    if code is not None and label in item:
        row["installedVersion"] = item[label]
    if rollback and "previousVersion" in item:
        row["previousVersion"] = item["previousVersion"]
    return row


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
    match = re.fullmatch(r"Gallery-(?:(cached|remove|update|rollback)-)?([a-z-]+)\.js", request)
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
    if key in ("index", "check") and action is None:
        if key == "check":
            check_published(catalog)
        rows = [index_row(root, k, item, versions[k]) for k, item in items.items()]
        source = "export const entries = " + json.dumps(rows) + ";"
        if release():
            source += "export const release = " + json.dumps(release()[0]) + ";"
        return source.encode()

    item = items[key]
    hashes = versions[key]
    if action == "remove":
        # Remove the fallback first so an interrupted removal cannot downgrade.
        if root.exists():
            with locked(root):
                for digest in reversed(hashes):
                    (root / (digest + ".js")).unlink(missing_ok=True)
        return b"export const removed = true;"

    if action == "rollback":
        if not root.exists():
            raise ValueError("no verified rollback available")
        with locked(root):
            code, previous = lookup(root, hashes)
            earlier, _ = lookup(root, hashes[1:])
            if code is None or previous or earlier is None:
                raise ValueError("no verified rollback available")
            # Lookup prefers the current file, so removing it is the commit point.
            (root / (hashes[0] + ".js")).unlink()
        return earlier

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
            # Keep the previous file for an offline rollback. Remove clears both.
            temp.replace(root / (hashes[0] + ".js"))
    return code


if __name__ == "__main__":
    data = Path(os.environ.get("XDG_DATA_HOME") or Path.home() / ".local/share")
    sys.stdout.buffer.write(serve(sys.argv[1], json.loads(sys.argv[2]), data / "iptv-rs/guide-gallery"))
