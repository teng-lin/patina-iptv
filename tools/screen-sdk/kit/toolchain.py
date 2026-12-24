"""Fetch the pinned NSH release and TypeScript compiler into a private cache.

toolchain.json holds the SHA-256 of every archive and of the program inside it.
An archive that does not match is discarded before anything is unpacked or run.
"""
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import platform
import shutil
import subprocess
import sys
import tarfile
import tempfile
import urllib.request

PINS = Path(__file__).resolve().parent / "toolchain.json"
NEEDED = 700 * 1024 * 1024
LIMIT = 300 * 1024 * 1024


class Unavailable(Exception):
    """A plain sentence for someone who does not know these tools."""


def host():
    arch = {"x86_64": "x64", "amd64": "x64", "aarch64": "arm64"}.get(platform.machine().lower(), platform.machine())
    return f"{sys.platform}-{arch}"


def cache():
    if os.environ.get("PATINA_GUIDE_TOOLS"):
        return Path(os.environ["PATINA_GUIDE_TOOLS"]).expanduser().absolute()
    base = (Path.home() / "Library/Caches" if sys.platform == "darwin"
            else Path(os.environ.get("XDG_CACHE_HOME") or Path.home() / ".cache"))
    return base / "patina-guide"


def pins(path=PINS):
    data = json.loads(path.read_text(encoding="utf-8"))
    chosen = {tool: data[tool]["platforms"].get(host()) for tool in ("nsh", "typescript")}
    if not all(chosen.values()):
        raise Unavailable(f"There are no ready-made tools for this computer ({host()}). "
                          "Use Linux or macOS on a 64-bit Intel, AMD or ARM processor.")
    return data, chosen


def digest(path):
    value = hashlib.sha256()
    with path.open("rb") as file:
        while block := file.read(1 << 20):
            value.update(block)
    return value.hexdigest()


def matches(path, wanted):
    return path.is_file() and not path.is_symlink() and os.access(path, os.X_OK) and digest(path) == wanted


def places(root, data):
    return (root / f"nsh-{data['nsh']['version']}-{host()}",
            root / f"typescript-{data['typescript']['version']}-{host()}")


def installed(root=None, path=PINS):
    """Return (nsh, tsc) when both programs still have their pinned bytes, else None."""
    try:
        data, chosen = pins(path)
    except Unavailable:
        return None
    nsh, typescript = places(root or cache(), data)
    cli, tsc = nsh / "bin/nsh", typescript / "package/lib/tsc"
    ready = (matches(cli, chosen["nsh"][2]) and matches(tsc, chosen["typescript"][2])
             and (nsh / "runtime/web/nsh.js").is_file())
    return (cli, tsc) if ready else None


def download(url, wanted, target, say):
    say(f"  Downloading {url.rsplit('/', 1)[-1]}")
    value, size = hashlib.sha256(), 0
    try:
        with urllib.request.urlopen(url, timeout=60) as response, target.open("xb") as file:
            while block := response.read(1 << 20):
                size += len(block)
                if size > LIMIT:
                    raise Unavailable(f"{url} is larger than expected, so it was thrown away.")
                value.update(block)
                file.write(block)
    except OSError as error:
        hint = (" On a Mac with Python from python.org, run its Install Certificates command first."
                if "CERTIFICATE" in str(error) else " Check the internet connection and run this again.")
        raise Unavailable(f"Could not download {url} ({error}).{hint}") from error
    if value.hexdigest() != wanted:
        raise Unavailable(f"{url} is not the file this kit was tested with, so it was thrown away "
                          "unopened. Please report this.")


def unpack(archive, folder, prefixes, strip=""):
    """Unpack plain files below the given prefixes. Links and unsafe names are refused."""
    with tarfile.open(archive, "r:gz") as tar:
        for item in tar:
            name = item.name.removeprefix("./")
            if item.isdir() or not name.startswith(prefixes):
                continue
            path = PurePosixPath(name.removeprefix(strip))
            if not item.isfile() or path.is_absolute() or ".." in path.parts:
                raise Unavailable(f"{archive.name} holds an unexpected entry, so it was thrown away.")
            out = folder / path
            out.parent.mkdir(parents=True, exist_ok=True)
            with tar.extractfile(item) as source, out.open("xb") as target:
                shutil.copyfileobj(source, target)
            out.chmod(0o755 if item.mode & 0o100 else 0o644)


def replace(staged, final):
    # Only this module's own versioned folder is ever replaced.
    if final.exists():
        shutil.rmtree(final)
    staged.rename(final)


def install(root=None, path=PINS, say=print):
    """Return (nsh, tsc), downloading whatever is missing or damaged."""
    root = root or cache()
    data, chosen = pins(path)
    ready = installed(root, path)
    if ready:
        return ready
    root.mkdir(parents=True, exist_ok=True)
    if shutil.disk_usage(root).free < NEEDED:
        raise Unavailable(f"Free about {NEEDED >> 20} MB of disk space for {root}, then run this again.")
    say(f"Getting the building tools (once, about 150 MB, kept in {root})")
    nsh, typescript = places(root, data)
    with tempfile.TemporaryDirectory(prefix=".partial-", dir=root) as temp:
        work = Path(temp)
        if not matches(typescript / "package/lib/tsc", chosen["typescript"][2]):
            name, wanted, program = chosen["typescript"]
            download(data["typescript"]["url"] + name, wanted, work / "ts.tgz", say)
            unpack(work / "ts.tgz", work / "ts", ("package/",))
            if not matches(work / "ts/package/lib/tsc", program):
                raise Unavailable("The TypeScript archive holds an unexpected program, so it was thrown away.")
            replace(work / "ts", typescript)
        if not (matches(nsh / "bin/nsh", chosen["nsh"][2]) and (nsh / "runtime/web/nsh.js").is_file()):
            name, wanted, program = chosen["nsh"]
            web, web_wanted = data["nsh"]["web"]
            download(data["nsh"]["url"] + name, wanted, work / "nsh.tgz", say)
            download(data["nsh"]["url"] + web, web_wanted, work / "web.tgz", say)
            # The desktop runtimes need system libraries. The browser preview does not.
            unpack(work / "nsh.tgz", work / "nsh", ("nsh/bin/nsh", "nsh/LICENSE", "nsh/README"), "nsh/")
            unpack(work / "web.tgz", work / "nsh", ("nsh/runtime/web/", "nsh/components/"), "nsh/")
            if not matches(work / "nsh/bin/nsh", program):
                raise Unavailable("The NSH archive holds an unexpected program, so it was thrown away.")
            replace(work / "nsh", nsh)
    ready = installed(root, path)
    if not ready:
        raise Unavailable(f"The tools in {root} are incomplete. Run this again.")
    return ready


def runs(cli, path=PINS):
    data = json.loads(path.read_text(encoding="utf-8"))["nsh"]
    wanted = f"nsh {data['version']} ({data['commit'][:7]})"
    try:
        result = subprocess.run([cli, "--version"], text=True, capture_output=True, timeout=30)
        answer = result.stdout.strip() or result.stderr.strip()
    except OSError as error:
        answer = str(error)
    if answer != wanted:
        raise Unavailable("The building tools do not run on this computer. On Linux they need a system "
                          f"about as new as Ubuntu 24.04. Details: {answer}")
