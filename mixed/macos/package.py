"""Stage and inspect a local, ad hoc signed mixed desktop pilot. Never launch it."""

import argparse
import json
import mmap
import os
from pathlib import Path, PurePosixPath
import platform
import plistlib
import posixpath
import re
import shutil
import stat
import subprocess
import sys
import tempfile
import zipfile


ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))
from mixed.desktop_artifact import (
    SCREENS_ENTRY,
    SETTINGS_ENTRY,
    REQUIRED_SCREENS_RENDERERS as REQUIRED_SCREENS_RENDERERS,
    STALE_LIBRARY_SLOT_PROPS as STALE_LIBRARY_SLOT_PROPS,
    sha256_file,
    verify_bundle_file,
    verify_release_inputs,
)

APP_SOURCE = ROOT / "crates/iptv-app"
TITLE = "Patina Settings Pilot"
SCREENS_TITLE = "Patina Screens Pilot"
ICON = "AppIcon.icns"
EXE = "patina"
LIBRARY = "libmpv.2.dylib"
RUNTIME_TOOL = ROOT / "tools/mpv-runtime-unix/runtime.py"
RUNTIME_PIN = RUNTIME_TOOL.with_name("runtime-macos.json")
NOTICES = {"LICENSE": ROOT / "LICENSE", "OFL.txt": APP_SOURCE / "fonts/OFL.txt"}
FORBIDDEN_PLIST_KEYS = ("CFBundleURLTypes", "SUFeedURL", "SUPublicEDKey")
RESERVED_PLIST_KEYS = (
    "CFBundleName",
    "CFBundleDisplayName",
    "CFBundleIdentifier",
    "CFBundleExecutable",
    "CFBundlePackageType",
    "CFBundleIconFile",
    "CFBundleShortVersionString",
    "CFBundleVersion",
    "LSMinimumSystemVersion",
)


def run(*args, stdout_only=False):
    result = subprocess.run(args, capture_output=True, text=True, timeout=120)
    if result.returncode:
        detail = result.stderr.strip() or result.stdout.strip() or f"exit {result.returncode}"
        raise ValueError(f"{args[0]} failed: {detail}")
    return result.stdout if stdout_only else result.stdout + result.stderr


def expect_bundle(binary, source):
    bundle = source.read_bytes()
    if not binary.stat().st_size or not bundle:
        raise ValueError("Empty executable or TSX bundle")
    with binary.open("rb") as file:
        with mmap.mmap(file.fileno(), 0, access=mmap.ACCESS_READ) as image:
            if image.find(bundle) < 0:
                raise ValueError("Executable lacks the requested TSX bundle")


def verify_library_bundle(bundle_path, *, screens):
    """Fail before packaging when a macOS release bundle omits required typed
    renderers, has profile drift, carries stale pre-renderer Library props, or
    leaks screens/Library renderers into a Settings-only archive."""
    verify_bundle_file(bundle_path, screens=screens, subject="macOS")


def make_icon(source, destination, scratch):
    icons = scratch / "AppIcon.iconset"
    icons.mkdir()
    for size in (16, 32, 128, 256, 512):
        for scale, suffix in ((1, ""), (2, "@2x")):
            pixels = str(size * scale)
            run("sips", "-z", pixels, pixels, source,
                "--out", icons / f"icon_{size}x{size}{suffix}.png")
    run("iconutil", "-c", "icns", icons, "-o", destination)


def macho(path):
    if run("lipo", "-archs", path).strip() != "arm64":
        raise ValueError(f"Expected an arm64 Mach-O: {path.name}")
    loads = run("otool", "-l", path)
    rpaths = re.findall(r"cmd LC_RPATH\s+cmdsize \d+\s+path (.+) \(offset \d+\)", loads)
    minos = re.search(
        r"cmd LC_BUILD_VERSION\s+cmdsize \d+\s+platform (?:1|macos)\s+minos ([\d.]+)",
        loads, re.IGNORECASE,
    )
    if minos is None:
        raise ValueError(f"Missing macOS deployment target: {path.name}")
    refs = [line.strip().split(" (compatibility", 1)[0]
            for line in run("otool", "-L", path).splitlines()[1:]]
    if (f"@rpath/{LIBRARY}" not in refs
            or any(ref != f"@rpath/{LIBRARY}" and not ref.startswith(("/usr/lib/", "/System/"))
                   for ref in refs)):
        raise ValueError(f"Unexpected linked libraries for {path.name}: {refs}")
    return minos[1], rpaths


