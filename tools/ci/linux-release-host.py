#!/usr/bin/env python3
"""Select and verify the executable staged by the real Linux package script."""
import argparse
import json
import mmap
import os
from pathlib import Path
import platform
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
PACKAGE_FORMATS = ("deb", "rpm", "pacman", "appimage")
PACKAGE_STAMP = "patina-package"
MARKER = "patina-renderer.json"
SCREENS_MARKER = SCREENS_PROFILE.encode()
SETTINGS_MARKER = SETTINGS_PROFILE.encode()
RELEASE_MARKER = b"patina-linux-release-host-v1"


def validate_mode(mode, env=None):
    if mode not in MODES:
        raise ValueError(f"PATINA_LINUX_RENDERER must be one of {MODES}, got {mode!r}")
    env = os.environ if env is None else env
    for variable in ("PATINA_COMPILED_UI", "PATINA_LINUX_RELEASE_HOST", "PATINA_ANDROID_MIXED_UI"):
        if variable in env:
            raise ValueError(f"Unset {variable}; only the Linux package builder selects its release host")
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


def package_info(directory, *, screens=False):
    info = read_json(directory / "nsh/app.json")
    expected = read_json(ROOT / "crates/iptv-app/nsh.json")
    if expected.get("root") != "App" or expected.get("rust") != ".":
        raise ValueError("Expected the shipping native NSH package scaffold")
    for key in ("name", "id", "appearance", "schemes", "version", "window"):
        if info.get(key) != expected.get(key):
            raise ValueError(f"Unexpected Linux package identity field {key}")
    if screens:
        # The embedded executable matches the current packaged host's options.
        # A future manifest option must be wired deliberately, not dropped.
        for key in ("dataDir", "logDir", "fileTypes", "singleInstance", "application", "links"):
            if key in info:
                raise ValueError(f"Embedded Linux release host does not support package field {key}")
        default_size = info.get("window", {}).get("defaultSize") if isinstance(info.get("window"), dict) else None
        if not isinstance(default_size, dict):
            raise ValueError("Missing Linux package window.defaultSize")
        for axis in ("width", "height"):
            value = default_size.get(axis)
            if isinstance(value, bool) or not isinstance(value, int) or value < 1:
                raise ValueError(f"Invalid Linux package window.defaultSize.{axis}")
    if (directory / "nsh/bundle.nshc").exists():
        raise ValueError("Unexpected external NSH bytecode in the Linux Rust/embedded package")


def executable(directory, name):
    if not isinstance(name, str) or not name or Path(name).name != name or name in (".", ".."):
        raise ValueError("Invalid Linux executable name")
    path = directory / name
    if path.is_symlink() or not path.is_file() or not os.access(path, os.X_OK):
        raise ValueError(f"Missing regular executable: {path}")
    return path


def verify_image(binary, mode, bundle=None):
    with binary.open("rb") as source:
        if source.read(4) != b"\x7fELF":
            raise ValueError(f"Expected Linux ELF executable: {binary}")
        with mmap.mmap(source.fileno(), 0, access=mmap.ACCESS_READ) as image:
            if mode == "rust":
                if any(image.find(marker) != -1 for marker in (SCREENS_MARKER, SETTINGS_MARKER, RELEASE_MARKER)):
                    raise ValueError("Native rollback contains an embedded UI profile marker")
            elif (
                not bundle or image.find(bundle) == -1
                or image.find(RELEASE_MARKER) == -1
                or image.find(SETTINGS_MARKER) != -1
            ):
                raise ValueError("Linux candidate lacks the exact embedded screens bundle or packaged host marker")
            else:
                verify_bundle_payload(bundle.decode("utf-8"), screens=True, subject="Linux")


def write_marker(directory, mode, name, bundle_sha=None):
    marker = {"renderer": mode, "binary": name}
    if bundle_sha is not None:
        marker["bundle_sha256"] = bundle_sha
    (directory / MARKER).write_text(json.dumps(marker, indent=2) + "\n", encoding="utf-8")


def prepare_native(directory, name):
    package_info(directory)
    verify_image(executable(directory, name), "rust")
    write_marker(directory, "rust", name)


def candidate_evidence(evidence, name):
    manifest = read_json(evidence / "artifact.json")
    verify_metadata(manifest, name, screens=True)
    if set(manifest["features"]) != {"mixed-ui", "mixed-screens"}:
        raise ValueError("Linux release candidate must have exactly the production screens features")
    bundle = evidence / "bundle.js"
    if bundle.is_symlink() or not bundle.is_file():
        raise ValueError("Missing regular Linux candidate bundle")
    if sha256_file(bundle) != manifest.get("bundle_sha256"):
        raise ValueError("Linux candidate bundle differs from build evidence")
    return manifest, bundle


def install_candidate(directory, name, evidence):
    package_info(directory, screens=True)
    target = executable(directory, name)
    verify_image(target, "rust")  # the actual staging input must be the native NSH runner
    manifest, bundle = candidate_evidence(evidence, name)
    candidate = executable(evidence, name)
    verify_release_inputs(candidate, candidate, bundle, screens=True)
    verify_image(candidate, "mixed-screens", bundle.read_bytes())
    # Verify before replacing the runner; publish atomically in the staging directory.
    with tempfile.TemporaryDirectory(dir=directory) as temporary:
        staged = Path(temporary) / name
        shutil.copy2(candidate, staged)
        verify_release_inputs(candidate, staged, bundle, screens=True)
        staged.replace(target)
    write_marker(directory, "mixed-screens", name, manifest["bundle_sha256"])


