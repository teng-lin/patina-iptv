#!/usr/bin/env python3
"""Build and verify the arm64 iOS simulator MobileScreens pilot."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import plistlib
import re
import shutil
import subprocess
import sys
import tempfile
import tomllib

from preflight import (
    NSH, ROOT, SHIPPED_FEATURES, app_feature_problems, fixture_problems, pinned_revision,
)

sys.path.insert(0, str(ROOT))
from mixed.mobile_library import (
    DESKTOP_BUNDLE_MARKERS, EDITOR_TSX, LIBRARY_TSX, NAVIGATION_TSX,
    SCREENS_BUNDLE_MARKERS, RECOVERY_TSX, slot_bundle_problems, MOBILE_SOURCE_FORBIDDEN,
    ANDROID_EXIT_MARKER, ANDROID_UPDATES_MARKERS, primary_settings_only_source_problems,
    PLAYBACK_TSX,
)
from tools.ci.verified_ui import restore, verified_files


TARGET = "aarch64-apple-ios-sim"
RUNNER = "patina-ios-screens"
MINIMUM_OS = "15.0"
BUILD = ROOT / "target/mixed-ios"
SHIPPING = ROOT / "crates/iptv-app/nsh.json"
MOBILE_SCREENS_TSX = (
    "BundledDefault.ts",
    "DefaultActionToast.tsx",
    "DefaultChannelPreview.tsx", "DefaultChooser.tsx", "DefaultConfirmation.tsx",
    "DefaultCustomGroups.tsx", "DefaultFavorites.tsx", "DefaultGameCheck.tsx",
    "DefaultGuide.tsx", "DefaultGuideSources.tsx",
    "DefaultInfo.tsx", "DefaultInspect.tsx", "DefaultLibrary.tsx",
    "DefaultMedia.tsx", "DefaultMenu.tsx", "DefaultMissing.tsx",
    "DefaultMultiview.tsx", "DefaultOrganization.tsx",
    "DefaultPicker.tsx", "DefaultPip.tsx",
    "DefaultPlayback.tsx", "DefaultPlayerPanels.tsx", "DefaultPlaylists.tsx",
    "DefaultRail.tsx", "DefaultRecordings.tsx", "DefaultRecovery.tsx",
    "DefaultRemoteEditor.tsx",
    "DefaultSearch.tsx",
    "DefaultSettings.tsx", "DefaultSports.tsx", "DefaultSpotlight.tsx",
    "DefaultStatus.tsx", "DefaultToast.tsx",
    "DefaultTheme.ts", "DefaultUI.ts",
    "Settings.tsx", "SettingsPageView.tsx", "UiUpdates.tsx", "TextEditor.tsx", "Vpn.tsx",
    "editorIdentity.ts", "settingsTheme.ts", "native.d.ts",
    "MobileScreens.tsx", "Search.tsx", "Sports.tsx",
    "SportsBoards.tsx",
    "SportsSlot.tsx",
    "SurfaceSlot.tsx",
    "ScreenSlot.tsx",
    "slotCommands.ts",
    "FullViews.tsx",
    "CatalogServices.ts",
    "GuideServices.ts",
    "GuideGallery.tsx",
    "BundledGuides.ts",
    "guides/cinema.js", "guides/cinema.d.ts", "guides/uhf.js", "guides/uhf.d.ts",
    "PluginReload.ts",
    "Presentation.ts",
    "ServiceSDK.ts",
    "WheelRows.ts",
    "navigation.ts",
    "playback.ts",
    "ScreenSDK.ts",
    "ViewSDK.ts",
    "DestinationSDK.ts",
    "Destinations.tsx",
    "NewsRoute.tsx",
    "NewsSetting.ts",
    "Pressroom.tsx",
    "SurfaceSDK.ts",
    "SlotSDK.ts",
    "Plugin.tsx",
    "Spotlight.tsx",
    "SpotlightAssets.ts",
    "SpotlightArt.tsx", "Recordings.tsx", "VodBrowse.tsx",
    *LIBRARY_TSX, *EDITOR_TSX, *PLAYBACK_TSX, *NAVIGATION_TSX, *RECOVERY_TSX,
)
RENDERERS = ("mixed-screens", "previous-tsx")
MARKER_REL = Path("nsh/patina-renderer.json")
CARGO_PROFILE = {"opt_level": "0", "debug_assertions": True, "test": False}


def run(args, *, env=None, stdout=None, timeout=60):
    return subprocess.run(
        args, cwd=ROOT, env=env, stdout=stdout, text=True, check=True, timeout=timeout,
    )


def output(args):
    return run(args, stdout=subprocess.PIPE).stdout.strip()


def check_cli(cli, revision):
    version = output([cli, "--version"])
    match = re.fullmatch(r"nsh \S+ \(([0-9a-f]{7,40})(?: nightly [0-9-]+)?\)", version)
    if not match or not revision.startswith(match[1]):
        raise ValueError(f"Expected an NSH CLI built from {revision}, got {version}")


def check_entry_source(source_path, *, wrapper_path):
    label = "iOS screens entry"
    source = Path(source_path).read_text(encoding="utf-8")
    wrapper = Path(wrapper_path).read_text(encoding="utf-8")
    if "../MobileScreens" not in wrapper or "mountMobileScreens()" not in wrapper:
        raise ValueError(f"{label} must delegate to ../MobileScreens")
    combined = source + "\n" + wrapper
    for marker in (*MOBILE_SOURCE_FORBIDDEN, ANDROID_EXIT_MARKER, *ANDROID_UPDATES_MARKERS):
        if marker in combined:
            raise ValueError(f"{label} must not include {marker!r}")
    for problem in primary_settings_only_source_problems(combined):
        raise ValueError(f"{label} {problem}")


def bundle_ui(cli, staging, config):
    source = staging / "source/ios"
    source.mkdir(parents=True)
    (source.parent / "guides").mkdir()
    for name in MOBILE_SCREENS_TSX:
        shutil.copyfile(ROOT / "mixed" / name, source.parent / name)
    entry = "Screens.tsx"
    shutil.copyfile(Path(__file__).with_name(entry), source / entry)
    check_entry_source(source.parent / "MobileScreens.tsx", wrapper_path=source / entry)
    manifest = {key: config[key] for key in ("id", "appearance", "statusBar", "schemes")}
    manifest["entry"] = entry
    (source / "nsh.json").write_text(json.dumps(manifest))
    bundle = staging / "bundle"
    run([cli, "build", source / entry, "--release", "-o", bundle])
    check_bundle(bundle)
    return bundle


def check_bundle(bundle):
    js = (bundle / "bundle.js").read_text()
    required = (
        "patina/desktop", "SettingsBridge", "primarySettingsOnly", "renderSettings", "tsx-settings",
        *SCREENS_BUNDLE_MARKERS,
    )
    problems = [f"missing {marker}" for marker in required if marker not in js]
    problems += [f"unexpected {marker}" for marker in DESKTOP_BUNDLE_MARKERS if marker in js]
    problems += slot_bundle_problems(js)
    if problems:
        raise ValueError("Unexpected iOS TSX bundle. " + ", ".join(problems))
    if not (bundle / "bundle.nshc").stat().st_size:
        raise ValueError("Missing iOS TSX bytecode")


def selected_renderer(env=None):
    """Read the same rollback switch as the device package."""
    renderer = (os.environ if env is None else env).get("PATINA_IOS_RENDERER", RENDERERS[0])
    if renderer not in RENDERERS:
        raise ValueError(f"PATINA_IOS_RENDERER must be one of {RENDERERS}, got {renderer!r}")
    return renderer


def select_bundle(renderer, cli, staging, config):
    if renderer == RENDERERS[0]:
        return bundle_ui(cli, staging, config)
    # Never compile the archived JavaScript again. Restore the pinned pair.
    bundle = staging / "bundle"
    restore("ios", bundle / "bundle.js")
    # The archive holds only the pair. Give the runner the identity file that
    # `nsh build` writes beside a compiled bundle.
    (bundle / "app.json").write_text(json.dumps({key: config[key] for key in ("id", "schemes")}))
    check_bundle(bundle)
    return bundle


def bundle_digests(bundle):
    return {
        "bundle_sha256": hashlib.sha256((bundle / "bundle.nshc").read_bytes()).hexdigest(),
        "js_sha256": hashlib.sha256((bundle / "bundle.js").read_bytes()).hexdigest(),
    }


def write_renderer_marker(app, bundle, renderer):
    marker = {"renderer": renderer, "binary": RUNNER, "target": TARGET, **bundle_digests(bundle)}
    (app / MARKER_REL).write_text(json.dumps(marker, indent=2) + "\n")


def check_fixture_isolation(packages):
    problems = app_feature_problems(packages.get("iptv-app", set()))
    if problems:
        raise ValueError(", ".join(problems))
    problems = fixture_problems(packages)
    if problems:
        raise ValueError(f"Unexpected fixture dependencies: {', '.join(problems)}")


def checked_runner(records, manifest):
    expected = {
        ROOT / "crates/iptv-app/Cargo.toml": "mixed-screens",
        NSH / "crates/nsh-ios-app/Cargo.toml": "js",
        NSH / "crates/nsh-platform-ios/Cargo.toml": "js",
        NSH / "crates/nsh-engine/Cargo.toml": "js-core",
    }
    binary = None
    resolved = set()
    packages = {}
    for record in records:
        if record.get("reason") != "compiler-artifact":
            continue
        path = Path(record["manifest_path"]).resolve()
        target = record["target"]
        features = record["features"]
        name = path.parent.name if "custom-build" in target["kind"] else target["name"].replace("_", "-")
        packages.setdefault(name, set()).update(features)
        if path in expected and "lib" in target["kind"]:
            if expected[path] not in features:
                raise ValueError(f"Unexpected features for {path.parent.name}: {features}")
            resolved.add(path)
        if path == manifest and target["name"] == RUNNER and "bin" in target["kind"]:
            if features:
                raise ValueError(f"Unexpected simulator runner features: {features}")
            profile = record["profile"]
            if any(profile.get(key) != value for key, value in CARGO_PROFILE.items()):
                raise ValueError(f"Expected the simulator dev profile, got {profile}")
            binary = Path(record["executable"]) if record["executable"] else None
    if resolved != expected.keys() or binary is None:
        raise ValueError("Cargo did not report the expected mixed simulator runner and libraries")
    check_fixture_isolation(packages)
    return binary


def build_runner(mpvkit):
    manifest = BUILD / "runner/Cargo.toml"
    shutil.copytree(Path(__file__).with_name("runner"), manifest.parent, dirs_exist_ok=True)
    shutil.copy2(ROOT / "Cargo.lock", manifest.parent)
    # Resolve only the private runner's lock. Use the actual pinned Cargo
    # because some wrappers ignore explicit target directories.
    with (ROOT / "rust-toolchain.toml").open("rb") as file:
        toolchain = tomllib.load(file)["toolchain"]["channel"]
    cargo = output(["rustup", "which", "--toolchain", toolchain, "cargo"])
    rustc = output(["rustup", "which", "--toolchain", toolchain, "rustc"])
    env = dict(
        os.environ, RUSTUP_TOOLCHAIN=toolchain, RUSTC=rustc, IPTV_RS_MPVKIT=str(mpvkit),
        IPHONEOS_DEPLOYMENT_TARGET=MINIMUM_OS, CARGO_PROFILE_DEV_DEBUG="0",
    )
    env.pop("PATINA_AIRPLAY_PROBE", None)
    args = ["--offline", "--manifest-path", manifest, "--target", TARGET]
    # Resolve the private lock and inspect normal target edges before compiling.
    graph = run([cargo, "tree", *args, "-e", "normal,features", "--prefix", "none",
                 "-f", "{p}|{f}", "--color", "never"], env=env, stdout=subprocess.PIPE)
    check_fixture_isolation(SHIPPED_FEATURES["enabled"](graph.stdout))
    log = BUILD / "cargo.jsonl"
    with log.open("w") as file:
        run([cargo, "build", *args, "--locked", "--target-dir", BUILD / "cargo",
             "--message-format=json-render-diagnostics"], env=env, stdout=file, timeout=1800)
    with log.open() as file:
        return checked_runner(map(json.loads, file), manifest.resolve())


def app_plist(config, name):
    return {
        **config["ios"]["infoPlist"],
        "CFBundleDisplayName": name,
        "CFBundleExecutable": RUNNER,
        "CFBundleIdentifier": config["id"],
        "CFBundlePackageType": "APPL",
        "CFBundleName": name,
        "CFBundleShortVersionString": config["version"].split("-", 1)[0],
        "CFBundleVersion": "1",
        "CFBundleSupportedPlatforms": ["iPhoneSimulator"],
        "CFBundleURLTypes": [{"CFBundleURLSchemes": config["schemes"]}],
        "LSRequiresIPhoneOS": True,
        "MinimumOSVersion": MINIMUM_OS,
        "UIApplicationSupportsMultipleScenes": False,
        "UIUserInterfaceStyle": config["appearance"].capitalize(),
        "UIStatusBarHidden": config["statusBar"]["hidden"],
        "UILaunchScreen": {},
    }


def check_payload(app, bundle, app_id, renderer):
    with (app / "Info.plist").open("rb") as file:
        info = plistlib.load(file)
    bundle_id = json.loads((app / "nsh/app.json").read_text()).get("id")
    if info.get("CFBundleIdentifier") != app_id or bundle_id != app_id:
        raise ValueError("App and TSX bundle must use Patina's simulator identity")
    if (
        info.get("CFBundleExecutable") != RUNNER
        or info.get("CFBundleSupportedPlatforms") != ["iPhoneSimulator"]
    ):
        raise ValueError("Expected the arm64 simulator runner in Info.plist")
    bytecode = (app / "nsh/bundle.nshc").read_bytes()
    if not bytecode or bytecode != (bundle / "bundle.nshc").read_bytes():
        raise ValueError("Packaged bytecode differs from the selected TSX bundle")
    digests = bundle_digests(bundle)
    marker = json.loads((app / MARKER_REL).read_text())
    if marker != {"renderer": renderer, "binary": RUNNER, "target": TARGET, **digests}:
        raise ValueError("The renderer marker does not describe the selected TSX bundle")
    if renderer == "previous-tsx":
        pinned = verified_files("ios")
        if (
            digests["js_sha256"] != hashlib.sha256(pinned["js"]).hexdigest()
            or digests["bundle_sha256"] != hashlib.sha256(pinned["nshc"]).hexdigest()
        ):
            raise ValueError("The previous-tsx bundle differs from the verified pin")


def assemble(staging, binary, bundle, config, renderer):
    name = "Patina Screens Pilot"
    app = staging / (name + ".app")
    app.mkdir()
    executable = app / RUNNER
    shutil.copy2(binary, executable)
    shutil.copytree(bundle, app / "nsh", ignore=shutil.ignore_patterns("bundle.js", "bundle.js.map"))
    with (app / "Info.plist").open("wb") as file:
        plistlib.dump(app_plist(config, name), file)
    write_renderer_marker(app, bundle, renderer)
    check_payload(app, bundle, config["id"], renderer)
    if output(["xcrun", "lipo", "-archs", executable]) != "arm64":
        raise ValueError("Expected a thin arm64 executable")
    platform = output(["xcrun", "vtool", "-show-build", executable])
    if not re.search(r"^\s*platform IOSSIMULATOR\s*$", platform, re.MULTILINE):
        raise ValueError("Expected an iOS simulator Mach-O")
    # An ad hoc signature takes no signing identity or entitlement file.
    run(["codesign", "--force", "--sign", "-", app])
    run(["codesign", "--verify", "--strict", app])
    run(["bash", ROOT / "tools/check-ios-simulator-entitlements.sh", app])
    print((app / MARKER_REL).read_text(), end="")
    return app


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--nsh", type=Path, required=True, help="Pinned NSH CLI executable")
    parser.add_argument("--mpvkit", type=Path, default=ROOT / "target/mpvkit")
    parser.add_argument("--bundle-only", action="store_true", help="Verify TSX without building native code.")
    args = parser.parse_args()
    try:
        renderer = selected_renderer()
        cli = args.nsh.resolve()
        check_cli(cli, pinned_revision())
        BUILD.mkdir(parents=True, exist_ok=True)
        config = json.loads(SHIPPING.read_text())
        if args.bundle_only:
            with tempfile.TemporaryDirectory(prefix="bundle-", dir=BUILD) as scratch:
                select_bundle(renderer, cli, Path(scratch), config)
            print(f"Verified the iOS {renderer} bundle.")
            return
        output(["xcrun", "--sdk", "iphonesimulator", "--show-sdk-path"])
        mpvkit = args.mpvkit.resolve()
        receipt = mpvkit / ".patina-libavformat-sha256"
        pin = json.loads((ROOT / "tools/mpv-runtime-ios/runtime-ios.json").read_text())["sha256"]
        if not receipt.is_file() or receipt.read_text().strip() != pin:
            raise ValueError("Fetch the guarded MPVKit first with tools/fetch-mpvkit.sh")
        # The cached Cargo workspace, executable and message log are shared
        # by runs in this worktree. Keep one owner through package verification.
        import fcntl

        with (BUILD / "build.lock").open("a") as lock:
            try:
                fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            except BlockingIOError as error:
                raise ValueError("An iOS pilot build is already running in this worktree") from error
            with tempfile.TemporaryDirectory(prefix="build-", dir=BUILD) as scratch:
                staging = Path(scratch)
                bundle = select_bundle(renderer, cli, staging, config)
                binary = build_runner(mpvkit)
                app = assemble(staging, binary, bundle, config, renderer)
                product = Path(tempfile.mkdtemp(prefix="verified-", dir=BUILD))
                app.rename(product / app.name)
                print(product / app.name)
    except (OSError, subprocess.SubprocessError, ValueError) as error:
        parser.exit(1, f"{error}\n")


if __name__ == "__main__":
    main()
