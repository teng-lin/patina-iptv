#!/usr/bin/env python3
"""Select, audit, and verify the executable staged by the shipping iOS build."""
import argparse
import hashlib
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
import tomllib

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))
sys.path.insert(0, str(ROOT / "mixed/ios"))
from mixed.desktop_artifact import (  # noqa: E402
    SCREENS_PROFILE,
    SETTINGS_PROFILE,
    SHARED_SCREENS_RENDERERS,
)
from mixed.ios.build_ios import (  # noqa: E402
    bundle_ui,
    check_bundle,
    check_cli,
    check_fixture_isolation,
)
from mixed.ios.preflight import (  # noqa: E402
    NSH,
    SHIPPED_FEATURES,
    app_feature_problems,
    fixture_problems,
    pinned_revision,
    resolved_features,
)

MODES = ("mixed-screens", "previous-tsx")
DEFAULT_MODE = "mixed-screens"
TARGET = "aarch64-apple-ios"
RUNNER = "patina-ios-release"
RUNNER_SOURCE = ROOT / "mixed/ios/release-runner"
SHIPPING_MANIFEST = ROOT / "crates/iptv-app/nsh.json"
MARKER_REL = Path("nsh/patina-renderer.json")
RELEASE_MARKER = b"patina-ios-release-host-v1"
EMBEDDED_BYTECODE_MAGIC = b"PATINA-IOS-NSHC\0"
SCREENS_MARKER = SCREENS_PROFILE.encode()
SETTINGS_MARKER = SETTINGS_PROFILE.encode()
IOS_FEATURES = "mixed-screens,nsh-platform-ios/js"
IOS_WORKSPACE_FEATURES = "iptv-app/mixed-screens,nsh-platform-ios/js"
REQUIRED_IOS_BYTECODE_ATOMS = (
    b"primarySettingsOnly",
    b"renderSettings",
    b"tsx-settings",
    *(prop.encode() for prop, _ in SHARED_SCREENS_RENDERERS),
    *(marker.encode() for _, marker in SHARED_SCREENS_RENDERERS),
)
FORBIDDEN_IOS_BINARY_MARKERS = (
    SCREENS_MARKER,
    SETTINGS_MARKER,
    b"tsx-pip-controls",
    b"tsx-peer-sports",
    b"tsx-root",
)
FORBIDDEN_IOS_BYTECODE_ATOMS = (
    b"renderPipControls",
    b"renderSportsPreview",
    b"renderSportsRail",
    b"supportsPipSoundBadge",
    b"tsx-pip-controls",
    b"nsh/desktop",
)
FORBIDDEN_RUST_MARKERS = (
    RELEASE_MARKER,
    EMBEDDED_BYTECODE_MAGIC,
    SCREENS_MARKER,
    SETTINGS_MARKER,
    b"primarySettingsOnly",
)
MACHO_MAGICS = (
    b"\xcf\xfa\xed\xfe",  # MH_MAGIC_64
    b"\xfe\xed\xfa\xcf",  # MH_CIGAM_64
    b"\xca\xfe\xba\xbe",  # FAT_MAGIC
    b"\xbe\xba\xfe\xca",  # FAT_CIGAM
)


def sha256_file(path):
    digest = hashlib.sha256()
    with path.open("rb") as source:
        for block in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def read_json(path):
    if path.is_symlink() or not path.is_file():
        raise ValueError(f"Missing regular JSON file: {path}")
    try:
        result = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError) as exc:
        raise ValueError(f"Cannot read {path}") from exc
    if not isinstance(result, dict):
        raise ValueError(f"Expected a JSON object in {path}")
    return result


def read_plist(path):
    if path.is_symlink() or not path.is_file():
        raise ValueError(f"Missing regular plist file: {path}")
    try:
        result = plistlib.loads(path.read_bytes())
    except (OSError, ValueError, plistlib.InvalidFileException) as exc:
        raise ValueError(f"Cannot read {path}") from exc
    if not isinstance(result, dict):
        raise ValueError(f"Expected a plist dictionary in {path}")
    return result


