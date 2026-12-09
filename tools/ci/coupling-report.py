#!/usr/bin/env python3
"""Render coupling tables from architecture data at two Git revisions."""
import argparse
from collections import Counter
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile
from typing import NamedTuple

ROOT = Path(__file__).resolve().parents[2]
DATA = "crates/iptv-app/tests/app/architecture-data"


class RevisionReport(NamedTuple):
    lines: list[str]
    architecture: dict[str, int]
    inventory: dict[tuple[str, str, str], str] | None


def git(*args):
    return subprocess.run(["git", *args], cwd=ROOT, capture_output=True, text=True, check=True).stdout.rstrip("\n")


def revision(ref):
    return git("rev-parse", "--verify", "--end-of-options", f"{ref}^{{commit}}")


def scan_revision(ref, output):
    """Run the same Rust scanner as the app fixtures against the named source tree."""
    scanner = ROOT / "tools/ci/coupling-scan/Cargo.toml"
    paths = ("crates/iptv-app/src", "crates/iptv-app/tests/app", "crates/iptv-runtime/src")
    with tempfile.TemporaryDirectory(prefix="patina-coupling-") as temporary:
        tree = Path(temporary)
        with subprocess.Popen(["git", "archive", ref, "--", *paths], cwd=ROOT, stdout=subprocess.PIPE) as archive:
            with tarfile.open(fileobj=archive.stdout, mode="r|") as snapshot:
                snapshot.extractall(tree, filter="data")
            if archive.wait() != 0:
                raise ValueError(f"could not read source tree at {ref}")

        legacy = tree / DATA
        if (legacy / "converted-store-needs.tsv").is_file():
            shutil.copytree(legacy, output)
        else:
            architecture = legacy.parent / "architecture.rs"
            if not architecture.is_file() or "const OWNER_PARAMETER_LIMITS:" not in architecture.read_text(encoding="utf-8"):
                output.mkdir(parents=True)
                (output / "revision.txt").write_text(f"{ref}\n", encoding="utf-8")
                return
            subprocess.run(
                [sys.executable, ROOT / "tools/ci/migrate-architecture-lists.py", architecture, output],
                cwd=ROOT, check=True, stdout=sys.stderr,
            )
        subprocess.run(
            ["cargo", "run", "--quiet", "--locked", "--manifest-path", scanner, "--", tree, output, output],
            cwd=ROOT, check=True, stdout=sys.stderr,
        )
        (output / "revision.txt").write_text(f"{ref}\n", encoding="utf-8")


def load_rows(ref, name, columns, *, required=False, key_columns=None):
    """Read a sorted checked-in list or return None at revisions that predate it."""
    path = f"{DATA}/{name}.tsv"
    if ref is None or isinstance(ref, Path):
        source = ROOT / path if ref is None else ref / f"{name}.tsv"
        content = source.read_text(encoding="utf-8") if source.is_file() else None
    else:
        content = git("show", f"{ref}:{path}") if git("ls-tree", ref, "--", path) else None
    if content is None:
        if required:
            raise ValueError(f"{ref or 'working tree'} has no {name}.tsv")
        return None
    lines = content.splitlines()
    if lines != sorted(set(lines)):
        raise ValueError(f"{name}.tsv must have strictly sorted rows")
    rows = [tuple(line.split("\t")) for line in lines]
    widths = (columns,) if isinstance(columns, int) else columns
    if any(len(row) not in widths for row in rows):
        expected = " or ".join(map(str, widths))
        raise ValueError(f"{name}.tsv must have {expected} columns")
    if key_columns is not None and len({row[:key_columns] for row in rows}) != len(rows):
        raise ValueError(f"{name}.tsv must have unique keys")
    return rows


def cell(value):
    return str(value).replace("|", r"\|")


def table(headers, rows):
    return [
        "| " + " | ".join(map(cell, row)) + " |"
        for row in (headers, ["---"] * len(headers), *rows)
    ]


def heading(out, title, headers, rows):
    out.extend(["", f"### {title}", "", *table(headers, rows)])


def counts(ref, name):
    return sum(int(count) for _, count in load_rows(ref, name, 2, required=True, key_columns=1))


