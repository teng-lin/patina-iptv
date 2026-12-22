#!/usr/bin/env python3
"""Exercise Settings in an existing optimized Linux mixed package, offline."""

import argparse
import json
import mmap
import os
from pathlib import Path
import re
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
SCREENS_MARKER = b"tsx-root-mixed-screens-v1"
SETTINGS_MARKER = b"tsx-root-mixed-ui-v1"
RELEASE_MARKER = b"patina-linux-release-host-v1"
HEX_SHA256 = re.compile(r"^[0-9a-f]{64}$")
EXEC_LINE = re.compile(r'^exec "\./([^/"]+)" "\$@"$')
EXTRACT_TIMEOUT = 30


def copy_checked(source, destination):
    digest = package_check.sha256_file(source)
    shutil.copyfile(source, destination)
    if package_check.sha256_file(destination) != digest:
        raise ValueError(f"Input changed during copy: {source.name}")
    return digest


def prepare(binary, archive, work, *, screens=True):
    if not screens:
        raise ValueError("Standalone Settings-only mode is retired; use Screens")
    builder = work / "builder"
    builder.mkdir()
    for name in (binary.name, "artifact.json", "bundle.js"):
        copy_checked(binary.parent / name, builder / name)
    staged = builder / binary.name
    bundle = builder / "bundle.js"
    package_check.verify_release_inputs(staged, staged, bundle, screens=True)
    package_check.verify_embedded_binary(staged, bundle, screens=True)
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
    for name in ("PATINA_COMPILED_UI", "PATINA_LINUX_RELEASE_HOST", "PATINA_MACOS_RELEASE_HOST", "PATINA_ANDROID_MIXED_UI"):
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


def normalize_sha256(value, label):
    normalized = value.strip().lower()
    if not HEX_SHA256.match(normalized):
        raise ValueError(f"Invalid {label} SHA-256: {value!r}")
    return normalized


def _single_member(members, prefix, label):
    matches = [m for m in members if m.startswith(prefix)]
    # Only use canonical DEB member names for temporary files and ar lookups.
    valid_names = {prefix + suffix for suffix in ("", ".gz", ".xz", ".bz2", ".lzma", ".zst")}
    if len(matches) != 1 or matches[0] not in valid_names:
        raise ValueError(f"Expected exactly one {label} member in DEB, found {matches!r}")
    return matches[0]


def _extract_ar_member(deb_path, member, dest_file):
    with dest_file.open("wb") as out:
        subprocess.run(
            ["ar", "p", str(deb_path), member],
            stdout=out,
            check=True,
            timeout=EXTRACT_TIMEOUT,
        )


def read_deb_control(deb_path, work):
    members = subprocess.check_output(
        ["ar", "t", str(deb_path)], text=True, timeout=EXTRACT_TIMEOUT
    ).splitlines()
    control_member = _single_member(members, "control.tar", "control.tar*")
    control_tar = work / f"{deb_path.name}.{control_member}"
    _extract_ar_member(deb_path, control_member, control_tar)
    try:
        with tarfile.open(control_tar, "r:*") as archive:
            candidates = [
                m for m in archive.getmembers()
                if m.isfile() and m.name in ("control", "./control")
            ]
            if len(candidates) != 1:
                raise ValueError(f"Expected one control file in {deb_path.name}")
            raw = archive.extractfile(candidates[0]).read().decode("utf-8")
    finally:
        control_tar.unlink(missing_ok=True)
    fields = {}
    for line in raw.splitlines():
        if ":" in line and not line[0].isspace():
            key, val = line.split(":", 1)
            fields[key.strip()] = val.strip()
    return fields


def extract_deb_payload(deb_path, dest, work):
    members = subprocess.check_output(
        ["ar", "t", str(deb_path)], text=True, timeout=EXTRACT_TIMEOUT
    ).splitlines()
    data_member = _single_member(members, "data.tar", "data.tar*")
    data_tar = work / f"{deb_path.name}.{data_member}"
    _extract_ar_member(deb_path, data_member, data_tar)
    dest.mkdir(parents=True, exist_ok=True)
    try:
        with tarfile.open(data_tar, "r:*") as archive:
            archive.extractall(dest, filter="data")
    except (tarfile.TarError, OSError) as exc:
        raise ValueError(f"Unsafe or unreadable DEB payload in {deb_path.name}: {exc}") from exc
    finally:
        data_tar.unlink(missing_ok=True)


def parse_deb_launcher(dest):
    launcher = dest / "usr/bin/patina"
    if launcher.is_symlink() or not launcher.is_file() or not os.access(launcher, os.X_OK):
        raise ValueError(f"Missing regular executable launcher: {launcher}")
    lines = [line.strip() for line in launcher.read_text(encoding="utf-8").splitlines()]
    if "cd /opt/patina" not in lines:
        raise ValueError(f"Launcher missing 'cd /opt/patina': {launcher}")
    exec_targets = [m.group(1) for line in lines if (m := EXEC_LINE.match(line))]
    if len(exec_targets) != 1:
        raise ValueError(f"Launcher must have one exec target: {launcher}")
    target = exec_targets[0]
    if target in ("", ".", "..") or Path(target).name != target:
        raise ValueError(f"Unsafe launcher target {target!r}")
    return target