def validate_mode(mode, env=None):
    if mode not in MODES:
        raise ValueError(f"PATINA_IOS_RENDERER must be one of {MODES}, got {mode!r}")
    env = os.environ if env is None else env
    for variable in (
        "PATINA_COMPILED_UI",
        "PATINA_IOS_COMPILED_UI",
        "PATINA_LINUX_RELEASE_HOST",
        "PATINA_ANDROID_MIXED_UI",
    ):
        if variable in env:
            raise ValueError(
                f"Unset {variable}; only the iOS package builder selects its release host"
            )
    version = env.get("VERSION")
    if version is not None and version != read_json(SHIPPING_MANIFEST).get("version"):
        raise ValueError("VERSION must match the stamped NSH manifest")
    return mode


def validate_candidate_host(nsh):
    if platform.system() != "Darwin":
        raise ValueError("The iOS release package requires macOS with the iPhoneOS SDK")
    revision = pinned_revision()
    if not nsh:
        raise ValueError("NSH must identify the pinned release CLI")
    check_cli(nsh, revision)
    return revision


def executable_path(app_dir, name):
    if not isinstance(name, str) or not name or Path(name).name != name or name in (".", ".."):
        raise ValueError("Invalid iOS executable name")
    path = app_dir / name
    if path.is_symlink() or not path.is_file() or not os.access(path, os.X_OK):
        raise ValueError(f"Missing regular executable: {path}")
    return path


def package_info(app_dir, *, screens=False):
    expected = read_json(SHIPPING_MANIFEST)
    if expected.get("root") != "App" or expected.get("rust") != ".":
        raise ValueError("Expected the shipping native NSH package scaffold")
    info = read_plist(app_dir / "Info.plist")
    if info.get("CFBundleIdentifier") != expected.get("id"):
        raise ValueError("Unexpected iOS CFBundleIdentifier")
    if info.get("CFBundleSupportedPlatforms") != ["iPhoneOS"]:
        raise ValueError("Expected an iPhoneOS device app bundle, not simulator")
    expected_family = expected.get("ios", {}).get("infoPlist", {}).get("UIDeviceFamily")
    if expected_family is not None and info.get("UIDeviceFamily") != expected_family:
        raise ValueError("Unexpected iOS UIDeviceFamily")
    min_os = info.get("MinimumOSVersion")
    if not isinstance(min_os, str) or not min_os.strip():
        raise ValueError("Missing iOS MinimumOSVersion in Info.plist")
    exe_name = info.get("CFBundleExecutable")
    if not isinstance(exe_name, str) or not exe_name or Path(exe_name).name != exe_name:
        raise ValueError("Invalid CFBundleExecutable in Info.plist")

    app_json = read_json(app_dir / "nsh/app.json")
    for key in ("id", "name", "schemes"):
        if app_json.get(key) != expected.get(key):
            raise ValueError(f"Unexpected iOS package identity field {key}")
    if screens:
        for key in ("dataDir", "fileTypes", "application", "links"):
            if key in app_json:
                raise ValueError(
                    f"Embedded iOS release host does not support package field {key}"
                )
    if (app_dir / "nsh/bundle.nshc").exists():
        raise ValueError("Unexpected external NSH bytecode in the iOS Rust/embedded package")
    return exe_name, min_os, expected


def _run_tool(args):
    result = subprocess.run(args, capture_output=True, text=True, check=True, timeout=60)
    return result.stdout


