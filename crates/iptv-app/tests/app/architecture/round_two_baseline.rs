//! Compare the generated round-two inventory with the reviewed baseline.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use super::lists::{is_blessing, write_rows};
use super::round_two::write_report;

#[test]
fn round_two_records_match_checked_in_lists() {
    let app = Path::new(env!("CARGO_MANIFEST_DIR"));
    let data = app.join("tests/app/architecture-data");
    let output = tempfile::tempdir().unwrap();
    write_report(&app.join("../.."), &data, output.path()).unwrap();

    macro_rules! check {
        ($($name:literal),+ $(,)?) => {
            $(check_rows(
                $name,
                include_str!(concat!("../architecture-data/", $name, ".tsv")),
                &fs::read_to_string(output.path().join(concat!($name, ".tsv"))).unwrap(),
            );)+
        };
    }
    check!(
        "absent-stores",
        "crossing-owner-evidence",
        "crossing-return-slots",
        "crossings",
        "playback-to-chooser",
        "root-functions",
        "runtime-ports",
        "runtime-state-accesses",
        "screen-references",
        "test-tiers",
        "wiring",
    );
    check_reviewed_evidence(
        &app.join("src"),
        include_str!("../architecture-data/round-one-open-points.tsv"),
    );
    check_reviewed_evidence(
        &app.join("src"),
        include_str!("../architecture-data/window-sharing.tsv"),
    );
}

fn check_reviewed_evidence(source: &Path, records: &str) {
    let rows: Vec<_> = records.lines().collect();
    assert!(rows.windows(2).all(|pair| pair[0] < pair[1]));
    for row in rows {
        let columns: Vec<_> = row.split('\t').collect();
        let [subject, file, symbol, reason] = columns.as_slice() else {
            panic!("expected a subject, source file, symbol and reason in {row}");
        };
        let text = fs::read_to_string(source.join(file)).unwrap();
        assert!(
            !symbol.is_empty() && !reason.is_empty() && text.contains(symbol),
            "review the evidence for {subject} in {file} ({symbol})",
        );
    }
}

fn check_rows(name: &str, checked_in: &str, generated: &str) {
    let expected: BTreeSet<_> = checked_in.lines().collect();
    assert!(
        checked_in.lines().eq(expected.iter().copied()),
        "{name} must have strictly sorted rows"
    );
    if checked_in == generated {
        return;
    }
    if is_blessing() {
        write_rows(
            name,
            expected.into_iter().map(str::to_owned),
            generated.lines().map(str::to_owned),
        );
        return;
    }
    let actual: BTreeSet<_> = generated.lines().collect();
    let removed: Vec<_> = expected.difference(&actual).take(10).collect();
    let added: Vec<_> = actual.difference(&expected).take(10).collect();
    panic!(
        "{name}: {} rows, expected {}. First removed: {removed:?}. First added: {added:?}. \
         Run IPTV_ARCHITECTURE_BLESS=1 with this test and review the data diff.",
        actual.len(),
        expected.len(),
    );
}

#[test]
fn round_two_dispositions_cover_every_crossing() {
    let crossings = include_str!("../architecture-data/crossings.tsv");
    let dispositions = include_str!("../architecture-data/round-two-dispositions.tsv");
    let identities = |contents: &'static str| {
        contents
            .lines()
            .map(|row| {
                let mut columns = row.split('\t');
                let identity = std::array::from_fn::<_, 3, _>(|_| columns.next().unwrap());
                (identity, columns)
            })
            .collect::<Vec<_>>()
    };
    let expected: BTreeSet<_> = identities(crossings)
        .into_iter()
        .map(|(key, _)| key)
        .collect();
    let mut actual = BTreeSet::new();
    for (identity, columns) in identities(dispositions) {
        let remaining: Vec<_> = columns.collect();
        let [step, shape, verification, _, reason] = remaining.as_slice() else {
            panic!("expected step, shape, verification, source and reason for {identity:?}");
        };
        assert!(
            matches!(*step, "stay" | "B1" | "B2" | "C" | "W"),
            "invalid step for {identity:?}"
        );
        assert!(
            matches!(
                *shape,
                "moved-to-owner"
                    | "own-port-read"
                    | "read-fact"
                    | "own-port-write"
                    | "reaction"
                    | "command"
                    | "root-workflow"
            ),
            "invalid dependency shape for {identity:?}"
        );
        assert!(
            matches!(
                *verification,
                "prior-independent-audit"
                    | "traced"
                    | "source-traced"
                    | "disputed"
                    | "source-anchor"
                    | "wiring-range"
                    | "proposal"
            ) && !reason.is_empty(),
            "missing or invalid disposition evidence for {identity:?}"
        );
        assert!(
            actual.insert(identity),
            "duplicate disposition for {identity:?}"
        );
    }
    let missing: Vec<_> = expected.difference(&actual).take(10).collect();
    let extra: Vec<_> = actual.difference(&expected).take(10).collect();
    assert!(
        expected == actual,
        "missing dispositions: {missing:?}; stale dispositions: {extra:?}"
    );
}
