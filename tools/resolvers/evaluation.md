# Sports matching evaluation

`evaluate.py` scores Sports matching on a synthetic lineup, first with the
built-in rules and then with model hints added. `sports_eval` does the scoring
and also accepts a playlist and guide exported by their owner. Both print
numbers only.

## Synthetic lineup

[lineup.tsv](evaluation/lineup.tsv) labels each station by hand with the team
or games it carries. [games.tsv](evaluation/games.tsv) is a fictional schedule.
Team names come from Patina's rosters. Stations, networks, listings and
kickoffs are invented. The label says what a careful viewer would conclude
from the same evidence, whatever the matcher does today.

```sh
python3 tools/resolvers/evaluate.py \
  --hints tools/resolvers/evaluation/proposals-qwen2.5-7b.json
```

This builds the evaluator in release mode and replays saved proposals. To ask
a model, start a loopback server and replace `--hints` with
`--endpoint http://127.0.0.1:PORT --model NAME`. Add `--save-hints FILE` to
keep the proposals.

| Result | Hints used |
| --- | --- |
| `unreviewed` | Every proposal, as if nobody checked it |
| `reviewed` | Only proposals that agree with the answer key |
| `corrected` | Reviewed proposals plus the ones a reviewer would fix or add |

The reviewer is the answer key, so `reviewed` and `corrected` are best cases.
A person can miss mistakes. Every result also holds a `rules` score without hints.

| Count | Meaning |
| --- | --- |
| `correct` | Game and feed pairs found |
| `wrong` | Pairs suggested for a feed that doesn't carry the game |
| `missed` | Pairs the feed carries that were not suggested |
| `abstained_right`, `abstained_wrong` | Feeds left without a suggestion, rightly or not |
| `needs_correction` | Feeds with a wrong or missed pair |
| `possible_admitted` | Suggestions accepted by the check before playback. Any fails the run |
| `reads_truncated` | Timed reads that reached a read limit, so part of the guide was skipped |

Copies of one feed count once. Timings cover a Sports query on the stored
lineup, after one untimed read. They exclude import, schedule download and
drawing. Compare runs on an idle machine: matching has a time budget, so a busy
one can skip listings and find fewer games.

## Your own playlist

Export a playlist and an XMLTV guide to local files, then run:

```sh
cargo run --locked --release -p iptv-runtime --features test-support \
  --example sports_eval -- --playlist FILE --guide FILE --public-schedule
```

The report counts channels, games, confirmed and possible matches, and timings.
It never prints a name, address, file path or listing, including in errors.
Totals can still describe a lineup. Read them before sharing.

`--public-schedule` downloads the public fixture schedule and sends nothing
from the playlist. Use `--schedule FILE` to stay offline. The evaluator drops
stream links and the playlist's own guide address before importing, so it
doesn't contact the provider. It works in an encrypted temporary profile and a
temporary copy of the station list, both removed when it exits. If you force it
to quit, delete the leftover directory from your temporary folder. It doesn't
open your Patina profile.

Add `--resolver FILE` to score a reviewed package. Add `--labels FILE` to get
correct, wrong and missed counts. Rows follow playlist order, and game IDs come
from the schedule file:

```json
{"rows": [{"shape": "team-feed", "feed": 1, "games": ["1001"]}]}
```