def verify_macho_device(binary, *, tool_runner=_run_tool):
    archs = tool_runner(["xcrun", "lipo", "-archs", str(binary)]).strip()
    if archs != "arm64":
        raise ValueError(f"Expected a thin arm64 iOS executable, got {archs!r}")
    build_info = tool_runner(["xcrun", "vtool", "-show-build", str(binary)])
    if re.search(r"^\s*platform IOSSIMULATOR\s*$", build_info, re.MULTILINE):
        raise ValueError("Expected an iPhoneOS device Mach-O, found IOSSIMULATOR")
    if not re.search(r"^\s*platform IOS\s*$", build_info, re.MULTILINE):
        raise ValueError("Expected an iPhoneOS device Mach-O (platform IOS)")
    entitlements = tool_runner(["otool", "-X", "-s", "__TEXT", "__entitlements", str(binary)])
    for line in entitlements.splitlines():
        fields = line.split("\t", 1)
        if len(fields) == 2 and any(
            re.fullmatch(r"[0-9a-f]+", word) for word in fields[1].split()
        ):
            raise ValueError(
                "Device iOS executable must not embed simulator __TEXT,__entitlements"
            )


def extract_embedded_bytecode(image):
    pos = image.find(EMBEDDED_BYTECODE_MAGIC)
    if pos == -1:
        raise ValueError("iOS candidate lacks framed embedded UI bytecode header")
    if image.find(EMBEDDED_BYTECODE_MAGIC, pos + len(EMBEDDED_BYTECODE_MAGIC)) != -1:
        raise ValueError("iOS candidate contains ambiguous embedded UI bytecode headers")
    header_end = pos + len(EMBEDDED_BYTECODE_MAGIC) + 8
    if header_end > len(image):
        raise ValueError("Truncated embedded UI bytecode header")
    length = int.from_bytes(image[pos + len(EMBEDDED_BYTECODE_MAGIC) : header_end], "little")
    if length == 0 or header_end + length > len(image):
        raise ValueError("Invalid embedded UI bytecode length in iOS candidate")
    return bytes(image[header_end : header_end + length])


def verify_image(
    binary,
    mode,
    bytecode=None,
    *,
    expected_bundle_sha=None,
    check_macho=True,
    tool_runner=_run_tool,
):
    with binary.open("rb") as source:
        magic = source.read(4)
        if magic not in MACHO_MAGICS:
            raise ValueError(f"Expected Mach-O executable: {binary}")
        with mmap.mmap(source.fileno(), 0, access=mmap.ACCESS_READ) as image:
            if mode == "scaffold":
                for marker in FORBIDDEN_RUST_MARKERS:
                    if image.find(marker) != -1:
                        raise ValueError(
                            f"Native iOS scaffold contains embedded UI marker {marker!r}"
                        )
            else:
                if image.find(RELEASE_MARKER) == -1:
                    raise ValueError("iOS candidate lacks packaged release host marker")
                for forbidden in FORBIDDEN_IOS_BINARY_MARKERS:
                    if image.find(forbidden) != -1:
                        raise ValueError(
                            f"iOS candidate contains desktop-only marker {forbidden!r}"
                        )
                embedded = extract_embedded_bytecode(image)
                for forbidden in FORBIDDEN_IOS_BYTECODE_ATOMS:
                    if forbidden in embedded:
                        raise ValueError(
                            f"iOS candidate bytecode contains desktop-only atom {forbidden!r}"
                        )
                for atom in REQUIRED_IOS_BYTECODE_ATOMS:
                    if atom not in embedded:
                        raise ValueError(
                            f"iOS candidate lacks required MobileScreens bytecode atom {atom!r}"
                        )
                if (
                    expected_bundle_sha is not None
                    and hashlib.sha256(embedded).hexdigest() != expected_bundle_sha
                ):
                    raise ValueError(
                        "iOS candidate embedded bytecode SHA-256 does not match renderer marker"
                    )
                if bytecode is not None and (not bytecode or embedded != bytecode):
                    raise ValueError(
                        "iOS candidate executable lacks the exact embedded MobileScreens bytecode"
                    )
    if check_macho:
        verify_macho_device(binary, tool_runner=tool_runner)


