"""Verify the Android mixed-screens TSX entry, generated runner, and NDK check."""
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
    ANDROID_EXIT_PROP, DESKTOP_BUNDLE_MARKERS,
    EDITOR_FRAME_CALLS, EDITOR_RENDERER_PROPS, LIBRARY_FRAME_PILOTS,
    LIBRARY_RENDERER_PROPS, LIBRARY_VIEW_SLOTS,
    MOBILE_SLOT_BRIDGE_DEPS, MOBILE_SOURCE_FORBIDDEN,
    MOBILE_VIEW_SLOTS, NAVIGATION_FRAME_CALLS, NAVIGATION_RENDERER_PROPS,
    PLAYBACK_FRAME_CALLS, PLAYBACK_RENDERER_PROPS, RECOVERY_SOURCE_TOKENS,
    SCREENS_BUNDLE_MARKERS, primary_settings_only_source_problems,
    slot_bundle_problems,
)

ANDROID_DIR = ROOT / "mixed/android"
SCREENS_DIR = ANDROID_DIR / "screens"
NSH = ROOT.parent / "nsh-patina"
SHIPPED_FEATURES = runpy.run_path(ROOT / "tools/ci/shipped-features.py")
ANDROID_NDK_VERSION = "30.0.16248370"
ANDROID_MIN_SDK = "26"
TARGET_TRIPLE = "aarch64-linux-android"
RUNNER_FEATURES = "js,svg"
SCREENS_ENTRY = "mixed/android/Screens.tsx"
MOBILE_SCREENS_SHARED = "mixed/MobileScreens.tsx"
SCREENS_NSH_ENTRY = "mixed/android/screens/Screens.tsx"
SCREENS_BRIDGE_DEPS = (
    "/shell/mixed/search.rs",
    "/shell/mixed/recordings.rs",
    "/shell/mixed/sports.rs",
    "/shell/mixed/updates.rs",
    "/screens/search_view/model.rs",
    "/screens/recordings_view/model.rs",
    "/screens/sports_view/model.rs",
    "/shell/mixed/recovery.rs",
    "/shell/mixed/confirmation.rs",
    *MOBILE_SLOT_BRIDGE_DEPS,
)


def _require_screens(screens: bool) -> None:
    if not screens:
        raise ValueError("Android Settings-only build path is retired; only Screens is supported")


def git(*args):
    return subprocess.check_output(["git", *args], cwd=NSH, text=True).strip()


def resolve_build_plan(screens: bool = True, target_dir: Path | None = None, root: Path = ROOT):
    _require_screens(screens)
    default_dir = root / "target/mixed-android-screens"
    resolved_dir = (target_dir or default_dir).resolve()
    app_dir = root / "mixed/android/screens"
    return {
        "entry": SCREENS_ENTRY,
        "nsh_entry": SCREENS_NSH_ENTRY,
        "manifest": app_dir / "nsh.json",
        "bridge_cargo": app_dir / "bridge/Cargo.toml",
        "runner_dir": app_dir / ".nsh/rust-describe/android",
        "target_dir": resolved_dir,
    }


def check_bridge_manifest(bridge_cargo: Path, screens: bool = True):
    _require_screens(screens)
    data = tomllib.loads(bridge_cargo.read_text(encoding="utf-8"))
    dep = data.get("dependencies", {}).get("iptv-app")
    if not isinstance(dep, dict):
        raise ValueError(f"Bridge manifest {bridge_cargo} missing iptv-app table dependency")
    features = set(dep.get("features", []))
    for forbidden in ("mixed-pilot", "test-support"):
        if forbidden in features:
            raise ValueError(f"Android bridge manifest must not enable {forbidden}")
    if "mixed-screens" not in features:
        raise ValueError("Android screens bridge manifest must enable mixed-screens")


