"""Build the Settings-only desktop entry and publish a verified local executable."""
import argparse
from contextlib import contextmanager
import hashlib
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

ROOT = Path(__file__).resolve().parents[1]
NSH = ROOT.parent / "nsh-patina"
try:
    from mixed.mobile_library import MOBILE_SLOT_BRIDGE_DEPS
except ImportError:
    from mobile_library import MOBILE_SLOT_BRIDGE_DEPS

PROFILES = ("debug", "release")
SETTINGS_ENTRY = "mixed/App.tsx"
SCREENS_ENTRY = "mixed/Lab.tsx"
DESKTOP_ONLY_BRIDGE_DEPS = ("/shell/mixed/updates.rs",)
SCREENS_BRIDGE_DEPS = (
    "/shell/mixed/search.rs",
    "/shell/mixed/recordings.rs",
    "/shell/mixed/sports.rs",
    "/shell/mixed/confirmation.rs",
    "/shell/mixed/recovery.rs",
    "/library_ui/organization_view/mixed.rs",
    "/screens/search_view/model.rs",
    "/screens/recordings_view/model.rs",
    "/screens/sports_view/model.rs",
    "/screens/vod_view/model.rs",
    *MOBILE_SLOT_BRIDGE_DEPS,
    *DESKTOP_ONLY_BRIDGE_DEPS,
)
# The bridge remains compiled even when these optional Lab renderers are
# omitted. Packaged Screens must mount both visual implementations.
SCREENS_REQUIRED_RENDERERS = {
    "renderPlayerStatus": "tsx-player-status",
    "renderStartupRecovery": "tsx-startup-recovery",
}
SETTINGS_ONLY_EXCLUDED_DEPS = (
    *SCREENS_BRIDGE_DEPS,
    "/screens/recordings_view/model/pilot.rs",
    "/screens/sports_view/model/pilot.rs",
)


def git(*args):
    return subprocess.check_output(["git", *args], cwd=NSH, text=True).strip()


