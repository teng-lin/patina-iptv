"""Packaging-only excerpt of tools/screen-sdk/launch_view.py for the offline kit."""
import hashlib
import json
import os
from pathlib import Path
import re
import stat

SURFACES = {3: "render", 4: "screens", 5: "views", 6: "destinations", 7: "presentation"}
SUPPORTED = ", ".join(map(str, list(SURFACES)[:-1])) + f" or {list(SURFACES)[-1]}"
MAX_PLUGIN = 5 * 1024 * 1024  # Same limit as the app.
MAX_MANIFEST = 64 * 1024
FILES = {"manifest.json", "Plugin.js"}
ID = re.compile(r"[a-z0-9]+(?:[._-][a-z0-9]+)*")
SHA256 = re.compile(r"[0-9a-f]{64}")


class Refused(Exception):
    pass


def read_file(folder, name, limit):
    """Read a regular file, relative to an open folder if given, without following links."""
    try:
        fd = os.open(name, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=folder)
    except OSError as error:
        raise Refused(f"cannot open {name} (links are not allowed): {error.strerror}") from error
    with os.fdopen(fd, "rb") as file:
        if not stat.S_ISREG(os.fstat(fd).st_mode):
            raise Refused(f"{name} is not a regular file")
        data = file.read(limit + 1)
    if len(data) > limit:
        raise Refused(f"{name} is larger than {limit} bytes")
    return data


def unique(pairs):
    result = dict(pairs)
    if len(result) != len(pairs):
        raise ValueError("duplicate field")
    return result


def exports(source):
    """Map each exported name to its name inside the bundle."""
    found = {}
    for block in re.findall(r"\bexport\s*\{([^}]*)\}", source):
        for item in filter(None, (part.strip() for part in block.split(","))):
            local, _, public = item.partition(" as ")
            found[(public or local).strip()] = local.strip()
    for name in re.findall(r"\bexport\s+(?:const|let|var|function)\s+([\w$]+)", source):
        found[name] = name
    return found


def check_exports(source, api):
    """Early compatibility check on the bundler's output. The host has the final say."""
    exported, surface = exports(source), SURFACES[api]
    if not {"api", surface} <= exported.keys():
        raise Refused(f"an api {api} Plugin.js must export api and {surface}")
    assigned = r"(?<![\w$.])" + re.escape(exported["api"]) + r"\s*=\s*(\d+)(?![\w.])"
    if api == 7:
        assigned += r"(?=\s*[,;]|\s*$|\s*\n\s*export\b)"
    # Minifiers reuse short names in inner scopes, so other numbers may also appear.
    if str(api) not in re.findall(assigned, source):
        raise Refused(f"Plugin.js must export a literal api = {api}")
    if api == 7:
        if exported.keys() & set(SURFACES.values()) != {surface}:
            raise Refused("Plugin.js must export presentation as its only surface")
        opening = r"(?<![\w$.])" + re.escape(exported[surface]) + r"\s*=\s*\{"
        if not re.search(opening, source):
            raise Refused("Plugin.js must export presentation as an object literal")
    elif api in (4, 5, 6):
        opening = r"(?<![\w$.])" + re.escape(exported[surface]) + r"\s*=\s*(?:Object\.freeze\(\s*)?\{"
        if not re.search(opening, source):
            raise Refused(f"Plugin.js must export {surface} as an object literal, such as {{ movies: (f) => ... }}")


def check_id(name):
    if not isinstance(name, str) or len(name) > 64 or not ID.fullmatch(name):
        raise Refused("the id is not valid: use up to 64 lowercase letters and digits,"
                      " with single . _ or - between them")


def decode(plugin):
    try:
        return plugin.decode()
    except UnicodeDecodeError as error:
        raise Refused("Plugin.js is not UTF-8 text") from error  # The app would ignore it silently.


def load(package, approved):
    """Return (id, exact plugin bytes) once every check has passed."""
    if not SHA256.fullmatch(approved):
        raise Refused("the approved digest must be 64 lowercase hex characters")
    try:
        # abspath drops a trailing slash, which would otherwise follow a link.
        folder = os.open(os.path.abspath(package), os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    except OSError as error:
        raise Refused(f"cannot open the package folder (links are not allowed): {error.strerror}") from error
    try:
        if set(os.listdir(folder)) != FILES:
            raise Refused("the package must hold exactly manifest.json and Plugin.js")
        try:
            manifest = json.loads(read_file(folder, "manifest.json", MAX_MANIFEST).decode(),
                                  object_pairs_hook=unique)
        except (ValueError, RecursionError) as error:
            raise Refused(f"manifest.json is not valid: {error}") from error
        if not isinstance(manifest, dict) or manifest.keys() != {"api", "id", "sha256"}:
            raise Refused("manifest.json must have exactly api, id and sha256")
        api, name = manifest["api"], manifest["id"]
        if type(api) is not int or api not in SURFACES:
            raise Refused(f"this launcher needs api {SUPPORTED}")
        check_id(name)
        plugin = read_file(folder, "Plugin.js", MAX_PLUGIN)
    finally:
        os.close(folder)
    actual = hashlib.sha256(plugin).hexdigest()
    if manifest["sha256"] != actual:
        raise Refused("Plugin.js does not match its manifest")
    if approved != actual:
        raise Refused("Plugin.js is not the approved build")
    check_exports(decode(plugin), api)
    return name, plugin


def pack(source_file, name, out, *, allowed_apis=SURFACES):
    """Create a new package folder from one compiled Plugin.js. Return its api and digest."""
    check_id(name)
    if Path(source_file).name != "Plugin.js":
        raise Refused("supply the compiled Plugin.js that nsh build --split wrote, not its source or bundle.js")
    plugin = read_file(None, source_file, MAX_PLUGIN)
    source = decode(plugin)
    # Only this file is shipped, so any other import would fail inside the app.
    other = re.search(r"""(?:^|;)\s*(?:import|export)\b[^;"'()]*["'](?!nsh(?:/base)?["':])([^"'\n]+)["']""", source, re.M)
    if other or "__nsh_import(" in source:
        raise Refused(f"Plugin.js needs another file ({other[1] if other else 'a second split point'});"
                      " build it as one file that imports only nsh and nsh/base")
    surfaces = exports(source).keys() & set(SURFACES.values())
    if len(surfaces) != 1:
        raise Refused("Plugin.js must export api with one of render (api 3), screens (api 4), views (api 5),"
                      " destinations (api 6) or presentation (api 7),"
                      " not multiple; the unbuilt placeholder has none")
    api = next(key for key, surface in SURFACES.items() if surface in surfaces)
    if api not in allowed_apis:
        raise Refused(f"expected one of APIs {', '.join(map(str, allowed_apis))}")
    check_exports(source, api)
    digest = hashlib.sha256(plugin).hexdigest()
    manifest = json.dumps({"api": api, "id": name, "sha256": digest}) + "\n"
    folder = Path(out)
    try:
        folder.mkdir()
    except FileExistsError as error:
        raise Refused(f"{out} already exists; choose a new folder") from error
    except OSError as error:
        raise Refused(f"cannot create {out}: {error.strerror}") from error
    try:
        (folder / "Plugin.js").write_bytes(plugin)
        (folder / "manifest.json").write_text(manifest, encoding="utf-8")
        load(folder, digest)  # The launcher must accept exactly what was written.
    except BaseException:
        for file in FILES:
            (folder / file).unlink(missing_ok=True)
        folder.rmdir()
        raise
    return api, digest
