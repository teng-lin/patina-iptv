"""Build the Settings-only desktop entry and publish a verified local executable."""
import argparse
from contextlib import contextmanager
import hashlib
import json
import mmap
import os
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
NSH = ROOT.parent / "nsh-patina"
PROFILES = ("debug", "release")


def git(*args):
    return subprocess.check_output(["git", *args], cwd=NSH, text=True).strip()


def resolve_profile(argv=None, env=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--profile",
        default=None,
        help="Cargo profile to build (debug or release; default: debug).",
    )
    parser.add_argument(
        "--release",
        action="store_true",
        help="Opt-in release profile build (shorthand for --profile release).",
    )
    args = parser.parse_args([] if argv is None else argv)
    if args.release and args.profile is not None and args.profile != "release":
        raise ValueError("Conflicting profile flags: --release with --profile " + args.profile)
    if args.profile is not None:
        profile = args.profile
    elif args.release:
        profile = "release"
    else:
        source_env = os.environ if env is None else env
        profile = source_env.get("PATINA_MIXED_PROFILE", "debug")
    if profile not in PROFILES:
        raise ValueError(f"Unsupported profile: {profile!r} (expected one of {PROFILES})")
    return profile


def build_plan(host, machine, profile="debug", root=ROOT):
    if profile not in PROFILES:
        raise ValueError(f"Unsupported profile: {profile!r} (expected one of {PROFILES})")
    ext = ".exe" if host == "Windows" else ""
    directory = root / (
        "target/mixed-desktop-release" if profile == "release" else "target/mixed-desktop"
    )
    output = directory / ("patina" + ext)
    flags = []
    if host == "Darwin":
        arch = {"arm64": "aarch64", "x86_64": "x86_64"}[machine]
        flags = ["--target", f"{arch}-apple-darwin"]
    cargo_cmd = [
        "cargo",
        "build",
        "--locked",
        "-p",
        "iptv-app",
        "--bin",
        "iptv-app",
        "--features",
        "mixed-ui",
    ]
    if profile == "release":
        cargo_cmd.append("--release")
    cargo_cmd.extend([*flags, "--message-format=json-render-diagnostics"])
    return {
        "profile": profile,
        "ext": ext,
        "directory": directory,
        "output": output,
        "cargo_cmd": cargo_cmd,
    }


def _verify_profile(app, binary, profile):
    if profile not in PROFILES:
        raise ValueError(f"Unsupported profile: {profile!r}")
    meta = app.get("profile")
    output_dir = binary.parent.name.lower()
    if profile == "release":
        if (
            not isinstance(meta, dict)
            or meta.get("test") is not False
            or meta.get("debug_assertions") is not False
            or meta.get("opt_level") not in ("1", "2", "3", "s", "z")
        ):
            raise ValueError("Unexpected cargo metadata for release profile build")
        if output_dir != "release":
            raise ValueError(f"Unexpected binary path for release path: {binary}")
        return str(meta.get("opt_level")), False
    if (
        not isinstance(meta, dict)
        or meta.get("test") is not False
        or meta.get("debug_assertions") is not True
        or meta.get("opt_level") not in ("0", "1", "2", "3", "s", "z")
    ):
        raise ValueError("Unexpected cargo metadata for debug profile build")
    if output_dir != "debug":
        raise ValueError(f"Unexpected binary path for debug profile: {binary}")
    return meta["opt_level"], True


@contextmanager
def publication_owner(directory):
    # mkdir is exclusive on all desktop hosts. Hold ownership across Cargo and
    # publication so builders cannot interleave their artifacts or evidence.
    lock = directory / ".build-lock"
    try:
        lock.mkdir()
    except FileExistsError as exc:
        raise SystemExit(
            f"A desktop build already owns {directory}. If the build was interrupted, "
            f"remove {lock} after confirming no builder is running."
        ) from exc
    try:
        yield
    finally:
        lock.rmdir()


