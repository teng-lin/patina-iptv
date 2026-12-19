#!/usr/bin/env python3
"""Finish DiskImages teardown, then verify and optionally mount a DMG."""
import argparse
import contextlib
import errno
import fcntl
import os
from pathlib import Path
import plistlib
import re
import subprocess
import sys
import time

WAIT = 60
POLL = 0.5


def run(*arguments, text=True):
    return subprocess.run(arguments, env=dict(os.environ, LC_ALL="C"),
                          capture_output=True, text=text, check=False)


def holders(image):
    """The processes that have the image open, as lsof lists them."""
    if not image.exists():
        return "(the image file is absent)"
    try:
        result = run("lsof", "-nP", image)
    except OSError as error:
        return f"(lsof unavailable: {error})"
    return result.stdout.strip() or result.stderr.strip() or "(lsof names no process with the image open)"


def image_entities(image):
    """The image's devices from hdiutil info, or None when hdiutil cannot list them."""
    result = run("hdiutil", "info", "-plist", text=False)
    if result.returncode:
        return None
    return [entity
            for entry in plistlib.loads(result.stdout)["images"]
            if entry.get("image-path") and Path(entry["image-path"]).resolve() == image
            for entity in entry.get("system-entities", [])]


def volume_holders(image):
    """The processes with files open on the image's mounted volumes, as lsof lists them."""
    entities = image_entities(image)
    if entities is None:
        return "(hdiutil could not list attached images)"
    mounts = [entity["mount-point"] for entity in entities if entity.get("mount-point")]
    if not mounts:
        return "(no volume of the image is mounted)"
    listed = []
    for mount in mounts:
        try:
            found = run("lsof", "-nP", "+f", "--", mount)
        except OSError as error:
            return f"(lsof unavailable: {error})"
        listed.append(f"{mount}:\n{found.stdout.strip() or '(lsof names no process with a file open there)'}")
    return "\n".join(listed)


def device_holders(image):
    """The processes with the image's devices open, block or raw, as lsof lists them.

    A holder of the device itself can keep an image busy with no volume mounted:
    a reader of the partition made hdiutil create fail "Resource busy" and leave
    the new image attached, unmounted, as on Dec 18 (#1244). Mounted-volume holders
    and lsof on the image file (DiskImages' own helper) do not show it.
    """
    entities = image_entities(image)
    if entities is None:
        return "(hdiutil could not list attached images)"
    devices = [entity["dev-entry"] for entity in entities if entity.get("dev-entry")]
    if not devices:
        return "(no device of the image is attached)"
    nodes = [node for device in devices for node in (device, device.replace("/dev/disk", "/dev/rdisk", 1))]
    try:
        found = run("lsof", "-nP", "--", *nodes)
    except OSError as error:
        return f"(lsof unavailable: {error})"
    return f"{' '.join(devices)}:\n{found.stdout.strip() or '(lsof names no process with a device open)'}"


def diagnostics(image):
    return (f"Open by:\n{holders(image)}\nOpen on its volumes:\n{volume_holders(image)}\n"
            f"Open on its devices:\n{device_holders(image)}")


def attached_devices(image):
    result = run("hdiutil", "info", "-plist", text=False)
    if result.returncode:
        raise SystemExit(f"hdiutil could not list attached images:\n{os.fsdecode(result.stderr).rstrip()}")
    devices = []
    for entry in plistlib.loads(result.stdout)["images"]:
        path = entry.get("image-path")
        if not path or Path(path).resolve() != image:
            continue
        # The backing disk comes first, before its partitions and any synthesized APFS disk.
        for entity in entry["system-entities"]:
            device = entity.get("dev-entry", "")
            if re.fullmatch(r"/dev/disk[0-9]+", device):
                devices.append(device)
                break
        else:
            raise SystemExit(f"No whole disk device for attached image {image}: {entry['system-entities']}")
    return devices


def detach_image(image, deadline):
    devices = attached_devices(image)
    if not devices:
        return
    for device in devices:
        # A device can disappear before detach sees it and still be listed by info.
        result = hdiutil("detach", device)
        device_gone = result.returncode == errno.ENOENT or "No such file or directory" in result.stderr
        if result.returncode and not device_gone and device in attached_devices(image):
            raise SystemExit(f"hdiutil could not detach {device} for {image}\n{diagnostics(image)}")
    while remaining := attached_devices(image):
        if time.monotonic() >= deadline:
            raise SystemExit(f"{image} stayed attached for {WAIT}s ({', '.join(remaining)})\n{diagnostics(image)}")
        time.sleep(POLL)


@contextlib.contextmanager
def image_lock(image, mode, deadline):
    start = time.monotonic()
    contended = False
    reason = "locked exclusively" if mode == fcntl.LOCK_SH else "locked"
    while True:
        with open(image, "rb") as handle:
            try:
                fcntl.flock(handle, mode | fcntl.LOCK_NB)
            except BlockingIOError:
                pass
            else:
                if contended:
                    print(f"{image} was released after {time.monotonic() - start:.1f}s", file=sys.stderr, flush=True)
                # Closing the handle releases the lock.
                yield
                return
        # Failed probes must leave no open descriptor during diagnostics or the wait.
        if time.monotonic() >= deadline:
            raise SystemExit(f"{image} stayed {reason} for {WAIT}s; open by:\n{holders(image)}")
        if not contended:
            contended = True
            print(f"{image} is {reason} by another process; waiting for it to close the image:\n{holders(image)}",
                  file=sys.stderr, flush=True)
        time.sleep(POLL)


def hdiutil(*arguments):
    result = run("hdiutil", *arguments)
    print(result.stdout, end="", flush=True)
    print(result.stderr, end="", file=sys.stderr, flush=True)
    return result


def release_image(image, deadline):
    detach_image(image, deadline)
    # DiskImages can unregister a device before closing the backing file.
    if image.exists():
        with image_lock(image, fcntl.LOCK_EX, deadline):
            pass


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("image", type=Path)
    operation = parser.add_mutually_exclusive_group()
    operation.add_argument("--attach", metavar="MOUNTPOINT",
                           help="after verification, attach the image read-only at MOUNTPOINT")
    operation.add_argument("--detach", action="store_true", help="detach the image and wait for its backing lock to clear")
    operation.add_argument("--holders", action="store_true",
                           help="name what holds the image, its volumes and its devices; changes nothing")
    args = parser.parse_args(argv)
    image = args.image.resolve()
    deadline = time.monotonic() + WAIT
    if args.detach:
        release_image(image, deadline)
        return 0
    if args.holders:
        print(f"{image}\n{diagnostics(image)}", flush=True)
        return 0
    # hdiutil create can return with its write-once image still registered. Waiting
    # on a lock alone cannot release an attachment that needs to be ejected.
    detach_image(image, deadline)
    # hdiutil's reader takes a shared lock. Retain ours from successful probe
    # through verify and attach to keep another process from taking it exclusively.
    attach_status = 0
    with image_lock(image, fcntl.LOCK_SH, deadline):
        print(f"Verifying {image}", flush=True)
        verify_status = hdiutil("verify", image).returncode
        if verify_status == 0 and args.attach:
            attach_status = hdiutil("attach", image, "-readonly", "-nobrowse", "-mountpoint", args.attach).returncode
    if verify_status:
        print(f"hdiutil could not verify the image; open by:\n{holders(image)}", file=sys.stderr, flush=True)
        return verify_status
    if attach_status:
        # A failed mount can still have attached the device. Release our shared
        # lock before cleanup, and let the caller handle the mount directory.
        release_image(image, deadline)
    return attach_status


if __name__ == "__main__":
    sys.exit(main())
