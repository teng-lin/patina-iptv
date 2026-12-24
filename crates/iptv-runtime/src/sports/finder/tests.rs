use super::benchmark::{FIRST_KICKOFF, Row, evidence, game, schedule};
use super::*;
use iptv_core::sports::mappings::Subject;

const NOW: i64 = FIRST_KICKOFF + 60;

fn query<'a>(first: &'a str, second: &'a str) -> GameQuery<'a> {
    GameQuery {
        teams: [first, second],
        league: Some("nfl"),
        day: None,
    }
}

fn answer(
    records: &[FixtureRecord],
    rows: &[Row<'_>],
    rules: &[(usize, Binding)],
    resolver: &Resolver,
) -> Answer {
    let evidence = evidence(rows, NOW);
    let mut by_channel: BTreeMap<ChannelRef, Vec<Binding>> = BTreeMap::new();
    for (index, rule) in rules {
        by_channel
            .entry(evidence.channels[*index].key.clone())
            .or_default()
            .push(rule.clone());
    }
    let viewer = Viewer {
        rules: &by_channel,
        resolver,
    };
    find(&query("Browns", "Ravens"), records, &evidence, viewer, NOW)
}

fn names(answer: &Answer) -> Vec<&str> {
    answer
        .channels
        .iter()
        .map(|found| found.name.as_str())
        .collect()
}

fn assign(item: Item, target: &str, priority: Priority) -> Binding {
    Binding {
        subject: Subject {
            source: 1,
            incarnation: "one".into(),
            item,
        },
        target: Target::Team(TeamKey(target.into())),
        priority,
    }
}

const FEEDS: [Row<'static>; 2] = [
    Row {
        name: "US: NFL CLEVELAND BROWNS HEVC",
        group: "USA NFL",
        listings: "0:195:NFL Football: Browns at Ravens^Sports!live",
    },
    Row {
        name: "US: NFL BALTIMORE RAVENS HEVC",
        group: "USA NFL",
        listings: "",
    },
];

#[test]
fn an_excluded_channel_never_appears_even_when_the_guide_names_the_game() {
    let none = Resolver::default();
    assert_eq!(answer(&schedule(), &FEEDS, &[], &none).channels.len(), 2);
    for item in [Item::Channel("row-00000".into()), Item::Group("g".into())] {
        let rule = assign(item, "nfl:cle", Priority::Ignore);
        let left = answer(&schedule(), &FEEDS, &[(0, rule)], &none);
        assert_eq!(names(&left), [FEEDS[1].name]);
    }
}

#[test]
fn an_assigned_channel_leads_its_tier() {
    let rows = [FEEDS[1].name, "US: NFL CLEVELAND BROWNS HEVC", "Den TV"].map(|name| Row {
        name,
        group: "USA NFL",
        listings: "",
    });
    let rule = assign(
        Item::Channel("row-00002".into()),
        "nfl:cle",
        Priority::Preferred,
    );
    let found = answer(&schedule(), &rows, &[(2, rule)], &Resolver::default());
    assert_eq!(names(&found)[0], "Den TV");
    assert!(found.channels[0].reasons.contains(&Reason::ViewerChoice));
}

#[test]
fn a_reviewed_rule_is_only_a_possibility_and_needs_unique_labels() {
    let rules = Resolver::parse(
        br#"{"version":1,"rules":[{"kind":"sport","scope":"nfl","group":"Local","channel":"Den TV","target":"nfl:cle"}]}"#,
    )
    .unwrap();
    let den = || Row {
        name: "Den TV",
        group: "Local",
        listings: "",
    };
    let one = answer(&schedule(), &[den()], &[], &rules);
    assert_eq!(one.channels[0].tier, Tier::Possible);
    let two = answer(&schedule(), &[den(), den()], &[], &rules);
    assert_eq!(two.abstained, Some(Abstention::NoEvidence));
}

#[test]
fn games_that_cannot_be_watched_say_why() {
    let set = |status| {
        let mut records = schedule();
        records[0].event.status = status;
        answer(&records, &FEEDS, &[], &Resolver::default()).abstained
    };
    assert_eq!(set(EventStatus::Scheduled), None);
    assert_eq!(set(EventStatus::Postponed), Some(Abstention::CalledOff));
    assert_eq!(set(EventStatus::Canceled), Some(Abstention::CalledOff));
    assert_eq!(set(EventStatus::Final), Some(Abstention::Finished));
}

#[test]
fn a_shared_city_works_only_when_the_schedule_settles_it() {
    let jets = game("one", "New York Jets", "Cleveland Browns", 0, &["CBS"]);
    let giants = game(
        "two",
        "New York Giants",
        "Cleveland Browns",
        10_080,
        &["FOX"],
    );
    let ask = query("New York", "Cleveland");
    let one = std::slice::from_ref(&jets);
    assert_eq!(fixture(&ask, one, NOW).unwrap().identity.event, "one");
    let both = [jets, giants];
    assert_eq!(
        fixture(&ask, &both, NOW).unwrap_err().abstained,
        Some(Abstention::AmbiguousTeams)
    );
    let day = GameQuery {
        day: Interval::new(NOW + 6 * 86_400, NOW + 8 * 86_400),
        ..ask
    };
    assert_eq!(fixture(&day, &both, NOW).unwrap().identity.event, "two");
}

#[test]
fn the_order_of_names_and_channels_does_not_change_the_answer() {
    let records = schedule();
    let none = Resolver::default();
    let forward = answer(&records, &FEEDS, &[], &none);
    let rows = evidence(&FEEDS, NOW);
    let viewer = Viewer {
        rules: &BTreeMap::new(),
        resolver: &none,
    };
    assert_eq!(
        find(&query("Ravens", "Browns"), &records, &rows, viewer, NOW),
        forward
    );
    let mut reversed = evidence(&FEEDS, NOW);
    reversed.channels.reverse();
    assert_eq!(
        find(&query("Browns", "Ravens"), &records, &reversed, viewer, NOW),
        forward
    );
}

#[test]
fn dates_in_names_accept_either_order_and_neighboring_days() {
    for (label, expected) in [
        ("Browns vs Ravens 12/27", Some(true)),
        ("Browns vs Ravens 27.12.2026", Some(true)),
        ("Browns vs Ravens Dec 26 8PM", Some(true)),
        ("Browns vs Ravens 28th December", Some(true)),
        ("Browns vs Ravens 10/11", Some(false)),
        ("Browns vs Ravens Nov 2", Some(false)),
        ("Browns vs Ravens 24/7", None),
        ("NFL 02 Browns vs Ravens 1:00", None),
        ("Marlins vs Ravens", None),
    ] {
        assert_eq!(
            names::printed_date(label, FIRST_KICKOFF),
            expected,
            "{label}"
        );
    }
}

#[cfg(feature = "native")]
#[test]
fn a_playlist_and_guide_file_produce_the_same_kind_of_answer() {
    let playlist = b"#EXTM3U\n\
        #EXTINF:-1 tvg-id=\"cle.us\" group-title=\"USA CBS\",US: CBS - OH - CLEVELAND (WQAH)\nhttp://lineup.invalid/1\n\
        #EXTINF:-1 tvg-id=\"den.us\" group-title=\"USA CBS\",US: CBS - ID - BOISE (KQAC)\nhttp://lineup.invalid/2\n";
    let guide = b"<tv><channel id=\"cle.us\"><display-name>CLE</display-name></channel>\
        <channel id=\"den.us\"><display-name>DEN</display-name></channel>\
        <programme channel=\"cle.us\" start=\"20261227180000 +0000\" stop=\"20261227211500 +0000\"><title>NFL Football: Browns at Ravens</title></programme>\
        <programme channel=\"den.us\" start=\"20261227180000 +0000\" stop=\"20261227211500 +0000\"><title>NFL Football: Patriots at Jets</title></programme>\
        <programme channel=\"den.us\" start=\"20270101180000 +0000\" stop=\"20270101211500 +0000\"><title>Outside the window</title></programme></tv>";
    let window = Interval::new(FIRST_KICKOFF - 21_600, FIRST_KICKOFF + 21_600).unwrap();
    let rows = files::evidence(playlist, guide, window).unwrap();
    assert_eq!((rows.channels.len(), rows.airings.len()), (2, 2));
    let viewer = Viewer {
        rules: &BTreeMap::new(),
        resolver: &Resolver::default(),
    };
    let found = find(&query("Browns", "Ravens"), &schedule(), &rows, viewer, NOW);
    assert_eq!(names(&found), ["US: CBS - OH - CLEVELAND (WQAH)"]);
    assert_eq!(found.channels[0].tier, Tier::VeryLikely);
    assert!(files::evidence(b"", guide, window).is_err());
}