def version(value):
    return tuple(int(part) for part in value.split("."))


def verify_input(binary, bundle, runtime, library):
    expect_bundle(binary, bundle)
    _, paths = macho(binary)
    if paths not in ([], [str(runtime / "lib")]):
        raise ValueError("Input must be linked with the selected pinned libmpv runtime")
    macho(library)


def verify(app, bundle, runtime, expected, floor, *, shipping_id=None, shipping_app_name=None):
    if shipping_app_name and app.name.casefold() == shipping_app_name.casefold():
        raise ValueError(f"Pilot app name must not collide with shipping {shipping_app_name}")
    contents = app / "Contents"
    info = plistlib.loads((contents / "Info.plist").read_bytes())
    if (
        any(info.get(key) != value for key, value in expected.items())
        or any(key in info for key in FORBIDDEN_PLIST_KEYS)
        or (shipping_id and info.get("CFBundleIdentifier") == shipping_id)
    ):
        raise ValueError("Unexpected desktop pilot identity or registration")
    resources = contents / "Resources"
    with (resources / ICON).open("rb") as icon:
        if icon.read(4) != b"icns":
            raise ValueError("Invalid app icon")
    for name, source in NOTICES.items():
        if (resources / name).read_bytes() != source.read_bytes():
            raise ValueError(f"Wrong resource: {name}")
    media_notices = resources / "notices/mpv-runtime"
    for name in ("NOTICE.txt", "SOURCE.txt", "components.json", "sources.lock.json",
                 "licenses", "build-config"):
        source = runtime / name
        inputs = sorted(p for p in source.rglob("*") if p.is_file()) if source.is_dir() else [source]
        if not inputs:
            raise ValueError(f"Missing mpv runtime resource: {name}")
        for path in inputs:
            relative = path.relative_to(runtime)
            sealed = media_notices / relative
            if not path.stat().st_size or not sealed.is_file() or sealed.read_bytes() != path.read_bytes():
                raise ValueError(f"Wrong mpv runtime resource: {relative}")

    exe = contents / "MacOS" / EXE
    if not os.access(exe, os.X_OK):
        raise ValueError("Pilot executable is missing or not executable")
    expect_bundle(exe, bundle)
    frameworks = contents / "Frameworks"
    if not all(path.resolve().is_relative_to(app.resolve())
               for path in (exe, frameworks / LIBRARY)):
        raise ValueError("Pilot executable or media library resolves outside the app")
    if {path.name for path in frameworks.iterdir()} != {LIBRARY}:
        raise ValueError("Unexpected desktop pilot frameworks")
    run(sys.executable, "-IB", RUNTIME_TOOL, "check-bundle",
        "--platform", "macos", "--runtime", runtime, "--libraries", frameworks)
    for file, rpath in ((exe, "@executable_path/../Frameworks"),
                        (frameworks / LIBRARY, "@loader_path")):
        minos, rpaths = macho(file)
        if rpaths != [rpath]:
            raise ValueError(f"Unexpected rpaths for {file.name}: {rpaths}")
        floor = max(floor, version(minos))
    if version(info.get("LSMinimumSystemVersion", "0")) != floor:
        raise ValueError("Info.plist minimum macOS version does not match the linked artifacts")
    run("codesign", "--verify", "--deep", "--strict", app)
    signature = run("codesign", "--display", "--verbose=4", app).splitlines()
    if "Signature=adhoc" not in signature or f"Identifier={info['CFBundleIdentifier']}" not in signature:
        raise ValueError("Expected an ad hoc signature for the desktop pilot")
    if run("codesign", "--display", "--entitlements", "-", app, stdout_only=True).strip():
        raise ValueError("Unexpected entitlements for the desktop pilot")


