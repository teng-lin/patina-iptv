# Write a resolver rule

Start with [sports.json](sports.json). A viewer sees **Local A** in **Team feeds**.
For an `nba` event, the rule suggests the team identified by `nba:atl`.
A channel called **Local A** in another group falls outside this rule.
The labels in these examples are synthetic.

A suggestion cannot override a preferred or ignored channel, parental controls,
or freshness checks. The player still needs authorization to tune the exact
channel. A rule alone cannot start playback.

## Choose the scope and target

| Example | `kind` | `scope` | `target` |
| --- | --- | --- | --- |
| [Sports](sports.json) | `sport` | League key `nba` | Canonical team key `nba:atl` |
| [News](news.json) | `news` | Region `North` | Exact network name `North Desk` |
| [Movie](movie.json) | `movie` | Language `en` | Exact title `A Lantern for Orbit` |

For this league, prefix the first column of the
[team directory](../../../crates/iptv-core/src/sports/nba-teams-v1.tsv)
with `nba:`. Other leagues can use a different key format.

## Try a temporary feed offline

From the repository root, run the following with Python 3. It edits a copy
in memory and prints the JSON. No profile or running app is needed.

```sh
cd tools/resolvers
python3 -B - <<'PY'
import json
from pathlib import Path
import rules

data = rules.load(Path("examples/sports.json"))
feed = data["rules"][0]
feed["channel"] = "Event A"
feed["expires"] = 2000000000
rules.validate(data)
assert rules.active(data, 1999999999) == [feed]
assert rules.active(data, 2000000000) == []
print(json.dumps(data, indent=2))
PY
```

The optional `expires` value is a positive integer in Unix seconds. The rule
stops applying at that second. Omit it for a recurring feed. To try the
error path, add `data["rules"].append(feed.copy())` before validation.
The duplicate should raise `ValueError`. Remove the extra row and rerun.

## Prepare one file

Keep `version` at `1` and put all rules in a single `rules` array in the
profile's private `resolvers.json`. Use only the fields shown above.
Keep the UTF-8 file within 64 KiB and include 1 to 128 rules.

- Match strings exactly, including case. Each string must be nonempty,
  at most 128 UTF-8 bytes, and free of surrounding whitespace, control
  characters and URLs.
- Use each JSON field once per object. Each combination of `kind`, `scope`,
  `group` and `channel` can appear only once, even with different targets.

Run `python3 -B -m unittest -v test_examples` from `tools/resolvers` to check
the three files, the expiry boundary and duplicate rule rejection.
