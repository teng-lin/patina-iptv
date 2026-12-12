use iptv_core::sports::{Event, EventKey, EventStatus, Interval, LeagueKey, Team, TeamKey};
use iptv_presentation::guide::Move;
use iptv_presentation::sports::{
    Coverage, Focus, GroupKey, RowKey, Scores, Timeline, event_title, rows,
};

const MINUTE: i64 = 60;

#[test]
fn timeline_skips_a_certified_ninety_minute_gap_with_inert_hit_area() {
    let events = [
        fixture("first", (30, 90), ["northport", "lake-city"]),
        fixture("second", (180, 240), ["northport", "summit"]),
    ];
    let window = minutes(0, 250);
    let timeline = Timeline::new(window, MINUTE, Coverage::FreshComplete(window), &events);
    assert_eq!(timeline.breaks().collect::<Vec<_>>(), [minutes(90, 180)]);
    assert_eq!(timeline.duration(), 165 * MINUTE);
    assert_eq!(timeline.offset(90 * MINUTE), Some(90 * MINUTE));
    assert_eq!(timeline.offset(91 * MINUTE), None);
    assert_eq!(timeline.offset(180 * MINUTE), Some(95 * MINUTE));
    assert_eq!(timeline.instant(92 * MINUTE), None);
    assert_eq!(timeline.instant(95 * MINUTE), Some(180 * MINUTE));
    assert_eq!(timeline.instant(timeline.duration()), Some(window.end()));
    for minute in 0..=250 {
        let instant = minute * MINUTE;
        if let Some(offset) = timeline.offset(instant) {
            assert_eq!(timeline.instant(offset), Some(instant));
        }
    }
}

#[test]
fn timeline_keeps_eighty_nine_minutes_and_uncertain_or_current_gaps_continuous() {
    let window = minutes(0, 260);
    let first = fixture("first", (30, 90), ["northport", "lake-city"]);
    let next = fixture("next", (181, 241), ["northport", "summit"]);
    let nearby = fixture("nearby", (179, 239), ["lake-city", "summit"]);
    let cases = [
        (
            Coverage::FreshComplete(window),
            MINUTE,
            [first.clone(), nearby],
        ),
        (Coverage::Unverified, MINUTE, [first.clone(), next.clone()]),
        (
            Coverage::FreshComplete(minutes(120, 260)),
            MINUTE,
            [first.clone(), next.clone()],
        ),
        (Coverage::FreshComplete(window), 120 * MINUTE, [first, next]),
    ];
    for (coverage, now, events) in cases {
        let timeline = Timeline::new(window, now, coverage, &events);
        assert!(timeline.breaks().next().is_none(), "{coverage:?}, {now}");
        assert_eq!(timeline.offset(now), Some(now));
    }
}

#[test]
fn timeline_keeps_live_overrun_unknown_and_occupied_spans_open() {
    let window = minutes(0, 300);
    let mut live = fixture("live", (30, 90), ["northport", "lake-city"]);
    live.status = EventStatus::Live;
    let next = fixture("next", (210, 270), ["northport", "summit"]);
    let timeline = Timeline::new(
        window,
        80 * MINUTE,
        Coverage::FreshComplete(window),
        &[live.clone(), next.clone()],
    );
    assert!(timeline.breaks().next().is_none());

    live.status = EventStatus::Final;
    let mut tbd = fixture("tbd", (100, 180), ["lake-city", "summit"]);
    tbd.interval = None;
    let timeline = Timeline::new(
        window,
        MINUTE,
        Coverage::FreshComplete(window),
        &[live.clone(), next.clone(), tbd],
    );
    assert!(timeline.breaks().next().is_none());

    // Occupancy from another fixture matters even when a playable-only filter
    // would hide its row.
    let simultaneous = fixture("simultaneous", (60, 130), ["east-bay", "milltown"]);
    let timeline = Timeline::new(
        window,
        MINUTE,
        Coverage::FreshComplete(window),
        &[live.clone(), next.clone(), simultaneous],
    );
    assert!(timeline.breaks().next().is_none());

    // Internal protection can veto a break without revealing a new end through
    // its resumed timestamp.
    let timeline = Timeline::with_protected(
        window,
        MINUTE,
        Coverage::FreshComplete(window),
        &[live, next],
        &[minutes(30, 92)],
    );
    assert!(timeline.breaks().next().is_none());
}