def build_commands(nsh, cargo, stage, target, env):
    from mixed.build_desktop import build_plan

    plan = build_plan("Linux", "x86_64", profile="release", screens=True)
    commands = [
        [nsh, "check", plan["entry"]],
        [nsh, "build", plan["entry"], "-o", str(stage)],
        [cargo, *plan["cargo_cmd"][1:]],
    ]
    build_env = dict(env, PATINA_COMPILED_UI=str(stage / "bundle.js"),
                     PATINA_LINUX_RELEASE_HOST="1", CARGO_TARGET_DIR=str(target))
    return commands, build_env


def validate_candidate_host(nsh):
    if platform.system() != "Linux" or platform.machine() != "x86_64":
        raise ValueError("The Linux release package currently targets x86_64 Linux")
    sibling = ROOT.parent / "nsh-patina"
    def git(*args):
        return subprocess.check_output(["git", *args], cwd=sibling, text=True).strip()
    revision = (ROOT / "nsh.rev").read_text().strip()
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


def build_candidate(directory, name, evidence, nsh):
    from mixed.build_desktop import publish

    # Check again after the native scaffold: the sibling may have changed.
    validate_candidate_host(nsh)
    package_info(directory, screens=True)
    verify_image(executable(directory, name), "rust")
    evidence.mkdir()
    target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target/linux-release-host-cargo")).resolve()
    with tempfile.TemporaryDirectory(dir=evidence.parent) as temporary:
        stage = Path(temporary)
        commands, env = build_commands(nsh, os.environ["IPTV_REAL_CARGO"], stage, target, os.environ)
        for cmd in commands[:2]:
            subprocess.run(cmd, cwd=ROOT, check=True)
        with (stage / "build.jsonl").open("wb") as log:
            subprocess.run(commands[2], cwd=ROOT, env=env, stdout=log, check=True)
        publish(stage, evidence / name, profile="release", screens=True)
    install_candidate(directory, name, evidence)


def verify_package_stamp(directory, expected_format):
    if expected_format not in PACKAGE_FORMATS:
        raise ValueError(f"Unsupported Linux package format: {expected_format!r}")
    stamp = directory / PACKAGE_STAMP
    if stamp.is_symlink() or not stamp.is_file():
        raise ValueError(f"Missing Linux package updater stamp: {stamp}")
    try:
        actual = stamp.read_text(encoding="utf-8").strip()
    except (OSError, UnicodeDecodeError) as exc:
        raise ValueError(f"Cannot read Linux package updater stamp: {stamp}") from exc
    if actual != expected_format:
        raise ValueError(
            f"Linux package updater stamp is {actual!r}, expected {expected_format!r}"
        )


def verify(directory, mode, evidence, reference=None, package_format=None):
    validate_mode(mode, {})
    package_info(directory, screens=mode == "mixed-screens")
    if package_format is not None:
        verify_package_stamp(directory, package_format)
    marker = read_json(directory / MARKER)
    if marker.get("renderer") != mode:
        raise ValueError(f"Linux package renderer does not match {mode}")
    name = marker.get("binary")
    binary = executable(directory, name)
    bundle = None
    if mode == "mixed-screens":
        manifest, path = candidate_evidence(evidence, name)
        if marker.get("bundle_sha256") != manifest["bundle_sha256"]:
            raise ValueError("Linux package marker differs from embedded build evidence")
        bundle = path.read_bytes()
    elif "bundle_sha256" in marker:
        raise ValueError("Native rollback declares an embedded bundle")
    verify_image(binary, mode, bundle)
    if reference is not None:
        if marker != read_json(reference / MARKER):
            raise ValueError("Linux package marker differs from its staged package")
        if sha256_file(binary) != sha256_file(executable(reference, name)):
            raise ValueError("Linux package executable differs from its staged package")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    validate = sub.add_parser("validate")
    validate.add_argument("mode")
    validate.add_argument("--nsh")
    prepare = sub.add_parser("prepare")
    prepare.add_argument("mode")
    prepare.add_argument("directory", type=Path)
    prepare.add_argument("executable")
    prepare.add_argument("evidence", type=Path)
    prepare.add_argument("nsh")
    check = sub.add_parser("verify")
    check.add_argument("mode")
    check.add_argument("directory", type=Path)
    check.add_argument("evidence", type=Path)
    check.add_argument("--reference", type=Path)
    check.add_argument("--package-format", choices=PACKAGE_FORMATS)
    args = parser.parse_args()
    try:
        if args.command == "validate":
            validate_mode(args.mode)
            if args.mode == "mixed-screens" and args.nsh is not None:
                validate_candidate_host(args.nsh)
        elif args.command == "prepare":
            validate_mode(args.mode)
            if args.mode == "rust":
                prepare_native(args.directory, args.executable)
            else:
                build_candidate(args.directory, args.executable, args.evidence, args.nsh)
            verify(args.directory, args.mode, args.evidence)
        else:
            verify(args.directory, args.mode, args.evidence, args.reference, args.package_format)
    except (ValueError, OSError, subprocess.CalledProcessError) as exc:
        parser.exit(1, f"Linux release host: {exc}\n")


if __name__ == "__main__":
    main()