def publish(stage, output, profile="debug"):
    with (stage / "build.jsonl").open(encoding="utf-8") as log:
        app = next((m for m in map(json.loads, log)
                    if m.get("executable") and m["target"]["name"] == "iptv-app"), None)
    if not app or "mixed-ui" not in app["features"] or "test-support" in app["features"]:
        raise ValueError("Unexpected desktop artifact or features")
    binary = Path(app["executable"])
    opt_level, debug_assertions = _verify_profile(app, binary, profile)
    inputs = binary.with_suffix(".d").read_text(encoding="utf-8").replace("\\", "/")
    for component in ("mixed", "device", "model/contract", "view", "editors"):
        present = f"/screens/settings_view/{component}.rs" in inputs
        if present != (component not in ("view", "editors")):
            raise ValueError(f"Unexpected Settings renderer dependency: {component}")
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
            raise ValueError(f"Unexpected experimental lab dependency in Settings-only build: {lab_only}")

    # Concurrent Cargo builds can replace the artifact before we copy it.
    # Validate the copy, then publish with a same-filesystem rename.
    candidate = stage / output.name
    shutil.copy2(binary, candidate)
    bundle = (stage / "bundle.js").read_bytes()
    with candidate.open("rb") as executable:
        with mmap.mmap(executable.fileno(), 0, access=mmap.ACCESS_READ) as image:
            if not bundle or image.find(bundle) == -1:
                raise ValueError("Desktop executable lacks the requested bundle")
            binary_sha256 = hashlib.sha256(image).hexdigest()
    manifest = {
        "profile": profile,
        "opt_level": opt_level,
        "debug_assertions": debug_assertions,
        "features": list(app["features"]),
        "binary": output.name,
        "bundle_sha256": hashlib.sha256(bundle).hexdigest(),
        "binary_sha256": binary_sha256,
    }
    manifest_tmp = stage / "artifact.json"
    manifest_tmp.write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    # Invalidate old evidence before changing either published input. The new
    # manifest is the commit point; a partial publication has no valid evidence.
    manifest_path = output.parent / "artifact.json"
    manifest_path.unlink(missing_ok=True)
    candidate.replace(output)
    (stage / "bundle.js").replace(output.parent / "bundle.js")
    manifest_tmp.replace(manifest_path)
    return manifest


def main(argv=None):
    os.chdir(ROOT)
    host = platform.system()
    if host not in ("Linux", "Darwin", "Windows"):
        raise SystemExit("Expected a desktop host")
    try:
        profile = resolve_profile(sys.argv[1:] if argv is None else argv)
    except ValueError as exc:
        raise SystemExit(str(exc)) from exc
    if git("rev-parse", "HEAD") != Path("nsh.rev").read_text().strip() or git(
        "status", "--porcelain", "--untracked-files=no"
    ):
        raise SystemExit("Use a clean sibling nsh-patina at the revision in nsh.rev")
    plan = build_plan(host, platform.machine(), profile=profile, root=ROOT)
    cli = os.getenv("NSH_CLI") or str(NSH / "target/release" / ("nsh" + plan["ext"]))
    directory = plan["directory"]
    directory.mkdir(parents=True, exist_ok=True)
    output = plan["output"]
    with publication_owner(directory), tempfile.TemporaryDirectory(dir=directory) as tmp:
        stage = Path(tmp)
        subprocess.run([cli, "check", "mixed/App.tsx"], check=True)
        subprocess.run([cli, "build", "mixed/App.tsx", "-o", stage], check=True)
        env = dict(os.environ, PATINA_COMPILED_UI=str(stage / "bundle.js"))
        env.setdefault("CARGO_TARGET_DIR", str(directory / "cargo"))
        with (stage / "build.jsonl").open("wb") as log:
            subprocess.run(plan["cargo_cmd"], stdout=log, env=env, check=True)
        publish(stage, output, profile=profile)
    print(f"Built {output} ({profile})")


if __name__ == "__main__":
    main()
