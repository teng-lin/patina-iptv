#!/usr/bin/env python3
"""Reproduce the Wave 3–6 architecture study. Run from the repo root with full history."""

import argparse
import json
from collections import Counter
from itertools import combinations
from pathlib import Path
import shutil
import subprocess
import tempfile

REVISIONS = ("6b39d8852", "821c48edf", "609283750", "fd2113345")
HISTORY = "31cd5c1db"
APP = "crates/iptv-app/src"
SCANNER = Path("tools/ci/coupling-scan")
PAIRS = (("live_tune", "sports_tune"), ("sports", "sports_watch"), ("sports_tune", "sports_watch"))


def read(path):
    return [line.split("\t") for line in path.read_text().splitlines()]


def write(path, header, rows):
    with path.open("w") as f:
        print(header.replace(" ", "\t"), file=f)
        for row in rows:
            print(*row, sep="\t", file=f)


def scan(rev, report):
    with tempfile.TemporaryDirectory() as tmp:
        tree = Path(tmp)
        archive = tree / "source.tar"
        subprocess.run(
            [
                "git",
                "archive",
                "-o",
                archive,
                rev,
                APP,
                "crates/iptv-app/tests/app",
                "crates/iptv-runtime/src",
            ],
            check=True,
        )
        shutil.unpack_archive(archive, tree, filter="data")
        src = tree / APP
        data = tree / "crates/iptv-app/tests/app/architecture-data"
        # Cargo can use a target directory outside this checkout.
        cargo = ["cargo", "run", "--quiet", "--locked", "--manifest-path", SCANNER / "Cargo.toml"]
        subprocess.run([*cargo, "--", tree, data, report], check=True)
        with (report / "syntax.tsv").open("w") as f:
            subprocess.run([*cargo, "--example", "topology", "--", src], stdout=f, check=True)


def graph_stats(nodes, edges):
    reach = {a: {a} for a in nodes}
    for a, b in edges:
        reach[a].add(b)
    for via in sorted(nodes):
        for a in nodes:
            if via in reach[a]:
                reach[a].update(reach[via])
    scc = {a: frozenset(b for b in reach[a] if a in reach[b]) for a in nodes}
    pairs = {(a, b) for a in nodes for b in reach[a] if a != b}
    return scc, pairs


def endpoints(edges):
    return {n for pair in edges for n in pair}


def stats(edges, nodes=None):
    nodes = endpoints(edges) if nodes is None else nodes
    scc, pairs = graph_stats(nodes, edges)
    return (
        len(nodes),
        len(edges),
        sum((b, a) in edges for a, b in edges) // 2,
        max(map(len, scc.values()), default=0),
        len(pairs),
    )


def matrix(path, weights):
    nodes = endpoints(weights)
    components, _ = graph_stats(nodes, weights)
    ordered = sorted(nodes, key=lambda x: (-len(components[x]), min(components[x]), x))
    write(
        path,
        "caller " + " ".join(ordered),
        ([a, *(weights[a, b] for b in ordered)] for a in ordered),
    )


def inventories(report):
    legacy, syntax, cross = Counter(), Counter(), Counter()
    for file, path, role, n in read(report / "root-call-sites.tsv"):
        if role == "lateral":
            legacy[file.split("/")[1].removesuffix(".rs"), path.split("::")[1]] += int(n)
    for a, b, _, _, n in read(report / "syntax.tsv"):
        syntax[a, b] += int(n)
    for a, b, _, _ in read(report / "crossings.tsv"):
        if a != b and "unresolved" not in (a, b):
            cross[a, b] += 1
    return {"legacy": legacy, "syntax": syntax, "crossings": cross}


