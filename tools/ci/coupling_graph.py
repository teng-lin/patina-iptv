"""Shared dependency graph measurements for the historical study and PR report."""
from collections import Counter


def read(path):
    return [line.split("\t") for line in path.read_text().splitlines()]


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
