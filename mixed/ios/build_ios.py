#!/usr/bin/env python3
"""Build and verify a private arm64 iOS simulator Settings app on macOS."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import plistlib
import re
import runpy
import shutil
import subprocess
import tempfile
import tomllib

from preflight import NSH, ROOT, pinned_revision


TARGET = "aarch64-apple-ios-sim"
RUNNER = "patina-ios-settings"
MINIMUM_OS = "15.0"
BUILD = ROOT / "target/mixed-ios"
SHIPPING = ROOT / "crates/iptv-app/nsh.json"
SHIPPED_FEATURES = runpy.run_path(ROOT / "tools/ci/shipped-features.py")
SHARED_TSX = (
    "Settings.tsx", "SettingsPageView.tsx", "TextEditor.tsx", "Vpn.tsx",
    "settingsTheme.ts", "native.d.ts",
)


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


def bundle_ui(cli, staging, config):
    source = staging / "source/ios"
    source.mkdir(parents=True)
    for name in SHARED_TSX:
        shutil.copyfile(ROOT / "mixed" / name, source.parent / name)
    # The existing Android entry mounts just the primary Settings slot.
    shutil.copyfile(ROOT / "mixed/android/App.tsx", source / "App.tsx")
    manifest = {key: config[key] for key in ("id", "appearance", "statusBar", "schemes")}
    manifest["entry"] = "App.tsx"
    (source / "nsh.json").write_text(json.dumps(manifest))
    bundle = staging / "bundle"
    run([cli, "build", source / "App.tsx", "--release", "-o", bundle])
    js = (bundle / "bundle.js").read_text()
    if any(marker not in js for marker in ("patina/desktop", "tsx-settings")):
        raise ValueError("Expected the Patina Settings TSX bundle")
    if any(marker in js for marker in ("nsh/desktop", "peerSettings")):
        raise ValueError("Expected only the primary Settings surface")
    if not (bundle / "bundle.nshc").stat().st_size:
        raise ValueError("Missing Settings bytecode")
    return bundle


def check_fixture_isolation(packages):
    app_features = packages.get("iptv-app", set())
    if "mixed-ui" not in app_features or {"mixed-screens", "mixed-pilot"} & app_features:
        raise ValueError(f"Expected Settings-only iptv-app features: {sorted(app_features)}")
    problems = SHIPPED_FEATURES["problems"](packages)
    problems.extend(f"package {name}" for name in sorted({"nsh-testing", "nsh-dev"} & packages.keys()))
    if problems:
        raise ValueError(f"Unexpected fixture dependencies: {', '.join(problems)}")


def checked_runner(records, manifest):
    expected = {
        ROOT / "crates/iptv-app/Cargo.toml": "mixed-ui",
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


def app_plist(config):
    return {
        **config["ios"]["infoPlist"],
        "CFBundleDisplayName": "Patina Settings Pilot",
        "CFBundleExecutable": RUNNER,
        "CFBundleIdentifier": config["id"],
        "CFBundlePackageType": "APPL",
        "CFBundleName": "Patina Settings Pilot",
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


def check_payload(app, bundle, app_id):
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
        raise ValueError("Packaged bytecode differs from the compiled Settings bundle")


def assemble(staging, binary, bundle, config):
    app = staging / "Patina Settings Pilot.app"
    app.mkdir()
    executable = app / RUNNER
    shutil.copy2(binary, executable)
    shutil.copytree(bundle, app / "nsh", ignore=shutil.ignore_patterns("bundle.js", "bundle.js.map"))
    with (app / "Info.plist").open("wb") as file:
        plistlib.dump(app_plist(config), file)
    check_payload(app, bundle, config["id"])
    if output(["xcrun", "lipo", "-archs", executable]) != "arm64":
        raise ValueError("Expected a thin arm64 executable")
    platform = output(["xcrun", "vtool", "-show-build", executable])
    if not re.search(r"^\s*platform IOSSIMULATOR\s*$", platform, re.MULTILINE):
        raise ValueError("Expected an iOS simulator Mach-O")
    # An ad hoc signature takes no signing identity or entitlement file.
    run(["codesign", "--force", "--sign", "-", app])
    run(["codesign", "--verify", "--strict", app])
    run(["bash", ROOT / "tools/check-ios-simulator-entitlements.sh", app])
    print("Settings bytecode SHA-256", hashlib.sha256((bundle / "bundle.nshc").read_bytes()).hexdigest())
    return app


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--nsh", type=Path, required=True, help="Pinned NSH CLI executable")
    parser.add_argument("--mpvkit", type=Path, default=ROOT / "target/mpvkit")
    args = parser.parse_args()
    try:
        cli = args.nsh.resolve()
        check_cli(cli, pinned_revision())
        output(["xcrun", "--sdk", "iphonesimulator", "--show-sdk-path"])
        mpvkit = args.mpvkit.resolve()
        receipt = mpvkit / ".patina-libavformat-sha256"
        pin = json.loads((ROOT / "tools/mpv-runtime-ios/runtime-ios.json").read_text())["sha256"]
        if not receipt.is_file() or receipt.read_text().strip() != pin:
            raise ValueError("Fetch the guarded MPVKit first with tools/fetch-mpvkit.sh")
        BUILD.mkdir(parents=True, exist_ok=True)
        config = json.loads(SHIPPING.read_text())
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
                bundle = bundle_ui(cli, staging, config)
                binary = build_runner(mpvkit)
                app = assemble(staging, binary, bundle, config)
                product = Path(tempfile.mkdtemp(prefix="verified-", dir=BUILD))
                app.rename(product / app.name)
                print(product / app.name)
    except (OSError, subprocess.SubprocessError, ValueError) as error:
        parser.exit(1, f"{error}\n")


if __name__ == "__main__":
    main()
