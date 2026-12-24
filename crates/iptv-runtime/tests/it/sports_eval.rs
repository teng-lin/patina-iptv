//! The `sports_eval` example: what it counts, and what it must never print.

#[path = "../../examples/sports_eval/evaluator.rs"]
mod evaluator;

use super::sports_journeys::in_child_without_query_deadline;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::PathBuf;

const HOUR: i64 = 3_600;
/// Appears in every private field of the inputs, and must appear in no output.
const CANARY: &str = "Zyzzyva";
const RESOLVER: &str = r#"{"version":1,"rules":[
 {"kind":"sport","scope":"nba","group":"Zyzzyva feeds","channel":"Zyzzyva One","target":"nba:den"}]}"#;

struct Inputs(tempfile::TempDir);

impl Inputs {
    /// A live game with a guide listing on row 0 and a feed only a hint finds
    /// on row 1. Row 2 is unrelated.
    fn new(header: &str) -> Self {
        let inputs = Self(tempfile::Builder::new().prefix(CANARY).tempdir().unwrap());
        let now = i64::try_from(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_secs(),
        )
        .unwrap();
        let start = now - now % 60 - HOUR / 2;
        let time = |at: i64, format: &str| {
            chrono::DateTime::from_timestamp(at, 0)
                .unwrap()
                .format(format)
                .to_string()
        };
        inputs.write(
            "playlist",
            &format!(
                "#EXTM3U {header}\n\
                 #EXTINF:-1 tvg-id=\"zyzzyva.a\" group-title=\"Zyzzyva news\",Zyzzyva Arena\n\
                 https://user:Zyzzyva@provider.example.test/Zyzzyva/0.ts\n\
                 #EXTINF:-1 group-title=\"Zyzzyva feeds\",Zyzzyva One\n\
                 https://provider.example.test/Zyzzyva/1.ts\n\
                 #EXTINF:-1 group-title=\"Zyzzyva feeds\",Zyzzyva Two\n\
                 https://provider.example.test/Zyzzyva/2.ts\n"
            ),
        );
        let stamp = |at| time(at, "%Y%m%d%H%M%S +0000");
        inputs.write(
            "guide",
            &format!(
                "<tv><channel id=\"zyzzyva.a\"><display-name>Zyzzyva Arena</display-name></channel>\
                 <programme start=\"{}\" stop=\"{}\" channel=\"zyzzyva.a\">\
                 <title>NBA Basketball: Denver Nuggets at Miami Heat</title>\
                 <desc>Zyzzyva listing</desc></programme></tv>",
                stamp(start),
                stamp(start + 3 * HOUR)
            ),
        );
        let game = |id: &str, at: i64, state: &str, away: &str, home: &str| {
            serde_json::json!({
                "id": id, "date": time(at, "%Y-%m-%dT%H:%MZ"),
                "status": {"type": {"state": state}},
                "competitions": [{
                    "id": id, "date": time(at, "%Y-%m-%dT%H:%MZ"),
                    "competitors": [
                        {"homeAway": "home", "team": {"id": format!("{id}1"), "displayName": home}},
                        {"homeAway": "away", "team": {"id": format!("{id}2"), "displayName": away}},
                    ],
                }],
            })
        };
        let schedule = serde_json::json!({"nba": {"events": [
            game("7", start, "in", "Denver Nuggets", "Miami Heat"),
            game("8", start + 24 * HOUR, "pre", "Utah Jazz", "Denver Nuggets"),
        ]}});
        inputs.write("schedule", &schedule.to_string());
        inputs.write(
            "labels",
            r#"{"rows":[{"shape":"guide-listing","feed":1,"games":["7"]},
                {"shape":"informal-team","feed":1,"games":["7","8"]},
                {"shape":"trap","feed":1,"games":[]}]}"#,
        );
        inputs.write("resolver", RESOLVER);
        inputs
    }

    fn path(&self, option: &str) -> PathBuf {
        self.0.path().join(format!("Zyzzyva-{option}"))
    }

    fn write(&self, option: &str, text: &str) {
        std::fs::write(self.path(option), text).unwrap();
    }

    fn run(&self) -> Result<String, &'static str> {
        let mut args: Vec<OsString> = vec!["--samples".into(), "1".into()];
        for option in ["playlist", "guide", "schedule", "labels", "resolver"] {
            args.push(format!("--{option}").into());
            args.push(self.path(option).into());
        }
        evaluator::run(&args)
    }
}

