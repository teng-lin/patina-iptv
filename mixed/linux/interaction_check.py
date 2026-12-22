#!/usr/bin/env python3
"""Exercise Settings in an existing optimized Linux mixed package, offline."""

import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import tarfile
import tempfile

import package_check
import rollback_check

BUS_CONFIG = """<busconfig>
<type>session</type><listen>unix:tmpdir=/tmp</listen><auth>EXTERNAL</auth>
<policy context="default"><allow send_destination="*"/><allow receive_sender="*"/>
<allow own="*"/></policy></busconfig>
"""
SETTINGS = {
    "format": "iptv-rs.settings", "version": 7,
    "global": {
        "appearance.accent": "amber", "appearance.ui_transparency": 65,
        "general.auto_update": False, "general.resume_last_channel": False,
        "guide.autoplay": False,
    },
    "playlists": {}, "groups": {},
}


def copy_checked(source, destination):
    digest = package_check.sha256_file(source)
    shutil.copyfile(source, destination)
    if package_check.sha256_file(destination) != digest:
        raise ValueError(f"Input changed during copy: {source.name}")
    return digest


def prepare(binary, archive, work, *, screens=False):
    builder = work / "builder"
    builder.mkdir()
    for name in (binary.name, "artifact.json", "bundle.js"):
        copy_checked(binary.parent / name, builder / name)
    staged = builder / binary.name
    bundle = builder / "bundle.js"
    package_check.verify_release_inputs(staged, staged, bundle, screens=screens)
    package_check.verify_embedded_binary(staged, bundle)
    digest = copy_checked(archive, work / "package.tar.gz")
    with tarfile.open(work / "package.tar.gz", "r:gz") as package:
        package.extractall(work / "extract", filter="data")
    extracted = work / "extract/opt/patina/patina"
    if package_check.sha256_file(extracted) != package_check.sha256_file(staged):
        raise ValueError("Extracted executable differs from verified release binary")
    package_check.verify_extracted_package(work / "extract")
    print(f"ARCHIVE_SHA256={digest}", flush=True)
    print(f"BINARY_SHA256={package_check.sha256_file(staged)}", flush=True)
    print(f"BUNDLE_SHA256={package_check.sha256_file(bundle)}", flush=True)


def native_artifact(records):
    apps = [
        r for r in records if r.get("reason") == "compiler-artifact"
        and r.get("target", {}).get("kind") == ["bin"]
        and r["target"].get("name") == "iptv-app"
    ]
    if len(apps) != 1:
        raise ValueError("Expected one iptv-app binary artifact")
    app = apps[0]
    profile = app.get("profile", {})
    features = app.get("features")
    manifest = package_check.ROOT / "crates/iptv-app/Cargo.toml"
    if (app.get("manifest_path") != str(manifest) or not app.get("executable") or profile.get("debug_assertions") is not False
            or profile.get("test") is not False or profile.get("opt_level") not in {"1", "2", "3", "s", "z"}
            or features != []):
        raise ValueError("Expected a native optimized build without the mixed renderer or test support")
    return Path(app["executable"])


def prepare_rollback(work):
    # Build the fallback from this checkout. Merely rejecting the candidate
    # bundle cannot distinguish a native binary from an older mixed binary.
    env = os.environ.copy()
    for name in ("PATINA_COMPILED_UI", "PATINA_LINUX_RELEASE_HOST", "PATINA_ANDROID_MIXED_UI"):
        env.pop(name, None)
    # Never read the application's ordinary release path. Another build can
    # replace its executable after Cargo exits but before we take the snapshot.
    import fcntl
    target = Path(env.get("CARGO_TARGET_DIR", package_check.ROOT / "target")).resolve() / "patina-rollback"
    target.mkdir(parents=True, exist_ok=True)
    with (target / ".snapshot.lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        built = subprocess.run(
            ["cargo", "build", "--target-dir", str(target), "--locked", "--release", "-p", "iptv-app", "--bin", "iptv-app",
             "--message-format=json-render-diagnostics"],
            cwd=package_check.ROOT, env=env, stdout=subprocess.PIPE, text=True, check=True,
        )
        source = native_artifact(json.loads(line) for line in built.stdout.splitlines())
        if source.resolve() != target / "release/iptv-app":
            raise ValueError("Expected executable under private native target")
        binary = work / "builder/native-patina"
        digest = copy_checked(source, binary)
    bundle = work / "builder/bundle.js"
    rollback_check.verify_native_binary(binary, bundle)
    mpv_dir = work / "extract/opt/patina/lib"
    archive = work / "native.tar.gz"
    package_check.stage_package(binary, mpv_dir, work / "native-stage", archive)
    root = work / "native"
    with tarfile.open(archive, "r:gz") as package:
        package.extractall(root, filter="data")
    package_check.verify_extracted_package(root)
    extracted = root / "opt/patina/patina"
    if package_check.sha256_file(extracted) != package_check.sha256_file(work / "native-stage/opt/patina/patina"):
        raise ValueError("Native package does not match staged fallback")
    rollback_check.verify_native_binary(extracted, bundle)
    print(f"NATIVE_BUILD_SHA256={digest}", flush=True)
    print(f"NATIVE_PACKAGE_BINARY_SHA256={package_check.sha256_file(extracted)}", flush=True)


