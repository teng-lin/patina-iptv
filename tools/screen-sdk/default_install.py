#!/usr/bin/env python3
"""Store one trusted API 7 package offline on Linux. Never starts the app.

Use a dedicated private root. Launch separately with launch_view.py
--package ROOT/active --expect-sha256 HEX --trust-local -- APP.
"""
import argparse
from contextlib import contextmanager, ExitStack
import fcntl
import json
import os
from pathlib import Path
import stat
import sys

import launch_view as launcher

RECEIPT = ".default-receipt"
DIRECTORY = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW


@contextmanager
def directory(path, create=False):
    """Pin each component before opening the next. Only create the final one."""
    parts = Path(path).parts
    if not path or ".." in parts:
        raise launcher.Refused("supply a path without '..'")
    with ExitStack() as stack:
        fd = None
        for index, part in enumerate(parts or (".",)):
            if create and index == len(parts) - 1:
                try:
                    os.mkdir(part, 0o700, dir_fd=fd)
                except FileExistsError:
                    pass
            fd = os.open(part, DIRECTORY, dir_fd=fd)
            stack.callback(os.close, fd)
        yield fd


def private(info, mode):
    if info.st_uid != os.geteuid() or stat.S_IMODE(info.st_mode) != mode:
        raise launcher.Refused(f"expected current user ownership and mode {mode:o}")
    if mode == 0o600 and (not stat.S_ISREG(info.st_mode) or info.st_nlink != 1):
        raise launcher.Refused("expected a private regular file")


def verify(parent, leaf, digest):
    return launcher.load(f"/proc/self/fd/{parent}/{leaf}", digest, required_api=7)


def receipt(active, name, digest):
    info = os.fstat(active)
    private(info, 0o700)
    identities = [(info.st_dev, info.st_ino)]
    for leaf in sorted(launcher.FILES):
        info = os.stat(leaf, dir_fd=active, follow_symlinks=False)
        private(info, 0o600)
        identities.append((info.st_dev, info.st_ino))
    return json.dumps([name, digest, identities]).encode()


def write(folder, leaf, data, rollback):
    fd = os.open(leaf, os.O_CREAT | os.O_EXCL | os.O_WRONLY | os.O_NOFOLLOW, 0o600, dir_fd=folder)
    with os.fdopen(fd, "wb") as output:
        rollback.callback(os.unlink, leaf, dir_fd=folder)
        output.write(data)


def install(root, name, plugin, digest):
    manifest = json.dumps({"api": 7, "id": name, "sha256": digest}) + "\n"
    # Keep the directory open through rollback. Only unlink files created here.
    with ExitStack() as handles, ExitStack() as rollback:
        os.mkdir("active", 0o700, dir_fd=root)
        rollback.callback(os.rmdir, "active", dir_fd=root)
        active = os.open("active", DIRECTORY, dir_fd=root)
        handles.callback(os.close, active)
        write(active, "Plugin.js", plugin, rollback)
        write(active, "manifest.json", manifest.encode(), rollback)
        verify(root, "active", digest)
        write(root, RECEIPT, receipt(active, name, digest), rollback)
        rollback.pop_all()


def manage(options):
    installing = options.action == "install"
    if not options.trust_local or not options.expect_sha256:
        raise launcher.Refused("supply --trust-local and an independently approved --expect-sha256")
    digest = options.expect_sha256
    if installing:
        if not options.package or not Path(options.package).name:
            raise launcher.Refused("install requires --package DIR")
        package = Path(options.package)
        with directory(str(package.parent)) as parent:
            name, plugin = verify(parent, package.name, digest)
    elif options.package is not None:
        raise launcher.Refused("only install takes --package")

    with directory(options.root, create=installing) as root:
        private(os.fstat(root), 0o700)
        fcntl.flock(root, fcntl.LOCK_EX | fcntl.LOCK_NB)
        if installing:
            install(root, name, plugin, digest)
            return name
        active = os.open("active", DIRECTORY, dir_fd=root)
        try:
            name, _ = verify(root, "active", digest)
            private(os.stat(RECEIPT, dir_fd=root, follow_symlinks=False), 0o600)
            if launcher.read_file(root, RECEIPT, 4096) != receipt(active, name, digest):
                raise launcher.Refused("active package does not match the install receipt")
            if options.action == "remove":
                for leaf in ("manifest.json", "Plugin.js"):
                    os.unlink(leaf, dir_fd=active)
                os.rmdir("active", dir_fd=root)
                os.unlink(RECEIPT, dir_fd=root)
            return name
        finally:
            os.close(active)


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("action", choices=("install", "inspect", "remove"))
    parser.add_argument("--root", required=True, help="dedicated private directory (0700)")
    parser.add_argument("--package", help="source folder for install only")
    parser.add_argument("--expect-sha256", help="independently approved digest")
    parser.add_argument("--trust-local", action="store_true", help="trust this code with the app's access")
    options = parser.parse_args()
    try:
        name = manage(options)
    except (OSError, launcher.Refused) as error:
        print(f"refused: {error}", file=sys.stderr)
        return launcher.REFUSED
    print(f"{options.action}: {name} API 7 {options.expect_sha256}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
