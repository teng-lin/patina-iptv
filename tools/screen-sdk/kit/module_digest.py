#!/usr/bin/env python3
"""Record and verify the sources of an app's local pure-TS nshm.

nsh.lock names a local module only by version and path, so an edit to its source
goes unnoticed. This keeps a digest of every module file in nsh.sources.json,
beside nsh.lock.

  module_digest.py digest MODULE_DIR [--expect DIGEST]
      print sha256:<hex>; with --expect, fail if it is not the reviewed one
  module_digest.py write APP_DIR              record every module in nsh.lock
  module_digest.py check APP_DIR [--map MAP]  compare with the record; with a
      bundle.js.map, also check that the bundle was compiled from those files

Exit codes: 0 good, 1 differs from the record, 2 invalid input or module.
Anything the digest would not cover is refused, never skipped.
"""
import argparse
import hashlib
import json
import os
import posixpath
import re
import stat
import sys
from pathlib import Path

LOCK, RECORD = "nsh.lock", "nsh.sources.json"
RUNTIME = {"nsh", "nsh/base"}
MANIFEST_KEYS = {"name", "version", "nsh", "exports", "description", "license", "dependencies"}
NAME = re.compile(r"[a-z0-9][a-z0-9-]*")
SEGMENT = re.compile(r"[A-Za-z0-9_][A-Za-z0-9._-]*")
WINDOWS = re.compile(r"(con|prn|aux|nul|com[0-9]|lpt[0-9])(\..*)?", re.I)
GAP = r"(?:\s|/\*.*?\*/|//[^\n]*\n)*"
# Raw text, comments included: a false alarm is fixed by rewording, a miss is not.
STATIC = re.compile(rf"\b(?:from|import){GAP}(?P<q>[\"'])(?P<spec>[^\"'\n]*)(?P=q)", re.S)
CALL = re.compile(rf"\b(?:import|require){GAP}\({GAP}(?:(?P<q>[\"'])(?P<spec>[^\"'\n]*)(?P=q){GAP}\))?", re.S)
AMBIENT = re.compile(r"///\s*<reference|\bimport\s*\.\s*meta\b|\brequire\s*[.\[]")


class Invalid(Exception):
    pass


def sha(data):
    return hashlib.sha256(data).hexdigest()


def load(data, what):
    def unique(pairs):
        if len({k for k, _ in pairs}) != len(pairs):
            raise Invalid(f"{what}: duplicate key")
        return dict(pairs)
    try:
        value = json.loads(data, object_pairs_hook=unique)
    except ValueError as error:
        raise Invalid(f"{what}: not JSON: {error}") from None
    if not isinstance(value, dict):
        raise Invalid(f"{what}: not a JSON object")
    return value


def read_files(root):
    """Every file under root by portable relative path; each is read once."""
    if root.is_symlink() or not root.is_dir():
        raise Invalid(f"{root}: not a module directory")
    files, seen = {}, set()

    def visit(directory, prefix):
        entries = sorted(os.scandir(directory), key=lambda e: e.name)
        if not entries:
            raise Invalid(f"{prefix or root}: empty directory")
        for entry in entries:
            path = prefix + entry.name
            if not SEGMENT.fullmatch(entry.name) or entry.name.endswith(".") or WINDOWS.fullmatch(entry.name):
                raise Invalid(f"{path!r}: not a portable path")
            if path.lower() in seen:
                raise Invalid(f"{path}: differs from another path only in case")
            seen.add(path.lower())
            mode = entry.stat(follow_symlinks=False).st_mode
            if stat.S_ISDIR(mode):
                visit(entry.path, path + "/")
            elif not stat.S_ISREG(mode):
                raise Invalid(f"{path}: symlink or special file")
            elif not (path == "nsh.json" or path == "LICENSE" or path.endswith((".ts", ".tsx", ".md"))):
                raise Invalid(f"{path}: not part of a pure-TS module")
            else:
                data = Path(entry.path).read_bytes()
                try:
                    data.decode("utf-8")
                except UnicodeDecodeError:
                    raise Invalid(f"{path}: not UTF-8") from None
                if b"\r" in data:
                    raise Invalid(f"{path}: has CR line endings, so its digest would vary by checkout")
                files[path] = data
    visit(root, "")
    return files


