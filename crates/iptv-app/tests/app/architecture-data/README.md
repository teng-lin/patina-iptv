# Architecture records

The round-one tests in `architecture/` scan the sources and compare the result
with the records here. Keep the tab-separated files sorted with one record per
line. Each converted-store row gives the store name and its store, page,
and live-port files. Multiple paths in a column are comma-separated and
`-` represents an empty file set. A shell static row also carries the
reason for keeping it.

Run the architecture checks to see what changed. To update existing
shrink-only counts and remove stale records, run the same test harness with
`IPTV_ARCHITECTURE_BLESS=1`, then inspect the diff and rerun without the
flag so the binary reads the updated data. The updater refuses new
records and count increases. Edit reviewed ownership, exceptions, and
new records explicitly.

```sh
IPTV_ARCHITECTURE_BLESS=1 cargo test --locked -p iptv-app --features test-support --test app -- architecture::
cargo test --locked -p iptv-app --features test-support --test app -- architecture:: catalog_lint::
report_directory=$(mktemp -d)
python3 tools/ci/coupling-report.py --head HEAD --base origin/master --scan-output "$report_directory"
```

The round-two scanner records and metrics are generated for the PR head and
merge base and retained in the `coupling-report` CI artifact. The app's source
line counts (`app-size.tsv`) exist only there. Scanner fixtures
run in the app test binary. Gate 0 records the audited baseline here.
`round_two_records_match_checked_in_lists` compares the generated lists
with the checked-in rows. That test accepts additions and removals in
bless mode. Review the diff and update the dispositions by hand.
Round one retains its shrink-only update rules.

Gate 0 approved the baseline on 2026-12-05. Dispositions are proposals until traced.
Each PR's budget commit traces the producer and route at file and line for the rows it changes or claims.
Settle disputes in every pair the PR touches and close the remaining disputes by Gate 1.
A directional cap is its starting count less named removals plus named additions.

Each disposition records the consumer, owner, operation, planned step,
dependency shape, verification status, source anchor and reason.
`round-two-pair-budgets.tsv` records each owner pair, both starting counts
and both caps. `round-two-pair-changes.tsv` names the consumer, owner, step,
action, operation and reason for each planned change or retained dependency
under review. Transfers appear as a removal and an addition. A retained
operation uses the same slot if only its route changes. The report shows
the budgets as review data.

The playback-to-chooser table shows the operations called from `playback/`
and from its feature modules in `root/`. It gives both the sum of the two
counts and the distinct operations across them. The artifact lists each
operation's caller files.