def write_marker(app_dir, mode, exe_name, *, bundle_sha=None, js_sha=None):
    marker = {"renderer": mode, "binary": exe_name, "target": TARGET}
    if bundle_sha is not None:
        marker["bundle_sha256"] = bundle_sha
    if js_sha is not None:
        marker["js_sha256"] = js_sha
    marker_path = app_dir / MARKER_REL
    marker_path.parent.mkdir(parents=True, exist_ok=True)
    marker_path.write_text(json.dumps(marker, indent=2) + "\n", encoding="utf-8")


def checked_release_runner(records, manifest):
    expected = {
        (ROOT / "crates/iptv-app/Cargo.toml").resolve(): ("mixed-screens",),
        (NSH / "crates/nsh-platform-ios/Cargo.toml").resolve(): ("js",),
        (NSH / "crates/nsh-engine/Cargo.toml").resolve(): ("js-core",),
    }
    binary = None
    opt_level = None
    resolved = set()
    packages = {}
    manifest = manifest.resolve()
    for record in records:
        if record.get("reason") != "compiler-artifact":
            continue
        path = Path(record["manifest_path"]).resolve()
        target = record["target"]
        features = record["features"]
        name = (
            path.parent.name
            if "custom-build" in target["kind"]
            else target["name"].replace("_", "-")
        )
        packages.setdefault(name, set()).update(features)
        if path in expected and "lib" in target["kind"]:
            missing = [f for f in expected[path] if f not in features]
            if missing:
                raise ValueError(
                    f"Missing required features {missing} for {path.parent.name}: {features}"
                )
            resolved.add(path)
        if path == manifest and target["name"] == RUNNER and "bin" in target["kind"]:
            profile = record.get("profile")
            if (
                not isinstance(profile, dict)
                or profile.get("test") is not False
                or profile.get("debug_assertions") is not False
                or profile.get("opt_level") not in ("1", "2", "3", "s", "z")
            ):
                raise ValueError(f"Expected optimized release profile, got {profile}")
            opt_level = profile["opt_level"]
            binary = Path(record["executable"]) if record.get("executable") else None
    if resolved != expected.keys() or binary is None:
        raise ValueError("Cargo did not report the expected iOS release runner and libraries")
    check_fixture_isolation(packages)
    return binary, opt_level, packages


def verify_evidence_manifest(evidence, exe_name, mode):
    manifest = read_json(evidence / "artifact.json")
    if (
        manifest.get("renderer") != mode
        or manifest.get("profile") != "release"
        or manifest.get("debug_assertions") is not False
        or manifest.get("opt_level") not in ("1", "2", "3", "s", "z")
        or manifest.get("target") != TARGET
        or manifest.get("entry") != "mixed/ios/Screens.tsx"
        or manifest.get("binary") != exe_name
    ):
        raise ValueError("Unexpected iOS release host evidence metadata")
    features = manifest.get("features")
    if (
        not isinstance(features, list)
        or set(features) != {"mixed-screens", "nsh-platform-ios/js"}
    ):
        raise ValueError("iOS release evidence must record exact production MobileScreens features")
    bytecode_path = evidence / "bundle.nshc"
    js_path = evidence / "bundle.js"
    for path in (bytecode_path, js_path):
        if path.is_symlink() or not path.is_file():
            raise ValueError(f"Missing regular iOS bundle artifact: {path}")
    if sha256_file(bytecode_path) != manifest.get("bundle_sha256"):
        raise ValueError("iOS evidence bundle.nshc SHA-256 does not match artifact.json")
    if sha256_file(js_path) != manifest.get("js_sha256"):
        raise ValueError("iOS evidence bundle.js SHA-256 does not match artifact.json")
    check_bundle(evidence)
    return manifest, bytecode_path, js_path


