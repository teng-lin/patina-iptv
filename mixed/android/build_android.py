"""Verify the opt-in Settings-only Android TSX entry, generated runner, and NDK check."""
import argparse
import json
import os
from pathlib import Path
import runpy
import shutil
import subprocess
import sys
import tempfile
import tomllib

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))
from mixed.mobile_library import (
    DESKTOP_NAVIGATION_MARKERS, EDITOR_FRAME_CALLS, EDITOR_PEER_MARKERS, EDITOR_RENDERER_PROPS,
    LIBRARY_FRAME_PILOTS, LIBRARY_PEER_MARKERS, LIBRARY_RENDERER_PROP, LIBRARY_VIEW_SLOTS,
    MOBILE_MARKERS, MOBILE_SLOT_BRIDGE_DEPS, MOBILE_SLOTS, MOBILE_VIEW_SLOTS,
    NAVIGATION_FRAME_CALLS, NAVIGATION_RENDERER_PROPS, SPORTS_STALE_MARKERS, slot_bundle_problems,
)

ANDROID_DIR = ROOT / "mixed/android"
SCREENS_DIR = ANDROID_DIR / "screens"
NSH = ROOT.parent / "nsh-patina"
SHIPPED_FEATURES = runpy.run_path(ROOT / "tools/ci/shipped-features.py")
ANDROID_NDK_VERSION = "30.0.16248370"
ANDROID_MIN_SDK = "26"
TARGET_TRIPLE = "aarch64-linux-android"
RUNNER_FEATURES = "js,svg"
SETTINGS_ENTRY = "mixed/android/App.tsx"
SCREENS_ENTRY = "mixed/android/Screens.tsx"
MOBILE_SCREENS_SHARED = "mixed/MobileScreens.tsx"
SCREENS_NSH_ENTRY = "mixed/android/screens/Screens.tsx"
SCREENS_BRIDGE_DEPS = (
    "/shell/mixed/search.rs",
    "/shell/mixed/recordings.rs",
    "/shell/mixed/sports.rs",
    "/screens/search_view/model.rs",
    "/screens/recordings_view/model.rs",
    "/screens/sports_view/model.rs",
    *MOBILE_SLOT_BRIDGE_DEPS,
)
SETTINGS_ONLY_EXCLUDED_DEPS = (
    "/shell/mixed/search.rs",
    "/shell/mixed/sports.rs",
    "/shell/mixed/recordings.rs",
    "/screens/search_view/model.rs",
    "/screens/recordings_view/model.rs",
    "/screens/recordings_view/model/pilot.rs",
    "/screens/sports_view/model.rs",
    "/screens/sports_view/model/pilot.rs",
    *MOBILE_SLOT_BRIDGE_DEPS,
)


def git(*args):
    return subprocess.check_output(["git", *args], cwd=NSH, text=True).strip()


def resolve_build_plan(screens: bool = False, target_dir: Path | None = None, root: Path = ROOT):
    default_dir = root / ("target/mixed-android-screens" if screens else "target/mixed-android")
    resolved_dir = (target_dir or default_dir).resolve()
    app_dir = root / ("mixed/android/screens" if screens else "mixed/android")
    return {
        "screens": screens,
        "entry": SCREENS_ENTRY if screens else SETTINGS_ENTRY,
        "nsh_entry": SCREENS_NSH_ENTRY if screens else SETTINGS_ENTRY,
        "app_dir": app_dir,
        "manifest": app_dir / "nsh.json",
        "bridge_cargo": app_dir / "bridge/Cargo.toml",
        "runner_dir": app_dir / ".nsh/rust-describe/android",
        "target_dir": resolved_dir,
    }


def check_bridge_manifest(bridge_cargo: Path, screens: bool = False):
    data = tomllib.loads(bridge_cargo.read_text(encoding="utf-8"))
    dep = data.get("dependencies", {}).get("iptv-app")
    if not isinstance(dep, dict):
        raise ValueError(f"Bridge manifest {bridge_cargo} missing iptv-app table dependency")
    features = set(dep.get("features", []))
    for forbidden in ("mixed-pilot", "test-support"):
        if forbidden in features:
            raise ValueError(f"Android bridge manifest must not enable {forbidden}")
    if screens:
        if "mixed-screens" not in features:
            raise ValueError("Android screens bridge manifest must enable mixed-screens")
    else:
        if "mixed-ui" not in features:
            raise ValueError("Android Settings-only bridge manifest must enable mixed-ui")
        if "mixed-screens" in features:
            raise ValueError("Android Settings-only bridge manifest must not enable mixed-screens")


