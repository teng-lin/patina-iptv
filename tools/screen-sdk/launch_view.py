#!/usr/bin/env python3
"""Package a compiled view, or launch Patina with one trusted, digest-pinned view or none.

This is NOT a sandbox. The digest shows the bytes are the ones you approved.
It says nothing about whether they are safe. See report.md.
"""
import argparse
import hashlib
import ipaddress
import json
import os
from pathlib import Path
import re
import signal
import stat
import subprocess
import sys
import tempfile

# What a view of each API must export besides api.
SURFACES = {3: "render", 4: "screens", 5: "views", 6: "destinations", 7: "presentation"}
SUPPORTED = ", ".join(map(str, list(SURFACES)[:-1])) + f" or {list(SURFACES)[-1]}"
MAX_PLUGIN = 5 * 1024 * 1024  # Same limit as the app.
MAX_MANIFEST = 64 * 1024
MAX_CREDENTIAL_SOURCE = 16 * 1024
MAX_STAGED_CREDENTIAL = 8192
MAX_ROUTES = 64
MAX_ROUTE_LEN = 2048
ROUTE_PATH = re.compile(r"^[A-Za-z0-9._~/-]+$")
ROUTE_QUERY = re.compile(r"^(?:[A-Za-z0-9._~=&,+:/-]|%[0-9A-Fa-f]{2})+$")
FILES = {"manifest.json", "Plugin.js"}
ID = re.compile(r"[a-z0-9]+(?:[._-][a-z0-9]+)*")
SHA256 = re.compile(r"[0-9a-f]{64}")
REFUSED = 125  # Nothing was launched or packaged.

# Every inherited choice of view. PATINA_LAB_SLOTS and PATINA_MIXED_BUNDLE stay.
OVERRIDES = {"PATINA_GUIDE_GALLERY", "PATINA_SHARE_CATALOG", "PATINA_DEV_RELOAD_DIR", "PATINA_DEV_RELOAD_ID",
             "PATINA_TRUST_LOCAL_EXPERIENCE", "PATINA_LOCAL_EXPERIENCE",
             "PATINA_TRUST_LOCAL_VIEW", "PATINA_LOCAL_VIEW", "PATINA_TEST_SPORTS_PLUGIN",
             "PATINA_VIEW_CHOICE_FILE", "PATINA_VIEW_CATALOG_FILE"}
OVERRIDE_PREFIX = "PATINA_SPORTS_"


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


def load(package, approved, *, development=False, required_api=None, allow_presentation=True):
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
        if required_api is not None and api != required_api:
            raise Refused(f"this package must use API {required_api}")
        check_id(name)
        plugin = read_file(folder, "Plugin.js", MAX_PLUGIN)
    finally:
        os.close(folder)
    actual = hashlib.sha256(plugin).hexdigest()
    if manifest["sha256"] != actual:
        raise Refused("Plugin.js does not match its manifest")
    if approved != actual:
        raise Refused("Plugin.js is not the approved build")
    source = decode(plugin)
    if development:
        if api != 5 or package_api(source) != 5:
            raise Refused("development reload requires an API 5 view")
    elif api == 7:
        if not allow_presentation:
            raise Refused("API 7 requires a local startup package without catalog sharing or provider access")
        if package_api(source) != api:
            raise Refused("an api 7 Plugin.js must export presentation")
    else:
        check_exports(source, api)
    return name, plugin


def package_api(source):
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
    check_exports(source, api)
    return api


def pack(source_file, name, out):
    """Create a new package folder from one compiled Plugin.js. Return its api and digest."""
    check_id(name)
    if Path(source_file).name != "Plugin.js":
        raise Refused("supply the compiled Plugin.js that nsh build --split wrote, not its source or bundle.js")
    plugin = read_file(None, source_file, MAX_PLUGIN)
    source = decode(plugin)
    api = package_api(source)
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