def install_candidate(app_dir, evidence, *, mode=DEFAULT_MODE, check_macho=True, tool_runner=_run_tool):
    validate_mode(mode, {})
    exe_name, _, _ = package_info(app_dir, screens=True)
    target_bin = executable_path(app_dir, exe_name)
    verify_image(target_bin, "scaffold", check_macho=check_macho, tool_runner=tool_runner)
    manifest, bytecode_path, _ = verify_evidence_manifest(evidence, exe_name, mode)
    candidate = executable_path(evidence, exe_name)
    if sha256_file(candidate) != manifest.get("binary_sha256"):
        raise ValueError("iOS candidate binary SHA-256 does not match artifact.json")
    bytecode = bytecode_path.read_bytes()
    verify_image(
        candidate,
        mode,
        bytecode,
        expected_bundle_sha=manifest["bundle_sha256"],
        check_macho=check_macho,
        tool_runner=tool_runner,
    )
    with tempfile.TemporaryDirectory(dir=app_dir) as temporary:
        staged = Path(temporary) / exe_name
        shutil.copy2(candidate, staged)
        if sha256_file(staged) != manifest["binary_sha256"]:
            raise ValueError("Staged iOS candidate SHA-256 mismatch")
        staged.replace(target_bin)
    write_marker(
        app_dir,
        mode,
        exe_name,
        bundle_sha=manifest["bundle_sha256"],
        js_sha=manifest["js_sha256"],
    )


def typecheck_ios_screens(nsh, staging):
    stage = staging / "typecheck"
    (stage / "ios").mkdir(parents=True)
    for path in (ROOT / "mixed").iterdir():
        if path.is_file() and path.suffix in (".ts", ".tsx", ".json"):
            shutil.copy2(path, stage / path.name)
    shutil.copy2(ROOT / "mixed/ios/BundledGuides.ts", stage / "BundledGuides.ts")
    shutil.copy2(ROOT / "mixed/ios/Screens.tsx", stage / "ios/Screens.tsx")
    shutil.copy2(ROOT / "mixed/tsconfig.json", stage / "ios/tsconfig.json")
    subprocess.run([str(nsh), "check", str(stage / "ios/Screens.tsx")], cwd=ROOT, check=True, timeout=120)


def check_preflight_device():
    packages = resolved_features(TARGET, IOS_FEATURES)
    problems = app_feature_problems(packages["iptv-app"])
    for name, feature in (("nsh-platform-ios", "js"), ("nsh-engine", "js-core")):
        if feature not in packages.get(name, set()):
            problems.append(f"missing {name}/{feature}")
    problems.extend(f"unexpected fixture {item}" for item in fixture_problems(packages))
    if problems:
        raise ValueError(f"{TARGET} preflight failed: " + ", ".join(problems))


def verify_mpvkit_receipt(mpvkit):
    receipt = mpvkit / ".patina-libavformat-sha256"
    pin = read_json(ROOT / "tools/mpv-runtime-ios/runtime-ios.json")["sha256"]
    if not receipt.is_file() or receipt.read_text(encoding="utf-8").strip() != pin:
        raise ValueError("Fetch the guarded MPVKit first with tools/fetch-mpvkit.sh")


def stage_runner_manifest(runner_dir):
    manifest = runner_dir / "Cargo.toml"
    text = manifest.read_text(encoding="utf-8")
    iptv_app_rel = "../../../crates/iptv-app"
    nsh_rel = "../../../../nsh-patina/"
    if iptv_app_rel not in text or nsh_rel not in text:
        raise ValueError("Unexpected path layout in mixed/ios/release-runner/Cargo.toml")
    # Match Cargo's lexical path resolution relative to ROOT so symlinked sibling
    # checkouts do not create duplicate package identities in Cargo.lock.
    rewritten = text.replace(iptv_app_rel, str(ROOT / "crates/iptv-app")).replace(
        nsh_rel, f"{ROOT.parent / 'nsh-patina'}/"
    )
    manifest.write_text(rewritten, encoding="utf-8")
    return manifest


