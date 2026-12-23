r"""Run a Linux mixed-screens debug build with a local Sports layout picker.

With the pinned mpv runtime on LD_LIBRARY_PATH and a trusted patina-plugins
checkout, use a package directory already populated by gallery.py fetch.

    python3 tools/sports-layouts/launch.py --app target/debug/iptv-app \
        --catalog ../patina-plugins/catalog/index.json --packages ./layouts \
        --choice ./sports-choice.txt --trust-local-code

Choose a layout in Settings > Sports and rerun this command after quitting.
A new preference starts on embedded Matchday. Classic is always available.
Omit --trust-local-code for built-ins only. External JS runs with app access.
Use an independently trusted index. A digest alone cannot establish trust.
"""

import argparse
import hashlib
import json
import mmap
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile


def read(path, limit):
    if path.is_symlink() or not path.is_file():
        raise ValueError(f"expected a regular file at {path}")
    with path.open("rb") as stream:
        data = stream.read(limit + 1)
    if len(data) > limit:
        raise ValueError(f"oversized file at {path}")
    return data


def unique(pairs):
    obj = dict(pairs)
    if len(obj) != len(pairs):
        raise ValueError("duplicate JSON field")
    return obj


def compatible(api, geometry):
    if type(api) is not int or not isinstance(geometry, str):
        return False
    if api == 1:
        return geometry in {"rail", "grid", "lanes", "list", "cards"}
    if api != 2:
        return False
    if geometry in {"list", "cards"}:
        return True
    rows = geometry.removeprefix("rows:").split("|")
    return (
        geometry.startswith("rows:")
        and "0" in geometry
        and len(rows) <= 8
        and all(
            re.fullmatch("[0-7](,[0-7])*", row) and row.split(",") == sorted(set(row.split(",")))
            for row in rows
        )
    )


def package(folder, entry):
    if folder.is_symlink():
        raise ValueError("linked package")
    manifest = json.loads(read(folder / "manifest.json", 65536), object_pairs_hook=unique)
    pin = entry["manifest"]
    if (
        manifest != pin
        or not isinstance(pin, dict)
        or set(pin) != {"id", "api", "geometry", "sha256"}
        or not isinstance(pin["id"], str)
        or ".." in pin["id"]
        or not re.fullmatch("[a-z0-9][a-z0-9._-]{0,63}", pin["id"])
        or type(manifest["api"]) is not int
        or not compatible(pin["api"], pin["geometry"])
    ):
        raise ValueError("manifest mismatch")
    code = read(folder / "Plugin.js", 5 * 1024**2)
    if (
        not code
        or type(entry["bytes"]) is not int
        or len(code) != entry["bytes"]
        or hashlib.sha256(code).hexdigest() != pin["sha256"]
    ):
        raise ValueError("size or digest mismatch")
    code.decode("utf-8")
    return code


def prepare(args, work):
    root = args.packages
    if root.is_symlink() or args.catalog.resolve().is_relative_to(root.resolve()):
        raise ValueError("keep the trusted index separate from downloaded packages")
    index = json.loads(read(args.catalog, 1024**2), object_pairs_hook=unique)
    if (
        not isinstance(index, dict)
        or type(index.get("schema")) is not int
        or index["schema"] != 1
        or not isinstance(index.get("layouts"), dict)
    ):
        raise ValueError("expected gallery schema 1")

    choice = args.choice.absolute()
    choice.parent.mkdir(parents=True, exist_ok=True)
    if not choice.exists() and not choice.is_symlink():
        with choice.open("x", encoding="ascii") as stream:
            stream.write("matchday\n")
    selected = read(choice, 65).removesuffix(b"\n") if choice.lstat().st_size <= 65 else b""
    geometry = "grid" if selected == b"matchday" else ""
    plugin = ""
    rows = ["matchday\tMatchday\n"]
    labels = {"matchday", "classic"}
    layouts = index["layouts"] if args.trust_local_code else {}
    for key, entry in layouts.items():
        if key in ("classic", "matchday"):
            continue
        if not re.fullmatch("[a-z][a-z0-9_-]{0,63}", key):
            raise ValueError("invalid catalog key")
        folder = root / key
        if not folder.is_dir():
            continue
        try:
            code = package(folder, entry)
        except (OSError, ValueError, KeyError, TypeError, RecursionError) as error:
            print(f"Skipping {key}: {error}", file=sys.stderr)
            continue
        name = entry.get("name")
        if (
            not isinstance(name, str)
            or not 1 <= len(name) <= 64
            or name != name.strip()
            or not name.isprintable()
            or name.lower() in labels
            or len(rows) >= 64
        ):
            raise ValueError(f"invalid catalog label or too many layouts at {key}")
        labels.add(name.lower())
        rows.append(f"{key}\t{name}\n")
        if selected == key.encode():
            # The app opens this private snapshot, never the mutable download.
            plugin = work / "Plugin.js"
            plugin.write_bytes(code)
            geometry = entry["manifest"]["geometry"]

    if not plugin and selected not in (b"matchday", b"classic"):
        print("Saved layout unavailable. Opening Classic without changing the choice.", file=sys.stderr)
    catalog = work / "layouts.tsv"
    catalog.write_text("".join(rows), encoding="utf-8")
    return dict(
        PATINA_VIEW_CHOICE_FILE=str(choice),
        PATINA_VIEW_CATALOG_FILE=str(catalog),
        PATINA_SPORTS_GEOMETRY=geometry,
        PATINA_LOCAL_VIEW=str(plugin),
        PATINA_TRUST_LOCAL_VIEW="1" if plugin else "0",
    )


def main():
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    for name in ("app", "catalog", "packages", "choice"):
        parser.add_argument("--" + name, required=True, type=Path)
    parser.add_argument("--trust-local-code", action="store_true", help="allow reviewed external JS")
    args = parser.parse_args()
    try:
        # The mixed-screens loader and its opt-in are compiled only in debug builds.
        with args.app.open("rb") as app, mmap.mmap(app.fileno(), 0, access=mmap.ACCESS_READ) as image:
            if image.find(b"PATINA_TRUST_LOCAL_VIEW") < 0:
                parser.error("expected a mixed-screens debug executable")
        with tempfile.TemporaryDirectory() as tmp:
            env = os.environ | prepare(args, Path(tmp))
            return subprocess.run([args.app.absolute()], env=env, check=False).returncode
    except (OSError, ValueError, RecursionError) as error:
        parser.error(str(error))


if __name__ == "__main__":
    sys.exit(main())
