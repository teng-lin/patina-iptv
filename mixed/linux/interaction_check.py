#!/usr/bin/env python3
"""Exercise Settings in an existing optimized Linux mixed package, offline."""

import argparse
import json
from pathlib import Path
import shutil
import subprocess
import tarfile
import tempfile

import package_check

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


def prepare(binary, archive, work):
    builder = work / "builder"
    builder.mkdir()
    for name in (binary.name, "artifact.json", "bundle.js"):
        copy_checked(binary.parent / name, builder / name)
    staged = builder / binary.name
    bundle = builder / "bundle.js"
    package_check.verify_release_inputs(staged, staged, bundle)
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


def sandbox_command(work):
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
    ]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--archive", type=Path, required=True)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="patina-interaction-") as temporary:
        work = Path(temporary)
        prepare(args.binary.resolve(), args.archive.resolve(), work)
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
        subprocess.run(sandbox_command(work), check=True, timeout=180)


if __name__ == "__main__":
    main()