def check_app_entry(
    app_tsx: Path,
    manifest_json: Path,
    shipping_manifest_json: Path,
    screens: bool = True,
    shared_mobile_tsx: Path | None = None,
):
    _require_screens(screens)
    source = app_tsx.read_text(encoding="utf-8")
    if shared_mobile_tsx is not None:
        combined = source + "\n" + shared_mobile_tsx.read_text(encoding="utf-8")
        if "../MobileScreens" not in source or "mountMobileScreens" not in source:
            raise ValueError("Android screens entry must delegate to ../MobileScreens")
        if "renderExitConfirmation: ExitConfirmation" not in source:
            raise ValueError("Android screens entry must supply ExitConfirmation")
        for token in ('"../Updates"', "UpdatesPilot.frame(0)", "renderUpdates:", 'testID="tsx-update-panel"'):
            if token not in source:
                raise ValueError(f"Android screens wrapper missing {token!r}")
    else:
        combined = source

    forbidden_tokens = MOBILE_SOURCE_FORBIDDEN
    required_tokens = (
        "./Settings",
        "./TextEditor",
        "./Search",
        "./Recordings",
        "./Sports",
        "./VodBrowse",
        "./PlayerStatus",
        "renderPlayerStatus={playerStatusChrome}",
        "renderVodDetail={renderVodDetail}",
        "renderVodBrowse={vodBrowseText}",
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
        f"{ANDROID_EXIT_PROP}=",
        "updates=",
        "renderSearchTitle=",
        "renderSearchControls=",
        "renderSearchHint=",
        "renderSearchHistory=",
        "renderSearchResults=",
        *LIBRARY_VIEW_SLOTS.values(), *LIBRARY_RENDERER_PROPS,
        *(f"{pilot}.frame(0)" for pilot in LIBRARY_FRAME_PILOTS),
        *EDITOR_FRAME_CALLS,
        *PLAYBACK_FRAME_CALLS,
        *NAVIGATION_FRAME_CALLS,
        *RECOVERY_SOURCE_TOKENS,
        *(f"{slot}=" for slot in MOBILE_VIEW_SLOTS),
        *(f"{prop}=" for prop in (*EDITOR_RENDERER_PROPS, *PLAYBACK_RENDERER_PROPS, *NAVIGATION_RENDERER_PROPS)),
    )
    label = "Android screens entry"

    for forbidden in forbidden_tokens:
        if forbidden in combined:
            raise ValueError(f"{label} must not include {forbidden!r}")
    for required in required_tokens:
        if required not in combined:
            raise ValueError(f"{label} missing {required!r}")

    for problem in primary_settings_only_source_problems(combined):
        raise ValueError(f"{label} {problem}")

    manifest = json.loads(manifest_json.read_text(encoding="utf-8"))
    if manifest.get("root") is not None:
        raise ValueError("Android mixed manifest must not set 'root'")
    if manifest.get("entry") != "Screens.tsx" or manifest.get("rust") != "bridge":
        raise ValueError("Android mixed manifest must point to Screens.tsx and bridge")

    shipping = json.loads(shipping_manifest_json.read_text(encoding="utf-8"))
    if shipping.get("root") != "App":
        raise ValueError("Default shipping crates/iptv-app/nsh.json must keep root='App'")


def check_bundle_stage(stage: Path, screens: bool = True):
    _require_screens(screens)
    for name in ("app.json", "bundle.js", "bundle.nshc"):
        path = stage / name
        if not path.is_file() or path.stat().st_size == 0:
            raise ValueError(f"Missing or empty Android TSX build artifact: {name}")
    bundle = (stage / "bundle.js").read_text(encoding="utf-8")
    required_tokens = (
        "patina/desktop", "SettingsBridge", "MixedRoot", "primarySettingsOnly",
        "renderSettings", "tsx-settings", *SCREENS_BUNDLE_MARKERS,
    )
    for required in required_tokens:
        if required not in bundle:
            raise ValueError(f"Compiled Android bundle missing {required!r}")
    for forbidden in DESKTOP_BUNDLE_MARKERS:
        if forbidden in bundle:
            raise ValueError(f"Compiled Android bundle unexpectedly includes {forbidden!r}")
    problems = slot_bundle_problems(bundle, screens=True, android=True)
    if problems:
        raise ValueError("Unexpected Android mobile slots: " + ", ".join(problems))