def check_app_entry(
    app_tsx: Path,
    manifest_json: Path,
    shipping_manifest_json: Path,
    screens: bool = False,
    shared_mobile_tsx: Path | None = None,
):
    source = app_tsx.read_text(encoding="utf-8")
    if screens:
        if shared_mobile_tsx is not None:
            combined = source + "\n" + shared_mobile_tsx.read_text(encoding="utf-8")
            if "../MobileScreens" not in source or "mountMobileScreens" not in source:
                raise ValueError("Android screens entry must delegate to ../MobileScreens")
        else:
            combined = source
        forbidden_tokens = (
            "nsh/desktop",
            "<Window",
            "peerSettings",
            "peerRecordings",
            "peerSearch",
            "guide=",
            "channels=",
            "NativeGuideGrid",
            "NativeChannelList",
            "frame(1)",
            "frame(2)",
            "frame(3)",
            *(call.replace("(0)", f"({peer})") for call in NAVIGATION_FRAME_CALLS for peer in (1, 2, 3)),
            "searchStatus=",
            "SearchStatus",
            "SearchPilot.frame(",
            "searchTitle=",
            "searchControls=",
            "searchHint=",
            "searchHistory=",
            "searchResults=",
            "guideInspect=", "GuideInspectPilot.frame(",
            "settings=",
            "recordings=",
            "RecordingsPilot.frame(",
            "sports=", *SPORTS_STALE_MARKERS,
            "PickerChrome.guideFrame(", "PickerChrome.channelFrame(",
            "guideAssignTitle=", "guideAssignActions=",
            "channelPickerTitle=", "channelPickerActions=",
            "MenuPilot.menuFrame(", "MenuPilot.playlistMenuFrame(", "MenuPilot.descriptionFrame(",
            "menu=", "playlistMenu=", "description=", "renderDescription=",
            "customGroups=", "customGroupsFrame(",
            "remoteEditor=", "RemoteEditorPilot.frame(",
            *LIBRARY_PEER_MARKERS, *EDITOR_PEER_MARKERS, *DESKTOP_NAVIGATION_MARKERS,
        )
        required_tokens = (
            "./Settings",
            "./TextEditor",
            "./Search",
            "./Recordings",
            "./Sports",
            "SettingsBridge.frame(0)",
            "recordingsChrome",
            "sportsChrome",
            "SearchPilot.send",
            "searchChromeRenderers",
            "menuChromeRenderers",
            "pickerChromeRenderers",
            "MixedRoot",
            "tsx-settings",
            "renderSettings=",
            "renderRecordings=",
            "renderSports={sportsChrome}",
            "renderSearchTitle=",
            "renderSearchControls=",
            "renderSearchHint=",
            "renderSearchHistory=",
            "renderSearchResults=",
            *LIBRARY_VIEW_SLOTS.values(), LIBRARY_RENDERER_PROP,
            *(f"{pilot}.frame(0)" for pilot in LIBRARY_FRAME_PILOTS),
            *EDITOR_FRAME_CALLS,
            *NAVIGATION_FRAME_CALLS,
            *(f"{slot}=" for slot in MOBILE_VIEW_SLOTS),
            *(f"{prop}=" for prop in (*EDITOR_RENDERER_PROPS, *NAVIGATION_RENDERER_PROPS)),
        )
        label = "Android screens entry"
        checked_source = combined
    else:
        forbidden_tokens = (
            "nsh/desktop",
            "<Window",
            "peerSettings",
            "peerRecordings",
            "peerSearch",
            "guide=",
            "channels=",
            "sports=",
            "settings=",
            "renderSports=",
            "sportsChrome", "SportsPilot", "tsx-sports",
            *SPORTS_STALE_MARKERS,
            "recordings=",
            "renderRecordings=",
            "recordingsChrome",
            "RecordingsPilot.frame(",
            "guideInspect=",
            "GuideInspectPilot.frame(",
            "MenuPilot.menuFrame(",
            "MenuPilot.playlistMenuFrame(",
            "MenuPilot.descriptionFrame(",
            "menu=",
            "playlistMenu=",
            "description=",
            "renderMenu=",
            "renderPlaylistMenu=",
            "renderDescription=",
            "menuChromeRenderers",
            "searchTitle=",
            "searchControls=",
            "searchHint=",
            "searchHistory=",
            "searchResults=",
            "renderSearchTitle=",
            "renderSearchControls=",
            "renderSearchHint=",
            "renderSearchHistory=",
            "renderSearchResults=",
            "searchChromeRenderers",
            "searchStatus=",
            "searchClear=",
            *MOBILE_MARKERS,
            *LIBRARY_PEER_MARKERS, *EDITOR_PEER_MARKERS, *DESKTOP_NAVIGATION_MARKERS,
            *(f"{slot}=" for slot in MOBILE_SLOTS),
        )
        required_tokens = (
            "../Settings",
            "../TextEditor",
            "SettingsBridge.frame(0)",
            "MixedRoot",
            "renderSettings=",
            "tsx-settings",
        )
        label = "Android Settings-only entry"
        checked_source = source

    for forbidden in forbidden_tokens:
        if forbidden in checked_source:
            raise ValueError(f"{label} must not include {forbidden!r}")
    for required in required_tokens:
        if required not in checked_source:
            raise ValueError(f"{label} missing {required!r}")

    manifest = json.loads(manifest_json.read_text(encoding="utf-8"))
    if manifest.get("root") is not None:
        raise ValueError("Android mixed manifest must not set 'root'")
    expected_entry = "Screens.tsx" if screens else "App.tsx"
    if manifest.get("entry") != expected_entry or manifest.get("rust") != "bridge":
        raise ValueError(f"Android mixed manifest must point to {expected_entry} and bridge")

    shipping = json.loads(shipping_manifest_json.read_text(encoding="utf-8"))
    if shipping.get("root") != "App":
        raise ValueError("Default shipping crates/iptv-app/nsh.json must keep root='App'")