# Hypotheses, not changes to production. Include replacement dependencies.
SOUND = {
    ("media", "sound"),
    ("player", "sound"),
    ("sound", "player_windows"),
    ("sound", "multiview"),
}
SCENARIOS = {
    "baseline": (set(), set()),
    "remove_sports_pair_only": ({("sports", "sports_watch"), ("sports_watch", "sports")}, set()),
    "admission": (
        {("sports_tune", "live_tune")},
        {("sports_tune", "admission"), ("live_tune", "admission")},
    ),
    "forwarding_only": (
        {("sports_tune", "live_tune")},
        {("sports_tune", "adapter"), ("adapter", "live_tune")},
    ),
    "existing_media": (
        {("player_windows", "multiview")},
        {("player", "media"), ("media", "player_windows"), ("media", "multiview")},
    ),
    "media_callback": ({("player_windows", "multiview")}, {("player_windows", "media")}),
    "sound": ({("player_windows", "multiview")}, SOUND),
    "sound_with_callback": (
        {("player_windows", "multiview")},
        SOUND | {("player_windows", "sound")},
    ),
    "wiring_feedback": (set(), {("live_tune", "window_wiring")}),
    "sports_context": (
        {("sports_watch", "sports"), ("sports_tune", "sports"), ("sports_tune", "sports_watch")},
        {(a, "game_context") for a in ("sports", "sports_watch", "sports_tune")},
    ),
}


def scenarios(edges):
    original = endpoints(edges)
    _, initial = graph_stats(original, edges)
    for name, (cuts, added) in SCENARIOS.items():
        if cuts - edges:
            raise ValueError(f"{name} assumes missing links: {cuts - edges}")
        changed = (edges - cuts) | added
        nodes = original | endpoints(added)
        components, pairs = graph_stats(nodes, changed)
        yield (
            name,
            *stats(changed, nodes),
            max((len(c & original) for c in components.values()), default=0),
            len(initial - pairs),
            len((pairs - initial) & {(a, b) for a in original for b in original}),
        )


def history(*options):
    raw = subprocess.check_output(
        ["git", "log", "--format=%x1e%H", "--name-only", *options, HISTORY], text=True
    )
    for record in raw.split("\x1e")[1:]:
        sha, *files = record.strip().splitlines()
        yield sha, {p for p in files if p}


def module_paths(files):
    return {
        p.removeprefix(APP + "/")
        for p in files
        if p.startswith(APP + "/")
        and p.endswith(".rs")
        and not p.endswith(("/tests.rs", "_tests.rs"))
        and not any(k in p for k in ("/tests/", "/fakes/", "/test_support/"))
    }


def changes(out):
    first = list(
        history("--no-renames", "--first-parent", "--diff-merges=first-parent", "-n", "1000")
    )
    exact = list(history("--no-merges", "--no-renames"))
    samples = []
    for window in (300, 1000):
        sample = []
        for sha, files in first[:window]:
            paths = module_paths(files)
            if 1 <= len(paths) <= 20:
                sample.append(
                    (
                        sha,
                        {
                            p.split("/")[1].removesuffix(".rs")
                            for p in paths
                            if p.startswith("root/")
                        },
                    )
                )
        samples.append((f"modules_{window}", sample))
    # A path-limited Git walk can prune side branches at merges.
    paths = {
        n: set(
            subprocess.check_output(
                ["git", "log", "--no-merges", "--format=%H", HISTORY, "--", f"{APP}/root/{n}.rs"],
                text=True,
            ).splitlines()
        )
        for n in sorted(endpoints(PAIRS))
    }
    samples.append(
        (
            "path_walk",
            [(sha, {n for n, commits in paths.items() if sha in commits}) for sha, _ in exact],
        )
    )
    for cap in (5, 10, None):
        sample = [
            (sha, {n for pair in PAIRS for n in pair if f"{APP}/root/{n}.rs" in files})
            for sha, files in exact
            if not isinstance(cap, int) or len(files) <= cap
        ]
        samples.append((f"files_{cap or 'all'}", sample))
    rows, commits = [], []
    for label, sample in samples:
        counts = Counter(n for _, names in sample for n in names)
        for a, b in PAIRS:
            joint = [sha for sha, names in sample if {a, b} <= names]
            rows.append((label, len(sample), a, b, counts[a], counts[b], len(joint)))
            commits.extend((label, a, b, sha) for sha in joint)
    write(out / "history.tsv", "sample retained a b touches_a touches_b joint", rows)
    write(out / "joint-commits.tsv", "sample a b commit", commits)
    co = Counter(pair for _, names in samples[1][1] for pair in combinations(sorted(names), 2))
    matrix(
        out / "cochange.tsv", Counter({p: n for (a, b), n in co.items() for p in [(a, b), (b, a)]})
    )


