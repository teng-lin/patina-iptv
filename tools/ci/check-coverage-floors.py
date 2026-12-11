#!/usr/bin/env python3
"""Check or raise the Linux source-line coverage floors."""
import argparse
from collections import defaultdict
from pathlib import Path
import re
import sys
from tempfile import TemporaryDirectory
import tomllib

FLOOR_PATH = Path("tools/ci/coverage-floors.toml")
MARGIN_TENTHS = 5

EXEMPTIONS = {
    "iptv-test-headless": (
        "Dev-only test harness crate with no test target of its own; "
        "exercised by iptv-app unit and integration tests."
    ),
}


def validate_inventory(root, floors, exemptions=EXEMPTIONS):
    workspace = tomllib.loads((root / "Cargo.toml").read_text())["workspace"]["members"]
    crates = {tomllib.loads((root / member / "Cargo.toml").read_text())["package"]["name"] for member in workspace}
    policy = set(floors) | set(exemptions)
    if (crates != policy or set(floors) & set(exemptions)
            or any(not isinstance(reason, str) or not reason.strip() for reason in exemptions.values())):
        raise ValueError(f"coverage inventory mismatch: missing={sorted(crates - policy)}, "
                         f"stale={sorted(policy - crates)}; exemptions need nonempty reasons and no floor")
    for crate, floor in floors.items():
        if type(floor) not in (int, float) or not 0 <= floor <= 100 or round(floor, 1) != floor:
            raise ValueError(f"{crate}: coverage floor must be a percentage with at most one decimal")


def parse_summary(summary_text, floors):
    totals = defaultdict(lambda: [0, 0])
    for line in summary_text.splitlines():
        # llvm-cov shortens paths to their common root; hosted output can
        # start at the crate name rather than include the workspace's crates/.
        parts = line.rsplit(maxsplit=12)
        if len(parts) < 13:
            continue
        path = re.split(r"[/\\]", parts[0])
        crate = next((parent for parent, child in zip(path, path[1:]) if child == "src" and parent in floors), None)
        if crate is None:
            continue
        lines_total, lines_missed = int(parts[-6]), int(parts[-5])
        if not 0 <= lines_missed <= lines_total:
            raise ValueError(f"{crate}: invalid coverage line counts ({lines_missed}/{lines_total} missed)")
        totals[crate][0] += lines_total
        totals[crate][1] += lines_missed
    return totals


def read_floors(root):
    floors = tomllib.loads((root / FLOOR_PATH).read_text(encoding="utf-8"))
    validate_inventory(root, floors)
    return floors


def ratchet(root, summary):
    # Lock a stable sidecar because replacing the policy changes its inode.
    lock = root / "target/coverage-floors.lock"
    lock.parent.mkdir(parents=True, exist_ok=True)
    with lock.open("a+b") as stream:
        if sys.platform == "win32":
            import msvcrt

            stream.seek(0)
            msvcrt.locking(stream.fileno(), msvcrt.LK_LOCK, 1)
        else:
            import fcntl

            fcntl.flock(stream, fcntl.LOCK_EX)
        return ratchet_locked(root, summary)


def ratchet_locked(root, summary):
    floors = read_floors(root)
    if not summary.rstrip().rsplit("\n", 1)[-1].startswith("TOTAL "):
        raise ValueError("incomplete coverage summary (missing TOTAL row)")
    totals = parse_summary(summary, floors)
    missing = sorted(crate for crate in floors if not totals.get(crate, (0, 0))[0])
    if missing:
        raise ValueError(f"no measured lines for {', '.join(missing)}")

    raised = {}
    for crate, floor in floors.items():
        total, missed = totals[crate]
        # In tenths of a percentage point, truncation and subtracting 5 commute.
        candidate = ((total - missed) * 1000 // total - MARGIN_TENTHS) / 10
        if candidate > floor:
            raised[crate] = candidate

    if raised:
        path = root / FLOOR_PATH
        # Replace only the values that went up so any comments stay with their floors.
        updated = path.read_text(encoding="utf-8")
        for crate, floor in raised.items():
            updated, count = re.subn(rf"^({re.escape(crate)}[ \t]*=[ \t]*)[^\s#]+",
                                     rf"\g<1>{floor:.1f}", updated, flags=re.MULTILINE)
            if count != 1:
                raise ValueError(f"{crate}: expected one bare key with a decimal coverage floor")
        with TemporaryDirectory(dir=path.parent) as temporary:
            replacement = Path(temporary) / path.name
            replacement.write_text(updated, encoding="utf-8")
            replacement.replace(path)
    return raised


def check(totals, floors):
    failures = []
    print(f"{'Crate':<20} {'Covered':<10} {'Floor':<10} {'Status'}")
    print("-" * 50)
    for crate, floor in sorted(floors.items()):
        total, missed = totals.get(crate, (0, 0))
        covered = total - missed
        # The floors have one decimal, so truncating to hundredths preserves the comparison.
        hundredths = covered * 10000 // total if total else 0
        percent = f"{hundredths // 100}.{hundredths % 100:02d}%" if total else "-"
        passed = total > 0 and hundredths >= round(floor * 100)
        status = "OK" if passed else "FAILED"
        print(f"{crate:<20} {percent:<10} {floor:5.1f}%     {status} ({covered}/{total} lines)")
        if not passed:
            reason = f"{percent} < floor {floor:.1f}% ({covered}/{total} lines)" if total else "no measured lines"
            failures.append(f"  {crate}: {reason}")
    if failures:
        print("\nCoverage floor check failed for:", file=sys.stderr)
        print("\n".join(failures), file=sys.stderr)
        return 1
    print("\nAll measured crates met or exceeded their coverage floors.")
    return 0


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--ratchet", action="store_true", help="raise floors with at least 0.5 points of headroom")
    parser.add_argument("summary", type=Path, nargs="?", default=Path("target/coverage/summary.txt"))
    arguments = parser.parse_args(argv)
    root = Path(__file__).resolve().parents[2]
    try:
        summary = arguments.summary.read_text(encoding="utf-8")
        if arguments.ratchet:
            raised = ratchet(root, summary)
            for crate, floor in raised.items():
                print(f"{crate}: raised floor to {floor:.1f}%")
            if not raised:
                print("Coverage floors are up to date.")
            return 0
        floors = read_floors(root)
        return check(parse_summary(summary, floors), floors)
    except (ValueError, OSError) as error:
        parser.exit(1, f"error: {error}\n")


if __name__ == "__main__":
    sys.exit(main())