def check_bundle_stage(stage: Path, screens: bool = False):
    for name in ("app.json", "bundle.js", "bundle.nshc"):
        path = stage / name
        if not path.is_file() or path.stat().st_size == 0:
            raise ValueError(f"Missing or empty Android TSX build artifact: {name}")
    bundle = (stage / "bundle.js").read_text(encoding="utf-8")
    if screens:
        required_tokens = (
            "patina/desktop",
            "SettingsBridge",
            "RecordingsPilot",
            "SearchPilot",
            "SportsPilot",
            "MixedRoot",
            "tsx-settings",
            "tsx-sports",
            "tsx-recordings",
            "tsx-search-title",
            "tsx-search-results",
            "tsx-search-status",
            "renderSettings",
            "renderRecordings",
            "renderGuideInspect",
            "renderSports",
            "renderSearchTitle",
            "renderSearchControls",
            "renderSearchHint",
            "renderSearchHistory",
            "renderSearchResults",
            *EDITOR_RENDERER_PROPS,
            *NAVIGATION_RENDERER_PROPS,
        )
        forbidden_tokens = (
            "nsh/desktop",
            "peerSettings",
            "peerRecordings",
            "peerSearch",
            "NativeGuideGrid",
            "NativeChannelList",
            "renderDescription",
            *LIBRARY_PEER_MARKERS, *EDITOR_PEER_MARKERS, *DESKTOP_NAVIGATION_MARKERS,
            *SPORTS_STALE_MARKERS,
        )
    else:
        required_tokens = (
            "patina/desktop",
            "SettingsBridge",
            "MixedRoot",
            "renderSettings",
            "tsx-settings",
        )
        forbidden_tokens = (
            "nsh/desktop",
            "peerSettings",
            "peerRecordings",
            "peerSearch",
            "RecordingsPilot",
            "renderRecordings",
            "renderGuideInspect",
            "SearchPilot",
            "renderSearchTitle",
            *EDITOR_RENDERER_PROPS,
            *NAVIGATION_RENDERER_PROPS,
            "renderDescription",
            "renderSports", "SportsPilot", "tsx-sports",
            *LIBRARY_PEER_MARKERS, *EDITOR_PEER_MARKERS, *DESKTOP_NAVIGATION_MARKERS,
            *SPORTS_STALE_MARKERS,
        )
    for required in required_tokens:
        if required not in bundle:
            raise ValueError(f"Compiled Android bundle missing {required!r}")
    for forbidden in forbidden_tokens:
        if forbidden in bundle:
            raise ValueError(f"Compiled Android bundle unexpectedly includes {forbidden!r}")
    problems = slot_bundle_problems(bundle, screens=screens)
    if problems:
        raise ValueError("Unexpected Android mobile slots: " + ", ".join(problems))


def check_generated_android_runner(runner_lib_rs: Path, screens: bool = False):
    source = runner_lib_rs.read_text(encoding="utf-8")
    expected_set = (
        "set_app_patina_android_mixed_screens()" if screens else "set_app_patina_android_mixed()"
    )
    for required in (
        "nsh::ui_sets!(",
        expected_set,
        "nsh::components!(app_components)",
    ):
        if required not in source:
            raise ValueError(f"Generated android/lib.rs missing {required!r}")
    if not screens and "set_app_patina_android_mixed_screens()" in source:
        raise ValueError("Settings-only android/lib.rs must not include set_app_patina_android_mixed_screens()")
    for forbidden in ("nsh::main!(app_root())", "nsh::root!(app_root())"):
        if forbidden in source:
            raise ValueError(f"Generated android/lib.rs must not include {forbidden!r}")


