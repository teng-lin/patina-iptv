"""Score Sports matching with and without model hints on a synthetic lineup.

Uses only the generated lineup beside this file. To score a private playlist,
run the sports_eval example directly. See evaluation.md.
"""

import argparse
from datetime import datetime, timezone
import json
import os
from pathlib import Path
import re
import statistics
import subprocess
import sys
import tempfile
import time
from xml.sax.saxutils import escape, quoteattr

if __package__:
    from . import assist, resolve, rules
else:
    import assist
    import resolve
    import rules


DATA = Path(__file__).resolve().parent / "evaluation"
ROOT = Path(__file__).resolve().parents[2]
SHAPES = {"team-feed", "informal-team", "regional-feed", "numbered-slot",
          "guide-listing", "duplicate", "trap", "unrelated"}
SPORTS = {"nba": "NBA Basketball", "nfl": "NFL Football", "premier-league": "Premier League Soccer"}
# The evaluator may print these names with a number, nothing else.
COUNTS = ("games_confirmed", "games_possible_only", "games_without_channel",
          "channels_suggested", "options", "options_unmapped", "confirmed_admitted",
          "possible_admitted", "latency_us_min", "latency_us_median",
          "latency_us_p95", "latency_samples",
          "reads_truncated", "scored_partial_read")
SCORES = ("feeds", "correct", "wrong", "missed", "abstained_right", "abstained_wrong",
          "needs_correction")
NAMES = {"channels", "games", "schedule_windows_failed",
         "hints.added", "hints.removed", "hints.confirmed_changed"}
for _arm in ("rules", "hinted"):
    NAMES.update(f"{_arm}.{name}" for name in COUNTS)
    NAMES.update(f"{_arm}.{shape}.{name}" for shape in ("score", *SHAPES) for name in SCORES)


def table(name, fields):
    lines = (DATA / name).read_text(encoding="utf-8").splitlines()
    rows = [line.split("\t") for line in lines if line and not line.startswith("#")]
    if any(len(row) != len(fields) for row in rows):
        raise ValueError(f"{name}: wrong column count")
    return [dict(zip(fields, row)) for row in rows]


def load():
    games = table("games.tsv", ("id", "league", "state", "minutes", "away", "home",
                                "home_network", "away_network"))
    lineup = table("lineup.tsv", ("shape", "feed", "group", "label", "tvg_id", "guide",
                                  "ask", "truth"))
    return games, lineup


def team_key(league, key):
    prefix = f"fixture:espn:{rules.FIXTURES[league]}" if league in rules.FIXTURES else league
    return f"{prefix}:{key}"


def carried(truth, games):
    """Game ids a row carries. A team feed carries each of its team's games."""
    if truth == "-":
        return []
    if ":" not in truth:
        return truth.split(",")
    return [game["id"] for game in games
            if truth in (team_key(game["league"], game[side]) for side in ("away", "home"))]


def scoreboards(games, now):
    leagues = {}
    for game in games:
        roster = resolve.roster(game["league"])
        kickoff = datetime.fromtimestamp(now + int(game["minutes"]) * 60, timezone.utc)

        def side(name):
            return {"homeAway": name, "score": "0", "team": {
                "id": game[name] if game[name].isdigit() else str(sum(game[name].encode())),
                "displayName": roster[team_key(game["league"], game[name])]}}

        event = {
            "id": game["id"], "date": kickoff.strftime("%Y-%m-%dT%H:%MZ"),
            "status": {"type": {"state": game["state"], "completed": False}},
            "competitions": [{
                "id": game["id"], "date": kickoff.strftime("%Y-%m-%dT%H:%MZ"),
                "competitors": [side("home"), side("away")],
                "geoBroadcasts": [
                    {"media": {"shortName": game[f"{name}_network"]}, "market": {"type": name}}
                    for name in ("home", "away") if game[f"{name}_network"] != "-"],
            }],
        }
        leagues.setdefault(game["league"], {"events": []})["events"].append(event)
    return leagues


def programme(row, games, now):
    kind, game_id = row["guide"].split(":")
    game = next(game for game in games if game["id"] == game_id)
    roster = resolve.roster(game["league"])
    away, home = (roster[team_key(game["league"], game[side])] for side in ("away", "home"))
    title = {
        "game": f"{SPORTS[game['league']]}: {away} at {home}",
        "replay": f"{SPORTS[game['league']]}: {away} at {home} (Replay)",
        "studio": f"{SPORTS[game['league']]} Pregame Show",
        "news": "Local News Live",
    }[kind]
    start = now + int(game["minutes"]) * 60
    return start, start + 3 * 3600, title


