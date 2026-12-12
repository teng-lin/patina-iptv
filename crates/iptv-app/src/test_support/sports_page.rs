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
use iptv_presentation::menu::{MenuItem, SportsItem};
use iptv_presentation::sports::{GroupKey, PanelOutcome, RowKey};
use iptv_runtime::sports::GuideCoverage;
use nsh_core::element::ImageSrc;
use nsh_core::prelude::*;

use crate::{
    kit::facts::{Kit, TouchHook},
    screens::sports_view::{self, Preview},
    shell::menu_view,
    shell::ports::{LiveNoticePort, LiveTaskPort},
    stores::fakes::menu::{FakeMenuPort, hooks as menu_hooks},
    stores::menu::{MenuHooks, MenuStore},
    stores::sports::{Choice, Hooks, Snapshot, SportsControl, SportsStore},
};

const HOUR: i64 = 3600;
const DAY: i64 = 24 * HOUR;
// Wednesday, December 9, 2026 at 23:00 UTC (18:00 EST).
const NOW: i64 = 1_796_857_200;

#[derive(Clone, Copy)]
pub(super) enum PanelFixture {
    One,
    Three,
    Messy,
    Final,
    Revealed,
    FinalThree,
}

pub(super) fn mount(kit: Kit, touch: TouchHook, state: super::State) -> impl IntoElement {
    use super::State;

    let league = LeagueKey("nba".to_owned());
    let window = interval(NOW - 90 * 60, NOW + 3 * DAY + 4 * HOUR);
    let today = interval(NOW - HOUR, NOW + 6 * HOUR);
    let owner = Owner::current();
    let sports = stored(None::<SportsStore>);
    let menu = MenuStore::new(
        0,
        FakeMenuPort::default(),
        LiveTaskPort,
        LiveNoticePort,
        MenuHooks {
            sports_rows: Rc::new(move |panel| sports.get()?.panel_rows(panel)),
            sports_closed: Rc::new(move || {
                if let Some(store) = sports.get() {
                    store.panel_closed();
                }
            }),
            sports_choose: Rc::new(move |panel, item| {
                sports
                    .get()
                    .map_or(PanelOutcome::Close, |store| store.panel_choose(panel, item))
            }),
            ..menu_hooks()
        },
    );
    let hooks = Hooks {
        open_panel: Rc::new(move |panel| {
            menu.open_sports(panel, false);
        }),
        close_panel: Rc::new(move || {
            if menu.sports_panel().is_some() {
                menu.close_silent();
            }
        }),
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
    sports.replace(Some(store));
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
            participants: vec![team(&league, home), team(&league, away)],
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
            number: Some(100 + snapshot.options.len() as u32),
            listing: Some(format!("{} at {}", home.0, away.0)),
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
    if matches!(state, State::SportsBye) {
        // A saved team with no game this week, and its next game after it.
        let harbor = team(&league, ("Harbor City", "HC"));
        let key = EventKey("harbor-bayview".to_owned());
        let kickoff = interval(NOW + 5 * DAY, NOW + 5 * DAY + 3 * HOUR);
        snapshot.events.push(Event {
            key: key.clone(),
            league: league.clone(),
            participants: vec![harbor.clone(), team(&league, ("Bayview", "BV"))],
            interval: Some(kickoff),
            scores: None,
            status: EventStatus::Scheduled,
        });
        snapshot.options.push(Choice {
            option: WatchOption {
                event: key,
                channel: Identity {
                    source: 1,
                    incarnation: "fixture".to_owned(),
                    channel: "Arena 9".to_owned(),
                },
                airing: kickoff,
                revision: "fixture".to_owned(),
                name: "Arena 9".to_owned(),
                status: WatchStatus::Confirmed,
            },
            source: "Fixture".to_owned(),
            in_schedule: true,
            start_over: false,
            dismissible: true,
            number: Some(109),
            listing: Some("Harbor City at Bayview".to_owned()),
        });
        let mut teams: Vec<Team> = snapshot
            .events
            .iter()
            .flat_map(|event| event.participants.iter().cloned())
            .collect();
        teams.dedup_by(|a, b| a.key == b.key);
        snapshot.directory = [(league.clone(), teams)].into();
        snapshot.follows.teams = [harbor.key].into();
    }
    let panel_game = if let State::SportsPanel(panel) = state {
        snapshot = panel_snapshot(panel);
        snapshot
            .events
            .first()
            .map(|event| (event.league.clone(), event.key.clone()))
    } else {
        None
    };
    store.publish(Some(snapshot));
    store.show(true);
    if matches!(state, State::SportsScores) {
        store.control(SportsControl::Scores);
    }
    if let Some((league, event)) = panel_game {
        store.select_group(GroupKey::League(league));
        store.focus_event(None, &event);
        store.key(Action::ShowMenu);
        if matches!(state, State::SportsPanel(PanelFixture::Revealed)) {
            menu.perform(MenuItem::Sports(SportsItem::Score));
        }
    } else {
        store.select_group(GroupKey::League(league));
        store.focus_event(
            Some(&RowKey::Team(TeamKey("nba/northport".to_owned()))),
            &EventKey("northport-lake".to_owned()),
        );
        if matches!(state, State::SportsDetails) {
            store.key(Action::ShowMenu);
        }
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
        on_key(key, move |_| {
            if menu.is_menu_open() {
                menu.key_menu(action);
            } else {
                store.key(action);
            }
        });
    }
    effect(move || {
        menu.track_sports();
        untracked(|| menu.sync_rows());
    });
    let sports_layer = sports_view::layer(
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
    );
    view()
        .absolute()
        .inset_0()
        .child(sports_layer)
        .child(menu_view::layer(
            menu,
            kit,
            touch,
            || false,
            || false,
            || false,
            || 8.0,
        ))
}

fn panel_snapshot(panel: PanelFixture) -> Snapshot {
    let final_game = matches!(
        panel,
        PanelFixture::Final | PanelFixture::Revealed | PanelFixture::FinalThree
    );
    let key = EventKey("synthetic-panel-match".to_owned());
    let league = LeagueKey("premier-league".to_owned());
    let teams = if final_game {
        [("Abbotsleigh", "ABB"), ("Kestrel Park Rangers", "KPR")]
    } else {
        [("Thornwick United", "THU"), ("Calderby Rovers", "CAL")]
    };
    let airing = interval(NOW - HOUR, if final_game { NOW - 1 } else { NOW + HOUR });
    let mut snapshot = Snapshot {
        guide: GuideCoverage::Complete,
        events: vec![Event {
            key: key.clone(),
            league: league.clone(),
            participants: teams.into_iter().map(|name| team(&league, name)).collect(),
            interval: Some(airing),
            scores: final_game.then_some([1, 1]),
            status: if final_game {
                EventStatus::Final
            } else {
                EventStatus::Live
            },
        }],
        ..Snapshot::default()
    };
    let feeds: &[(&str, &str)] = match panel {
        PanelFixture::One => &[(
            "Crown Sports Main Event",
            "Premier League Soccer: Thornwick United v Calderby Rovers",
        )],
        PanelFixture::Three => &[
            (
                "Pinnacle Network",
                "Premier League Soccer: Thornwick United v Calderby Rovers",
            ),
            ("Crown Sports Main Event", "Live: Thornwick Utd v Calderby"),
            ("Harbor Sports", "Live football"),
        ],
        PanelFixture::Messy => &[
            (
                "Pinnacle Network International Football Main Event HD Multi-Audio",
                "LIVE PREMIER LEAGUE FOOTBALL: Thornwick United v Calderby Rovers (HD, Multi-Audio)",
            ),
            (
                "Harbor Sports International Football Premier Match Centre 4K",
                "Premier League: Thornwick United v Calderby Rovers (4K)",
            ),
            (
                "Crown Sports Main Event",
                "Premier League: Thornwick United v Calderby Rovers",
            ),
        ],
        PanelFixture::Final | PanelFixture::Revealed => &[],
        PanelFixture::FinalThree => &[
            ("Meridian Sport 1", "Premier League: Abbotsleigh v KPR"),
            (
                "Crown Sports Main Event",
                "Premier League Soccer: Abbotsleigh v Kestrel Park Rangers",
            ),
            ("Harbor Sports", "Abbotsleigh v KPR"),
        ],
    };
    for (index, &(name, listing)) in feeds.iter().enumerate() {
        snapshot.options.push(Choice {
            option: WatchOption {
                event: key.clone(),
                channel: Identity {
                    source: 1,
                    incarnation: "fixture".to_owned(),
                    channel: name.to_owned(),
                },
                airing,
                revision: "fixture".to_owned(),
                name: name.to_owned(),
                status: WatchStatus::Confirmed,
            },
            source: "Fixture".to_owned(),
            in_schedule: true,
            start_over: final_game,
            dismissible: true,
            number: Some(100 + index as u32),
            listing: Some(listing.to_owned()),
        });
    }
    snapshot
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

fn team(league: &LeagueKey, (name, initials): (&str, &str)) -> Team {
    Team {
        key: TeamKey(format!("{}/{}", league.0, name.to_lowercase())),
        name: name.to_owned(),
        initials: initials.to_owned(),
    }
}