fn counts(report: &str) -> BTreeMap<&str, usize> {
    report
        .lines()
        .map(|line| {
            let (name, value) = line.split_once(' ').unwrap();
            (name, value.parse().unwrap())
        })
        .collect()
}

fn assert_private(text: &str) {
    let text = text.to_lowercase();
    for private in [
        CANARY, "nuggets", "heat", "nba", "http", "provider", "arena", "/",
    ] {
        assert!(!text.contains(&private.to_lowercase()), "printed {private}");
    }
}

#[test]
fn report_scores_hints_without_giving_them_playback_authority() {
    in_child_without_query_deadline(
        "sports_eval::report_scores_hints_without_giving_them_playback_authority",
        || {
            let inputs = Inputs::new("");
            let report = inputs.run().unwrap();
            assert_private(&report);
            let counts = counts(&report);
            for (name, value) in [
                ("channels", 3),
                ("games", 2),
                ("schedule_windows_failed", 0),
                ("rules.games_confirmed", 1),
                ("rules.score.correct", 1),
                ("rules.score.missed", 2),
                ("rules.informal-team.abstained_wrong", 1),
                ("rules.trap.abstained_right", 1),
                ("hints.added", 2),
                ("hints.removed", 0),
                ("hints.confirmed_changed", 0),
                ("hinted.score.correct", 3),
                ("hinted.score.wrong", 0),
                ("hinted.score.missed", 0),
                ("hinted.score.needs_correction", 0),
                // The same check admits the listing the guide proves is on air.
                ("hinted.confirmed_admitted", 1),
                ("hinted.possible_admitted", 0),
            ] {
                assert_eq!(counts[name], value, "{name}");
            }

            // The score follows the answer key: the same hint on a feed that
            // carries neither game is two wrong matches.
            inputs.write(
                "labels",
                r#"{"rows":[{"shape":"guide-listing","feed":1,"games":["7"]},
                    {"shape":"trap","feed":1,"games":[]},{"shape":"trap","feed":2,"games":[]}]}"#,
            );
            let report = inputs.run().unwrap();
            let counts = self::counts(&report);
            assert_eq!(counts["rules.score.wrong"], 0);
            assert_eq!(counts["hinted.trap.wrong"], 2);
            assert_eq!(counts["hinted.trap.needs_correction"], 1);
        },
    );
}

#[test]
fn problems_name_no_input() {
    for (option, text) in [
        ("playlist", "Zyzzyva is not a playlist"),
        ("guide", "Zyzzyva <<<"),
        ("schedule", r#"{"Zyzzyva":{"events":[]}}"#),
        ("schedule", r#"{"nba":"Zyzzyva"}"#),
        (
            "labels",
            r#"{"rows":[{"shape":"Zyzzyva","feed":1,"games":[]}]}"#,
        ),
        ("labels", r#"{"rows":[]}"#),
        ("resolver", r#"{"version":1,"rules":["Zyzzyva"]}"#),
    ] {
        let inputs = Inputs::new("");
        inputs.write(option, text);
        assert_private(inputs.run().expect_err(option));
    }
    for option in ["playlist", "guide", "schedule", "labels", "resolver"] {
        let inputs = Inputs::new("");
        std::fs::remove_file(inputs.path(option)).unwrap();
        assert_private(inputs.run().expect_err(option));
    }
    assert_private(
        evaluator::run(&["--Zyzzyva".into()])
            .unwrap_err()
            .split(':')
            .next()
            .unwrap(),
    );
}

#[test]
fn the_playlists_own_guide_address_is_never_contacted() {
    in_child_without_query_deadline(
        "sports_eval::the_playlists_own_guide_address_is_never_contacted",
        || {
            let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let address = server.local_addr().unwrap();
            // Hangs up on its first caller, so a regression fails at once.
            let first = std::thread::spawn(move || server.accept().unwrap().1);
            let inputs = Inputs::new(&format!("url-tvg=\"http://{address}/Zyzzyva.xml\""));
            let report = inputs.run();
            // With no earlier caller, this connection is the first.
            let own = std::net::TcpStream::connect(address).map(|own| own.local_addr().unwrap());
            assert_eq!(own.ok(), Some(first.join().unwrap()));
            report.unwrap();
        },
    );
}
