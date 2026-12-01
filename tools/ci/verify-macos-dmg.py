#!/usr/bin/env python3
"""Verify, and optionally attach, a DMG while no other process can lock it.

hdiutil opens an image with a shared, non-blocking lock. While any other
process holds an exclusive lock on the file, every hdiutil call fails at once
with "unable to recognize ... as a disk image. (Resource temporarily
unavailable)" (EAGAIN); an exclusive flock(2) on a finished image reproduces
exactly that message. Master run 46646355560 failed four verification retries
over seven seconds that way: retrying hdiutil only raced the holder.

So this script takes the same shared lock first. It waits up to WAIT seconds
for an exclusive holder to close the image, naming the process (lsof) as soon
as there is one, and fails with its name if it never lets go. It then keeps
its shared lock while hdiutil verifies and attaches, so no process can take
the image exclusively between those checks.
"""
import argparse
import contextlib
import fcntl
import os
import subprocess
import sys
import time

WAIT = 60
POLL = 0.5


def holders(image):
    """The processes that have the image open, as lsof lists them."""
    try:
        result = subprocess.run(["lsof", "--", image], env=dict(os.environ, LC_ALL="C"),
                                capture_output=True, text=True, check=False)
    except OSError as error:
        return f"(lsof unavailable: {error})"
    return result.stdout.strip() or "(lsof names no process with the image open)"


@contextlib.contextmanager
def shared_lock(image, wait=WAIT):
    with open(image, "rb") as handle:
        start = time.monotonic()
        contended = False
        while True:
            try:
                fcntl.flock(handle, fcntl.LOCK_SH | fcntl.LOCK_NB)
                break
            except BlockingIOError:
                if not contended:
                    contended = True
                    print(f"{image} is locked exclusively by another process; waiting up to {wait}s "
                          f"for it to close the image:\n{holders(image)}", file=sys.stderr, flush=True)
                if time.monotonic() - start >= wait:
                    raise SystemExit(f"{image} stayed locked exclusively for {wait}s; "
                                     f"open by:\n{holders(image)}") from None
                time.sleep(POLL)
        if contended:
            print(f"{image} was released after {time.monotonic() - start:.1f}s", file=sys.stderr, flush=True)
        # Closing the handle releases the lock.
        yield


def hdiutil(*arguments):
    result = subprocess.run(["hdiutil", *arguments], env=dict(os.environ, LC_ALL="C"),
                            capture_output=True, text=True, check=False)
    print(result.stdout, end="", flush=True)
    print(result.stderr, end="", file=sys.stderr, flush=True)
    return result.returncode


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("image")
    parser.add_argument("--attach", metavar="MOUNTPOINT",
                        help="after verification, attach the image read-only at MOUNTPOINT")
    args = parser.parse_args(argv)
    with shared_lock(args.image):
        print(f"Verifying {args.image}", flush=True)
        status = hdiutil("verify", args.image)
        if status:
            print(f"hdiutil could not verify the image; open by:\n{holders(args.image)}", file=sys.stderr, flush=True)
            return status
        if args.attach:
            return hdiutil("attach", args.image, "-readonly", "-nobrowse", "-mountpoint", args.attach)
    return 0


if __name__ == "__main__":
    sys.exit(main())