def resolve_options(argv=None, env=None):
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
    parser.add_argument(
        "--screens",
        action="store_true",
        help="Opt-in mixed screens desktop build (compiles mixed/Lab.tsx with mixed-screens).",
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
    return profile, args.screens


def resolve_profile(argv=None, env=None):
    return resolve_options(argv, env)[0]


def build_plan(host, machine, profile="debug", root=ROOT, screens=False):
    if profile not in PROFILES:
        raise ValueError(f"Unsupported profile: {profile!r} (expected one of {PROFILES})")
    ext = ".exe" if host == "Windows" else ""
    base = "target/mixed-desktop-screens" if screens else "target/mixed-desktop"
    directory = root / (f"{base}-release" if profile == "release" else base)
    output = directory / ("patina" + ext)
    entry = SCREENS_ENTRY if screens else SETTINGS_ENTRY
    feature = "mixed-screens" if screens else "mixed-ui"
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
        feature,
    ]
    if profile == "release":
        cargo_cmd.append("--release")
    cargo_cmd.extend([*flags, "--message-format=json-render-diagnostics"])
    return {
        "profile": profile,
        "screens": screens,
        "entry": entry,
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


def publish(stage, output, profile="debug", screens=False, entry=None):
    expected_entry = SCREENS_ENTRY if screens else SETTINGS_ENTRY
    resolved_entry = expected_entry if entry is None else entry
    if resolved_entry != expected_entry:
        raise ValueError(
            f"Unexpected entry point: {resolved_entry!r} (expected {expected_entry!r})"
        )
    with (stage / "build.jsonl").open(encoding="utf-8") as log:
        app = next((m for m in map(json.loads, log)
                    if m.get("executable") and m["target"]["name"] == "iptv-app"), None)
    features = set(app["features"]) if app else set()
    forbidden_features = {"test-support", "mixed-pilot"}
    if not screens:
        forbidden_features.add("mixed-screens")
    required_features = {"mixed-ui", "mixed-screens"} if screens else {"mixed-ui"}
    if not app or not required_features.issubset(features) or (features & forbidden_features):
        raise ValueError("Unexpected desktop artifact or features")
    binary = Path(app["executable"])
    opt_level, debug_assertions = _verify_profile(app, binary, profile)
    inputs = binary.with_suffix(".d").read_text(encoding="utf-8").replace("\\", "/")
    for component in ("mixed", "device", "model/contract", "view", "editors"):
        present = f"/screens/settings_view/{component}.rs" in inputs
        if present != (component not in ("view", "editors")):
            raise ValueError(f"Unexpected Settings renderer dependency: {component}")
    if screens:
        for bridge_dep in SCREENS_BRIDGE_DEPS:
            if bridge_dep not in inputs:
                raise ValueError(f"Missing screens bridge dependency: {bridge_dep}")
    else:
        for lab_only in SETTINGS_ONLY_EXCLUDED_DEPS:
            if lab_only in inputs:
                raise ValueError(
                    f"Unexpected experimental lab dependency in Settings-only build: {lab_only}"
                )

    bundle = (stage / "bundle.js").read_bytes()
    if screens:
        source = bundle.decode("utf-8")
        for prop, marker in SCREENS_REQUIRED_RENDERERS.items():
            # Match a compiled JSX property, not an incidental module symbol.
            key = rf"""(?:{prop}|"{prop}"|'{prop}')"""
            binding = re.search(rf"(?<![\w$]){key}\s*:\s*([^,}}\s]+)", source)
            if not binding or binding[1] in ("undefined", "null", "void", "false", "!1", "0"):
                raise ValueError(f"Missing screens renderer binding: {prop}")
            if not any(f"{quote}{marker}{quote}" in source for quote in ('"', "'", "`")):
                raise ValueError(f"Missing screens renderer marker: {marker}")

    # Concurrent Cargo builds can replace the artifact before we copy it.
    # Validate the copy, then publish with a same-filesystem rename.
    candidate = stage / output.name
    shutil.copy2(binary, candidate)
    with candidate.open("rb") as executable:
        with mmap.mmap(executable.fileno(), 0, access=mmap.ACCESS_READ) as image:
            if not bundle or image.find(bundle) == -1:
                raise ValueError("Desktop executable lacks the requested bundle")
            binary_sha256 = hashlib.sha256(image).hexdigest()
    manifest = {
        "profile": profile,
        "entry": resolved_entry,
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


def cargo_build_env(host, base_env, bundle_path, directory):
    env = dict(base_env, PATINA_COMPILED_UI=str(bundle_path))
    env.setdefault("CARGO_TARGET_DIR", str(directory / "cargo"))
    if host == "Darwin" and env.get("PATINA_MPV_LIB") and not env.get("IPTV_RS_MPV_LIB_DIR"):
        env["IPTV_RS_MPV_LIB_DIR"] = env["PATINA_MPV_LIB"]
    return env


def main(argv=None):
    os.chdir(ROOT)
    host = platform.system()
    if host not in ("Linux", "Darwin", "Windows"):
        raise SystemExit("Expected a desktop host")
    try:
        profile, screens = resolve_options(sys.argv[1:] if argv is None else argv)
    except ValueError as exc:
        raise SystemExit(str(exc)) from exc
    if git("rev-parse", "HEAD") != Path("nsh.rev").read_text().strip() or git(
        "status", "--porcelain", "--untracked-files=no"
    ):
        raise SystemExit("Use a clean sibling nsh-patina at the revision in nsh.rev")
    plan = build_plan(host, platform.machine(), profile=profile, root=ROOT, screens=screens)
    cli = os.getenv("NSH_CLI") or str(NSH / "target/release" / ("nsh" + plan["ext"]))
    directory = plan["directory"]
    directory.mkdir(parents=True, exist_ok=True)
    output = plan["output"]
    with publication_owner(directory), tempfile.TemporaryDirectory(dir=directory) as tmp:
        stage = Path(tmp)
        subprocess.run([cli, "check", plan["entry"]], check=True)
        subprocess.run([cli, "build", plan["entry"], "-o", stage], check=True)
        env = cargo_build_env(host, os.environ, stage / "bundle.js", directory)
        with (stage / "build.jsonl").open("wb") as log:
            subprocess.run(plan["cargo_cmd"], stdout=log, env=env, check=True)
        publish(stage, output, profile=profile, screens=screens, entry=plan["entry"])
    mode = f"{profile}, screens" if screens else profile
    print(f"Built {output} ({mode})")



if __name__ == "__main__":
    main()