def app_info_plist(config):
    macos = config.get("macos", {})
    if macos is None:
        return {}
    if not isinstance(macos, dict):
        raise ValueError("Invalid macos section in nsh.json")
    extra = macos.get("infoPlist", {})
    if extra is None:
        return {}
    if not isinstance(extra, dict):
        raise ValueError("Invalid macos.infoPlist in nsh.json")
    conflict = sorted(set(extra) & (set(FORBIDDEN_PLIST_KEYS) | set(RESERVED_PLIST_KEYS)))
    if conflict:
        raise ValueError(f"Unexpected macos.infoPlist keys: {conflict}")
    try:
        plistlib.dumps(extra)
    except (TypeError, ValueError) as error:
        raise ValueError("Invalid macos.infoPlist in nsh.json") from error
    return extra


def verify_archive_members(archive_path, app_name):
    try:
        with zipfile.ZipFile(archive_path) as archive:
            infos = archive.infolist()
            if not infos:
                raise ValueError("Archive is empty")
            prefix = f"{app_name}/"
            for info in infos:
                name = info.filename
                parts = PurePosixPath(name).parts
                if (
                    name.startswith("/")
                    or "\\" in name
                    or ".." in parts
                    or not (name == app_name or name.startswith(prefix))
                ):
                    raise ValueError(f"Unexpected archive entry outside {app_name}: {name}")
                if parts and parts[-1].startswith("._"):
                    raise ValueError(f"Unexpected AppleDouble entry in {app_name}: {name}")
                mode = stat.S_IFMT(info.external_attr >> 16)
                if mode == stat.S_IFLNK:
                    target = archive.read(info).decode("utf-8", errors="surrogateescape")
                    if not target or target.startswith("/") or "\\" in target:
                        raise ValueError(f"Unexpected symlink target outside {app_name}: {name} -> {target}")
                    parent = posixpath.dirname(name.rstrip("/"))
                    resolved = posixpath.normpath(posixpath.join(parent, target))
                    if not (resolved == app_name or resolved.startswith(prefix)):
                        raise ValueError(f"Archive symlink escapes {app_name}: {name} -> {target}")
    except zipfile.BadZipFile as error:
        raise ValueError(f"Invalid archive: {error}") from error


