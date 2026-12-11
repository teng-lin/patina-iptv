//! Fixed synthetic schedule driving the actual Sports view without a library.

use std::rc::Rc;

use base64::Engine as _;
use iptv_core::{
    live::Identity,
    sports::{
        Event, EventKey, EventStatus, Interval, LeagueKey, Team, TeamKey, WatchOption, WatchStatus,
    },
};
use iptv_nav::Action;
use iptv_presentation::sports::{GroupKey, RowKey};
use iptv_runtime::sports::GuideCoverage;
use nsh_core::element::ImageSrc;
use nsh_core::prelude::*;

use crate::{
    kit::facts::{Kit, TouchHook},
    screens::sports_view::{self, Preview},
    stores::sports::{Choice, Hooks, Snapshot, SportsControl, SportsStore},
};

const HOUR: i64 = 3600;
const DAY: i64 = 24 * HOUR;
// Wednesday, December 9, 2026 at 23:00 UTC (18:00 EST).
const NOW: i64 = 1_796_857_200;

pub(super) fn mount(kit: Kit, touch: TouchHook, state: super::State) -> impl IntoElement {
    use super::State;

    let league = LeagueKey("nba".to_owned());
    let window = interval(NOW - 90 * 60, NOW + 3 * DAY + 4 * HOUR);
    let today = interval(NOW - HOUR, NOW + 6 * HOUR);
    let owner = Owner::current();
    let hooks = Hooks {
        agenda: crate::kit::layout::sports_agenda,
        rail_items: Rc::new(|| {
            iptv_presentation::browse::rail_items_with_sports(
                iptv_presentation::browse::VodAvailability {
                    shown: true,
                    any: true,
                    live_only: false,
                },
                true,
            )
        }),
        spawn: Rc::new(move |task| owner.run(|| drop(spawn(task)))),
        team_image: matches!(state, State::SportsLogos | State::SportsOverlap)
            .then(|| Rc::new(|team, _| signal(generated_logo(&team))) as Rc<_>),
        ..Hooks::default()
    };
    let store = SportsStore::new(hooks, NOW, today, window);
    let fixture = [
        (
            "northport-lake",
            ("Northport", "NP"),
            ("Lake City", "LC"),
            NOW - HOUR,
            EventStatus::Live,
            "Arena 1",
        ),
        (
            "bayview-valley",
            ("Bayview", "BV"),
            ("Red Valley", "RV"),
            NOW - 15 * 60,
            EventStatus::Live,
            "Arena 6",
        ),
        (
            "east-milltown",
            ("East Bay", "EB"),
            ("Milltown City Mariners", "MT"),
            NOW + 7 * HOUR / 2,
            EventStatus::Scheduled,
            "Arena 4",
        ),
        (
            "northport-summit",
            ("Northport", "NP"),
            ("Summit", "SU"),
            NOW + 3 * DAY + 90 * 60,
            EventStatus::Scheduled,
            "Arena 3",
        ),
    ];
    let mut snapshot = Snapshot {
        guide: GuideCoverage::Complete,
        complete_fixture_leagues: [league.clone()].into(),
        ..Snapshot::default()
    };
    let rematch = matches!(state, State::SportsOverlap).then_some((
        "lake-northport",
        ("Lake City", "LC"),
        ("Northport", "NP"),
        NOW + 45 * 60,
        EventStatus::Scheduled,
        "Arena 2",
    ));
    for (id, home, away, start, status, channel) in fixture.into_iter().chain(rematch) {
        let key = EventKey(id.to_owned());
        let extent = interval(start, start + 135 * 60);
        let airing = if id == "northport-lake" {
            interval(start, start + 105 * 60)
        } else {
            extent
        };
        snapshot.events.push(Event {
            key: key.clone(),
            league: league.clone(),
            participants: vec![team(home), team(away)],
            interval: Some(extent),
            scores: (status == EventStatus::Live).then_some([68, 64]),
            status,
        });
        snapshot.options.push(Choice {
            option: WatchOption {
                event: key,
                channel: Identity {
                    source: 1,
                    incarnation: "fixture".to_owned(),
                    channel: channel.to_owned(),
                },
                airing,
                revision: "fixture".to_owned(),
                name: channel.to_owned(),
                status: WatchStatus::Confirmed,
            },
            source: "Fixture".to_owned(),
            in_schedule: true,
            start_over: status == EventStatus::Live,
            dismissible: true,
        });
    }
    if matches!(state, State::SportsLogos) {
        snapshot.events.extend((0..2).map(|index| Event {
            key: EventKey(format!("unmatched-{index}")),
            league: league.clone(),
            participants: Vec::new(),
            interval: Some(interval(NOW, NOW + HOUR)),
            scores: None,
            status: EventStatus::Live,
        }));
    }
    store.publish(Some(snapshot));
    store.show();
    if matches!(state, State::SportsScores) {
        store.control(SportsControl::Scores);
    }
    store.select_group(GroupKey::League(league));
    store.focus_event(
        &RowKey::Team(TeamKey("nba/northport".to_owned())),
        &EventKey("northport-lake".to_owned()),
    );
    if matches!(state, State::SportsDetails) {
        store.key(Action::ShowMenu);
    }
    for (key, action) in [
        ("left", Action::MoveLeft),
        ("right", Action::MoveRight),
        ("up", Action::MoveUp),
        ("down", Action::MoveDown),
        ("home", Action::JumpToNow),
        ("escape", Action::Back),
        ("enter", Action::Select),
        ("m", Action::ShowMenu),
    ] {
        on_key(key, move |_| store.key(action));
    }
    sports_view::layer(
        store,
        kit,
        touch,
        Preview {
            layout: || {
                crate::guide::panels::guide_header_for(crate::wiring::settings::text_factor())
            },
            playing: || true,
            label: || "Arena 1".to_owned(),
            fixture: Some(
                format!(
                    "data:image/webp;base64,{}",
                    base64::engine::general_purpose::STANDARD
                        .encode(include_bytes!("fixtures/arena.webp"))
                )
                .into(),
            ),
        },
        || false,
    )
}

fn generated_logo(team: &TeamKey) -> Option<ImageSrc> {
    let northport = match team.0.as_str() {
        "nba/northport" => true,
        "nba/lake city" => false,
        "nba/east bay" => return Some("asset:/generated/missing-team-logo.png".into()),
        _ => return None,
    };
    let color = if northport {
        [129, 201, 255, 255]
    } else {
        [121, 217, 184, 255]
    };
    let mut pixels = Vec::with_capacity(32 * 32 * 4);
    for y in 0_i32..32 {
        for x in 0_i32..32 {
            let filled = if northport {
                (5..27).contains(&y)
                    && (x - 16).abs() <= (y - 2) / 2
                    && (x - 16).abs() >= (y - 10) / 2
            } else {
                (5..27).contains(&x) && (8..24).contains(&y) && (y - x / 4).rem_euclid(8) < 4
            };
            pixels.extend(if filled { color } else { [0; 4] });
        }
    }
    Some(ImageSrc::rgba(32, 32, pixels))
}

fn interval(start: i64, end: i64) -> Interval {
    Interval::new(start, end).expect("fixed fixture schedule is ordered")
}

fn team((name, initials): (&str, &str)) -> Team {
    Team {
        key: TeamKey(format!("nba/{}", name.to_lowercase())),
        name: name.to_owned(),
        initials: initials.to_owned(),
    }
}