def crossing_inventory(ref):
    rows = load_rows(ref, "crossings", 4)
    if rows is None:
        return None
    by_identity = {(consumer, owner, symbol): route for consumer, owner, symbol, route in rows}
    if len(by_identity) != len(rows):
        raise ValueError("crossings.tsv contains duplicate consumer, owner and symbol identities")
    return by_identity


def playback_chooser_counts(ref):
    rows = load_rows(ref, "playback-to-chooser", 3)
    if rows is None:
        return None
    direct = {operation for part, operation, _ in rows if part == "playback"}
    root = {operation for part, operation, _ in rows if part == "playback-root"}
    if any(part not in ("playback", "playback-root") for part, _, _ in rows):
        raise ValueError("playback-to-chooser.tsv has an unknown source part")
    return (len(direct), len(root), len(direct) + len(root), len(direct | root))


def crossing_tables(out, ref, inventory):
    heading(out, "M1 routes", ("Route", "Crossings"), sorted(Counter(inventory.values()).items()))
    labels = load_rows(ref, "crossing-owner-evidence", 4, required=True)
    reviewed = Counter(consumer for consumer, owner, _, _ in labels if owner != "unresolved")
    if reviewed:
        heading(out, "Owners inherited from round one labels", ("Consumer", "Records"), sorted(reviewed.items()))
    unresolved = Counter(consumer for consumer, owner, _ in inventory if owner == "unresolved")
    if unresolved:
        heading(out, "Owner labels awaiting review", ("Consumer", "Unresolved"), sorted(unresolved.items()))
    owners = Counter(owner for _, owner, _ in inventory)
    symbols = {}
    for _, owner, symbol in inventory:
        symbols.setdefault(owner, set()).add(symbol)
    heading(out, "M2 operation reach", ("Owner", "Crossings", "Distinct operations"), [
        (owner, count, len(symbols[owner])) for owner, count in sorted(owners.items())
    ])

    screens = load_rows(ref, "screen-references", 3, required=True)
    totals = Counter()
    for screen, _, count in screens:
        totals[screen] += int(count)
    heading(out, "M3 screen reference files and overlay mentions", ("Screen or overlay", "Count"), sorted(totals.items()))

    ports = load_rows(ref, "runtime-ports", 2, required=True)
    heading(out, "M4 runtime port methods", ("Store", "Methods"), sorted(Counter(store for store, _ in ports).items()))
    accesses = Counter()
    for consumer, owner, _, _, count in load_rows(ref, "runtime-state-accesses", 5, required=True):
        accesses[consumer, owner] += int(count)
    heading(out, "M4 runtime cross-module state access", ("Consumer module", "Owner module", "Accesses"), [
        (consumer, owner, count) for (consumer, owner), count in sorted(accesses.items())
    ])

    wiring = Counter()
    for kind, _, _, count in load_rows(ref, "wiring", 4, required=True):
        wiring[kind] += int(count)
    heading(out, "M5 wiring", ("Kind", "Count"), sorted(wiring.items()))
    roots = load_rows(ref, "root-functions", (3, 4), required=True, key_columns=2)
    heading(out, "M5 root functions", ("Kind", "Count"), sorted(Counter(row[2] for row in roots).items()))
    entry_evidence = [row for row in roots if len(row) == 4 and row[3] != "-"]
    if entry_evidence:
        heading(out, "M5 root caller evidence", ("File", "Function", "Kind", "Reason"), entry_evidence)

    tests = load_rows(ref, "test-tiers", 3, required=True)
    heading(out, "M6 test tiers", ("Tier", "Tests"), sorted(Counter(tier for tier, _, _ in tests).items()))

    # Counted by the scan and not checked in: every change to the app would edit it.
    size = load_rows(ref, "app-size", 2)
    if size is not None:
        heading(out, "M7 non-test app source lines", ("Tree", "Lines"), [
            *size, ("Total", sum(int(lines) for _, lines in size))
        ])


def crossing_changes(out, head, base):
    if head is None or base is None:
        return
    added = head.keys() - base.keys()
    missing = base.keys() - head.keys()
    changed_route = {record for record in head.keys() & base.keys() if head[record] != base[record]}
    heading(out, "Crossing changes", ("Change", "Count"), [
        ("Added identities", len(added)),
        ("Missing identities awaiting disposition", len(missing)),
        ("Same identity, different evidence route", len(changed_route)),
    ])