def verify_deb_elf_markers(binary, *, expect_mixed):
    with binary.open("rb") as source:
        if source.read(4) != b"\x7fELF":
            raise ValueError(f"Expected Linux ELF executable: {binary}")
        with mmap.mmap(source.fileno(), 0, access=mmap.ACCESS_READ) as image:
            has_screens = image.find(SCREENS_MARKER) != -1
            has_settings = image.find(SETTINGS_MARKER) != -1
            has_release = image.find(RELEASE_MARKER) != -1
            if expect_mixed:
                if not (has_screens and has_release) or has_settings:
                    raise ValueError(f"Mixed DEB executable lacks expected screens/release markers: {binary}")
            elif has_screens or has_settings or has_release:
                raise ValueError(f"Native DEB executable contains unexpected embedded TSX markers: {binary}")


def prepare_deb_package(deb_path, expected_deb_sha256, dest, work, *, expect_mixed, expected_version=None):
    expected_deb_sha256 = normalize_sha256(expected_deb_sha256, "DEB")
    work.mkdir(parents=True, exist_ok=True)
    staged_deb = work / f"input-{dest.name}.deb"
    deb_sha256 = copy_checked(deb_path, staged_deb)
    if deb_sha256 != expected_deb_sha256:
        staged_deb.unlink(missing_ok=True)
        raise ValueError(
            f"DEB SHA-256 mismatch for {deb_path.name}: got {deb_sha256}, expected {expected_deb_sha256}"
        )
    try:
        control = read_deb_control(staged_deb, work)
        if control.get("Package") != "patina":
            raise ValueError(f"Unexpected DEB Package field: {control.get('Package')!r}")
        deb_version = control.get("Version", "")
        if not deb_version:
            raise ValueError(f"Missing DEB Version field in {deb_path.name}")
        extract_deb_payload(staged_deb, dest, work)
    finally:
        staged_deb.unlink(missing_ok=True)

    target_name = parse_deb_launcher(dest)
    opt_dir = dest / "opt/patina"
    binary = opt_dir / target_name
    if binary.is_symlink() or not binary.is_file() or not os.access(binary, os.X_OK):
        raise ValueError(f"Missing regular executable payload: {binary}")
    binary_sha256 = package_check.sha256_file(binary)
    verify_deb_elf_markers(binary, expect_mixed=expect_mixed)

    stamp = opt_dir / "patina-package"
    if stamp.is_symlink() or not stamp.is_file():
        raise ValueError(f"Missing Linux package updater stamp: {stamp}")
    stamp_value = stamp.read_text(encoding="utf-8").strip()
    if stamp_value != "deb":
        raise ValueError(f"Unexpected patina-package stamp {stamp_value!r}, expected 'deb'")

    app_json = opt_dir / "nsh/app.json"
    if app_json.is_symlink() or not app_json.is_file():
        raise ValueError(f"Missing regular nsh/app.json in {deb_path.name}")
    info = json.loads(app_json.read_text(encoding="utf-8"))
    if info.get("id") != "com.hantekllc.iptvrs":
        raise ValueError(f"Unexpected app id in {deb_path.name}: {info.get('id')!r}")
    app_version = info.get("version")
    if app_version != deb_version.replace("~", "-"):
        raise ValueError(
            f"DEB control version {deb_version!r} does not match nsh/app.json version {app_version!r}"
        )
    if expected_version is not None and app_version != expected_version:
        raise ValueError(
            f"DEB version {app_version!r} does not match expected {expected_version!r}"
        )
    if (opt_dir / "nsh/bundle.nshc").exists():
        raise ValueError(f"Unexpected external nsh/bundle.nshc in {deb_path.name}")
    renderer_marker = opt_dir / "patina-renderer.json"
    if renderer_marker.exists():
        if renderer_marker.is_symlink() or not renderer_marker.is_file():
            raise ValueError(f"Invalid patina-renderer.json in {deb_path.name}")
        renderer = json.loads(renderer_marker.read_text(encoding="utf-8")).get("renderer")
        expected_renderer = "mixed-screens" if expect_mixed else "rust"
        if renderer != expected_renderer:
            raise ValueError(
                f"DEB patina-renderer.json is {renderer!r}, expected {expected_renderer!r}"
            )
    return {
        "deb_name": deb_path.name,
        "deb_sha256": deb_sha256,
        "binary_name": target_name,
        "binary_sha256": binary_sha256,
        "version": app_version,
    }