def check_generated_android_runner(runner_lib_rs: Path, screens: bool = True):
    _require_screens(screens)
    source = runner_lib_rs.read_text(encoding="utf-8")
    for required in (
        "nsh::ui_sets!(",
        "set_app_patina_android_mixed_screens()",
        "nsh::components!(app_components)",
    ):
        if required not in source:
            raise ValueError(f"Generated android/lib.rs missing {required!r}")
    for forbidden in (
        "set_app_patina_android_mixed()",
        "nsh::main!(app_root())",
        "nsh::root!(app_root())",
    ):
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


def check_cargo_artifacts(jsonl_path: Path, *, screens: bool = True):
    _require_screens(screens)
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
            elif "nsh-app-patina-android-mixed-screens" in pkg and "cdylib" in kinds:
                runner = msg

    features = set(iptv_app.get("features", [])) if iptv_app else set()
    if not iptv_app or "mixed-ui" not in features:
        raise ValueError("Missing iptv-app lib artifact with mixed-ui feature")
    for forbidden in ("test-support", "mixed-pilot"):
        if forbidden in features:
            raise ValueError(f"Android mixed artifact must not enable {forbidden}")
    if "mixed-screens" not in features:
        raise ValueError("Missing iptv-app lib artifact with mixed-screens feature")
    problems = SHIPPED_FEATURES["problems"](packages)
    problems.extend(
        f"package {name}" for name in sorted({"nsh-testing", "nsh-dev"} & packages.keys())
    )
    if problems:
        raise ValueError(f"Unexpected Android fixture dependencies: {', '.join(problems)}")
    if not nsh_android or "js" not in nsh_android.get("features", []):
        raise ValueError("Missing nsh-platform-android artifact with js feature")
    if not runner or "js" not in runner.get("features", []):
        raise ValueError("Missing generated Android mixed-screens cdylib runner artifact with js feature")

    dep_info = find_dep_info(Path(iptv_app["filenames"][0]))
    inputs = dep_info.read_text(encoding="utf-8").replace("\\", "/")
    for component in ("mixed", "device", "model/contract", "view", "editors"):
        present = f"/screens/settings_view/{component}.rs" in inputs
        expected = component not in ("view", "editors")
        if present != expected:
            raise ValueError(
                f"Unexpected Settings renderer dependency {component} "
                f"(present={present}, expected={expected})"
            )
    for bridge_dep in SCREENS_BRIDGE_DEPS:
        if bridge_dep not in inputs:
            raise ValueError(f"Missing Android screens bridge dependency: {bridge_dep}")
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


def parse_args(argv: list[str] | None = None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--target-dir",
        type=Path,
        default=None,
        help="Separate Cargo target directory for Android mixed-screens checks",
    )
    parser.add_argument(
        "--screens",
        action="store_true",
        help="Accepted for compatibility; Android mixed-screens is the default and only build path.",
    )
    return parser.parse_args(argv)


def main(argv: list[str] | None = None):
    args = parse_args(argv)
    plan = resolve_build_plan(target_dir=args.target_dir, root=ROOT)

    os.chdir(ROOT)
    if git("rev-parse", "HEAD") != (ROOT / "nsh.rev").read_text(encoding="utf-8").strip() or git(
        "status", "--porcelain", "--untracked-files=no"
    ):
        raise SystemExit("Use a clean sibling nsh-patina at the revision in nsh.rev")

    check_app_entry(
        ROOT / plan["entry"],
        plan["manifest"],
        ROOT / "crates/iptv-app/nsh.json",
        shared_mobile_tsx=ROOT / MOBILE_SCREENS_SHARED,
    )
    check_bridge_manifest(plan["bridge_cargo"])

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
        check_bundle_stage(stage)

        runner_dir = plan["runner_dir"]
        check_generated_android_runner(runner_dir / "lib.rs")

        android_env = ndk_env(base_env)
        android_env["CARGO_TARGET_DIR"] = str(target_dir / "android")
        android_env["PATINA_ANDROID_MIXED_UI"] = "1"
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
        dep_info = check_cargo_artifacts(jsonl)
        shutil.copy2(stage / "bundle.js", target_dir / "bundle.js")
        shutil.copy2(stage / "bundle.nshc", target_dir / "bundle.nshc")
    print(f"Verified Android screens TSX runner ({dep_info.name})")


if __name__ == "__main__":
    main()
