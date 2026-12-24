//! News and Movie searches over labeled synthetic lineups.
use super::*;

const RULES: &str = include_str!("news-movies-rules.json");
const CORPUS: &str = include_str!("news-movies-corpus.tsv");

#[derive(Debug, Default, PartialEq, Eq)]
struct Score {
    cases: usize,
    wrong: usize,
    missed: usize,
    abstained: usize,
}

fn positions(field: &str) -> Vec<usize> {
    field
        .split(',')
        .filter(|s| !s.is_empty())
        .map(|s| s.parse().unwrap())
        .collect()
}

fn exclusion(field: &str) -> Subject {
    let parts: Vec<_> = field.split(':').collect();
    let [kind, source, incarnation, id] = parts[..] else {
        panic!("bad exclusion {field}");
    };
    Subject {
        source: source.parse().unwrap(),
        incarnation: incarnation.into(),
        item: match kind {
            "channel" => Item::Channel(id.into()),
            "group" => Item::Group(id.into()),
            _ => panic!("bad exclusion {field}"),
        },
    }
}

/// Runs every case. `apply_exclusions: false` is the deliberately broken input.
fn score(apply_exclusions: bool) -> (Score, Vec<String>) {
    let resolver = Resolver::parse(RULES.as_bytes()).unwrap();
    let mut score = Score::default();
    let mut differing = Vec::new();
    for line in CORPUS.lines().filter(|line| !line.starts_with('#')) {
        let fields: Vec<_> = line.split('|').collect();
        let [
            label,
            kind,
            scope,
            target,
            through,
            excluded,
            lineup,
            carries,
            suggested,
        ] = fields[..]
        else {
            panic!("bad case {line}");
        };
        let intent = match kind {
            "news" => Intent::News {
                region: scope,
                network: target,
            },
            "movie" => Intent::Movie {
                language: scope,
                title: target,
            },
            _ => panic!("bad kind {kind}"),
        };
        let lineup: Vec<Vec<_>> = lineup.split(',').map(|r| r.split(':').collect()).collect();
        let groups: Vec<[&str; 1]> = lineup.iter().map(|row| [row[2]]).collect();
        let rows: Vec<_> = lineup
            .iter()
            .zip(&groups)
            .map(|(row, groups)| Candidate {
                source: row[0].parse().unwrap(),
                incarnation: "now",
                channel: row[1],
                groups,
                group_name: Some(row[3]).filter(|s| !s.is_empty()),
                station_name: Some(row[4]),
            })
            .collect();
        let excluded: Vec<_> = excluded
            .split(',')
            .filter(|s| apply_exclusions && !s.is_empty())
            .map(exclusion)
            .collect();
        let found = resolver.candidates(intent, &rows, &excluded, through.parse().unwrap());
        let carries = positions(carries);
        score.cases += 1;
        score.wrong += found.iter().filter(|i| !carries.contains(i)).count();
        score.missed += carries.iter().filter(|i| !found.contains(i)).count();
        score.abstained += usize::from(found.is_empty());
        if found != positions(suggested) {
            differing.push(label.to_owned());
        }
    }
    (score, differing)
}

#[test]
fn labeled_lineups_have_known_wrong_missed_and_abstain_counts() {
    let (score, differing) = score(true);
    assert_eq!(differing, Vec::<String>::new());
    assert_eq!(
        score,
        Score {
            cases: 20,
            // reused-slot
            wrong: 1,
            // duplicate-label, renamed-station, expired-still-showing, title-with-year
            missed: 4,
            abstained: 12,
        }
    );
}

#[test]
fn dropping_viewer_exclusions_is_detected() {
    let (score, differing) = score(false);
    assert_eq!(
        differing,
        [
            "duplicate-one-excluded",
            "channel-excluded",
            "group-excluded",
        ]
    );
    assert_eq!((score.wrong, score.missed), (4, 5));
}

#[test]
fn results_are_bounded_in_lineup_order() {
    let resolver = Resolver::parse(RULES.as_bytes()).unwrap();
    let rules: Vec<_> = (0..=MAX_CANDIDATES)
        .map(|i| {
            format!(
                r#"{{"kind":"news","scope":"North","group":"Bulletins","channel":"{i}","target":"North Desk"}}"#
            )
        })
        .collect();
    let many = format!(r#"{{"version":1,"rules":[{}]}}"#, rules.join(","));
    let many = Resolver::parse(many.as_bytes()).unwrap();
    let names: Vec<_> = (0..=MAX_CANDIDATES).rev().map(|i| i.to_string()).collect();
    let rows: Vec<_> = names
        .iter()
        .map(|name| Candidate {
            source: 1,
            incarnation: "now",
            channel: name,
            groups: &[],
            group_name: Some("Bulletins"),
            station_name: Some(name),
        })
        .collect();
    let intent = Intent::News {
        region: "North",
        network: "North Desk",
    };
    let found = many.candidates(intent, &rows, &[], 0);
    assert_eq!(found, (0..MAX_CANDIDATES).collect::<Vec<_>>());
    assert!(resolver.candidates(intent, &rows, &[], 0).is_empty());
}

#[test]
fn a_bad_news_or_movie_rule_rejects_the_whole_package() {
    assert!(Resolver::parse(RULES.as_bytes()).is_some());
    for (from, to) in [
        ("North Desk\"", "http://invalid\""),
        ("The Paper Harbor", " padded "),
        ("\"Desk C\"", "\"Desk B\""),
        ("\"expires\": 2000", "\"expires\": 0"),
        ("\"Screen D\"", "\"Screen D\", \"play\": true"),
        ("\"kind\": \"movie\"", "\"kind\": \"series\""),
    ] {
        let broken = RULES.replacen(from, to, 1);
        assert_ne!(broken, RULES, "{from}");
        assert!(Resolver::parse(broken.as_bytes()).is_none(), "{to}");
    }
}
