"""Build and sign a local UI package with NSH_CLI and NSH_TSC. Never uploads."""

import argparse
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile

import ui_contract

ROOT = Path(__file__).resolve().parents[2]
ENTRIES = {"desktop": "Lab.tsx", "android": "android/Screens.tsx"}


def stage_guides(stage, packages):
    # Reuse the validation host's exact API 5 archive and code pins. Never
    # copy a caller's manifest, app entry or extra modules into the shell.
    import sys
    sys.path.insert(0, str(ROOT / "mixed/android"))
    try:
        from build_guides import verified_plugin
    finally:
        sys.path.pop(0)
    catalog = json.loads((ROOT / "tools/screen-sdk/dev/gallery.json").read_bytes())
    guides = stage / "android"
    guides.mkdir(exist_ok=True)
    for name in ("cinema", "uhf"):
        code = verified_plugin(packages, catalog, name)
        (guides / (name + ".js")).write_bytes(code)
        (guides / (name + ".d.ts")).write_text("export const api: 5;\n")
    shutil.copyfile(ROOT / "mixed/android/BundledGuides.ts.in", guides / "Guides.ts")


def stage_sources(stage, platform, guides=None):
    # Exclude host manifests, Rust bridges, fixture trees and cached .nsh files.
    mixed = ROOT / "mixed"
    entry = stage / ENTRIES[platform]
    entry.parent.mkdir(parents=True)
    for source in mixed.iterdir():
        if source.suffix in {".ts", ".tsx"}:
            shutil.copyfile(source, stage / source.name)
    if platform == "android":
        shutil.copyfile(mixed / ENTRIES[platform], entry)
    if guides is not None:
        stage_guides(stage, guides)
        path = "./android/Guides" if platform == "desktop" else "./Guides"
        with entry.open("a", encoding="utf-8") as output:
            output.write(f'\nimport "{path}";\n')
    # Omitting capabilities leaves access unrestricted. Match restrict_plugin
    # on desktop and request no grants on Android.
    grants = {"windows": {}, "application": True} if platform == "desktop" else {}
    config = {"name": "Patina", "entry": entry.name, "capabilities": grants}
    (entry.parent / "nsh.json").write_text(json.dumps(config), encoding="utf-8")
    prefix = "../" if platform == "android" else ""
    ts = {
        "extends": "./.nsh/tsconfig.json",
        "include": [entry.name, prefix + "*.ts", prefix + "*.tsx"],
    }
    (entry.parent / "tsconfig.json").write_text(json.dumps(ts), encoding="utf-8")
    return entry


def executable(name):
    value = os.environ.get(name)
    if not value or not Path(value).is_file() or not os.access(value, os.X_OK):
        raise ValueError(f"Set {name} to a local executable")
    return Path(value).resolve()


def publish(args):
    cli = executable("NSH_CLI")
    tsc = executable("NSH_TSC")
    app = ui_contract.app_id(args.platform, ROOT)
    pin = json.loads((ROOT / "tools/ci/nsh-release.json").read_text())
    revision = (ROOT / "nsh.rev").read_text().strip()
    expected = f"nsh {pin['tag'].removeprefix('v')} ({revision[:7]})"
    key = args.key.resolve(strict=True)
    cert = args.cert.resolve(strict=True)
    if not key.is_file() or not cert.is_file():
        raise ValueError("Supply key and certificate files")
    out = args.out.absolute()
    if out.suffix != ".nshpkg" or os.path.lexists(out):
        raise ValueError("--out must be a new .nshpkg file")
    out.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=out.parent) as temp:
        work = Path(temp)
        env = dict(os.environ, HOME=temp, XDG_CACHE_HOME=str(work / "cache"),
                   XDG_CONFIG_HOME=str(work / "config"), XDG_DATA_HOME=str(work / "data"),
                   NSH_TSC=str(tsc))

        def run(*command, capture=False):
            return subprocess.run([cli, *command], cwd=work, env=env, check=True,
                                  text=True, capture_output=capture)

        if pin["commit"] != revision or run("--version", capture=True).stdout.strip() != expected:
            raise ValueError(f"Expected pinned {expected} matching nsh.rev")
        entry = stage_sources(work / "mixed", args.platform, args.guides)
        package = work / "ui.nshpkg"
        run("check", entry, "--tsc", tsc)
        run("publish", entry, "--id", app, "--build", str(args.build),
            "--app-version", args.version, "--key", key, "--cert", cert, "--out", package)
        run("verify", package)
        # Publish only a complete file, without clobbering a concurrent signer.
        os.link(package, out)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--guides", type=Path, help="Bundle pinned Cinema and UHF from this ZIP directory")
    parser.add_argument("--platform", choices=ENTRIES, required=True)
    parser.add_argument("--build", required=True, type=int)
    parser.add_argument("--version", required=True)
    for flag in ("key", "cert", "out"):
        parser.add_argument("--" + flag, required=True, type=Path)
    args = parser.parse_args()
    if not 0 < args.build < 2**64:
        parser.error("--build must be a positive u64")
    if not re.fullmatch(r"(?:0|[1-9][0-9]*)(?:\.(?:0|[1-9][0-9]*)){2}", args.version):
        parser.error("--version must be X.Y.Z")
    try:
        publish(args)
        print(args.out)
    except (OSError, ValueError) as error:
        parser.error(str(error))
    except subprocess.CalledProcessError as error:
        parser.exit(1, f"nsh {error.cmd[1]} failed\n")


if __name__ == "__main__":
    main()