def find_dep_info(artifact_path: Path) -> Path:
    direct = artifact_path.with_suffix(".d")
    if direct.is_file():
        return direct
    matches = sorted(artifact_path.parent.glob("*.d"))
    if len(matches) == 1:
        return matches[0]
    raise ValueError(f"Unable to locate .d dep-info beside {artifact_path}")


def check_cargo_artifacts(jsonl_path: Path, expect_embedded_ui: bool = True, screens: bool = False):
    iptv_app = None
    nsh_android = None
    runner = None
    packages = {}
    with jsonl_path.open(encoding="utf-8") as log:
        for line in log:
            line = line.strip()
            if not line:
                continue
            msg = json.loads(line)
            if msg.get("reason") != "compiler-artifact":
                continue
            pkg = msg.get("package_id", "")
            target = msg["target"]
            kinds = target.get("kind", [])
            name = target["name"].replace("_", "-")
            if "custom-build" in kinds and msg.get("manifest_path"):
                name = Path(msg["manifest_path"]).parent.name
            packages.setdefault(name, set()).update(msg.get("features", []))
            if "iptv-app#" in pkg and "lib" in kinds:
                iptv_app = msg
            elif "nsh-platform-android#" in pkg and ("rlib" in kinds or "cdylib" in kinds):
                nsh_android = msg
            elif "nsh-app-patina-android-mixed" in pkg and "cdylib" in kinds:
                runner = msg

    features = set(iptv_app.get("features", [])) if iptv_app else set()
    if not iptv_app or "mixed-ui" not in features:
        raise ValueError("Missing iptv-app lib artifact with mixed-ui feature")
    for forbidden in ("test-support", "mixed-pilot"):
        if forbidden in features:
            raise ValueError(f"Android mixed artifact must not enable {forbidden}")
    if screens and "mixed-screens" not in features:
        raise ValueError("Missing iptv-app lib artifact with mixed-screens feature")
    if not screens and "mixed-screens" in features:
        raise ValueError("Android Settings-only artifact must not enable mixed-screens")
    problems = SHIPPED_FEATURES["problems"](packages)
    problems.extend(
        f"package {name}" for name in sorted({"nsh-testing", "nsh-dev"} & packages.keys())
    )
    if problems:
        raise ValueError(f"Unexpected Android fixture dependencies: {', '.join(problems)}")
    if not nsh_android or "js" not in nsh_android.get("features", []):
        raise ValueError("Missing nsh-platform-android artifact with js feature")
    if not runner or "js" not in runner.get("features", []):
        raise ValueError("Missing generated Android mixed cdylib runner artifact with js feature")

    dep_info = find_dep_info(Path(iptv_app["filenames"][0]))
    inputs = dep_info.read_text(encoding="utf-8").replace("\\", "/")
    for component in ("mixed", "device", "model/contract", "view", "editors"):
        present = f"/screens/settings_view/{component}.rs" in inputs
        expected = True if not expect_embedded_ui else component not in ("view", "editors")
        if present != expected:
            raise ValueError(
                f"Unexpected Settings renderer dependency {component} "
                f"(present={present}, expected={expected})"
            )
    if screens:
        for bridge_dep in SCREENS_BRIDGE_DEPS:
            if bridge_dep not in inputs:
                raise ValueError(f"Missing Android screens bridge dependency: {bridge_dep}")
    else:
        for lab_only in SETTINGS_ONLY_EXCLUDED_DEPS:
            if lab_only in inputs:
                raise ValueError(
                    f"Unexpected experimental lab dependency in Android Settings-only build: {lab_only}"
                )
    return dep_info