def check_import(path, spec, name, files):
    if spec in RUNTIME or spec == name:
        return
    if spec.startswith(("./", "../")):
        target = posixpath.normpath(posixpath.join(posixpath.dirname(path), spec))
        stem = re.sub(r"\.jsx?$", "", target)
        candidates = [target] + [base + end for base in (target, stem)
                                 for end in (".ts", ".tsx", ".d.ts", "/index.ts", "/index.tsx")]
        if any(c in files and c.endswith((".ts", ".tsx")) for c in candidates):
            return
    raise Invalid(f"{path}: import {spec!r} is not nsh, nsh/base or a file of this module")


def read_module(root):
    files = read_files(root)
    if "nsh.json" not in files:
        raise Invalid(f"{root}: no nsh.json")
    manifest = load(files["nsh.json"], "nsh.json")
    name, version, exports = (manifest.get(k) for k in ("name", "version", "exports"))
    unknown = sorted(manifest.keys() - MANIFEST_KEYS)
    if unknown:
        raise Invalid(f"nsh.json: {', '.join(unknown)} not allowed in a pure-TS module")
    if manifest.get("dependencies"):
        raise Invalid("nsh.json: the module must have no dependencies")
    if not isinstance(name, str) or not NAME.fullmatch(name) or not isinstance(version, str) or not version:
        raise Invalid("nsh.json: needs a name and a version")
    if not isinstance(exports, dict) or not exports:
        raise Invalid("nsh.json: needs exports")
    for spec, target in exports.items():
        if spec != name and not spec.startswith(name + "/"):
            raise Invalid(f"nsh.json: export {spec!r} is not under {name!r}")
        if target not in files or not target.endswith((".ts", ".tsx")):
            raise Invalid(f"nsh.json: export {target!r} is not a source file of this module")
    for path, data in files.items():
        if not path.endswith((".ts", ".tsx")):
            continue
        text = data.decode("utf-8")
        if found := AMBIENT.search(text):
            raise Invalid(f"{path}: {found[0]!r} can hide a dependency")
        for pattern in (STATIC, CALL):
            for found in pattern.finditer(text):
                if found["spec"] is None:
                    raise Invalid(f"{path}: import with a computed path")
                check_import(path, found["spec"], name, files)
    hashes = {path: sha(files[path]) for path in sorted(files)}
    # Paths cannot contain spaces or newlines, so this listing is unambiguous.
    listing = "patina-module-v1\n" + "".join(f"{h} {p}\n" for p, h in hashes.items())
    return {"name": name, "version": version, "exports": exports, "digest": "sha256:" + sha(listing.encode()),
            "files": hashes}


def locked_modules(app):
    """The app's modules, all of which nsh.lock must take from a local path."""
    try:
        lock = load((app / LOCK).read_bytes(), LOCK)
    except OSError as error:
        raise Invalid(f"{app / LOCK}: {error.strerror}") from None
    packages = lock.get("packages")
    if lock.get("version") != 2 or not isinstance(packages, list) or not packages:
        raise Invalid(f"{LOCK}: expected version 2 with at least one module")
    out = {}
    for package in packages:
        name, path = (package.get(k) for k in ("name", "path")) if isinstance(package, dict) else (None, None)
        if not isinstance(path, str) or not path or "\\" in path or ":" in path or path.startswith("/"):
            raise Invalid(f"{LOCK}: {name}: not a module at a relative path")
        if set(package) - {"name", "version", "path", "exports"}:
            raise Invalid(f"{LOCK}: {name}: not a pure-TS module")
        module = read_module(app / path)
        if any(package.get(k) != module[k] for k in ("name", "version", "exports")):
            raise Invalid(f"{LOCK}: {name}: name, version or exports differ from its nsh.json; run nsh add again")
        if name in out:
            raise Invalid(f"{LOCK}: {name}: listed twice")
        out[name] = {"path": path, **{k: module[k] for k in ("version", "digest", "files")}}
    return out


