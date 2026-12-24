"""Compile the two pinned API 5 packages into one Android validation asset."""
import argparse
import hashlib
import io
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import zipfile

from build_android import ANDROID_DIR, ROOT, SCREENS_DIR, check_bundle_stage


def verified_plugin(packages, catalog, name):
    if name not in ("cinema", "uhf"):
        raise ValueError("unsupported guide")
    item, = (p for p in catalog["plugins"] if p["id"] == "lab." + name)
    path = packages / (name + ".zip")
    if item["api"] != 5 or item["file"] != path.name or not 0 < item["bytes"] <= 2**21:
        raise ValueError("invalid gallery pin")
    with path.open("rb") as stream:
        raw = stream.read(item["bytes"] + 1)
    if len(raw) != item["bytes"] or hashlib.sha256(raw).hexdigest() != item["archiveSha256"]:
        raise ValueError("unexpected guide archive")
    with zipfile.ZipFile(io.BytesIO(raw)) as archive:
        manifest = json.loads(archive.read("manifest.json"))
        if manifest != {key: item[key] for key in ("id", "api", "sha256")}:
            raise ValueError("unexpected guide manifest")
        code = archive.read("Plugin.js")
    if hashlib.sha256(code).hexdigest() != item["sha256"]:
        raise ValueError("unexpected guide code")
    return code


def build(packages, dest, work):
    catalog = json.loads((ROOT / "tools/screen-sdk/dev/gallery.json").read_text())
    android = work / "android"
    screens = android / "screens"
    screens.mkdir(parents=True)
    for name in ("cinema", "uhf"):
        (android / (name + ".js")).write_bytes(verified_plugin(packages, catalog, name))
        (android / (name + ".d.ts")).write_text("export const api: 5;\n")
    for pattern in ("*.ts", "*.tsx"):
        for source in ANDROID_DIR.parent.glob(pattern):
            shutil.copyfile(source, work / source.name)
    shutil.copyfile(ANDROID_DIR / "Screens.tsx", android / "Screens.tsx")
    shutil.copyfile(ANDROID_DIR / "BundledGuides.ts.in", android / "Guides.ts")
    for name in ("Screens.tsx", "tsconfig.json"):
        shutil.copyfile(SCREENS_DIR / name, screens / name)
    # Start the selector after the normal mobile root and stock slot installation.
    with (screens / "Screens.tsx").open("a") as entry_file:
        entry_file.write('\nimport "../Guides";\n')
    # Compile JS only. The normal staged host supplies native bindings and metadata.
    manifest = json.loads((SCREENS_DIR / "nsh.json").read_text())
    if manifest.pop("rust") != "bridge":
        raise ValueError("unexpected Android bridge")
    manifest.pop("icon")
    manifest.setdefault("build", 1)
    (screens / "nsh.json").write_text(json.dumps(manifest))
    cli = os.environ["NSH_CLI"]
    entry = "android/screens/Screens.tsx"
    env = dict(os.environ, CARGO="/usr/bin/false")
    for args in (["build", entry, "--release", "-o", "out"],
                 ["check", "--tsc", os.environ["NSH_TSC"], entry]):
        subprocess.run([cli, *args], cwd=work, env=env, check=True)
    stage = work / "out"
    check_bundle_stage(stage)
    bundle = (stage / "bundle.js").read_text()
    for marker in ("renderGuideLineup", "customSurfaces", "cinema-home-guide", "uhf-home-guide"):
        if marker not in bundle:
            raise ValueError(f"missing bundled guide marker {marker}")
    dest.parent.mkdir(parents=True, exist_ok=True)
    # Keep the previous overlay intact if copying from the build volume fails.
    with tempfile.TemporaryDirectory(dir=dest.parent) as tmp:
        pending = Path(tmp) / dest.name
        shutil.copyfile(stage / "bundle.nshc", pending)
        pending.replace(dest)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("packages", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        build(args.packages, args.output, Path(tmp))