def verify_runner_lock(runner_lock, root_lock=ROOT / "Cargo.lock"):
    root_packages = {
        (pkg["name"], pkg["version"]): (pkg.get("source"), pkg.get("checksum"))
        for pkg in tomllib.loads(root_lock.read_text(encoding="utf-8"))["package"]
    }
    runner_packages = tomllib.loads(runner_lock.read_text(encoding="utf-8"))["package"]
    saw_runner = False
    for pkg in runner_packages:
        key = (pkg["name"], pkg["version"])
        identity = (pkg.get("source"), pkg.get("checksum"))
        if key == (RUNNER, "0.1.0") and identity == (None, None):
            saw_runner = True
            continue
        expected = root_packages.get(key)
        if expected is None:
            raise ValueError(f"iOS runner lock introduced unpinned package {key[0]} {key[1]}")
        if identity != expected:
            raise ValueError(
                f"iOS runner lock drifted from root Cargo.lock for {key[0]} {key[1]}"
            )
    if not saw_runner:
        raise ValueError(f"iOS runner lock is missing {RUNNER} 0.1.0")


def select_bundle(mode, nsh, staging, config):
    validate_mode(mode, {})
    if mode == DEFAULT_MODE:
        typecheck_ios_screens(nsh, staging)
        return bundle_ui(Path(nsh).resolve(), staging, config)

    # The device runner embeds QuickJS bytecode. Restore the pinned pair
    # together so the JS evidence describes exactly the selected build.
    bundle = staging / "bundle"
    bundle.mkdir()
    subprocess.run(
        [sys.executable, ROOT / "tools/ci/verified_ui.py", "restore", "ios", bundle / "bundle.js"],
        cwd=ROOT, check=True, timeout=120,
    )
    check_bundle(bundle)
    return bundle


def build_candidate(app_dir, evidence, nsh, mpvkit, mode):
    validate_candidate_host(nsh)
    exe_name, min_os, config = package_info(app_dir, screens=True)
    verify_image(executable_path(app_dir, exe_name), "scaffold")
    check_preflight_device()
    mpvkit = mpvkit.resolve()
    verify_mpvkit_receipt(mpvkit)

    evidence = evidence.resolve()
    if evidence.exists():
        shutil.rmtree(evidence)
    evidence.mkdir(parents=True)

    with (ROOT / "rust-toolchain.toml").open("rb") as file:
        toolchain = tomllib.load(file)["toolchain"]["channel"]
    cargo = os.environ.get("IPTV_REAL_CARGO") or subprocess.check_output(
        ["rustup", "which", "--toolchain", toolchain, "cargo"], text=True
    ).strip()
    rustc = subprocess.check_output(
        ["rustup", "which", "--toolchain", toolchain, "rustc"], text=True
    ).strip()

    with tempfile.TemporaryDirectory(dir=evidence) as temporary:
        staging = Path(temporary)
        bundle_dir = select_bundle(mode, nsh, staging, config)
        bundle_nshc = bundle_dir / "bundle.nshc"
        bundle_js = bundle_dir / "bundle.js"
        # Bind evidence to the inputs selected before the native build.
        bundle_sha = sha256_file(bundle_nshc)
        js_sha = sha256_file(bundle_js)

        runner_dir = evidence / "runner"
        shutil.copytree(RUNNER_SOURCE, runner_dir)
        shutil.copy2(ROOT / "Cargo.lock", runner_dir / "Cargo.lock")
        manifest = stage_runner_manifest(runner_dir)

        cargo_target = Path(
            os.environ.get("CARGO_TARGET_DIR", ROOT / "target/ios-release-host-cargo")
        ).resolve()
        env = dict(
            os.environ,
            RUSTUP_TOOLCHAIN=toolchain,
            RUSTC=rustc,
            IPTV_RS_MPVKIT=str(mpvkit),
            IPHONEOS_DEPLOYMENT_TARGET=min_os,
            PATINA_IOS_COMPILED_UI=str(bundle_nshc),
            PATINA_IOS_SHIPPING_MANIFEST=str(SHIPPING_MANIFEST),
        )
        env.pop("PATINA_AIRPLAY_PROBE", None)

        base_args = ["--offline", "--manifest-path", str(manifest), "--target", TARGET]
        graph = subprocess.run(
            [cargo, "tree", *base_args, "-e", "normal,features", "--prefix", "none", "-f", "{p}|{f}", "--color", "never"],
            cwd=ROOT, env=env, capture_output=True, text=True, check=True, timeout=120,
        )
        verify_runner_lock(runner_dir / "Cargo.lock")
        check_fixture_isolation(SHIPPED_FEATURES["enabled"](graph.stdout))

        log_path = staging / "build.jsonl"
        with log_path.open("wb") as log:
            subprocess.run(
                [
                    cargo, "build", *base_args, "--locked", "--release",
                    "--target-dir", str(cargo_target),
                    "--message-format=json-render-diagnostics",
                ],
                cwd=ROOT, env=env, stdout=log, check=True, timeout=1800,
            )
        with log_path.open(encoding="utf-8") as log:
            built_bin, opt_level, _ = checked_release_runner(map(json.loads, log), manifest)

        shutil.copy2(bundle_nshc, evidence / "bundle.nshc")
        shutil.copy2(bundle_js, evidence / "bundle.js")
        out_bin = evidence / exe_name
        shutil.copy2(built_bin, out_bin)
        out_bin.chmod(0o755)
        artifact = {
            "renderer": mode,
            "profile": "release",
            "debug_assertions": False,
            "opt_level": opt_level,
            "target": TARGET,
            "entry": "mixed/ios/Screens.tsx",
            "features": ["mixed-screens", "nsh-platform-ios/js"],
            "binary": exe_name,
            "bundle_sha256": bundle_sha,
            "js_sha256": js_sha,
            "binary_sha256": sha256_file(out_bin),
        }
        (evidence / "artifact.json").write_text(
            json.dumps(artifact, indent=2) + "\n", encoding="utf-8"
        )
    install_candidate(app_dir, evidence, mode=mode)