def sandbox_command(work, *, rollback=False):
    command = [
        "bwrap", "--unshare-net", "--unshare-pid", "--unshare-ipc",
        "--die-with-parent", "--new-session", "--clearenv",
        "--ro-bind", "/usr", "/usr", "--ro-bind", "/etc", "/etc",
        "--symlink", "usr/bin", "/bin", "--symlink", "usr/lib", "/lib",
        "--symlink", "usr/lib", "/lib64", "--dev", "/dev", "--proc", "/proc",
        "--tmpfs", "/tmp", "--tmpfs", "/run", "--bind", str(work), "/scratch",
        "--chdir", "/scratch",
    ]
    environment = {
        "PATH": "/usr/bin:/bin", "HOME": "/scratch/home", "LANG": "C.UTF-8",
        "GDK_BACKEND": "x11", "GIO_USE_VFS": "local", "GSETTINGS_BACKEND": "memory",
        "LIBGL_ALWAYS_SOFTWARE": "1", "ATSPI_DBUS_IMPLEMENTATION": "dbus-daemon",
        "RUST_LOG": "info",
        "__EGL_VENDOR_LIBRARY_FILENAMES": "/usr/share/glvnd/egl_vendor.d/50_mesa.json",
    }
    for name in ("CONFIG", "DATA", "CACHE", "STATE"):
        environment[f"XDG_{name}_HOME"] = f"/scratch/home/{name.lower()}"
    environment["XDG_RUNTIME_DIR"] = "/scratch/home/run"
    for key, value in environment.items():
        command.extend(("--setenv", key, value))
    return command + [
        "--", "dbus-run-session", "--config-file=/scratch/bus.conf", "--",
        "/usr/bin/python3", "/scratch/interaction_driver.py",
    ] + (["--rollback"] if rollback else [])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--archive", type=Path, required=True)
    parser.add_argument("--screens", action="store_true", help="Check a mixed-screens archive")
    parser.add_argument("--rollback", action="store_true", help="Build and exercise the native fallback")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="patina-interaction-") as temporary:
        work = Path(temporary)
        prepare(args.binary.resolve(), args.archive.resolve(), work, screens=args.screens)
        if args.rollback:
            prepare_rollback(work)
        settings = work / "home/.local/share/iptv-rs/settings.json"
        settings.parent.mkdir(parents=True)
        settings.write_text(json.dumps(SETTINGS), encoding="utf-8")
        for name in ("config", "data", "cache", "state", "run"):
            (work / "home" / name).mkdir(mode=0o700)
        (work / "bus.conf").write_text(BUS_CONFIG, encoding="utf-8")
        (work / "synthetic.m3u").write_text(
            '#EXTM3U\n#EXTINF:-1 tvg-id="synthetic-one" group-title="Synthetic",Synthetic Channel\n'
            "https://example.invalid/synthetic.ts\n", encoding="utf-8",
        )
        shutil.copyfile(Path(__file__).with_name("interaction_driver.py"), work / "interaction_driver.py")
        subprocess.run(sandbox_command(work, rollback=args.rollback), check=True, timeout=300 if args.rollback else 180)


if __name__ == "__main__":
    main()