def render(out):
    tip = out / REVISIONS[-1]
    layers, losses, symbols = {}, {}, {}
    for name, scope in [
        ("Root calls", "syntax"),
        ("Root tokens", "legacy"),
        ("Resolved crossings", "crossings"),
    ]:
        layers[name + " · " + tip.name] = read(tip / f"{scope}.tsv")
        if scope != "crossings":
            losses[name + " · " + tip.name] = {
                a + "/" + b: n for a, b, n in read(out / f"{scope}-cuts.tsv")[1:]
            }
    layers["Joint changes · " + HISTORY] = read(out / "cochange.tsv")
    for a, b, _, symbol, n in read(tip / "report/syntax.tsv"):
        symbols.setdefault(a + "/" + b, []).append(f"{symbol} × {n}")
    data = json.dumps(dict(layers=layers, losses=losses, symbols=symbols)).replace("<", r"\u003c")
    page = Path(__file__).with_name("coupling-matrix.html").read_text()
    (out / "index.html").write_text(page.replace("MATRIX_DATA", data))


def analyze(out, compare=None):
    rows, previous, delta = [], {}, []
    for rev in (*REVISIONS, *([compare] if compare else [])):
        report = out / rev / "report"
        for scope, weights in inventories(report).items():
            edges = set(weights)
            rows.append((rev, scope, sum(weights.values()), *stats(edges)))
            if scope in previous:
                delta.extend(
                    (rev, scope, "add" if p in edges else "remove", *p)
                    for p in sorted(edges ^ previous[scope])
                )
            if rev != compare:
                previous[scope] = edges
            matrix(out / rev / f"{scope}.tsv", weights)
    header = "nodes links reciprocal largest_scc reachable"
    write(out / "graphs.tsv", "revision scope weight " + header, rows)
    write(out / "delta.tsv", "revision scope change caller owner", delta)
    edges = previous["syntax"]
    nodes = endpoints(edges)
    write(
        out / "scenarios.tsv",
        "scenario " + header + " original_scc lost_pairs gained_pairs",
        scenarios(edges),
    )
    for key in ("legacy", "syntax"):
        graph = previous[key]
        _, before = graph_stats(endpoints(graph), graph)
        write(
            out / f"{key}-cuts.tsv",
            "caller owner lost_pairs",
            (
                (*p, len(before - graph_stats(endpoints(graph), graph - {p})[1]))
                for p in sorted(graph)
            ),
        )
    groups, _ = graph_stats(nodes, edges)
    write(
        out / "components.tsv",
        "module component size",
        ((n, min(groups[n]), len(groups[n])) for n in sorted(nodes)),
    )
    changes(out)
    render(out)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    parser.add_argument(
        "--reuse", action="store_true", help="Use existing REV/report inventories in OUT"
    )
    parser.add_argument(
        "--compare",
        metavar="COMMIT",
        help="Append a candidate to graphs.tsv and delta.tsv. Simulations stay pinned to Wave 6.",
    )
    args = parser.parse_args()
    candidate = None
    if args.compare:
        candidate = subprocess.check_output(
            ["git", "rev-parse", "--verify", "--end-of-options", args.compare + "^{commit}"],
            text=True,
        ).strip()
    if (
        subprocess.check_output(["git", "rev-parse", "--is-shallow-repository"], text=True).strip()
        == "true"
    ):
        parser.error("full Git history is required")
    if not args.reuse:
        args.out.mkdir(parents=True)
        for revision in REVISIONS:
            scan(revision, args.out / revision / "report")
    if candidate and not (args.reuse and (args.out / candidate / "report/syntax.tsv").is_file()):
        scan(candidate, args.out / candidate / "report")
    analyze(args.out, candidate)