def clean_environment():
    return {key: value for key, value in os.environ.items()
            if key not in OVERRIDES and not key.startswith(OVERRIDE_PREFIX)}


def run(command, environment):
    """Run in the foreground, pass on signals, and return the exit status."""
    child, pending = None, []

    def forward(number, _frame):
        if child is None:
            pending.append(number)
        elif child.poll() is None:
            child.send_signal(number)

    # Handled signals return to their defaults in the child, ignored ones would not.
    signals = (signal.SIGINT, signal.SIGTERM, signal.SIGHUP)
    previous = {number: signal.signal(number, forward) for number in signals}
    try:
        try:
            child = subprocess.Popen(command, env=environment)
        except OSError as error:
            raise Refused(f"cannot start {command[0]}: {error.strerror}") from error
        for number in pending:
            child.send_signal(number)
        code = child.wait()
    finally:
        for number, handler in previous.items():
            signal.signal(number, handler)
    return 128 - code if code < 0 else code


def validate_routes(routes):
    """Validate 1..64 unique exact GET-only /path[?query] routes matching the native p8 contract."""
    if not isinstance(routes, list) or not (1 <= len(routes) <= MAX_ROUTES):
        raise ValueError
    seen = set()
    validated = []
    for route in routes:
        if not isinstance(route, str) or not (1 <= len(route) <= MAX_ROUTE_LEN):
            raise ValueError
        if not route.isascii():
            raise ValueError
        if not route.startswith("/") or route.startswith("//"):
            raise ValueError
        path_part, has_query, query_part = route.partition("?")
        if not ROUTE_PATH.fullmatch(path_part) or "//" in path_part:
            raise ValueError
        if any(seg in (".", "..") for seg in path_part.split("/")):
            raise ValueError
        if has_query:
            if not query_part or not ROUTE_QUERY.fullmatch(query_part):
                raise ValueError
        if route in seen:
            raise ValueError
        seen.add(route)
        validated.append(route)
    return validated


def credential(path, name, digest, origin):
    """Bind one locally approved GET-only header and exact route policy to one build and origin.

    Staged native wire format (ASCII, <= 8192 bytes, no trailing LF):
        <header>\\n<value>\\n<compact JSON array of route strings>
    """
    try:
        flags = os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK
        with os.fdopen(os.open(path, flags), "rb") as source:
            meta = os.fstat(source.fileno())
            if not stat.S_ISREG(meta.st_mode) or meta.st_uid != os.getuid() or meta.st_mode & 0o077:
                raise ValueError
            raw = source.read(MAX_CREDENTIAL_SOURCE + 1)
        if len(raw) > MAX_CREDENTIAL_SOURCE:
            raise ValueError
        record = json.loads(raw.decode(), object_pairs_hook=unique)
        if not isinstance(record, dict) or record.keys() != {
            "id", "sha256", "origin", "header", "value", "routes"
        }:
            raise ValueError
        if (record["id"], record["sha256"], record["origin"]) != (name, digest, origin):
            raise ValueError
        key, value = record["header"], record["value"]
        if not re.fullmatch(r"Authorization|X-[A-Za-z0-9]{1,32}-Token", key):
            raise ValueError
        if not re.fullmatch(r"[ -~]{1,4096}", value) or value != value.strip():
            raise ValueError
        routes = validate_routes(record["routes"])
        routes_json = json.dumps(routes, separators=(",", ":"), ensure_ascii=True)
        staged = f"{key}\n{value}\n{routes_json}".encode("ascii")
        if len(staged) > MAX_STAGED_CREDENTIAL:
            raise ValueError
        return staged
    except (ValueError, TypeError, OSError, RecursionError, Refused):
        raise Refused("credential unavailable or outside approved scope") from None