def archive_and_verify_install(
    staged_app,
    output_path,
    archive_path,
    bundle,
    runtime,
    expected,
    floor,
    *,
    shipping_id,
    shipping_app_name,
):
    staged_digest = sha256_file(staged_app / "Contents/MacOS" / EXE)
    archive_path.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=archive_path.parent) as temporary:
        scratch = Path(temporary)
        staged_archive = scratch / archive_path.name
        run("ditto", "-c", "-k", "--norsrc", "--noextattr", "--keepParent", staged_app, staged_archive)
        verify_archive_members(staged_archive, staged_app.name)

        # Extract into a fresh isolated install root alongside a synthetic
        # shipping app marker to prove side-by-side install and rollback
        # removal never touch shipping Patina.app.
        install_root = scratch / "install"
        install_root.mkdir()
        shipping_app = install_root / shipping_app_name
        shipping_marker = shipping_app / "Contents/Info.plist"
        shipping_marker.parent.mkdir(parents=True)
        sentinel = b"synthetic-shipping-patina-sentinel"
        shipping_marker.write_bytes(sentinel)

        run("ditto", "-x", "-k", staged_archive, install_root)
        extracted = install_root / staged_app.name
        if not extracted.is_dir() or extracted.is_symlink():
            raise ValueError(f"Extracted archive missing {staged_app.name}")
        exe = extracted / "Contents/MacOS" / EXE
        if exe.is_symlink() or not exe.is_file() or sha256_file(exe) != staged_digest:
            raise ValueError("Extracted executable differs from staged release")
        verify(
            extracted,
            bundle,
            runtime,
            expected,
            floor,
            shipping_id=shipping_id,
            shipping_app_name=shipping_app_name,
        )
        if shipping_marker.is_symlink() or not shipping_marker.is_file() or shipping_marker.read_bytes() != sentinel:
            raise ValueError("Pilot install modified sibling shipping app")
        shutil.rmtree(extracted)
        if extracted.exists():
            raise ValueError("Pilot rollback removal left app bundle behind")
        if {entry.name for entry in install_root.iterdir()} != {shipping_app_name}:
            raise ValueError("Pilot rollback removal left unexpected entries in install root")
        if (
            shipping_marker.is_symlink()
            or not shipping_marker.is_file()
            or shipping_marker.read_bytes() != sentinel
            or {p.relative_to(shipping_app) for p in shipping_app.rglob("*") if p.is_file()}
            != {Path("Contents/Info.plist")}
        ):
            raise ValueError("Pilot rollback removal affected sibling shipping app")

        digest = sha256_file(staged_archive)
        staged_app.rename(output_path)
        try:
            staged_archive.rename(archive_path)
        except OSError:
            shutil.rmtree(output_path, ignore_errors=True)
            raise
        return digest


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--runtime", type=Path, required=True, help="unpacked pinned macOS runtime")
    parser.add_argument("--binary", type=Path)
    parser.add_argument("--bundle", type=Path)
    parser.add_argument(
        "--profile", choices=("debug", "release"), default="debug",
        help="Default: debug. Release staging requires explicit --binary and --bundle "
             "and a matching artifact.json beside the binary.",
    )
    parser.add_argument(
        "--screens", action="store_true",
        help="Verify the opt-in mixed/Lab.tsx release artifact built with mixed-screens.",
    )
    parser.add_argument(
        "--output", type=Path,
        help="Output .app path (defaults to the selected pilot name under target/mixed-macos).",
    )
    parser.add_argument(
        "--archive", type=Path,
        help="Opt-in release qualification .zip archive path: archives the staged .app, "
             "extracts into a fresh isolated install root, and re-verifies install and "
             "rollback isolation without launching the app.",
    )
    parser.add_argument("--verify-only", action="store_true", help="inspect the existing output")
    args = parser.parse_args()
    release = args.profile == "release"
    if args.screens and not release:
        parser.error("--screens requires --profile release")
    if args.archive is not None and not release:
        parser.error("--archive requires --profile release")
    if release:
        if args.verify_only:
            parser.error("--profile release cannot be used with --verify-only")
        if args.binary is None or args.bundle is None:
            parser.error("--profile release requires explicit --binary and --bundle")
    binary = args.binary or ROOT / "target/mixed-desktop/patina"
    bundle = args.bundle or ROOT / "target/mixed-desktop/bundle.js"
    title, suffix = (SCREENS_TITLE, ".screens-pilot") if args.screens else (TITLE, ".settings-pilot")
    args.output = args.output or ROOT / "target/mixed-macos" / f"{title}.app"
    if platform.system() != "Darwin":
        parser.error("requires macOS")
    if args.output.suffix != ".app" or args.output.is_symlink():
        parser.error("output must be a non-symlink .app path")
    if args.archive is not None and (args.archive.suffix != ".zip" or args.archive.is_symlink()):
        parser.error("archive must be a non-symlink .zip path")
    if args.archive is not None:
        output_resolved = args.output.resolve()
        archive_resolved = args.archive.resolve()
        if archive_resolved.is_relative_to(output_resolved) or output_resolved.is_relative_to(archive_resolved):
            parser.error("archive and output paths must not overlap")

    pin = json.loads(RUNTIME_PIN.read_text(encoding="utf-8"))
    runtime = args.runtime.resolve()
    if json.loads((runtime / "runtime.json").read_text(encoding="utf-8")) != pin:
        raise ValueError("Runtime manifest does not match the repository pin")
    library = runtime / "lib" / LIBRARY
    if sha256_file(library) != pin["library_sha256"]:
        raise ValueError("Runtime library does not match the repository pin")
    floor = version(pin["macos_minimum"])
    config = json.loads((APP_SOURCE / "nsh.json").read_text(encoding="utf-8"))
    shipping_id = config["id"]
    shipping_app_name = f"{config.get('name', 'Patina')}.app"
    if args.output.name.casefold() == shipping_app_name.casefold():
        parser.error(f"output must not collide with shipping {shipping_app_name}")
    info = {
        **app_info_plist(config),
        "CFBundleName": title,
        "CFBundleDisplayName": title,
        "CFBundleIdentifier": shipping_id + suffix,
        "CFBundleExecutable": EXE,
        "CFBundlePackageType": "APPL",
        "CFBundleIconFile": ICON,
        "CFBundleShortVersionString": config["version"],
        "CFBundleVersion": config.get("build", "1"),
    }
    archive_digest = None
    if not args.verify_only:
        if args.output.exists():
            parser.error("output already exists; choose a fresh --output")
        if args.archive is not None and args.archive.exists():
            parser.error("archive already exists; choose a fresh --archive")
        if not release:
            verify_input(binary, bundle, runtime, library)
        args.output.parent.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(dir=args.output.parent) as temporary:
            scratch = Path(temporary)
            staged = scratch / args.output.name
            contents = staged / "Contents"
            resources = contents / "Resources"
            resources.mkdir(parents=True)
            exe = contents / "MacOS" / EXE
            exe.parent.mkdir()
            shutil.copyfile(binary, exe)
            exe.chmod(0o755)
            if release:
                # The builder can replace its outputs. Verify the private copies
                # before the bundler rewrites and signs the staged executable.
                staged_bundle = scratch / "bundle.js"
                shutil.copyfile(bundle, staged_bundle)
                verify_release_inputs(binary, exe, staged_bundle, screens=args.screens)
                verify_library_bundle(staged_bundle, screens=args.screens)
                verify_input(exe, staged_bundle, runtime, library)
                bundle = staged_bundle
            (contents / "Info.plist").write_bytes(plistlib.dumps(dict(info, LSMinimumSystemVersion=pin["macos_minimum"])))
            make_icon(APP_SOURCE / config["icon"]["macos"], resources / ICON, scratch)
            for name, resource in NOTICES.items():
                shutil.copyfile(resource, resources / name)
            run(sys.executable, "-IB", ROOT / "tools/bundle-macos.py",
                "--runtime", runtime, staged)
            verify(
                staged,
                bundle,
                runtime,
                info,
                floor,
                shipping_id=shipping_id,
                shipping_app_name=shipping_app_name,
            )
            if args.archive is not None:
                archive_digest = archive_and_verify_install(
                    staged,
                    args.output,
                    args.archive,
                    bundle,
                    runtime,
                    info,
                    floor,
                    shipping_id=shipping_id,
                    shipping_app_name=shipping_app_name,
                )
            else:
                staged.rename(args.output)
    else:
        verify(
            args.output,
            bundle,
            runtime,
            info,
            floor,
            shipping_id=shipping_id,
            shipping_app_name=shipping_app_name,
        )
    if release:
        print("VERIFIED_PROFILE=release")
        print(f"VERIFIED_ENTRY={SCREENS_ENTRY if args.screens else SETTINGS_ENTRY}")
        print(f"VERIFIED_BUNDLE_ID={info['CFBundleIdentifier']}")
        if archive_digest is not None:
            print(f"ARCHIVE_PATH={args.archive}")
            print(f"ARCHIVE_SHA256={archive_digest}")
            print("INSTALL_EXTRACT_VERIFIED=true")
            print("ROLLBACK_ISOLATION_VERIFIED=true")
    print(f"Verified {args.output}")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, subprocess.TimeoutExpired, zipfile.BadZipFile) as error:
        raise SystemExit(str(error)) from error
