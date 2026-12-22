#!/usr/bin/env python3
"""Select and verify the executable staged by the macOS package script."""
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
from mixed.desktop_artifact import (  # noqa: E402
    SCREENS_PROFILE, SETTINGS_PROFILE, sha256_file, verify_bundle_payload,
    verify_metadata, verify_release_inputs,
)

MODES = ("rust", "mixed-screens")
DEFAULT_MODE = "mixed-screens"
MARKER = "patina-renderer.json"
SCREENS_MARKER = SCREENS_PROFILE.encode()
SETTINGS_MARKER = SETTINGS_PROFILE.encode()
RELEASE_MARKER = b"patina-macos-release-host-v1"
MACHO_MAGICS = (
    b"\xcf\xfa\xed\xfe",  # MH_MAGIC_64 (little-endian, arm64/x86_64)
    b"\xfe\xed\xfa\xcf",  # MH_CIGAM_64
    b"\xca\xfe\xba\xbe",  # FAT_MAGIC
    b"\xbe\xba\xfe\xca",  # FAT_CIGAM
)
SHA256_RE = re.compile(r"^[0-9a-f]{64}$")


def validate_mode(mode, env=None):
    if mode not in MODES:
        raise ValueError(f"PATINA_MACOS_RENDERER must be one of {MODES}, got {mode!r}")
    env = os.environ if env is None else env
    for variable in ("PATINA_COMPILED_UI", "PATINA_MACOS_RELEASE_HOST", "PATINA_ANDROID_MIXED_UI"):
        if variable in env:
            raise ValueError(f"Unset {variable}; only the macOS package builder selects its release host")
    version = env.get("VERSION")
    if version is not None and version != read_json(ROOT / "crates/iptv-app/nsh.json").get("version"):
        raise ValueError("VERSION must match the stamped NSH manifest")
    return mode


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


def marker_path(app):
    return app / "Contents/Resources" / MARKER


def package_info(app, *, screens=False):
    expected = read_json(ROOT / "crates/iptv-app/nsh.json")
    if expected.get("root") != "App" or expected.get("rust") != ".":
        raise ValueError("Expected the shipping native NSH package scaffold")
    plist = read_plist(app / "Contents/Info.plist")
    if plist.get("CFBundleIdentifier") != expected.get("id"):
        raise ValueError(
            f"Unexpected macOS CFBundleIdentifier: {plist.get('CFBundleIdentifier')!r}"
        )
    if plist.get("CFBundleName") != expected.get("name"):
        raise ValueError(f"Unexpected macOS CFBundleName: {plist.get('CFBundleName')!r}")
    if plist.get("CFBundleShortVersionString") != expected.get("version"):
        raise ValueError(
            f"Unexpected macOS CFBundleShortVersionString: {plist.get('CFBundleShortVersionString')!r}"
        )
    exe_name = plist.get("CFBundleExecutable")
    if not isinstance(exe_name, str) or not exe_name or Path(exe_name).name != exe_name or exe_name in (".", ".."):
        raise ValueError(f"Invalid macOS CFBundleExecutable: {exe_name!r}")
    expected_schemes = expected.get("schemes") or []
    declared_schemes = {
        scheme
        for entry in plist.get("CFBundleURLTypes", [])
        if isinstance(entry, dict)
        for scheme in entry.get("CFBundleURLSchemes", [])
        if isinstance(scheme, str)
    }
    if not set(expected_schemes).issubset(declared_schemes):
        raise ValueError(
            f"macOS Info.plist CFBundleURLTypes missing schemes {expected_schemes!r}"
        )
    macos_plist = (expected.get("macos") or {}).get("infoPlist") or {}
    for key, value in macos_plist.items():
        if plist.get(key) != value:
            raise ValueError(f"Unexpected macOS Info.plist field {key}")

    nsh_dir = app / "Contents/Resources/nsh"
    info = read_json(nsh_dir / "app.json")
    for key in ("name", "id", "appearance", "schemes", "version", "window"):
        if info.get(key) != expected.get(key):
            raise ValueError(f"Unexpected macOS package identity field {key}")
    if screens:
        # The embedded executable matches the current packaged host's options.
        # A future manifest option must be wired deliberately, not dropped.
        for key in (
            "dataDir",
            "logDir",
            "fileTypes",
            "singleInstance",
            "application",
            "links",
            "activationPolicy",
        ):
            if key in info:
                raise ValueError(f"Embedded macOS release host does not support package field {key}")
        default_size = info.get("window", {}).get("defaultSize") if isinstance(info.get("window"), dict) else None
        if not isinstance(default_size, dict):
            raise ValueError("Missing macOS package window.defaultSize")
        for axis in ("width", "height"):
            value = default_size.get(axis)
            if isinstance(value, bool) or not isinstance(value, int) or value < 1:
                raise ValueError(f"Invalid macOS package window.defaultSize.{axis}")
    if (nsh_dir / "bundle.nshc").exists():
        raise ValueError("Unexpected external NSH bytecode in the macOS Rust/embedded package")
    return exe_name