def prepare_deb_rollback(
    mixed_deb, mixed_deb_sha256, native_deb, native_deb_sha256, work, *, mixed_version=None, native_version=None
):
    mixed_info = prepare_deb_package(
        mixed_deb, mixed_deb_sha256, work / "extract", work,
        expect_mixed=True, expected_version=mixed_version,
    )
    native_info = prepare_deb_package(
        native_deb, native_deb_sha256, work / "native", work,
        expect_mixed=False, expected_version=native_version,
    )
    targets = {
        "extract": {"binary": mixed_info["binary_name"], "sha256": mixed_info["binary_sha256"]},
        "native": {"binary": native_info["binary_name"], "sha256": native_info["binary_sha256"]},
    }
    (work / "deb-targets.json").write_text(json.dumps(targets, indent=2) + "\n", encoding="utf-8")
    print(f"MIXED_DEB={mixed_info['deb_name']} {mixed_info['deb_sha256']}", flush=True)
    print(f"MIXED_BINARY={mixed_info['version']} {mixed_info['binary_sha256']}", flush=True)
    print(f"NATIVE_DEB={native_info['deb_name']} {native_info['deb_sha256']}", flush=True)
    print(f"NATIVE_BINARY={native_info['version']} {native_info['binary_sha256']}", flush=True)
    return mixed_info, native_info


def sandbox_command(work, *, rollback=False, deb_rollback=False):
    if rollback and deb_rollback:
        raise ValueError("Cannot combine --rollback with --deb-rollback")
    command = [
        "bwrap", "--unshare-net", "--unshare-pid", "--unshare-ipc",
        "--die-with-parent", "--new-session", "--clearenv",
        "--ro-bind", "/usr", "/usr", "--ro-bind", "/etc", "/etc",
        "--symlink", "usr/bin", "/bin", "--symlink", "usr/lib", "/lib",
        "--symlink", "usr/lib", "/lib64", "--dev", "/dev", "--proc", "/proc",
        "--tmpfs", "/tmp", "--tmpfs", "/run", "--bind", str(work), "/scratch",
        "--chdir", "/scratch",
    ]
    if deb_rollback:
        command.extend(("--symlink", "/scratch/current", "/opt"))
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
    driver_args = ["--deb-rollback"] if deb_rollback else (["--rollback"] if rollback else [])
    return command + [
        "--", "dbus-run-session", "--config-file=/scratch/bus.conf", "--",
        "/usr/bin/python3", "/scratch/interaction_driver.py",
    ] + driver_args


def parse_args(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path)
    parser.add_argument("--archive", type=Path)
    parser.add_argument(
        "--screens",
        action="store_true",
        help="Accepted for CLI compatibility; staged archives always verify mixed-screens.",
    )
    parser.add_argument("--rollback", action="store_true", help="Build and exercise the native fallback")
    parser.add_argument("--mixed-deb", type=Path, help="Pinned mixed-screens .deb payload")
    parser.add_argument("--mixed-deb-sha256", help="Expected full SHA-256 of --mixed-deb")
    parser.add_argument("--mixed-version", help="Optional expected version of --mixed-deb")
    parser.add_argument("--native-deb", type=Path, help="Pinned native .deb payload")
    parser.add_argument("--native-deb-sha256", help="Expected full SHA-256 of --native-deb")
    parser.add_argument("--native-version", help="Optional expected version of --native-deb")
    args = parser.parse_args(argv)
    staged_mode = any((args.binary is not None, args.archive is not None, args.screens, args.rollback))
    deb_mode = any(
        v is not None
        for v in (
            args.mixed_deb, args.mixed_deb_sha256, args.mixed_version,
            args.native_deb, args.native_deb_sha256, args.native_version,
        )
    )
    if staged_mode == deb_mode:
        parser.error(
            "Choose either --binary + --archive or --mixed-deb/--mixed-deb-sha256 + --native-deb/--native-deb-sha256"
        )
    if staged_mode and (args.binary is None or args.archive is None):
        parser.error("--binary and --archive are both required for staged archive mode")
    if deb_mode and not all((args.mixed_deb, args.mixed_deb_sha256, args.native_deb, args.native_deb_sha256)):
        parser.error(
            "--mixed-deb, --mixed-deb-sha256, --native-deb, and --native-deb-sha256 are all required for DEB rollback mode"
        )
    args.deb_rollback = deb_mode
    return args


def main(argv=None):
    args = parse_args(argv)
    with tempfile.TemporaryDirectory(prefix="patina-interaction-") as temporary:
        work = Path(temporary)
        if args.deb_rollback:
            prepare_deb_rollback(
                args.mixed_deb.resolve(),
                args.mixed_deb_sha256,
                args.native_deb.resolve(),
                args.native_deb_sha256,
                work,
                mixed_version=args.mixed_version,
                native_version=args.native_version,
            )
        else:
            prepare(args.binary.resolve(), args.archive.resolve(), work, screens=True)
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
        timeout = 330 if args.deb_rollback else (300 if args.rollback else 180)
        subprocess.run(
            sandbox_command(work, rollback=args.rollback, deb_rollback=args.deb_rollback),
            check=True,
            timeout=timeout,
        )


if __name__ == "__main__":
    main()
