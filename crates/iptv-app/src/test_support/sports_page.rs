//! Fixed synthetic schedule driving the actual Sports view without a library.

use base64::Engine as _;
use iptv_core::{
    live::Identity,
    sports::{
        Event, EventKey, EventStatus, Interval, LeagueKey, Team, TeamKey, WatchOption, WatchStatus,
    },
};
use iptv_nav::Action;
use iptv_presentation::sports::{Coverage, GroupKey, RowKey};
use iptv_runtime::sports::GuideCoverage;
use nsh_core::prelude::*;

use crate::{
    kit::facts::{Kit, TouchHook},
    screens::sports_view::{self, Preview},
    stores::sports::{Choice, Hooks, Snapshot, SportsStore},
};

const HOUR: i64 = 3600;
const DAY: i64 = 24 * HOUR;
// Wednesday, December 9, 2026 at 23:00 UTC (18:00 EST).
const NOW: i64 = 1_796_857_200;

pub(super) fn mount(kit: Kit, touch: TouchHook) -> impl IntoElement {
    let league = LeagueKey("nba".to_owned());
    let window = interval(NOW - 90 * 60, NOW + 3 * DAY + 4 * HOUR);
    let today = interval(NOW - HOUR, NOW + 6 * HOUR);
    let store = SportsStore::new(Hooks::default(), NOW, today, window);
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
            ("Milltown", "MT"),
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
        fixture_coverage: Coverage::FreshComplete(window),
        ..Snapshot::default()
    };
    for (id, home, away, start, status, channel) in fixture {
        let key = EventKey(id.to_owned());
        let airing = interval(start, start + 135 * 60);
        snapshot.events.push(Event {
            key: key.clone(),
            league: league.clone(),
            participants: vec![team(home), team(away)],
            interval: Some(airing),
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
        });
    }
    store.publish(Some(snapshot));
    store.show();
    store.select_group(GroupKey::League(league));
    store.focus_event(
        &RowKey::Team(TeamKey("nba/northport".to_owned())),
        &EventKey("northport-lake".to_owned()),
    );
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
