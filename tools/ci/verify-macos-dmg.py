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
import shlex
import subprocess
import sys
import time

WAIT = 60
# Verification can read the whole compressed image, outside the teardown budget.
VERIFY_WAIT = 300
POLL = 0.5


class CommandTimeout(SystemExit):
    pass


def run(*arguments, deadline, text=True):
    command = shlex.join(map(str, arguments))
    remaining = deadline - time.monotonic()
    if remaining <= 0:
        raise CommandTimeout(f"{command}: deadline expired before launch")
    try:
        return subprocess.run(arguments, env=dict(os.environ, LC_ALL="C"),
                              capture_output=True, text=text, check=False, timeout=remaining)
    except subprocess.TimeoutExpired as error:
        raise CommandTimeout(f"{command}: timed out after {remaining:.1f}s") from error


def run_lsof(*arguments, deadline):
    """Run lsof, falling back to non-interactive sudo if plain lsof names no holder."""
    result = run("lsof", "-nP", *arguments, deadline=deadline)
    if result.stdout.strip():
        return result
    try:
        elevated = run("sudo", "-n", "lsof", "-nP", *arguments, deadline=deadline)
    except (OSError, CommandTimeout):
        return result
    return elevated if elevated.returncode == 0 and elevated.stdout.strip() else result


def holders(image, deadline):
    """The processes that have the image open, as lsof lists them."""
    if not image.exists():
        return "(the image file is absent)"
    try:
        result = run_lsof(image, deadline=deadline)
    except (OSError, CommandTimeout) as error:
        return f"(lsof unavailable: {error})"
    return result.stdout.strip() or result.stderr.strip() or "(lsof names no process with the image open)"


def image_entities(image, deadline):
    """The image's devices from hdiutil info, or None when hdiutil cannot list them."""
    result = run("hdiutil", "info", "-plist", deadline=deadline, text=False)
    if result.returncode:
        return None
    return [entity
            for entry in plistlib.loads(result.stdout)["images"]
            if entry.get("image-path") and Path(entry["image-path"]).resolve() == image
            for entity in entry.get("system-entities", [])]


def volume_holders(image, deadline):
    """The processes with files open on the image's mounted volumes, as lsof lists them."""
    entities = image_entities(image, deadline)
    if entities is None:
        return "(hdiutil could not list attached images)"
    mounts = [entity["mount-point"] for entity in entities if entity.get("mount-point")]
    if not mounts:
        return "(no volume of the image is mounted)"
    listed = []
    for mount_point in mounts:
        try:
            found = run_lsof("+f", "--", mount_point, deadline=deadline)
        except (OSError, CommandTimeout) as error:
            return f"(lsof unavailable: {error})"
        listed.append(f"{mount_point}:\n{found.stdout.strip() or '(lsof names no process with a file open there)'}")
    return "\n".join(listed)


def device_holders(image, deadline):
    """The processes with the image's devices open, block or raw, as lsof lists them.

    A holder of the device itself can keep an image busy with no volume mounted:
    a reader of the partition made hdiutil create fail "Resource busy" and leave
    the new image attached, unmounted, as on Dec 18 (#1244). Mounted-volume holders
    and lsof on the image file (DiskImages' own helper) do not show it.
    """
    entities = image_entities(image, deadline)
    if entities is None:
        return "(hdiutil could not list attached images)"
    devices = [entity["dev-entry"] for entity in entities if entity.get("dev-entry")]
    if not devices:
        return "(no device of the image is attached)"
    nodes = [node for device in devices for node in (device, device.replace("/dev/disk", "/dev/rdisk", 1))]
    try:
        found = run_lsof("--", *nodes, deadline=deadline)
    except (OSError, CommandTimeout) as error:
        return f"(lsof unavailable: {error})"
    return f"{' '.join(devices)}:\n{found.stdout.strip() or '(lsof names no process with a device open)'}"


