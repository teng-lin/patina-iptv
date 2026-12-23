#!/usr/bin/env python3
"""Submit one reviewed API 5 build to a trusted local desktop debug host.

Start launch_view.py with --dev-reload and copy its printed session path.
After editing, verify into a fresh package and review the build independently.
Supply that approved digest and --trust-local on every submission. Never
automatically approve the digest from a watched package or its manifest.

The editor checks the startup ID. The adjacent digest detects damage only.
Anyone with this user's access can replace both bytes and digest. This is
not a sandbox. Exit 0 means submitted only. Check the host's stderr for
applied or kept. An already active digest is a no-op. Hosts without the
reload hook require a restart via launch_view.py.
"""
import argparse
import fcntl
import os
import secrets
import stat
import sys

from launch_view import REFUSED, Refused, load


def check_session(directory, name):
    info = os.fstat(directory)
    if info.st_uid != os.getuid() or stat.S_IMODE(info.st_mode) != 0o700:
        raise Refused("use the launcher's private 0700 session directory")
    flags = os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK
    with os.fdopen(os.open("session", flags, dir_fd=directory), "rb") as session:
        marker = os.fstat(session.fileno())
        if (not stat.S_ISREG(marker.st_mode) or marker.st_uid != os.getuid()
                or marker.st_nlink != 1 or stat.S_IMODE(marker.st_mode) != 0o400):
            raise Refused("invalid development session")
        if session.read(65) != name.encode("ascii"):
            raise Refused("package ID differs from the startup view")
        try:
            fcntl.flock(session, fcntl.LOCK_SH | fcntl.LOCK_NB)
        except BlockingIOError:
            return  # The foreground launcher owns the exclusive lock.
        raise Refused("the development launcher is no longer running")


def submit(path, package, approved):
    name, plugin = load(package, approved, development=True)
    if not os.path.isabs(path):
        raise Refused("use the absolute session path printed by the launcher")
    directory = os.open(os.path.normpath(path), os.O_DIRECTORY | os.O_RDONLY | os.O_NOFOLLOW)
    try:
        check_session(directory, name)
        temporary = ".reload-" + secrets.token_hex(16)
        fd = os.open(temporary, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o400, dir_fd=directory)
        try:
            with os.fdopen(fd, "wb") as output:
                os.fchmod(fd, 0o400)
                output.write(approved.encode("ascii") + b"\n" + plugin)
                output.flush()
                os.fsync(fd)
            os.replace(temporary, "reload", src_dir_fd=directory, dst_dir_fd=directory)
        except BaseException:
            os.unlink(temporary, dir_fd=directory)
            raise
    finally:
        os.close(directory)


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--session", required=True, help="absolute path from launch_view.py --dev-reload")
    parser.add_argument("--package", required=True, help="verified package with the same ID")
    parser.add_argument("--expect-sha256", required=True, help="independently approved Plugin.js digest")
    parser.add_argument("--trust-local", required=True, action="store_true", help="trust this build with app access")
    options = parser.parse_args()
    try:
        submit(options.session, options.package, options.expect_sha256)
    except (OSError, Refused) as error:
        print(f"refused: {error}", file=sys.stderr)
        return REFUSED
    print(f"submitted {options.expect_sha256[:12]}. Check host stderr for application status.", file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main())
