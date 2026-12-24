//! Run generated_hint_quality with IPTV_SPORTS_BENCH=1 and --nocapture in an
//! optimized native test build for end-to-end in-memory matching latency.
use super::{
    WatchStatus, channel, collect, current, fixture, games, grouped, guide_window, observed,
    team_fixture,
};
use crate::time::Instant;

type Pair<'a> = (&'a str, &'a str);

fn assert_quality(expected: &[Pair<'_>], actual: &[Pair<'_>], report: bool) {
    let expected: std::collections::BTreeSet<_> = expected.iter().copied().collect();
    let found: std::collections::BTreeSet<_> = actual.iter().copied().collect();
    let extra: Vec<_> = found.difference(&expected).collect();
    let missed: Vec<_> = expected.difference(&found).collect();
    let duplicates = actual.len() - found.len();
    if report {
        eprintln!(
            "correct={} false_positives={} missed={} duplicates={duplicates}",
            found.len() - extra.len(),
            extra.len(),
            missed.len()
        );
    }
    assert!(
        extra.is_empty() && missed.is_empty() && duplicates == 0,
        "false positives {extra:?}, missed {missed:?}, duplicates {duplicates}"
    );
}

#[test]
fn generated_hint_quality() {
    check_lineup(2, 32, false);
    if std::env::var("IPTV_SPORTS_BENCH").as_deref() == Ok("1") {
        for noise in [256, 2_048] {
            check_lineup(10, noise, true);
        }
    }
}

fn check_lineup(team_games: usize, noise: usize, benchmark: bool) {
    const NOW: i64 = 1_000;
    let ids: Vec<_> = (0..team_games).map(|i| format!("team-{i}")).collect();
    let mut records = vec![fixture("cup", 1_600)];
    let mut expected = vec![("cup", "affiliate"), ("cup", "slot")];
    for (i, id) in ids.iter().enumerate() {
        records.push(team_fixture(id, 10_000 + 28_800 * i as i64));
        expected.push((id.as_str(), "home"));
    }
    let schedule = observed(records);
    let mut rows = vec![
        grouped("home", "UK | Premier League", "EPL: Quillhaven Utd HD"),
        grouped("wrong-league", "NFL", "Mossgate"),
        grouped("nonparticipant", "EPL", "Thornwick City"),
        grouped("highlights", "EPL", "Mossgate Highlights"),
        channel("affiliate", "US | KQZX-DT HD"),
        channel("near-call", "US | KQZY-HD"),
        channel("unnamed", "KQZX-TV Event 9"),
        channel(
            "slot",
            "Premier League 8: Generated Rovers vs Generated City",
        ),
        channel(
            "replay",
            "Replay | Premier League: Generated Rovers vs Generated City",
        ),
    ];
    for i in 0..noise {
        let id = format!("noise-{i}");
        rows.push(match i % 3 {
            0 => grouped(&id, "EPL", &format!("Generated Town {i}")),
            1 => channel(&id, &format!("Generated Local {i} HD")),
            _ => channel(&id, &format!("Event {i}: Generated Rovers vs Town {i}")),
        });
    }

    let window = guide_window();
    let resolve = || {
        let hints = collect(games(&schedule, NOW), window, &rows, &[]);
        current(hints, &schedule, NOW)
    };
    let check = |choices: &[super::SportsOption], report| {
        let actual: Vec<_> = choices
            .iter()
            .map(|choice| {
                assert_eq!(choice.option.status, WatchStatus::Possible);
                assert!(choice.proof().is_err());
                (
                    choice.option.event.0.as_str(),
                    choice.option.channel.channel.as_str(),
                )
            })
            .collect();
        assert_quality(&expected, &actual, report);
    };
    check(&resolve(), benchmark);
    if benchmark {
        // Warm-up above. Keep setup, scoring and output outside each sample.
        let mut samples = [std::time::Duration::ZERO; 21];
        for sample in &mut samples {
            let start = Instant::now();
            let choices = std::hint::black_box(resolve());
            *sample = start.elapsed();
            check(&choices, false);
        }
        samples.sort_unstable();
        eprintln!(
            "games={} channels={} samples={} median={:?} p95={:?}",
            team_games + 1,
            rows.len(),
            samples.len(),
            samples[10],
            samples[19]
        );
    }
}