def notice_commands(notices_dir, env=None):
    env = os.environ if env is None else env
    deny_checks = (
        ["check", "bans", "licenses", "sources"]
        if env.get("IPTV_DENY_ADVISORIES", "true") == "false"
        else ["check"]
    )
    cargo = env.get("IPTV_REAL_CARGO", "cargo")
    return {
        "deny": [
            cargo, "deny", "--locked", "--exclude-dev",
            "--manifest-path", "crates/iptv-app/Cargo.toml",
            "--features", IOS_FEATURES,
            "--target", TARGET, "--config", "deny.toml",
            *deny_checks,
        ],
        "about": [
            cargo, "about", "generate", "--fail", "--locked",
            "--config", "about.toml", "tools/ci/notices.hbs",
            "--features", IOS_WORKSPACE_FEATURES,
        ],
        "metadata": [
            cargo, "metadata", "--locked", "--format-version", "1",
            "--features", IOS_WORKSPACE_FEATURES,
        ],
        "inventory": [sys.executable, "tools/ci/component-inventory.py", "Cargo.lock"],
        "third_party": notices_dir / "THIRD-PARTY.html",
        "components": notices_dir / "components.json",
    }


def update_notices(mode, notices_dir):
    validate_mode(mode, {})
    cmds = notice_commands(notices_dir)
    subprocess.run(cmds["deny"], cwd=ROOT, check=True, timeout=300)
    about = subprocess.run(cmds["about"], cwd=ROOT, capture_output=True, text=True, check=True, timeout=300)
    cmds["third_party"].write_text(about.stdout, encoding="utf-8")
    meta = subprocess.run(cmds["metadata"], cwd=ROOT, capture_output=True, text=True, check=True, timeout=300)
    inv = subprocess.run(
        cmds["inventory"], input=meta.stdout, cwd=ROOT, capture_output=True, text=True, check=True, timeout=120
    )
    cmds["components"].write_text(inv.stdout, encoding="utf-8")
    inventory = json.loads(inv.stdout)
    names = {entry.get("name") for entry in inventory.get("components", []) if isinstance(entry, dict)}
    for required in ("nsh-js", "quickjs-jit"):
        if required not in names:
            raise ValueError(f"iOS mixed-screens component inventory is missing {required!r}")