def launch(options, command):
    if options.headless:
        if os.environ.get("PATINA_LAB_SLOTS") != "1" or not os.environ.get("PATINA_MIXED_BUNDLE"):
            raise Refused("--headless needs PATINA_LAB_SLOTS=1 and PATINA_MIXED_BUNDLE")
    environment = clean_environment()
    environment.pop("PATINA_PROVIDER_LAN", None)
    environment.pop("PATINA_PROVIDER_AUTH", None)
    if options.allow_lan_origin:
        raw = options.allow_lan_origin
        match = re.fullmatch(r"https://([0-9.]+)(?::([0-9]{1,5}))?", raw)
        try:
            if not match or options.headless or options.builtin or raw != environment.get("PATINA_PROVIDER_ORIGIN"):
                raise ValueError
            addr = ipaddress.IPv4Address(match[1])
            if not any(addr in ipaddress.ip_network(block) for block in ("10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16")):
                raise ValueError
            if match[2] and (match[2].startswith("0") or int(match[2]) > 65535 or int(match[2]) == 443):
                raise ValueError
        except ValueError:
            raise Refused("LAN approval requires the exact private HTTPS origin") from None
        environment["PATINA_PROVIDER_LAN"] = raw
    if options.credential_file and (options.headless or options.builtin):
        raise Refused("credentials require a reviewed desktop provider")
    if options.share_catalog and options.dev_reload:
        raise Refused("catalog sharing requires a fixed approved build without reload")
    if options.share_catalog and (options.builtin or options.credential_file or options.allow_lan_origin
                                  or environment.get("PATINA_PROVIDER_ORIGIN")):
        raise Refused("catalog sharing requires a trusted local package without provider access")
    if options.builtin:
        if options.dev_reload:
            raise Refused("development reload requires --package")
        if options.approved or options.trust:
            raise Refused("--builtin takes no digest and no trust")
        environment.pop("PATINA_PROVIDER_ORIGIN", None)
        print("launching the built-in view", file=sys.stderr)
        return run(command, environment)
    if not options.trust:
        raise Refused("this code gets the app's access; pass --trust-local to accept that")
    if not options.approved:
        raise Refused("--expect-sha256 is required")
    if options.dev_reload and (options.headless or options.credential_file or options.allow_lan_origin
                               or environment.get("PATINA_PROVIDER_ORIGIN")):
        raise Refused("development reload needs a local desktop view without provider access")
    allow_presentation = not (options.share_catalog or options.credential_file or options.allow_lan_origin
                              or environment.get("PATINA_PROVIDER_ORIGIN"))
    name, plugin = load(options.package, options.approved, development=options.dev_reload,
                        allow_presentation=allow_presentation)
    if options.share_catalog:
        environment["PATINA_SHARE_CATALOG"] = "1"
    # mkdtemp makes the folder private to this user (0700).
    provider = not options.headless and sys.platform == "linux" and environment.get("PATINA_PROVIDER_ORIGIN")
    if environment.get("PATINA_PROVIDER_ORIGIN") and not provider:
        raise Refused("provider transport requires the Linux desktop lab")
    if options.credential_file and not provider:
        raise Refused("credentials require an explicit Linux provider origin")
    with tempfile.TemporaryDirectory(prefix="patina-view-", dir="/dev/shm" if provider else None) as staged:
        path = Path(staged, "Plugin.js")
        with open(os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o400), "wb") as file:
            file.write(plugin)
        if options.headless:
            environment["PATINA_TEST_SPORTS_PLUGIN"] = str(path)
        else:
            if provider:
                if options.credential_file:
                    data = credential(options.credential_file, name, options.approved, provider)
                    auth = Path(staged, "credential")
                    with open(os.open(auth, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o400), "wb") as file:
                        file.write(data)
                    environment["PATINA_PROVIDER_AUTH"] = "1"
                (Path(staged) / "audio").mkdir(mode=0o700)
                environment["GIO_USE_VFS"] = "local"
                # NSH can only reach the process-local relay. Keep that hop local.
                for key in ("ALL_PROXY", "HTTPS_PROXY", "HTTP_PROXY"):
                    environment.pop(key, None)
                    environment.pop(key.lower(), None)
                environment["GIO_USE_PROXY_RESOLVER"] = "dummy"
            environment["PATINA_TRUST_LOCAL_VIEW"] = "1"
            environment["PATINA_LOCAL_VIEW"] = str(path)
        print(f"launching with {name} {options.approved[:12]}", file=sys.stderr)
        if options.dev_reload:
            # The editor checks this lock before publishing. An abandoned
            # directory after a killed launcher is no longer a live session.
            import fcntl

            directory = path.parent.resolve()
            directory.chmod(0o700)
            environment["PATINA_DEV_RELOAD_DIR"] = str(directory)
            environment["PATINA_DEV_RELOAD_ID"] = name
            with (directory / "session").open("xb") as session:
                os.fchmod(session.fileno(), 0o400)
                session.write(name.encode("ascii"))
                session.flush()
                fcntl.flock(session, fcntl.LOCK_EX)
                print(f"development reload session {directory}", file=sys.stderr, flush=True)
                return run(command, environment)
        return run(command, environment)


