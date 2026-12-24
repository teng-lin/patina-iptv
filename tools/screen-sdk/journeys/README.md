# Viewer journeys

`qualify.py` checks Patina and API 5 designs against 20 priority viewer journeys. It runs on Linux and needs no device, display or account. [ranks.json](ranks.json) splits each journey into claims and names the test behind each one, or the gap where no test exists.

## Run it

Use one revision for everything. Build the app test with `--features mixed-pilot --no-run --message-format=json` and keep the JSON output. Build the bundle with `mixed/run.sh --split-desktop`. Set `NSH_CLI` and `NSH_RUNTIME` to the pinned NSH.

```sh
python3 -B tools/screen-sdk/journeys/qualify.py --build-log tests.jsonl \
  --bundle target/mixed/split-desktop/bundle.js --mpv-lib target/mpv-runtime-linux/lib \
  --revision "$(git rev-parse HEAD)" --design atlas.json --out evidence
```

A design file holds the reviewed package and its digest. Paths are relative to the file.

```json
{"name": "atlas", "package": "atlas", "sha256": "…", "source": "Atlas.tsx", "env": {"PATINA_TEST_VIEW": "atlas"}}
```

The shared app tests find controls by a prefix, such as `atlas-guide-0` for the first row, and reach other pages in one of three ways. Set `PATINA_TEST_VIEW` to the prefix and pick the way the design offers.

| The design has | Add to `env` | Example |
| --- | --- | --- |
| a `<prefix>-guide-open-rail` button | nothing | Atlas |
| a `<prefix>-top-navigation` bar | `"PATINA_TEST_TOP_NAV": "1"` | Cinema |
| labelled buttons inside `<prefix>-guide` | `"PATINA_TEST_HOME": "<prefix>"` | UHF |

Both current gallery packages export `guideReturn = "direct"`. Check that a single Back returns to the guide with the following settings. Use each package's pinned digest from [gallery.json](../dev/gallery.json).

| Design | `env` |
| --- | --- |
| Cinema | `{"PATINA_TEST_VIEW":"cinema","PATINA_TEST_TOP_NAV":"1","PATINA_TEST_DIRECT_RETURN":"1"}` |
| UHF | `{"PATINA_TEST_VIEW":"uhf","PATINA_TEST_HOME":"uhf","PATINA_TEST_DIRECT_RETURN":"1"}` |

The bundled News example uses `"PATINA_TEST_VIEW": "news"`. Its pointer journey follows `trial-row-0` and activates `trial-select-0` directly. It has no Groups button.

A design with none of the supported navigation paths stays unproven in the corresponding tests. The reason names the control the test looked for.

Add `"sdk": "patina-sdk"` if the source imports it. Without `source`, the synthetic journeys stay unproven. The output folder gets `report.md`, `results.json` and one log for each run. Exit status 1 means a claim failed, 2 means the run was refused.

## Read the result

| Verdict | Meaning |
| --- | --- |
| qualified | Every claim passed, at least one of them in the real app |
| partial | Some claims passed and others have no proof |
| inherited | The design leaves these pages to Patina, whose own test passed without the design loaded |
| failed | A test of a claim failed. The report gives the cause |
| unproven | Nothing in this run proves a claim |

Each app test runs three times by default and must pass every time. A mixed result is reported with its count.

A pass counts only if the scenario started and, for a design, the design drew that page. Many app tests return early and pass when a setting is missing. An unproven claim is work to do, not a fault in the design. The walkthrough column is history and never changes a verdict.

App tests use a fake player, so they prove which stream opened and which position was requested, not picture or sound. The synthetic journeys in `host/` draw the design from generated snapshots and find controls by visible text and accessible name.

Each test gets new home and XDG folders and a network with loopback only. Without that isolation nothing starts. The executable must be the app *test* recorded by Cargo. Designs still run as trusted code, so review them first.

## Verify the stock, Cinema and UHF matrix offline

Keep the logs, synthetic JUnit XML and `results.json` together. Run this from the checkout used to build the test and bundle.

```sh
python3 -B tools/screen-sdk/journeys/qualify.py --validate-results evidence/results.json \
  --revision "$(git rev-parse HEAD)"
```

Replay checks each recorded trial against its log digest, recomputes all 60 verdicts and checks the two package pins. It runs no executable from the evidence folder. Exit 2 means invalid evidence, 1 means a failed rank and 0 means no failed ranks. Inspect partial, inherited and unproven claims even on exit 0. The builder supplies the revision and run metadata. Compare `inputs.testApp` and `inputs.bundle` with trusted build digests independently.

Only the named scenario's timing file counts. A design must draw the claimed page in every repeat. A missing draw leaves the claim unproven, and a failure in another required test still wins. Stock Movies search and genre tests cannot prove a replacement Movies page.

## Add a claim

Add the test, name it in `ranks.json` and remove the gap. Set `"design": true` for app tests that run with a design loaded. For a host journey, add a defect to `test_host.py` that makes it fail. Then run the following checks.

```sh
python3 -B tools/screen-sdk/journeys/qualify.py --check
python3 -B tools/screen-sdk/journeys/test_qualify.py
python3 -B tools/screen-sdk/journeys/test_host.py
```