def executable(app, name):
    if not isinstance(name, str) or not name or Path(name).name != name or name in (".", ".."):
        raise ValueError("Invalid macOS executable name")
    path = app / "Contents/MacOS" / name
    if path.is_symlink() or not path.is_file() or not os.access(path, os.X_OK):
        raise ValueError(f"Missing regular executable: {path}")
    return path


def verify_image(binary, mode, bundle=None):
    with binary.open("rb") as source:
        magic = source.read(4)
        if magic not in MACHO_MAGICS:
            raise ValueError(f"Expected macOS Mach-O executable: {binary}")
        with mmap.mmap(source.fileno(), 0, access=mmap.ACCESS_READ) as image:
            if mode == "rust":
                if any(image.find(marker) != -1 for marker in (SCREENS_MARKER, SETTINGS_MARKER, RELEASE_MARKER)):
                    raise ValueError("Native rollback contains an embedded UI profile marker")
            elif bundle is not None:
                if (
                    not bundle
                    or image.find(bundle) == -1
                    or image.find(RELEASE_MARKER) == -1
                    or image.find(SETTINGS_MARKER) != -1
                ):
                    raise ValueError("macOS release binary lacks the exact embedded screens bundle or packaged host marker")
                verify_bundle_payload(bundle.decode("utf-8"), screens=True, subject="macOS")
            elif (
                image.find(SCREENS_MARKER) == -1
                or image.find(RELEASE_MARKER) == -1
                or image.find(SETTINGS_MARKER) != -1
            ):
                raise ValueError("macOS release binary lacks the embedded screens profile or packaged host marker")


def write_marker(app, mode, name, bundle_sha=None):
    marker = {"renderer": mode, "binary": name}
    if bundle_sha is not None:
        marker["bundle_sha256"] = bundle_sha
    path = marker_path(app)
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(marker, indent=2) + "\n", encoding="utf-8")


def prepare_native(app):
    name = package_info(app)
    verify_image(executable(app, name), "rust")
    write_marker(app, "rust", name)


def candidate_evidence(evidence, name):
    manifest = read_json(evidence / "artifact.json")
    verify_metadata(manifest, name, screens=True)
    if set(manifest["features"]) != {"mixed-ui", "mixed-screens"}:
        raise ValueError("macOS release candidate must have exactly the production screens features")
    bundle = evidence / "bundle.js"
    if bundle.is_symlink() or not bundle.is_file():
        raise ValueError("Missing regular macOS candidate bundle")
    if sha256_file(bundle) != manifest.get("bundle_sha256"):
        raise ValueError("macOS candidate bundle differs from build evidence")
    return manifest, bundle


def install_candidate(app, evidence):
    name = package_info(app, screens=True)
    target = executable(app, name)
    verify_image(target, "rust")  # the actual staging input must be the native NSH runner
    manifest, bundle = candidate_evidence(evidence, name)
    candidate = executable_in_dir(evidence, name)
    verify_release_inputs(candidate, candidate, bundle, screens=True)
    verify_image(candidate, "mixed-screens", bundle.read_bytes())
    # Verify before replacing the runner; publish atomically in Contents/MacOS.
    with tempfile.TemporaryDirectory(dir=target.parent) as temporary:
        staged = Path(temporary) / name
        shutil.copy2(candidate, staged)
        verify_release_inputs(candidate, staged, bundle, screens=True)
        staged.replace(target)
    write_marker(app, "mixed-screens", name, manifest["bundle_sha256"])


def executable_in_dir(directory, name):
    if not isinstance(name, str) or not name or Path(name).name != name or name in (".", ".."):
        raise ValueError("Invalid macOS executable name")
    path = directory / name
    if path.is_symlink() or not path.is_file() or not os.access(path, os.X_OK):
        raise ValueError(f"Missing regular executable: {path}")
    return path


def deployment_target():
    pin = read_json(ROOT / "tools/mpv-runtime-unix/runtime-macos.json")
    minimum = pin.get("macos_minimum")
    if not isinstance(minimum, str) or not re.fullmatch(r"\d+(?:\.\d+)+", minimum):
        raise ValueError(f"Invalid macos_minimum in runtime-macos.json: {minimum!r}")
    return minimum


def build_commands(nsh, cargo, stage, target, env, machine=None):
    from mixed.build_desktop import build_plan

    arch = platform.machine() if machine is None else machine
    plan = build_plan("Darwin", arch, profile="release", screens=True)
    commands = [
        [nsh, "check", plan["entry"]],
        [nsh, "build", plan["entry"], "-o", str(stage)],
        [cargo, *plan["cargo_cmd"][1:]],
    ]
    build_env = dict(
        env,
        PATINA_COMPILED_UI=str(stage / "bundle.js"),
        PATINA_MACOS_RELEASE_HOST="1",
        PATINA_UPDATE_PACKAGE="dmg",
        CARGO_TARGET_DIR=str(target),
    )
    build_env.setdefault("MACOSX_DEPLOYMENT_TARGET", deployment_target())
    return commands, build_env