def main(arguments):
    # Split by hand so nothing after -- is ever read as our own option.
    split = arguments.index("--") if "--" in arguments else len(arguments)
    own, command = arguments[:split], arguments[split + 1:]
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False,
                                     usage="\n  %(prog)s --pack Plugin.js --id ID --out NEW_DIR"
                                           "\n  %(prog)s --package DIR --expect-sha256 HEX --trust-local"
                                           " [--headless | --dev-reload] -- COMMAND [ARG ...]"
                                           "\n  %(prog)s --builtin [--headless] -- COMMAND [ARG ...]")
    view = parser.add_mutually_exclusive_group(required=True)
    view.add_argument("--package", help="folder with manifest.json and Plugin.js")
    view.add_argument("--builtin", action="store_true", help="roll back: no trust, no local view")
    view.add_argument("--pack", metavar="Plugin.js",
                      help="package one compiled view and print its digest; launches nothing")
    parser.add_argument("--id", help="with --pack: name of the view, such as demo.view")
    parser.add_argument("--out", metavar="NEW_DIR", help="with --pack: folder to create")
    parser.add_argument("--expect-sha256", dest="approved", metavar="HEX",
                        help="digest you approved, kept outside the package")
    parser.add_argument("--trust-local", dest="trust", action="store_true",
                        help="accept that the view is not sandboxed")
    parser.add_argument("--allow-lan-origin", help="approve only this exact private HTTPS IPv4 origin")
    parser.add_argument("--credential-file", help="private header bound to package digest, id and origin")
    parser.add_argument("--share-catalog", action="store_true",
                        help="grant local views independent catalog and playback offers for this session")
    parser.add_argument("--dev-reload", action="store_true",
                        help="open a private API 5 debug session for explicit approvals via reload_view.py")
    parser.add_argument("--headless", action="store_true",
                        help="for the test executable: PATINA_TEST_SPORTS_PLUGIN, no trust variable")
    options = parser.parse_args(own)
    packing = options.pack is not None
    if packing and (options.share_catalog or options.dev_reload or options.allow_lan_origin or options.credential_file or split < len(arguments)
                    or options.approved or options.trust or options.headless):
        parser.error("--pack takes only --id and --out")
    if packing and not (options.id and options.out):
        parser.error("--pack needs --id and --out")
    if not packing and (options.id is not None or options.out is not None):
        parser.error("--id and --out go with --pack")
    if not packing and not command:
        parser.error("put the command after --")
    try:
        if packing:
            api, digest = pack(options.pack, options.id, options.out)
            print(f"created {options.out} (api {api}). Keep this digest outside the folder.", file=sys.stderr)
            print(digest)
            return 0
        return launch(options, command)
    except (Refused, OSError) as error:
        print(f"refused: {error}", file=sys.stderr)
        return REFUSED


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
