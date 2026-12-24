"""Linux development gallery. Only pinned, reviewed code can reach the engine."""
import hashlib
import io
import json
import os
from pathlib import Path
import re
import stat
import sys
import tempfile
import urllib.request
import zipfile

URL = "https://nightly.link/teng-lin/patina-plugins/actions/runs/51484231867/guide-packages.zip"
ARTIFACT = "2402468aeb2836e742485f423abc2e22d6349a60917a4edf72877bc9ace4f317"
MAX_BYTES = 2 * 1024 * 1024


def checked(raw, digest):
    if hashlib.sha256(raw).hexdigest() != digest:
        raise ValueError("unexpected gallery content")
    return raw


def download(item):
    with urllib.request.urlopen(URL, timeout=20) as response:
        data = checked(response.read(MAX_BYTES + 1), ARTIFACT)
    with zipfile.ZipFile(io.BytesIO(data)) as outer:
        package = checked(outer.read(item["file"]), item["archiveSha256"])
    with zipfile.ZipFile(io.BytesIO(package)) as archive:
        if json.loads(archive.read("manifest.json")) != {k: item[k] for k in ("id", "sha256", "api")}:
            raise ValueError("invalid manifest")
        return checked(archive.read("Plugin.js"), item["sha256"])


def cached(path, item):
    try:
        fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
        with os.fdopen(fd, "rb") as stream:
            if not stat.S_ISREG(os.fstat(fd).st_mode):
                return None
            return checked(stream.read(MAX_BYTES + 1), item["sha256"])
    except (OSError, ValueError):
        return None


def serve(request, catalog, root):
    match = re.fullmatch(r"Gallery-([a-z-]+)\.js", request)
    if not match:
        raise ValueError("unknown request")
    key = match[1]
    if root.is_symlink():
        raise ValueError("unsafe gallery folder")
    if root.exists():
        info = root.stat()
        if not stat.S_ISDIR(info.st_mode) or info.st_uid != os.getuid() or info.st_mode & 0o022:
            raise ValueError("unsafe gallery folder")
    items = {item["id"][4:]: item for item in catalog["plugins"]}
    def path(item):
        return root / (item["sha256"] + ".js")
    if key == "index":
        rows = [{"id": k, "title": v["name"].replace("-News", " + Pressroom"),
                 "installed": cached(path(v), v) is not None} for k, v in items.items()]
        return b"export const entries = " + json.dumps(rows).encode() + b";"
    local = key.startswith("cached-")
    item = items[key.removeprefix("cached-")]
    target = path(item)
    code = cached(target, item)
    if code is None:
        if local:
            raise ValueError("local package unavailable")
        code = download(item)
        root.mkdir(mode=0o700, parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(dir=root) as folder:
            temp = Path(folder) / "download"
            temp.write_bytes(code)
            temp.chmod(0o600)
            temp.replace(target)
    return code


if __name__ == "__main__":
    data = Path(os.environ.get("XDG_DATA_HOME") or Path.home() / ".local/share")
    sys.stdout.buffer.write(serve(sys.argv[1], json.loads(sys.argv[2]), data / "iptv-rs/guide-gallery"))