def validate_candidate_host(nsh):
    if platform.system() != "Darwin" or platform.machine() not in ("arm64", "x86_64"):
        raise ValueError("The macOS release package requires a Darwin arm64/x86_64 host")
    sibling = ROOT.parent / "nsh-patina"

    def git(*args):
        return subprocess.check_output(["git", *args], cwd=sibling, text=True).strip()

    revision = (ROOT / "nsh.rev").read_text(encoding="utf-8").strip()
    if git("rev-parse", "HEAD") != revision or git(
        "status", "--porcelain", "--untracked-files=no"
    ):
        raise ValueError("Use the clean sibling NSH revision in nsh.rev")
    if not nsh:
        raise ValueError("NSH must identify the pinned release CLI")
    version = subprocess.check_output([nsh, "--version"], text=True).strip()
    match = re.match(r"^nsh \S+ \(([0-9a-f]{7,40})(?:\s|\))", version)
    if not match or not revision.startswith(match.group(1)):
        raise ValueError(f"NSH CLI does not match nsh.rev: {version}")


def build_candidate(app, evidence, nsh):
    from mixed.build_desktop import publish

    # Check again after the native scaffold: the sibling may have changed.
    validate_candidate_host(nsh)
    name = package_info(app, screens=True)
    verify_image(executable(app, name), "rust")
    evidence.mkdir(parents=True, exist_ok=True)
    target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target/macos-release-host-cargo")).resolve()
    cargo = os.environ.get("IPTV_REAL_CARGO", "cargo")
    with tempfile.TemporaryDirectory(dir=evidence.parent) as temporary:
        stage = Path(temporary)
        commands, env = build_commands(nsh, cargo, stage, target, os.environ)
        for cmd in commands[:2]:
            subprocess.run(cmd, cwd=ROOT, check=True)
        with (stage / "build.jsonl").open("wb") as log:
            subprocess.run(commands[2], cwd=ROOT, env=env, stdout=log, check=True)
        publish(stage, evidence / name, profile="release", screens=True)
    install_candidate(app, evidence)


def verify(app, mode, evidence=None, reference=None):
    validate_mode(mode, {})
    exe_name = package_info(app, screens=mode == "mixed-screens")
    marker = read_json(marker_path(app))
    if marker.get("renderer") != mode:
        raise ValueError(f"macOS package renderer does not match {mode}")
    name = marker.get("binary")
    if name != exe_name:
        raise ValueError(
            f"macOS package marker binary {name!r} does not match Info.plist {exe_name!r}"
        )
    binary = executable(app, name)
    bundle = None
    if mode == "mixed-screens":
        marker_sha = marker.get("bundle_sha256")
        if not isinstance(marker_sha, str) or not SHA256_RE.match(marker_sha):
            raise ValueError("macOS mixed-screens marker lacks a valid bundle_sha256")
        if evidence is not None:
            manifest, path = candidate_evidence(evidence, name)
            if marker_sha != manifest["bundle_sha256"]:
                raise ValueError("macOS package marker differs from embedded build evidence")
            bundle = path.read_bytes()
    elif "bundle_sha256" in marker:
        raise ValueError("Native rollback declares an embedded bundle")
    verify_image(binary, mode, bundle)
    if reference is not None:
        if marker != read_json(marker_path(reference)):
            raise ValueError("macOS package marker differs from its staged package")
        if sha256_file(binary) != sha256_file(executable(reference, name)):
            raise ValueError("macOS package executable differs from its staged package")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    validate = sub.add_parser("validate")
    validate.add_argument("mode")
    validate.add_argument("--nsh")
    prepare = sub.add_parser("prepare")
    prepare.add_argument("mode")
    prepare.add_argument("app", type=Path)
    prepare.add_argument("evidence", type=Path)
    prepare.add_argument("nsh")
    check = sub.add_parser("verify")
    check.add_argument("mode")
    check.add_argument("app", type=Path)
    check.add_argument("--evidence", type=Path)
    check.add_argument("--reference", type=Path)
    args = parser.parse_args()
    try:
        if args.command == "validate":
            validate_mode(args.mode)
            if args.mode == "mixed-screens" and args.nsh is not None:
                validate_candidate_host(args.nsh)
        elif args.command == "prepare":
            validate_mode(args.mode)
            if args.mode == "rust":
                prepare_native(args.app)
                verify(args.app, args.mode)
            else:
                build_candidate(args.app, args.evidence, args.nsh)
                verify(args.app, args.mode, args.evidence)
        else:
            verify(args.app, args.mode, args.evidence, args.reference)
    except (ValueError, OSError, subprocess.CalledProcessError) as exc:
        parser.exit(1, f"macOS release host: {exc}\n")


if __name__ == "__main__":
    main()
