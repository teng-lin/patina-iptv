"""Stage and inspect a local, ad hoc signed mixed desktop pilot. Never launch it."""

import argparse
import json
import mmap
import os
from pathlib import Path
import platform
import plistlib
import re
import shutil
import subprocess
import sys
import tempfile


ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))
from mixed.desktop_artifact import sha256_file, verify_release_inputs
from mixed.mobile_library import LIBRARY_RENDERER_MARKERS, LIBRARY_SLOTS

REQUIRED_LIBRARY_RENDERERS = tuple(
    (prop, LIBRARY_SLOTS[prop]) for prop in LIBRARY_RENDERER_MARKERS
)
STALE_LIBRARY_SLOT_PROPS = (
    "guideInspect",
    "missingFavoritesBanner",
    "guideRepair",
    "playlists",
    "playlistsModal",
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


def run(*args, stdout_only=False):
    result = subprocess.run(args, capture_output=True, text=True, timeout=120)
    if result.returncode:
        raise ValueError(f"{args[0]} failed: {result.stderr.strip() or result.stdout.strip()}")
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
    Library slots, carries stale pre-renderer Library props, or leaks Library
    renderers into a Settings-only archive."""
    text = bundle_path.read_text(encoding="utf-8")
    if screens:
        for prop, marker in REQUIRED_LIBRARY_RENDERERS:
            has_prop = re.search(rf"(?<![-\w]){re.escape(prop)}(?![-\w])", text) is not None
            has_marker = any(f"{quote}{marker}{quote}" in text for quote in ('"', "'", "`"))
            if not has_prop or not has_marker:
                raise ValueError(
                    f"macOS screens bundle is missing required typed Library renderer {prop!r} ({marker!r})"
                )
        for stale in STALE_LIBRARY_SLOT_PROPS:
            if re.search(rf"(?<![-\w]){re.escape(stale)}(?![-\w])", text):
                raise ValueError(
                    f"macOS screens bundle contains stale Library slot prop {stale!r}"
                )
    else:
        for prop, marker in REQUIRED_LIBRARY_RENDERERS:
            has_prop = re.search(rf"(?<![-\w]){re.escape(prop)}(?![-\w])", text) is not None
            has_marker = any(f"{quote}{marker}{quote}" in text for quote in ('"', "'", "`"))
            if has_prop or has_marker:
                raise ValueError(
                    f"macOS Settings-only bundle must not contain Library renderer {prop!r} ({marker!r})"
                )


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


def verify(app, bundle, runtime, expected, floor):
    contents = app / "Contents"
    info = plistlib.loads((contents / "Info.plist").read_bytes())
    if (any(info.get(key) != value for key, value in expected.items())
            or "CFBundleURLTypes" in info or "SUFeedURL" in info):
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
    parser.add_argument("--verify-only", action="store_true", help="inspect the existing output")
    args = parser.parse_args()
    release = args.profile == "release"
    if args.screens and not release:
        parser.error("--screens requires --profile release")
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

    pin = json.loads(RUNTIME_PIN.read_text(encoding="utf-8"))
    runtime = args.runtime.resolve()
    if json.loads((runtime / "runtime.json").read_text(encoding="utf-8")) != pin:
        raise ValueError("Runtime manifest does not match the repository pin")
    library = runtime / "lib" / LIBRARY
    if sha256_file(library) != pin["library_sha256"]:
        raise ValueError("Runtime library does not match the repository pin")
    floor = version(pin["macos_minimum"])
    config = json.loads((APP_SOURCE / "nsh.json").read_text(encoding="utf-8"))
    info = {
        "CFBundleName": title,
        "CFBundleDisplayName": title,
        "CFBundleIdentifier": config["id"] + suffix,
        "CFBundleExecutable": EXE,
        "CFBundlePackageType": "APPL",
        "CFBundleIconFile": ICON,
        "CFBundleShortVersionString": config["version"],
        "CFBundleVersion": config.get("build", "1"),
    }
    if not args.verify_only:
        if args.output.exists():
            parser.error("output already exists; choose a fresh --output")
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
            verify(staged, bundle, runtime, info, floor)
            staged.rename(args.output)
    else:
        verify(args.output, bundle, runtime, info, floor)
    print(f"Verified {args.output}")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, subprocess.TimeoutExpired) as error:
        raise SystemExit(str(error)) from error