def generate(folder, now, filler=0):
    """Write the lineup, guide, schedule and answer key. Return their paths."""
    # Whole minutes: the schedule format has no seconds.
    now -= now % 60
    games, lineup = load()
    rows = lineup + [
        {"shape": "unrelated", "feed": str(1000 + number), "group": f"Region {number % 40}",
         "label": f"Generated Station {number} HD", "tvg_id": f"generated{number}",
         "guide": "filler", "ask": "-", "truth": "-"}
        for number in range(filler)]
    playlist, channels, programmes = ["#EXTM3U"], {}, []

    def stamp(value):
        return datetime.fromtimestamp(value, timezone.utc).strftime("%Y%m%d%H%M%S +0000")

    def listing(channel, start, stop, title):
        programmes.append(f'<programme start="{stamp(start)}" stop="{stamp(stop)}" '
                          f"channel={quoteattr(channel)}><title>{escape(title)}</title></programme>")

    for number, row in enumerate(rows):
        tvg = "" if row["tvg_id"] == "-" else f' tvg-id="{row["tvg_id"]}"'
        playlist.append(f'#EXTINF:-1{tvg} group-title="{row["group"]}",{row["label"]}\n'
                        f"https://provider.example.test/live/{number}.ts")
        if row["guide"] == "-" or row["tvg_id"] in channels:
            continue
        channels[row["tvg_id"]] = row["label"]
        if row["guide"] == "filler":
            for slot in range(20):
                start = now - 86400 + (slot * 6 + number % 6) * 3600
                listing(row["tvg_id"], start, start + 6 * 3600, f"Generated Programme {slot}")
        else:
            listing(row["tvg_id"], *programme(row, games, now))
    guide = ['<?xml version="1.0" encoding="UTF-8"?><tv>']
    guide += [f"<channel id={quoteattr(key)}><display-name>{escape(name)}</display-name></channel>"
              for key, name in channels.items()]
    guide += [*programmes, "</tv>"]
    answers = {"rows": [
        {"shape": row["shape"], "feed": int(row["feed"]), "games": carried(row["truth"], games)}
        for row in rows]}
    files = {
        "playlist": ("lineup.m3u", "\n".join(playlist) + "\n"),
        "guide": ("guide.xml", "\n".join(guide)),
        "schedule": ("schedule.json", json.dumps(scoreboards(games, now))),
        "labels": ("answers.json", json.dumps(answers)),
    }
    paths = {}
    for option, (name, text) in files.items():
        paths[option] = Path(folder) / name
        paths[option].write_text(text, encoding="utf-8")
    return paths


def warm_up(endpoint, model):
    """Load the model, which can outlast the assistant's ten second limit."""
    body = json.dumps({"model": model, "max_tokens": 1,
                       "messages": [{"role": "user", "content": "Reply with OK."}]}).encode()
    started = time.perf_counter()
    assist._post(endpoint, body, 180)
    return time.perf_counter() - started


def ask(lineup, *, endpoint, model, transport=None):
    """Ask about each selected group. Return proposed rules, call times and counts."""
    batches = {}
    for row in lineup:
        if row["ask"] != "-":
            labels = batches.setdefault((row["ask"], row["group"]), [])
            if row["label"] not in labels:
                labels.append(row["label"])
    proposed, seconds, withheld, failed = [], [], 0, 0
    for (league, group), labels in batches.items():
        withheld += sum(not assist._safe(label) for label in labels)
        started = time.perf_counter()
        try:
            answer = assist.suggest(labels, resolve.roster(league), endpoint=endpoint,
                                    model=model, transport=transport)
        except ValueError:
            # The command installs nothing after a failed call. Score it as abstaining.
            answer, failed = {}, failed + 1
        seconds.append(time.perf_counter() - started)
        proposed += [{"kind": "sport", "scope": league, "group": group,
                      "channel": labels[index], "target": team}
                     for index, team in sorted(answer.items())]
    return proposed, seconds, {
        "calls": len(batches), "failed_calls": failed, "withheld_labels": withheld,
        "asked_labels": sum(map(len, batches.values()))}


def review(proposed, lineup):
    """Apply the answer key as a perfect reviewer. Return kept, completed and counts."""
    truth = {(row["group"], row["label"]): row["truth"] for row in lineup if row["ask"] != "-"}
    scope = {(row["group"], row["label"]): row["ask"] for row in lineup if row["ask"] != "-"}
    teams = {key: value for key, value in truth.items() if ":" in value}
    kept, completed, changed, rejected = [], [], 0, 0
    seen = set()
    for rule in proposed:
        key = rule["group"], rule["channel"]
        seen.add(key)
        if key not in teams:
            rejected += 1
        elif rule["target"] == teams[key]:
            kept.append(rule)
            completed.append(rule)
        else:
            changed += 1
            completed.append({**rule, "target": teams[key]})
    added = [{"kind": "sport", "scope": scope[key], "group": key[0], "channel": key[1],
              "target": team} for key, team in teams.items() if key not in seen]
    return kept, completed + added, {
        "proposed": len(proposed), "accepted": len(kept), "retargeted": changed,
        "rejected": rejected, "added": len(added),
        "corrections": changed + rejected + len(added)}