def verify(app_dir, mode=None, evidence=None, *, check_macho=True, tool_runner=_run_tool):
    marker = read_json(app_dir / MARKER_REL)
    declared = marker.get("renderer")
    validate_mode(declared, {})
    if mode is not None:
        validate_mode(mode, {})
        if declared != mode:
            raise ValueError(f"iOS package renderer is {declared!r}, expected {mode!r}")
    if marker.get("target") != TARGET:
        raise ValueError(f"iOS package target is {marker.get('target')!r}, expected {TARGET!r}")
    exe_name, _, _ = package_info(app_dir, screens=True)
    if marker.get("binary") != exe_name:
        raise ValueError("iOS renderer marker binary does not match Info.plist")
    binary = executable_path(app_dir, exe_name)
    bytecode = None
    expected_bundle_sha = marker.get("bundle_sha256")
    for key in ("bundle_sha256", "js_sha256"):
        digest = marker.get(key)
        if not isinstance(digest, str) or not re.fullmatch("[0-9a-f]{64}", digest):
            raise ValueError(f"Invalid iOS renderer marker {key}")
    if evidence is not None:
        manifest, bytecode_path, _ = verify_evidence_manifest(evidence, exe_name, declared)
        if any(marker[key] != manifest[key] for key in ("bundle_sha256", "js_sha256")):
            raise ValueError("iOS package marker differs from embedded build evidence")
        if sha256_file(binary) != manifest["binary_sha256"]:
            raise ValueError("iOS package executable differs from embedded build evidence")
        bytecode = bytecode_path.read_bytes()
    if declared == "previous-tsx":
        # Signing receives only the app. Check both marker digests against the
        # trusted checkout before using the marker to verify embedded bytecode.
        from tools.ci.verified_ui import verified_files

        pinned = verified_files("ios")
        if (
            hashlib.sha256(pinned["js"]).hexdigest() != marker["js_sha256"]
            or hashlib.sha256(pinned["nshc"]).hexdigest() != expected_bundle_sha
        ):
            raise ValueError("iOS previous-tsx bundle differs from the verified pin")
    verify_image(
        binary,
        declared,
        bytecode,
        expected_bundle_sha=expected_bundle_sha,
        check_macho=check_macho,
        tool_runner=tool_runner,
    )
    return declared


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    p_val = sub.add_parser("validate")
    p_val.add_argument("mode")
    p_val.add_argument("--nsh")
    p_prep = sub.add_parser("prepare")
    p_prep.add_argument("mode")
    p_prep.add_argument("app", type=Path)
    p_prep.add_argument("evidence", type=Path)
    p_prep.add_argument("nsh")
    p_prep.add_argument("--mpvkit", type=Path, default=ROOT / "target/mpvkit")
    p_not = sub.add_parser("notices")
    p_not.add_argument("mode")
    p_not.add_argument("notices_dir", type=Path)
    p_ver = sub.add_parser("verify")
    p_ver.add_argument("app", type=Path)
    p_ver.add_argument("--mode")
    p_ver.add_argument("--evidence", type=Path)
    args = parser.parse_args()
    try:
        if args.command == "validate":
            validate_mode(args.mode)
            if args.nsh:
                validate_candidate_host(args.nsh)
        elif args.command == "prepare":
            validate_mode(args.mode)
            build_candidate(args.app, args.evidence, args.nsh, args.mpvkit, args.mode)
            verify(args.app, args.mode, args.evidence)
        elif args.command == "notices":
            update_notices(args.mode, args.notices_dir)
        else:
            verify(args.app, args.mode, args.evidence)
    except (ValueError, OSError, subprocess.SubprocessError) as exc:
        parser.exit(1, f"iOS release host: {exc}\n")


if __name__ == "__main__":
    main()