#[test]
fn scores_do_not_change_labels_rows_or_ruler() {
    let mut game = fixture("game", (30, 90), ["northport", "lake-city"]);
    game.status = EventStatus::Final;
    game.scores = Some([72, 0]);
    let mut alternative = game.clone();
    alternative.scores = Some([0, 108]);
    let upcoming = fixture("next", (180, 240), ["northport", "summit"]);

    assert_eq!(event_title(&game), event_title(&alternative));
    assert_eq!(Scores::Hidden.for_event(&game), None);
    assert_eq!(Scores::Hidden.for_event(&alternative), None);
    assert_eq!(Scores::Visible.for_event(&game), Some([72, 0]));
    let window = minutes(0, 250);
    let coverage = Coverage::FreshComplete(window);
    assert_eq!(
        Timeline::new(window, MINUTE, coverage, &[game, upcoming.clone()]),
        Timeline::new(window, MINUTE, coverage, &[alternative, upcoming]),
    );
}

#[test]
fn horizontal_focus_advances_between_two_games_in_the_same_team_row() {
    let slate = [
        fixture("today", (30, 100), ["northport", "lake-city"]),
        fixture("next", (4_320, 4_440), ["northport", "summit"]),
    ];
    let rows = rows(&slate);
    let first_team = team_row(&rows, "northport");
    let opponent = team_row(&rows, "lake-city");
    assert!(std::ptr::eq(first_team.events[0], opponent.events[0]));
    let mut focus = Focus::new(GroupKey::Following, 40 * MINUTE);
    focus.select(first_team, &slate[0]);
    assert!(!focus.step(&rows, Move::Left));
    assert!(focus.step(&rows, Move::Right));
    assert_eq!(focus.event, Some(slate[1].key.clone()));
    assert_eq!(focus.row, Some(first_team.key.clone()));
    assert_eq!(focus.anchor, 4_320 * MINUTE);
    assert!(!focus.step(&rows, Move::Right));
}

#[test]
fn refresh_preserves_identity_across_reschedule_and_tbd_then_recovers_to_same_row() {
    let mut slate = [
        fixture("first", (20, 40), ["northport", "lake-city"]),
        fixture("next", (100, 180), ["northport", "summit"]),
        fixture("unrelated", (130, 160), ["east-bay", "milltown"]),
    ];
    let mut focus = Focus::new(GroupKey::Today, 20 * MINUTE);
    focus.select(team_row(&rows(&slate), "northport"), &slate[0]);

    slate[0].interval = Some(minutes(125, 170));
    focus.reconcile(&rows(&slate));
    assert_eq!(focus.event, Some(slate[0].key.clone()));
    assert_eq!(focus.anchor, 125 * MINUTE);

    slate[0].interval = None;
    focus.reconcile(&rows(&slate));
    assert_eq!(focus.row, Some(RowKey::Unscheduled));
    assert_eq!(focus.event, Some(slate[0].key.clone()));
    assert!(focus.step(&rows(&slate), Move::Up));
    assert_ne!(focus.row, Some(RowKey::Unscheduled));
    assert!(focus.step(&rows(&slate), Move::Down));
    assert_eq!(focus.event, Some(slate[0].key.clone()));

    slate[0].interval = Some(minutes(160, 190));
    let rescheduled = rows(&slate);
    focus.select(team_row(&rescheduled, "northport"), &slate[0]);
    focus.reconcile(&rows(&slate[1..]));
    assert_eq!(focus.row, Some(RowKey::Team(TeamKey("northport".into()))));
    assert_eq!(focus.event, Some(slate[1].key.clone()));
    focus.reconcile(&[]);
    assert_eq!(focus.row, None);
    assert_eq!(focus.event, None);
}

fn team_row<'r, 'e>(
    rows: &'r [iptv_presentation::sports::Row<'e>],
    key: &str,
) -> &'r iptv_presentation::sports::Row<'e> {
    rows.iter()
        .find(|row| row.team.is_some_and(|team| team.key.0 == key))
        .expect("generated team row")
}

fn fixture(key: &str, (start, end): (i64, i64), teams: [&str; 2]) -> Event {
    Event {
        key: EventKey(key.into()),
        league: LeagueKey("nba".into()),
        participants: teams
            .map(|name| Team {
                key: TeamKey(name.into()),
                name: name.into(),
                initials: name.chars().take(2).collect(),
                short_name: None,
            })
            .to_vec(),
        interval: Some(minutes(start, end)),
        status: EventStatus::Scheduled,
        scores: None,
    }
}

fn minutes(start: i64, end: i64) -> Interval {
    Interval::new(start * MINUTE, end * MINUTE).expect("positive fixture range")
}
