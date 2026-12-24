"""Prepare, review and install private Patina channel rules (POSIX)."""

import argparse
import json
from pathlib import Path
import sys
import time

if __package__:
    from . import assist, rules
else:
    import assist
    import rules


SPORTS = Path(__file__).resolve().parents[2] / "crates/iptv-core/src/sports"


def roster(scope):
    if scope not in ("nba", "nfl", *rules.FIXTURES):
        raise ValueError("unknown league")
    path = SPORTS / f"{scope}-teams-v1.tsv"
    prefix = f"fixture:espn:{rules.FIXTURES[scope]}" if scope in rules.FIXTURES else scope
    teams = {}
    for line in path.read_text(encoding="utf-8").splitlines():
        if line and not line.startswith("#"):
            key, name, *_ = line.split("\t")
            teams[f"{prefix}:{key}"] = name
    return teams


def check(document):
    directories = {}
    for row in rules.validate(document)["rules"]:
        if row["kind"] == "sport":
            scope = row["scope"]
            if scope not in directories:
                directories[scope] = roster(scope)
            if row["target"] not in directories[scope]:
                raise ValueError("unknown team")
    return document


def propose(args, source):
    # Never read the user's playlist, profile, URLs or EPG into a model.
    raw = source.read(65537)
    if len(raw) > 65536:
        raise ValueError("input too large")
    labels = json.loads(raw.decode("utf-8"))
    if (type(labels) is not list or not labels or not all(type(x) is str for x in labels)
            or len(labels) != len(set(labels))):
        raise ValueError("expected distinct station labels")
    proposals = assist.suggest(labels, roster(args.league), endpoint=args.endpoint, model=args.model)
    if not proposals:
        raise ValueError("no suggested mappings")
    return check({"version": 1, "rules": [
        {"kind": "sport", "scope": args.league, "group": args.group,
         "channel": labels[index], "target": team}
        for index, team in sorted(proposals.items())
    ]})


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    commands = parser.add_subparsers(dest="action", required=True)
    model = commands.add_parser("suggest", allow_abbrev=False,
                                help="send selected public labels on stdin to a local model")
    for name in ("league", "group", "model", "endpoint"):
        model.add_argument("--" + name, required=True)
    model.add_argument("--allow-local-model", action="store_true", required=True)
    for name in ("check", "install", "inspect", "remove"):
        command = commands.add_parser(name, allow_abbrev=False)
        if name in ("check", "install"):
            command.add_argument("file", type=Path)
        if name != "check":
            command.add_argument("--profile", type=Path, required=True)
        if name == "install":
            command.add_argument("--reviewed", action="store_true", required=True)
    args = parser.parse_args(argv)
    try:
        if args.action == "suggest":
            print(json.dumps(propose(args, sys.stdin.buffer), indent=2))
            return 0
        if args.action == "check":
            document = check(rules.load(args.file))
        else:
            path = args.profile / "resolvers.json"
            if args.action == "install":
                rules.install(path, check(rules.load(args.file)))
                print("Installed. Restart Patina to load the reviewed rules.")
                return 0
            if args.action == "remove":
                rules.remove(path)
                print("Removed. Restart Patina to clear the loaded rules.")
                return 0
            document = check(rules.load(path, installed=True))
        active = rules.active(document, int(time.time()))
        print(f"{len(active)} of {len(document['rules'])} rules unexpired")
        return 0
    except (ValueError, OSError, RecursionError):
        # Never echo untrusted service responses or profile paths.
        print(f"{args.action} failed. Check inputs, permissions and local model availability. "
              "Installation requires a new destination.", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
