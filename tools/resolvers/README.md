# Channel resolvers

A resolver adds a candidate to a content search. In Sports, a viewer who
recognizes a feed can help Patina find it even when its EPG is missing.
A suggestion stays **Possible**. It cannot prove what's on air or start playback.

## Try the built-in controls first

In Settings, open Sports → Sports mappings. Choose a group or channel.
Review detected teams and select Preferred, Fallback or Ignore suggestion.
You can edit or remove saved mappings. The Sports Hub also learns from play
history and your answers about specific games. A confirmation for one event
doesn't establish what that channel carries tomorrow.

For example, a provider may label a team channel with a league, initials,
home or away, and a stream quality. Patina compares the original station,
group, guide identity, fixture participants and the announced broadcast
market. It rejects conflicting evidence. A numbered event slot needs a
unique match among unfinished games. The same slot can carry a different
match later. The app can use channel and schedule evidence offline when it
has fresh data. Getting new schedules still requires a configured source.

## Add a reviewed package

Use the [authoring examples](examples/README.md) for labels the standard
matcher misses. One private file per profile can contain multiple rules.
The SDK is a versioned JSON contract. Packages cannot execute code.

The following smoke test uses Python 3.10+ on Linux, from the repository root.
It creates a disposable private directory. Replace it with Patina's private
data directory only when ready to install your own reviewed rules.

```sh
profile=$(mktemp -d)
cli=tools/resolvers/resolve.py
python3 "$cli" check tools/resolvers/examples/sports.json
python3 "$cli" install tools/resolvers/examples/sports.json --profile "$profile" --reviewed
python3 "$cli" inspect --profile "$profile"
python3 "$cli" remove --profile "$profile"
```

Close Patina before installing or removing. Restart it afterward. Installation
requires an existing directory owned by the current user with no group or other access (normally mode 0700), rejects symlink path components and
refuses to replace an existing file. Keep your source file for reinstallation.
If an install is interrupted, run remove and install again. Patina ignores an
incomplete file.
Inspect reports the on-disk rule count. The app loads a fixed snapshot for
each profile owner and ignores an absent or invalid package.

Use original provider group and station labels, including case. A rule applies
across the profile, so avoid labels that could mean different things on two
playlists. Changing a playlist can change which stations match. Review rules
after changes.

When two channels share the same original group and station labels, for
example on two playlists, Patina can't tell which one the rule means:

- With no other evidence about either channel, neither is suggested.
- A channel stops counting as a duplicate once it's saved as a team's preferred
  feed, it or its group has a saved mapping, or Patina detects its team from the
  guide ID or name. The rule skips that channel, which follows its own evidence.
  If one matching channel is left, the rule applies to it and it's offered as
  **Possible**.
- Ignore suggestion is a saved mapping too. The ignored channel isn't suggested
  for the team or league you ignored, but the other channel can now be offered
  as **Possible**. Ignore both to hide both.

A team rule needs the exact roster key, a participating team, a fresh fixture
and an unoccupied guide window. It must last through the end of the fixture.
An expiration during a game prevents that suggestion from appearing in the
first place. Replay and event-slot exclusions still apply. Saved channel and
group assignments take precedence. The aggregate coverage report intentionally
omits private resolver hints. Only Sports consumes rules in the app today.

News and Movie searches follow the same contract in the portable core, through
`Resolver::candidates`. It returns positions in an eligible lineup, never a
stream. It skips channels and groups the viewer excluded, channels that share
the same provider labels, and expired rules. Other matching channels are still
returned. It can't tell that a provider reused a channel, so give temporary
rules an expiry. It doesn't search for games, and no app screen runs these
searches yet.

## Optional model assistance

Use a trusted, locally running OpenAI-compatible chat server that supports
JSON responses. The assistant accepts **only manually selected public station
labels** on standard input. Never paste a playlist, credentials, URLs, EPG
descriptions, restricted content or profile dumps. Filtering can miss sensitive
text. A local server may itself log or forward inputs. Check its configuration.

```sh
printf '%s\n' '["Home feed A","Away feed B"]' | python3 tools/resolvers/resolve.py suggest \
  --allow-local-model --endpoint http://127.0.0.1:8000 --model local \
  --league nba --group "Team feeds"
```

The example is deliberately ambiguous. Abstention is a valid outcome. Use a
model name and numeric loopback port that match your server. Only eligible
labels, their positions and public roster options enter the request. The group
stays local. The command never opens a profile or saves suggestions. No call
runs when opening Sports Hub. Timeouts, invalid replies, unknown keys and
empty answers cannot install anything.

Review every proposed team against the actual channel. Save the corrected JSON
privately, check it and install it with the separate command above. The CLI
does not transfer files to a TV or modify a running app. Normal matching and
in-app correction work without the CLI or a model.

## Verification

To measure how rules and model hints affect matching, see the
[evaluation](evaluation.md).

Run `python3 -B -m unittest discover -s tools/resolvers` for the offline SDK
and mocked model tests. Run `cargo test -p iptv-core resolver::` and
`cargo test -p iptv-runtime --lib sports::fixture_links::broadcasters`
for the host contract. Set `IPTV_SPORTS_BENCH=1` and add `-- --nocapture`
to the latter to measure generated lineup costs. Compare builds using the
same compilation profile, fixtures and CPU load.