def architecture_changes(out, head, base):
    rows = []
    for measure in dict.fromkeys([*head, *base]):
        current, previous = head.get(measure), base.get(measure)
        delta = "—"
        if current is not None and previous is not None:
            difference = current - previous
            delta = f"{difference:+d}" if difference else "0"
        rows.append((
            measure,
            "—" if current is None else current,
            "—" if previous is None else previous,
            delta,
        ))
    heading(out, "Architecture", ("Measure", "Head", "Merge base", "Delta"), rows)


def pair_budgets(out, ref):
    rows = load_rows(ref, "round-two-pair-budgets", 6, key_columns=2)
    if rows is None:
        return
    changes = load_rows(ref, "round-two-pair-changes", 6, required=True, key_columns=5)
    heading(out, "Gate 0 pair budgets", ("A", "B", "A to B start", "A to B cap", "B to A start", "B to A cap"), [
        (left, right, forward, cap_forward, reverse, cap_reverse)
        for left, right, forward, reverse, cap_forward, cap_reverse in rows
    ])
    heading(out, "Named budget entries", ("Consumer", "Owner", "Step", "Action", "Operation", "Reason"), changes)


def render(ref, label, *, required=False):
    out = [f"## {label}", ""]
    needs = load_rows(ref, "converted-store-needs", 3, required=required, key_columns=2)
    if needs is None:
        return RevisionReport(out + ["This revision predates the architecture data files."], {}, None)
    stores = load_rows(ref, "converted-stores", 4, required=True, key_columns=1)
    roots = load_rows(ref, "root-file-limits", 4, required=True, key_columns=1)
    edges = load_rows(ref, "store-root-operation-edges", 2, required=True)
    lateral = load_rows(ref, "cross-screen-imports", 2, required=True)
    windows = load_rows(ref, "window-stores-outside-shell-and-root", 1, required=True)
    root_calls = load_rows(ref, "root-call-site-limits", 2, required=True, key_columns=1)
    ambient = load_rows(ref, "ambient-service-call-limits", 2, key_columns=1)
    inventory = crossing_inventory(ref)
    consumers = Counter({name: 0 for name, *_ in stores})
    if inventory is None:
        consumers.update(consumer for consumer, _, _ in needs)
        owners = Counter(owner for _, _, owner in needs)
        pairs = Counter((consumer, owner) for consumer, _, owner in needs)
        out.append("Needs use the round-one inventory until the crossings scanner supplies the round-two baseline.")
    else:
        consumers.update(consumer for consumer, _, _ in inventory)
        owners = Counter(owner for _, owner, _ in inventory)
        pairs = Counter((consumer, owner) for consumer, owner, _ in inventory)
        out.append("The scanner records source dependencies. Traced dispositions govern budget credit.")
    architecture = [
        ("Converted stores", len(stores)),
        ("Checked-in needs" if inventory is None else "Scanned crossings",
         len(needs) if inventory is None else len(inventory)),
        ("Files outside shell, root and stores that name WindowStores", len(windows)),
        ("Owner parameters", counts(ref, "owner-parameter-limits")),
        ("Root call sites outside root", sum(int(count) for tree, count in root_calls if tree != "root")),
        ("Root public functions", sum(int(public) for _, public, _, _ in roots)),
        ("Root forwarders", sum(int(forwarders) for _, _, _, forwarders in roots)),
        ("Store and root operation edges", len(edges)),
        ("Lateral import pairs", len(lateral)),
        ("View runtime and settings references", counts(ref, "view-runtime-settings-ref-limits")),
        ("Functions taking the whole Ui", counts(ref, "ui-parameter-limits")),
        ("External signal writes", counts(ref, "external-signal-write-limits")),
    ]
    if ambient is not None:
        # The same ratchet revision added root-to-root calls and ambient calls.
        architecture.append(("Root-to-root call sites", int(dict(root_calls)["root"])))
        architecture.append(("Ambient runtime, schedule and settings calls", sum(int(count) for _, count in ambient)))
    heading(out, "Architecture", ("Measure", "Count"), architecture)
    heading(out, "Needs by consumer", ("Consumer", "Needs"), sorted(consumers.items()))
    heading(out, "Needs by owner", ("Owner", "Needs"), sorted(owners.items()))
    directions = {tuple(sorted(pair)) for pair in pairs}
    heading(out, "Needs in both directions", ("A", "B", "A to B", "B to A"), [
        (left, right, pairs[left, right], pairs[right, left] if left != right else "—")
        for left, right in sorted(directions)
    ])
    if inventory is not None:
        crossing_tables(out, ref, inventory)
    pair_budgets(out, ref)
    playback_chooser = playback_chooser_counts(ref)
    if playback_chooser is not None:
        heading(out, "Playback operations on chooser", ("Playback files", "Playback root files", "Sum", "Distinct"), [
            playback_chooser,
        ])
    return RevisionReport(out, dict(architecture), inventory)