def ndk_env(base_env: dict[str, str]) -> dict[str, str]:
    env = dict(base_env)
    android_home = Path(env.get("ANDROID_HOME") or (Path.home() / "Android/Sdk"))
    ndk_home = Path(env.get("ANDROID_NDK_HOME") or (android_home / "ndk" / ANDROID_NDK_VERSION))
    toolchain = ndk_home / "toolchains/llvm/prebuilt/linux-x86_64"
    clang = toolchain / "bin" / f"{TARGET_TRIPLE}{ANDROID_MIN_SDK}-clang"
    clangxx = toolchain / "bin" / f"{TARGET_TRIPLE}{ANDROID_MIN_SDK}-clang++"
    llvm_ar = toolchain / "bin/llvm-ar"
    llvm_ranlib = toolchain / "bin/llvm-ranlib"
    clang_includes = sorted((toolchain / "lib/clang").glob("*/include"))
    if not clang.is_file() or not clang_includes:
        raise SystemExit(f"Android NDK toolchain not found under {toolchain}")
    extra = (
        f'--target={TARGET_TRIPLE}{ANDROID_MIN_SDK} '
        f'--sysroot="{(toolchain / "sysroot").as_posix()}" '
        f'-idirafter "{clang_includes[0].as_posix()}"'
    )
    env["ANDROID_HOME"] = str(android_home)
    env["ANDROID_NDK_HOME"] = str(ndk_home)
    env["CC_aarch64_linux_android"] = str(clang)
    env["CXX_aarch64_linux_android"] = str(clangxx)
    env["AR_aarch64_linux_android"] = str(llvm_ar)
    env["RANLIB_aarch64_linux_android"] = str(llvm_ranlib)
    env["CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER"] = str(clang)
    env["BINDGEN_EXTRA_CLANG_ARGS_aarch64_linux_android"] = extra
    return env


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--target-dir",
        type=Path,
        default=None,
        help="Separate Cargo target directory for Android mixed checks",
    )
    parser.add_argument(
        "--screens",
        action="store_true",
        help="Opt-in Android multi-screen entry (mixed/android/Screens.tsx with mixed-screens).",
    )
    args = parser.parse_args()
    plan = resolve_build_plan(screens=args.screens, target_dir=args.target_dir, root=ROOT)

    os.chdir(ROOT)
    if git("rev-parse", "HEAD") != (ROOT / "nsh.rev").read_text(encoding="utf-8").strip() or git(
        "status", "--porcelain", "--untracked-files=no"
    ):
        raise SystemExit("Use a clean sibling nsh-patina at the revision in nsh.rev")

    check_app_entry(
        ROOT / plan["entry"],
        plan["manifest"],
        ROOT / "crates/iptv-app/nsh.json",
        screens=args.screens,
        shared_mobile_tsx=(ROOT / MOBILE_SCREENS_SHARED) if args.screens else None,
    )
    check_bridge_manifest(plan["bridge_cargo"], screens=args.screens)

    cli = os.getenv("NSH_CLI") or str(NSH / "target/release/nsh")
    target_dir = plan["target_dir"]
    target_dir.mkdir(parents=True, exist_ok=True)
    tmp_dir = target_dir / "tmp"
    tmp_dir.mkdir(parents=True, exist_ok=True)

    base_env = dict(os.environ)
    base_env.setdefault("CARGO_TARGET_DIR", str(target_dir / "host"))
    base_env["TMPDIR"] = str(tmp_dir)
    base_env.setdefault("CARGO_BUILD_JOBS", "3")
    base_env.setdefault("CARGO_PROFILE_DEV_DEBUG", "0")

    with tempfile.TemporaryDirectory(dir=target_dir) as tmp:
        stage = Path(tmp)
        subprocess.run([cli, "check", plan["nsh_entry"]], env=base_env, check=True)
        subprocess.run(
            [cli, "build", plan["nsh_entry"], "-o", str(stage)],
            env=base_env,
            check=True,
        )
        check_bundle_stage(stage, screens=args.screens)

        runner_dir = plan["runner_dir"]
        check_generated_android_runner(runner_dir / "lib.rs", screens=args.screens)

        android_env = ndk_env(base_env)
        android_env["CARGO_TARGET_DIR"] = str(target_dir / "android")
        android_env["PATINA_ANDROID_MIXED_UI"] = "1"
        if args.screens:
            android_env["PATINA_ANDROID_MIXED_SCREENS"] = "1"
        jsonl = stage / "check.jsonl"
        with jsonl.open("wb") as log:
            subprocess.run(
                [
                    "cargo",
                    "check",
                    "--locked",
                    "--manifest-path",
                    str(runner_dir / "Cargo.toml"),
                    "--target",
                    TARGET_TRIPLE,
                    "--no-default-features",
                    "--features",
                    RUNNER_FEATURES,
                    "--message-format=json-render-diagnostics",
                ],
                stdout=log,
                env=android_env,
                check=True,
            )
        dep_info = check_cargo_artifacts(jsonl, expect_embedded_ui=True, screens=args.screens)
        shutil.copy2(stage / "bundle.js", target_dir / "bundle.js")
        shutil.copy2(stage / "bundle.nshc", target_dir / "bundle.nshc")
    label = "screens" if args.screens else "Settings-only"
    print(f"Verified Android {label} TSX runner ({dep_info.name})")


if __name__ == "__main__":
    main()