def diagnostics(image, deadline):
    reports = []
    for label, report in (
        ("Open by", holders),
        ("Open on its volumes", volume_holders),
        ("Open on its devices", device_holders),
    ):
        try:
            detail = report(image, deadline)
        except CommandTimeout as error:
            detail = str(error)
        reports.append(f"{label}:\n{detail}")
    return "\n".join(reports)


def attached_devices(image, deadline):
    result = run("hdiutil", "info", "-plist", deadline=deadline, text=False)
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
    devices = attached_devices(image, deadline)
    if not devices:
        return
    for device in devices:
        # A device can disappear before detach sees it and still be listed by info.
        result = hdiutil("detach", device, deadline=deadline)
        device_gone = result.returncode == errno.ENOENT or "No such file or directory" in result.stderr
        if result.returncode and not device_gone and device in attached_devices(image, deadline):
            raise SystemExit(f"hdiutil could not detach {device} for {image}\n{diagnostics(image, deadline)}")
    while remaining := attached_devices(image, deadline):
        pause = deadline - time.monotonic()
        if pause > 0:
            time.sleep(min(POLL, pause))
        if time.monotonic() >= deadline:
            raise SystemExit(f"{image} stayed attached for {WAIT}s ({', '.join(remaining)})")


@contextlib.contextmanager
def image_lock(image, mode, deadline):
    start = time.monotonic()
    holder_report = None
    reason = "locked exclusively" if mode == fcntl.LOCK_SH else "locked"
    while True:
        with open(image, "rb") as handle:
            try:
                fcntl.flock(handle, mode | fcntl.LOCK_NB)
            except BlockingIOError:
                pass
            else:
                if holder_report is not None:
                    print(f"{image} was released after {time.monotonic() - start:.1f}s", file=sys.stderr, flush=True)
                # Closing the handle releases the lock.
                yield
                return
        # Failed probes must leave no open descriptor during diagnostics or the wait.
        if time.monotonic() < deadline and holder_report is None:
            holder_report = holders(image, deadline)
            print(f"{image} is {reason} by another process; waiting for it to close the image:\n{holder_report}",
                  file=sys.stderr, flush=True)
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            detail = f"\nLast holder check:\n{holder_report}" if holder_report is not None else ""
            raise SystemExit(f"{image} stayed {reason} for {WAIT}s{detail}")
        time.sleep(min(POLL, remaining))


def hdiutil(*arguments, deadline):
    result = run("hdiutil", *arguments, deadline=deadline)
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
        print(f"{image}\n{diagnostics(image, deadline)}", flush=True)
        return 0
    # hdiutil create can return with its write-once image still registered. Waiting
    # on a lock alone cannot release an attachment that needs to be ejected.
    detach_image(image, deadline)
    # hdiutil's reader takes a shared lock. Retain ours from successful probe
    # through verify and attach to keep another process from taking it exclusively.
    attach_status = 0
    attaching = False
    try:
        with image_lock(image, fcntl.LOCK_SH, deadline):
            print(f"Verifying {image}", flush=True)
            verify_status = hdiutil("verify", image, deadline=time.monotonic() + VERIFY_WAIT).returncode
            if verify_status == 0 and args.attach:
                attaching = True
                attach_status = hdiutil("attach", image, "-readonly", "-nobrowse", "-mountpoint", args.attach,
                                        deadline=time.monotonic() + WAIT).returncode
    except CommandTimeout as error:
        if attaching:
            # The command may have registered a device before it timed out.
            # Cleanup runs after our shared lock closes and has its own budget.
            try:
                release_image(image, time.monotonic() + WAIT)
            except SystemExit as cleanup:
                raise SystemExit(f"{error}\nCleanup failed for {image}: {cleanup}") from cleanup
        raise
    if verify_status:
        open_by = holders(image, time.monotonic() + WAIT)
        print(f"hdiutil could not verify the image; open by:\n{open_by}", file=sys.stderr, flush=True)
        return verify_status
    if attach_status:
        # A failed mount can still have attached the device.
        release_image(image, time.monotonic() + WAIT)
    return attach_status


if __name__ == "__main__":
    sys.exit(main())