def differences(recorded, current):
    for name in sorted(recorded.keys() | current.keys()):
        old, new = recorded.get(name), current.get(name)
        if not isinstance(old, dict) or new is None:
            yield f"{name}: {'not recorded' if new else 'recorded but not in ' + LOCK}"
        elif old != new:
            a, b = old.get("files"), new["files"]
            a = a if isinstance(a, dict) else {}
            changed = [f"{'added' if p not in a else 'removed' if p not in b else 'changed'} {p}"
                       for p in sorted(a.keys() | b.keys()) if a.get(p) != b.get(p)]
            yield f"{name}: " + (", ".join(changed) or "path, version or digest differs from the record")


def map_problems(app, map_file, modules):
    """The map embeds each compiled source, which ties the bundle to the record."""
    try:
        source_map = load(map_file.read_bytes(), map_file.name)
    except OSError as error:
        raise Invalid(f"{map_file}: {error.strerror}") from None
    sources, contents = source_map.get("sources"), source_map.get("sourcesContent")
    if (not isinstance(sources, list) or not isinstance(contents, list) or len(sources) != len(contents)
            or not sources or source_map.get("sourceRoot") or not all(isinstance(s, str) for s in sources + contents)):
        raise Invalid(f"{map_file}: not an nsh source map with embedded sources")
    app = app.resolve()
    roots = {name: (app / module["path"]).resolve() for name, module in modules.items()}
    used = set()
    for source, content in zip(sources, contents):
        full = Path(os.path.normpath(app / source))
        owner = next((n for n, root in roots.items() if full.is_relative_to(root)), None)
        if owner:
            used.add(owner)
            path = full.relative_to(roots[owner]).as_posix()
            if modules[owner]["files"].get(path) != sha(content.encode("utf-8", "surrogatepass")):
                yield f"{owner}: the bundle was compiled from a different {path}"
        elif not full.is_relative_to(app):
            yield f"the bundle contains {source}, from outside the app and its modules"
    for name in sorted(roots.keys() - used):
        yield f"{name}: no source of it is in the bundle"


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest="command", required=True)
    digest = commands.add_parser("digest")
    digest.add_argument("dir", type=Path)
    digest.add_argument("--expect")
    commands.add_parser("write").add_argument("dir", type=Path)
    check = commands.add_parser("check")
    check.add_argument("dir", type=Path)
    check.add_argument("--map", type=Path, action="append", default=[])
    args = parser.parse_args()
    try:
        if args.command == "digest":
            found = read_module(args.dir)["digest"]
            if args.expect is not None and args.expect != found:
                print(f"{args.dir}: is {found}, expected {args.expect}", file=sys.stderr)
                return 1
            print(found)
            return 0
        modules = locked_modules(args.dir)
        record = args.dir / RECORD
        if args.command == "write":
            partial = record.with_name(RECORD + ".tmp")
            partial.write_text(json.dumps({"version": 1, "modules": modules}, indent=2, sort_keys=True) + "\n",
                               encoding="utf-8", newline="\n")
            os.replace(partial, record)
            problems = []
        else:
            if not record.is_file():
                raise Invalid(f"{record}: missing; review the module and run write")
            saved = load(record.read_bytes(), RECORD)
            if saved.get("version") != 1 or not isinstance(saved.get("modules"), dict):
                raise Invalid(f"{RECORD}: unknown format")
            problems = list(differences(saved["modules"], modules))
            for map_file in args.map:
                problems += map_problems(args.dir, map_file, modules)
        for problem in problems:
            print(problem, file=sys.stderr)
        if problems:
            return 1
        for name, module in modules.items():
            print(name, module["digest"])
        return 0
    except (Invalid, OSError, RecursionError) as error:
        print(f"error: {error}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
