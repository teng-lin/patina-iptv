"""Verify the opt-in Settings-only Android TSX entry, generated runner, and NDK check."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]
ANDROID_DIR = ROOT / "mixed/android"
NSH = ROOT.parent / "nsh-patina"
ANDROID_NDK_VERSION = "30.0.16248370"
ANDROID_MIN_SDK = "26"
TARGET_TRIPLE = "aarch64-linux-android"
RUNNER_FEATURES = "js,svg"


def git(*args):
    return subprocess.check_output(["git", *args], cwd=NSH, text=True).strip()


def check_app_entry(app_tsx: Path, manifest_json: Path, shipping_manifest_json: Path):
    source = app_tsx.read_text(encoding="utf-8")
    for forbidden in (
        "nsh/desktop",
        "<Window",
        "peerSettings",
        "guide=",
        "channels=",
        "sports=",
        "recordings=",
        "searchClear=",
    ):
        if forbidden in source:
            raise ValueError(f"Android Settings-only entry must not include {forbidden!r}")
    for required in (
        "../Settings",
        "../TextEditor",
        "SettingsBridge.frame(0)",
        "MixedRoot",
        "tsx-settings",
    ):
        if required not in source:
            raise ValueError(f"Android Settings-only entry missing {required!r}")

    manifest = json.loads(manifest_json.read_text(encoding="utf-8"))
    if manifest.get("root") is not None:
        raise ValueError("Android mixed manifest must not set 'root'")
    if manifest.get("entry") != "App.tsx" or manifest.get("rust") != "bridge":
        raise ValueError("Android mixed manifest must point to App.tsx and bridge")

    shipping = json.loads(shipping_manifest_json.read_text(encoding="utf-8"))
    if shipping.get("root") != "App":
        raise ValueError("Default shipping crates/iptv-app/nsh.json must keep root='App'")


def check_bundle_stage(stage: Path):
    for name in ("app.json", "bundle.js", "bundle.nshc"):
        path = stage / name
        if not path.is_file() or path.stat().st_size == 0:
            raise ValueError(f"Missing or empty Android TSX build artifact: {name}")
    bundle = (stage / "bundle.js").read_text(encoding="utf-8")
    for required in ("patina/desktop", "SettingsBridge", "MixedRoot", "tsx-settings"):
        if required not in bundle:
            raise ValueError(f"Compiled Android bundle missing {required!r}")
    for forbidden in ("nsh/desktop", "peerSettings"):
        if forbidden in bundle:
            raise ValueError(f"Compiled Android bundle unexpectedly includes {forbidden!r}")


def check_generated_android_runner(runner_lib_rs: Path):
    source = runner_lib_rs.read_text(encoding="utf-8")
    for required in (
        "nsh::ui_sets!(",
        "set_app_patina_android_mixed()",
        "nsh::components!(app_components)",
    ):
        if required not in source:
            raise ValueError(f"Generated android/lib.rs missing {required!r}")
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


def check_cargo_artifacts(jsonl_path: Path, expect_embedded_ui: bool = True):
    iptv_app = None
    nsh_android = None
    runner = None
    with jsonl_path.open(encoding="utf-8") as log:
        for line in log:
            line = line.strip()
            if not line:
                continue
            msg = json.loads(line)
            if msg.get("reason") != "compiler-artifact":
                continue
            pkg = msg.get("package_id", "")
            kinds = msg["target"].get("kind", [])
            if "iptv-app#" in pkg and "lib" in kinds:
                iptv_app = msg
            elif "nsh-platform-android#" in pkg and ("rlib" in kinds or "cdylib" in kinds):
                nsh_android = msg
            elif "nsh-app-patina-android-mixed" in pkg and "cdylib" in kinds:
                runner = msg

    if not iptv_app or "mixed-ui" not in iptv_app.get("features", []):
        raise ValueError("Missing iptv-app lib artifact with mixed-ui feature")
    if "test-support" in iptv_app.get("features", []):
        raise ValueError("Android mixed artifact must not enable test-support")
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
    for lab_only in (
        "/shell/mixed/search.rs",
        "/shell/mixed/sports.rs",
        "/shell/mixed/recordings.rs",
        "/screens/search_view/model.rs",
        "/screens/recordings_view/model.rs",
        "/screens/recordings_view/model/pilot.rs",
        "/screens/sports_view/model.rs",
        "/screens/sports_view/model/pilot.rs",
    ):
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
        default=ROOT / "target/mixed-android",
        help="Separate Cargo target directory for Android mixed checks",
    )
    args = parser.parse_args()

    os.chdir(ROOT)
    if git("rev-parse", "HEAD") != (ROOT / "nsh.rev").read_text(encoding="utf-8").strip() or git(
        "status", "--porcelain", "--untracked-files=no"
    ):
        raise SystemExit("Use a clean sibling nsh-patina at the revision in nsh.rev")

    check_app_entry(
        ANDROID_DIR / "App.tsx",
        ANDROID_DIR / "nsh.json",
        ROOT / "crates/iptv-app/nsh.json",
    )

    cli = os.getenv("NSH_CLI") or str(NSH / "target/release/nsh")
    target_dir = args.target_dir.resolve()
    target_dir.mkdir(parents=True, exist_ok=True)
    tmp_dir = target_dir / "tmp"
    tmp_dir.mkdir(parents=True, exist_ok=True)

    base_env = dict(os.environ)
    base_env.setdefault("CARGO_TARGET_DIR", str(target_dir / "host"))
    base_env["TMPDIR"] = str(tmp_dir)
    base_env.setdefault("CARGO_BUILD_JOBS", "4")
    base_env.setdefault("CARGO_PROFILE_DEV_DEBUG", "0")

    with tempfile.TemporaryDirectory(dir=target_dir) as tmp:
        stage = Path(tmp)
        subprocess.run([cli, "check", "mixed/android/App.tsx"], env=base_env, check=True)
        subprocess.run(
            [cli, "build", "mixed/android/App.tsx", "-o", str(stage)],
            env=base_env,
            check=True,
        )
        check_bundle_stage(stage)

        runner_dir = ANDROID_DIR / ".nsh/rust-describe/android"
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
        dep_info = check_cargo_artifacts(jsonl, expect_embedded_ui=True)
        shutil.copy2(stage / "bundle.js", target_dir / "bundle.js")
        shutil.copy2(stage / "bundle.nshc", target_dir / "bundle.nshc")
    print(f"Verified Android Settings-only TSX runner ({dep_info.name})")


if __name__ == "__main__":
    main()