def scenario_timings(directory):
    """Read the head host lane's existing per-scenario elapsed milliseconds."""
    if not directory.is_dir():
        raise ValueError(f"scenario timings directory does not exist: {directory}")
    return [
        (path.stem, int(path.read_text(encoding="utf-8")))
        for path in sorted(directory.glob("*.txt"))
    ]


def record_details(output, appendix):
    record_file = output / "crossings.tsv"
    if record_file.is_file():
        appendix.extend([
            "", "### Crossing records", "", "```tsv",
            "consumer\towner\toperation\troute", record_file.read_text(encoding="utf-8").rstrip("\n"),
            "```",
        ])


def compare(head, base, head_label, base_label):
    parts = [f"## {head_label} · {base_label}"]
    crossing_changes(parts, head.inventory, base.inventory)
    architecture_changes(parts, head.architecture, base.architecture)
    for label, report in ((head_label, head), (base_label, base)):
        parts.extend(["", f"<details><summary>{label} details</summary>", "", *report.lines[2:], "", "</details>"])
    return parts


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--head", help="head revision (default: working tree)")
    comparison = parser.add_mutually_exclusive_group()
    comparison.add_argument("--base", help="base revision to compare with head")
    comparison.add_argument("--merge-base", help="the already resolved merge base")
    parser.add_argument("--base-data", type=Path, help="lists migrated from a merge base that predates the TSV files")
    parser.add_argument("--head-data", type=Path, help="lists migrated from a head that predates the TSV files")
    parser.add_argument("--scan-output", type=Path, help="write fresh head and merge-base inventories to this directory")
    parser.add_argument("--scenario-timings", type=Path, help="head host lane's app-scenario-timings directory")
    args = parser.parse_args()
    if args.base_data and not (args.base or args.merge_base):
        parser.error("--base-data requires --base or --merge-base")
    if args.head_data and not args.head:
        parser.error("--head-data requires --head")
    if args.scan_output and (not args.head or not (args.base or args.merge_base) or args.head_data or args.base_data):
        parser.error("--scan-output requires head and base revisions without explicit data directories")
    try:
        head = revision(args.head) if args.head else None
        base = revision(args.merge_base) if args.merge_base else None
        if args.base:
            base = git("merge-base", head or revision("HEAD"), revision(args.base))
        if args.scan_output:
            output = args.scan_output.resolve()
            args.head_data = output / "head"
            args.base_data = output / "base"
            scan_revision(head, args.head_data)
            scan_revision(base, args.base_data)
        head_label = f"Head ({head[:12]})" if head else "Working tree"
        head_report = render(args.head_data or head, head_label, required=True)
        if args.scenario_timings:
            timings = scenario_timings(args.scenario_timings)
            heading(head_report.lines, "Head scenario timings", ("Scenarios", "Sum (seconds)"), [
                (len(timings), f"{sum(ms for _, ms in timings) / 1000:.3f}")
            ])
        parts = head_report.lines
        if base:
            base_label = f"Merge base ({base[:12]})"
            base_report = render(args.base_data or base, base_label, required=False)
            if args.scan_output:
                record_details(args.head_data, head_report.lines)
                record_details(args.base_data, base_report.lines)
            parts = compare(head_report, base_report, head_label, base_label)
        print("\n".join(parts))
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        parser.exit(1, f"coupling report: {error}\n")


if __name__ == "__main__":
    main()