def install(rows, profile):
    """Check and install through the reviewed command. Return the installed file."""
    profile.mkdir(mode=0o700)
    draft = profile.with_suffix(".json")
    draft.write_text(json.dumps({"version": 1, "rules": rows}), encoding="utf-8")
    command = [sys.executable, "-B", str(Path(__file__).with_name("resolve.py")),
               "install", str(draft), "--profile", str(profile), "--reviewed"]
    subprocess.run(command, check=True, stdout=subprocess.DEVNULL)
    return profile / "resolvers.json"


def parse(text):
    """Read the evaluator's counts. Refuse anything that is not a count."""
    counts = {}
    for line in text.splitlines():
        name, _, value = line.partition(" ")
        if name not in NAMES or name in counts or not re.fullmatch("[0-9]+", value):
            raise ValueError("the evaluator printed something other than counts")
        counts[name] = int(value)
    if not counts:
        raise ValueError("the evaluator printed nothing")
    return counts


def evaluate(binary, paths, resolver=None, samples=21):
    command = [str(binary), "--samples", str(samples)]
    for option, path in paths.items():
        command += [f"--{option}", str(path)]
    if resolver:
        command += ["--resolver", str(resolver)]
    result = subprocess.run(command, capture_output=True, text=True, timeout=600)
    if result.returncode or result.stderr:
        raise ValueError(f"evaluator failed: {result.stderr.strip()[:200]}")
    return parse(result.stdout)


def build():
    command = ["cargo", "build", "--locked", "--release", "-p", "iptv-runtime",
               "--features", "test-support", "--example", "sports_eval"]
    subprocess.run(command, cwd=ROOT, check=True)
    target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
    return target / "release/examples/sports_eval"


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--binary", type=Path, help="use this evaluator instead of building it")
    parser.add_argument("--filler", type=int, default=1000, help="unrelated channels to add")
    parser.add_argument("--samples", type=int, default=21)
    parser.add_argument("--generate", type=Path, metavar="DIR", help="only write the inputs")
    source = parser.add_mutually_exclusive_group()
    source.add_argument("--hints", type=Path, help="replay proposals saved by --save-hints")
    source.add_argument("--endpoint", help="ask a loopback model")
    parser.add_argument("--model")
    parser.add_argument("--repeat", type=int, default=3, help="times to ask the model")
    parser.add_argument("--save-hints", type=Path)
    args = parser.parse_args(argv)
    if bool(args.endpoint) != bool(args.model):
        parser.error("--endpoint and --model go together")
    if args.generate:
        generate(args.generate, int(time.time()), args.filler)
        return 0
    _, lineup = load()
    report = {}
    proposed = None
    if args.hints:
        proposed = json.loads(args.hints.read_text(encoding="utf-8"))
    elif args.endpoint:
        loading = warm_up(args.endpoint, args.model)
        runs = [ask(lineup, endpoint=args.endpoint, model=args.model)
                for _ in range(max(1, args.repeat))]
        proposed = runs[0][0]
        calls = [value for run in runs for value in run[1]]
        report["model"] = {
            **runs[0][2], "identical_answers": sum(run[0] == proposed for run in runs),
            "repeats": len(runs), "warm_up_ms": round(loading * 1000),
            "call_ms_median": round(statistics.median(calls) * 1000),
            "call_ms_max": round(max(calls) * 1000)}
        if args.save_hints:
            args.save_hints.write_text(json.dumps(proposed, indent=1) + "\n", encoding="utf-8")
    binary = args.binary or build()
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder).resolve()
        paths = generate(root, int(time.time()), args.filler)
        packages = {}
        if proposed is not None:
            kept, completed, report["review"] = review(proposed, lineup)
            packages = {"unreviewed": proposed, "reviewed": kept, "corrected": completed}
        if not any(packages.values()):
            report["rules"] = evaluate(binary, paths, samples=args.samples)
        for name, rows in packages.items():
            if rows:
                resolver = install(rows, root / name)
                report[name] = evaluate(binary, paths, resolver, args.samples)
    print(json.dumps(report, indent=1))
    return 0


if __name__ == "__main__":
    sys.exit(main())
