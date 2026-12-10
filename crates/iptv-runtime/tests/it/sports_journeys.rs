//! Guide-backed Sports publication, proof and persistence through the runtime entry points.
use crate::{common, support::block_on};
use iptv_core::organization::BlockKind;
use iptv_core::sports::{Interval, TeamKey, WatchStatus};
use iptv_epg::{Broadcast, ChannelKey, EpgRef, FeedId, MatchKind, ProgramData, StoreOptions};
use iptv_guide::EpgSchedule;
use iptv_import::{EpgImport, EpgSourceConfig, GuideSink, ListedChannel};
use iptv_providers::{
    ContentId, SecretUrl,
    model::{CatchUp, CatchUpKind},
};
use iptv_runtime::inspection::{ChannelRef, InspectionControl, InspectionError};
use iptv_runtime::sports::{FollowState, GuideCoverage, SportsFollow, SportsSnapshot};
use iptv_runtime::{Ports, Runtime, model::DatabaseKey};
use iptv_store_sqlite::{
    EpgFeedMeta, EpgOverride, EpgStage, EpgWindow, GuideSource, SourceId, Store,
};
use std::rc::Rc;
use std::sync::Arc;

const NOW: i64 = 1_794_009_600;
const HOUR: i64 = 3_600;
const FEED: FeedId = FeedId(1);
const KEY: [u8; 32] = [0x65; 32];
const ARENA: [&str; 2] = ["generated-1", "generated-2"];
const FIRST: &str = "NBA: Northport vs Lake City";
const NBA_BASKETBALL: &str = "NBA Basketball: Northport vs. Lake City";
const NFL_FOOTBALL: &str = "NFL Football: Ridgefield vs. High Plains";
const NEXT: &str = "NBA: Northport vs Summit";
const NON_SPORT: &str = "Generated Documentary";

type Listing<'a> = (&'a str, i64, Option<i64>, &'a str);

struct App {
    owner: Rc<Runtime>,
    store: Store,
    source: SourceId,
    catalog: common::Catalog,
    directory: tempfile::TempDir,
}

fn feed() -> GuideSource {
    GuideSource {
        feed: FEED,
        provider_index: None,
        url: SecretUrl::new("https://generated.invalid/guide.xml"),
        name: None,
        enabled: true,
        shift_minutes: 0,
    }
}

impl App {
    fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        let mut store = Store::open_encrypted(
            directory.path().join("iptv.sqlite"),
            &DatabaseKey::from_bytes(KEY),
        )
        .unwrap();
        store.set_clock(|| NOW);
        let source = store
            .add_source(&common::m3u_source("Generated Sports lineup"))
            .unwrap();
        let mut catalog = common::catalog(2, 1, "generated");
        for (i, channel) in catalog.channels.iter_mut().enumerate() {
            channel.id = ContentId::from_stored(ARENA[i]);
            channel.name = format!("Generated Arena {}", i + 1);
            channel.epg_id = Some(ARENA[i].into());
            channel.catch_up = Some(CatchUp {
                kind: CatchUpKind::Append,
                days: Some(3),
                source: Some("?start={utc}&duration={duration}".into()),
                correction_secs: 0,
            });
        }
        common::replace(&mut store, source, &catalog);
        store.set_guide_sources(source, &[feed()]).unwrap();
        let mut ports = Ports::new(directory.path().into(), |_| {
            Ok(DatabaseKey::from_bytes(KEY))
        });
        ports.sports_reminder_delivery = iptv_core::sports::reminders::Delivery::Foreground;
        let owner = Rc::new(Runtime::new(ports));
        owner.bind_tasks(drop, |_| Box::pin(std::future::pending()));
        owner.start_services();
        Self {
            owner,
            store,
            source,
            catalog,
            directory,
        }
    }

    fn publish(
        &mut self,
        listings: &[Listing<'_>],
        matched: impl IntoIterator<Item = MatchKind>,
        observed: i64,
    ) {
        self.publish_with_other_guide(listings, matched, observed, None);
    }

    fn publish_with_other_guide(
        &mut self,
        listings: &[Listing<'_>],
        matched: impl IntoIterator<Item = MatchKind>,
        observed: i64,
        other_stations: Option<&[&str]>,
    ) {
        let mut stage = EpgStage::create_in_store(&self.store, self.directory.path()).unwrap();
        stage
            .begin_feed(FEED, 1, StoreOptions::default(), observed)
            .unwrap();
        for &(channel, start, stop, title) in listings {
            stage
                .program(
                    channel,
                    &ProgramData {
                        start,
                        stop,
                        title,
                        broadcast: if [FIRST, NEXT, NBA_BASKETBALL, NFL_FOOTBALL].contains(&title) {
                            Broadcast::Live
                        } else {
                            Broadcast::Unknown
                        },
                        ..Default::default()
                    },
                )
                .unwrap();
        }
        stage.finish_feed().unwrap();
        let channels = self
            .catalog
            .channels
            .iter()
            .map(|channel| channel.id.as_str());
        let mut import = EpgImport {
            bindings: channels
                .clone()
                .zip(matched)
                .map(|(channel, kind)| {
                    (
                        ChannelKey::new(channel),
                        EpgRef {
                            source: FEED,
                            epg_id: channel.into(),
                            kind,
                        },
                    )
                })
                .collect(),
            listed: vec![(
                FEED,
                channels
                    .map(|name| ListedChannel {
                        id: name.into(),
                        name: Some(name.into()),
                    })
                    .collect(),
            )],
            ..Default::default()
        };
        let meta = EpgFeedMeta {
            config: EpgSourceConfig::new(FEED, feed().url),
            fetched_at: observed,
            etag: None,
            last_modified: None,
            bytes: 1024,
        };
        let mut metas = vec![meta];
        if let Some(stations) = other_stations {
            let other = GuideSource {
                feed: FeedId(2),
                url: SecretUrl::new("https://generated.invalid/other-guide.xml"),
                ..feed()
            };
            self.store
                .set_guide_sources(self.source, &[feed(), other.clone()])
                .unwrap();
            stage
                .begin_feed(other.feed, 0, StoreOptions::default(), observed)
                .unwrap();
            stage.finish_feed().unwrap();
            import.listed.push((
                other.feed,
                stations
                    .iter()
                    .map(|&id| ListedChannel {
                        id: id.into(),
                        name: None,
                    })
                    .collect(),
            ));
            metas.push(EpgFeedMeta {
                config: EpgSourceConfig::new(other.feed, other.url),
                ..metas[0].clone()
            });
        }
        self.store
            .replace_epg(self.source, &mut stage, &import, &metas, 0)
            .unwrap();
        let results: Vec<_> = metas.iter().map(|meta| (meta.config.id, None)).collect();
        self.store
            .record_epg_feed_results(self.source, &results)
            .unwrap();
        let epg = self
            .store
            .load_epg(self.source, &EpgWindow::from(NOW, 4))
            .unwrap();
        let stored = self.store.source(self.source).unwrap().unwrap();
        let schedule =
            EpgSchedule::from_catalog(&self.catalog.groups, &self.catalog.channels, epg, NOW)
                .with_source_authority(Some(Arc::new(Runtime::stored_source_authority(&stored))));
        iptv_runtime::stored::note_shown(&self.owner, Some(self.source));
        self.owner.set_test_schedule(Rc::new(schedule));
    }

    fn query(&self, now: i64) -> SportsSnapshot {
        block_on(self.owner.query_sports(
            Interval::new(NOW, NOW + 2 * HOUR).unwrap(),
            now,
            InspectionControl::default(),
        ))
        .unwrap()
    }
}
impl Drop for App {
    fn drop(&mut self) {
        assert!(self.owner.drain_services());
    }
}

#[test]
fn ordinary_programs_do_not_crowd_out_games_on_later_guide_channels() {
    const CHANNELS: usize = 64;
    const HALF_HOUR: i64 = HOUR / 2;
    const PROGRAMS: i64 = 8 * 24 * 2;

    let mut app = App::new();
    let mut catalog = common::catalog(CHANNELS, 1, "generated");
    let stations: Vec<_> = (0..CHANNELS)
        .map(|number| format!("generated-{number:03}"))
        .collect();
    for (station, channel) in stations.iter().zip(&mut catalog.channels) {
        channel.id = ContentId::from_stored(station);
        channel.name = format!("Station {station}");
        channel.epg_id = Some(station.clone());
    }
    common::replace(&mut app.store, app.source, &catalog);
    app.catalog = catalog;
    let last = stations.last().unwrap().as_str();
    let listings: Vec<_> = stations
        .iter()
        .flat_map(|station| {
            (0..PROGRAMS).map(move |slot| {
                let start = NOW + slot * HALF_HOUR;
                let title = if station == last && slot == 0 {
                    FIRST
                } else {
                    NON_SPORT
                };
                (station.as_str(), start, Some(start + HALF_HOUR), title)
            })
        })
        .collect();
    app.publish(&listings, [MatchKind::TvgId; CHANNELS], NOW);

    let snapshot = block_on(app.owner.query_sports(
        Interval::new(NOW + 1, NOW + PROGRAMS * HALF_HOUR).unwrap(),
        NOW + 1,
        InspectionControl::default(),
    ))
    .unwrap();
    assert_eq!(snapshot.coverage, GuideCoverage::Complete);
    assert_eq!(snapshot.events.len(), 1);
    assert_eq!(snapshot.options.len(), 1);
    assert_eq!(snapshot.options[0].option.channel.channel, last);
    assert_eq!(snapshot.options[0].option.airing.start(), NOW);
    assert_eq!(snapshot.options[0].option.status, WatchStatus::Confirmed);
}

#[test]
fn same_team_alternate_channels_keep_airing_proof_and_scoped_revocation() {
    let mut app = App::new();
    app.publish(
        &[
            (ARENA[0], NOW, Some(NOW + HOUR), FIRST),
            (ARENA[0], NOW + HOUR, Some(NOW + 2 * HOUR), NON_SPORT),
            (ARENA[1], NOW, Some(NOW + HOUR), NON_SPORT),
            (ARENA[1], NOW + HOUR, Some(NOW + 2 * HOUR), NEXT),
        ],
        [MatchKind::TvgId; 2],
        NOW,
    );
    let snapshot = app.query(NOW + 1);
    assert_eq!(snapshot.coverage, GuideCoverage::Complete);
    assert_eq!(snapshot.search("northport").len(), 2);
    let first = snapshot.search("lake")[0];
    let second = snapshot.search("summit")[0];
    let pick = |event: &iptv_core::sports::Event| {
        snapshot
            .options
            .iter()
            .find(|option| option.option.event == event.key)
            .unwrap()
    };
    let first_choice = pick(first);
    let next_choice = pick(second);
    assert_eq!(first_choice.option.status, WatchStatus::Confirmed);
    assert_eq!(next_choice.option.status, WatchStatus::Confirmed);
    assert_ne!(first_choice.option.channel, next_choice.option.channel);
    let first_admission = block_on(app.owner.revalidate_sports(
        first_choice.clone(),
        NOW + 1,
        InspectionControl::default(),
    ))
    .unwrap();
    let later = NOW + HOUR + 1;
    let next_admission = block_on(app.owner.revalidate_sports(
        next_choice.clone(),
        later,
        InspectionControl::default(),
    ))
    .unwrap();
    assert_eq!(app.owner.sports_live_row(&first_admission, NOW + 1), Ok(0));
    assert_eq!(
        app.owner.sports_live_row(&first_admission, later),
        Err(InspectionError::StaleEvidence)
    );
    assert_eq!(app.owner.sports_live_row(&next_admission, later), Ok(1));
    assert!(app.owner.sports_can_start_over(next_choice, later));
    assert_eq!(
        app.owner.sports_archive_row(&first_admission, later),
        Ok((0, 0))
    );
    let saved = app.owner.dismiss_sports_option(first_choice);
    assert_eq!(
        app.owner.sports_live_row(&first_admission, NOW + 1),
        Err(InspectionError::StaleEvidence)
    );
    block_on(saved).unwrap();
    assert_eq!(app.owner.sports_live_row(&next_admission, later), Ok(1));
    assert!(matches!(
        block_on(app.owner.revalidate_sports(
            first_choice.clone(),
            NOW + 1,
            InspectionControl::default()
        )),
        Err(InspectionError::PermissionDenied)
    ));
    assert_eq!(
        app.query(later)
            .options
            .iter()
            .find(|option| option.option.event == first.key)
            .unwrap()
            .option
            .status,
        WatchStatus::Restricted
    );
    iptv_runtime::stored::note_shown(&app.owner, Some(SourceId(app.source.0 + 999)));
    assert_eq!(
        app.owner.sports_live_row(&next_admission, later),
        Err(InspectionError::ChannelMissing)
    );
}

#[test]
fn renaming_a_timeshifted_station_preserves_its_display_name_and_abstention() {
    let mut app = App::new();
    app.catalog.channels[0].name = "Generated Arena +1".into();
    common::replace(&mut app.store, app.source, &app.catalog);
    app.publish(
        &[
            (ARENA[0], NOW, Some(NOW + 2 * HOUR), FIRST),
            (ARENA[1], NOW, Some(NOW + 2 * HOUR), NEXT),
        ],
        [MatchKind::TvgId; 2],
        NOW,
    );
    let shifted = |snapshot: &SportsSnapshot| {
        snapshot
            .options
            .iter()
            .find(|option| option.option.channel.channel == ARENA[0])
            .unwrap()
            .clone()
    };
    let before = shifted(&app.query(NOW + 1));
    assert_eq!(before.option.status, WatchStatus::Possible);

    let channel = ContentId::from_stored(ARENA[0]);
    app.store
        .rename_channel(app.source, &channel, Some("My Generated Arena"))
        .unwrap();
    let snapshot = app.query(NOW + 1);
    let after = shifted(&snapshot);
    assert_eq!(after.option.name, "My Generated Arena");
    assert_eq!(after.option.status, WatchStatus::Possible);
    assert_eq!(after.option.event, before.option.event);
    assert_eq!(after.option.revision, before.option.revision);
    assert!(snapshot.options.iter().any(|option| {
        option.option.channel.channel == ARENA[1] && option.option.status == WatchStatus::Confirmed
    }));
    assert!(matches!(
        block_on(
            app.owner
                .revalidate_sports(after, NOW + 1, InspectionControl::default())
        ),
        Err(InspectionError::StaleEvidence)
    ));
}

#[test]
fn an_unrelated_guide_namespace_does_not_need_bound_programs_to_rule_out_a_conflict() {
    let mut app = App::new();
    let listings = [
        (ARENA[0], NOW, Some(NOW + 2 * HOUR), FIRST),
        (ARENA[1], NOW, Some(NOW + 2 * HOUR), NON_SPORT),
    ];
    let match_kinds = [MatchKind::TvgId; 2];

    app.publish_with_other_guide(&listings, match_kinds, NOW, Some(&["generated-unrelated"]));
    assert_eq!(
        app.query(NOW + 1).options[0].option.status,
        WatchStatus::Confirmed
    );

    app.publish_with_other_guide(&listings, match_kinds, NOW, Some(&[ARENA[0]]));
    assert_eq!(
        app.query(NOW + 1).options[0].option.status,
        WatchStatus::Possible,
        "the same station ID in an enabled feed is an ambiguous binding"
    );

    app.publish(&listings, match_kinds, NOW);
    assert_eq!(
        app.query(NOW + 1).options[0].option.status,
        WatchStatus::Possible,
        "an enabled feed with no accepted namespace cannot rule out a collision"
    );
}

#[test]
fn inferred_and_trimmed_ends_and_conflicting_manual_bindings_abstain() {
    let mut app = App::new();
    let listings = [
        (ARENA[0], NOW, None, FIRST),
        (ARENA[0], NOW + HOUR, Some(NOW + 2 * HOUR), NON_SPORT),
        (ARENA[1], NOW, Some(NOW + HOUR + 120), NEXT),
        (ARENA[1], NOW + HOUR, Some(NOW + 2 * HOUR), NON_SPORT),
    ];
    app.publish(&listings, [MatchKind::TvgId; 2], NOW);
    let weak = app.query(NOW + 1);
    assert_eq!(weak.coverage, GuideCoverage::Unknown);
    assert_eq!(weak.options.len(), 2);
    assert!(
        weak.options
            .iter()
            .all(|option| option.option.status == WatchStatus::Possible)
    );
    assert!(matches!(
        block_on(app.owner.revalidate_sports(
            weak.options[0].clone(),
            NOW + 1,
            InspectionControl::default()
        )),
        Err(InspectionError::StaleEvidence)
    ));

    let id = ContentId::from_stored(ARENA[0]);
    app.store
        .set_epg_override(app.source, &id, Some(&EpgOverride::Disabled))
        .unwrap();
    let disabled = app.query(NOW + 1);
    assert_eq!(
        disabled.options.len(),
        1,
        "pending no-guide choice revokes the old binding"
    );
    app.store
        .set_epg_override(
            app.source,
            &id,
            Some(&EpgOverride::for_feed(FEED, ARENA[0])),
        )
        .unwrap();
    let fixed = [
        (ARENA[0], NOW, Some(NOW + HOUR), FIRST),
        (ARENA[0], NOW + HOUR, Some(NOW + 2 * HOUR), NON_SPORT),
        (ARENA[1], NOW, Some(NOW + 2 * HOUR), NON_SPORT),
    ];
    app.publish(&fixed, [MatchKind::Override, MatchKind::TvgId], NOW);
    assert_eq!(
        app.query(NOW + 1).options[0].option.status,
        WatchStatus::Confirmed
    );
    app.store
        .set_epg_override(
            app.source,
            &id,
            Some(&EpgOverride::for_feed(FEED, "generated-station-not-loaded")),
        )
        .unwrap();
    assert!(
        app.query(NOW + 1).options.is_empty(),
        "prior binding is superseded by explicit remap"
    );
}

#[test]
fn frozen_guide_does_not_renew_watch_and_follow_survives_backup() {
    let mut app = App::new();
    let listings = [
        (ARENA[0], NOW, Some(NOW + 2 * HOUR), FIRST),
        (ARENA[1], NOW, Some(NOW + 2 * HOUR), NON_SPORT),
    ];
    app.publish(&listings, [MatchKind::TvgId; 2], NOW);
    let team = TeamKey("nba:northport".into());
    let follows = block_on(
        app.owner
            .set_sports_follow(SportsFollow::Team(team.clone()), FollowState::Following),
    )
    .unwrap();
    assert!(follows.teams.contains(&team));
    let later = NOW + 48 * HOUR;
    app.store.set_clock(|| NOW + 48 * HOUR);
    app.publish(&listings, [MatchKind::TvgId; 2], later);
    let frozen = app.query(later);
    assert_eq!(frozen.coverage, GuideCoverage::Stale);
    assert_eq!(frozen.options[0].option.status, WatchStatus::Stale);
    assert!(frozen.follows.teams.contains(&team));

    let backup = app.directory.path().join("generated-backup.sqlite");
    app.store.snapshot_to(&backup).unwrap();
    let backup = Store::open(backup).unwrap();
    assert_eq!(
        backup.sports_follows().unwrap(),
        vec![iptv_runtime::inspection::SportsPreference::Team(team.0)]
    );
    let loaded = backup
        .load_epg(app.source, &EpgWindow::from(NOW, 4))
        .unwrap();
    assert_eq!(
        loaded
            .programs(&ChannelKey::new(ARENA[0]), NOW, NOW + 2 * HOUR)
            .count(),
        0
    );
}

#[test]
fn complete_eligible_empty_is_distinct_from_an_all_blocked_lineup() {
    let mut app = App::new();
    app.publish(
        &[
            (ARENA[0], NOW, Some(NOW + 2 * HOUR), NON_SPORT),
            (ARENA[1], NOW, Some(NOW + 2 * HOUR), NON_SPORT),
        ],
        [MatchKind::TvgId; 2],
        NOW,
    );
    let local = app.query(NOW + 1);
    assert_eq!(local.coverage, GuideCoverage::Complete);
    assert!(local.events.is_empty());
    for channel in ARENA {
        app.store
            .set_guide_block(app.source, BlockKind::Channel, channel, true)
            .unwrap();
    }
    let blocked = app.query(NOW + 1);
    assert_eq!(blocked.coverage, GuideCoverage::Unknown);
    assert!(blocked.events.is_empty());

    let result = app.owner.inspect_channel(
        ChannelRef {
            source: app.source,
            content: ContentId::from_stored(ARENA[0]),
        },
        InspectionControl::default(),
    );
    assert!(
        block_on(result).is_ok(),
        "Sports hard-block filtering is narrower than generic inspection"
    );
}

#[test]
fn foreground_reminder_uses_current_event_and_preference_and_duplicate_taps_never_tune() {
    use iptv_core::sports::reminders::Delivery;
    use iptv_runtime::{LocalTask, RuntimeEvent};
    use std::cell::RefCell;
    use std::collections::VecDeque;

    let mut app = App::new();
    app.publish(
        &[
            (ARENA[0], NOW, Some(NOW + HOUR), NON_SPORT),
            (ARENA[0], NOW + HOUR, Some(NOW + 2 * HOUR), FIRST),
            (ARENA[1], NOW, Some(NOW + 2 * HOUR), NON_SPORT),
        ],
        [MatchKind::TvgId; 2],
        NOW,
    );
    let now = NOW + HOUR - 60;
    let window = Interval::new(NOW, NOW + 2 * HOUR).unwrap();
    let snapshot = app.query(now);
    let event = snapshot.search("lake")[0];
    let task_queue: Rc<RefCell<VecDeque<LocalTask>>> = Default::default();
    let enqueue = task_queue.clone();
    app.owner.bind_tasks(
        move |task| enqueue.borrow_mut().push_back(task),
        |_| panic!("the generated alarm is already due"),
    );
    let deliveries: Rc<RefCell<Vec<_>>> = Default::default();
    let seen = deliveries.clone();
    app.owner.bind(move |event| {
        if let RuntimeEvent::SportsReminderDue(alarm) = event {
            seen.borrow_mut().push(alarm);
        }
    });
    assert_eq!(app.owner.sports_reminder_delivery(), Delivery::Foreground);
    let game = event.interval.unwrap();
    let original = block_on(
        app.owner
            .upsert_sports_reminder(event.key.clone(), 120, game, now),
    )
    .unwrap();
    let edited = block_on(
        app.owner
            .upsert_sports_reminder(event.key.clone(), 180, game, now),
    )
    .unwrap();
    assert_eq!(original.key, edited.key);
    assert_eq!(edited.revision, original.revision + 1);
    assert_eq!(
        block_on(app.owner.list_sports_reminders()).unwrap(),
        vec![edited.clone()]
    );
    let original_schedule = app.owner.schedule();

    app.owner.schedule_sports_reminders(&snapshot, now);
    let timer = task_queue.borrow_mut().pop_front().unwrap();
    block_on(timer);
    let alarm = deliveries.borrow()[0].clone();
    assert_eq!(alarm.revision, edited.revision);
    assert_eq!(alarm.event, event.key);
    assert_eq!(alarm.kickoff, NOW + HOUR);
    app.owner.quiesce_sports_reminders();
    app.owner.schedule_sports_reminders(&snapshot, now);
    let next_timer = task_queue.borrow_mut().pop_front().unwrap();
    block_on(next_timer);
    assert_eq!(deliveries.borrow().len(), 1);

    let from_tap = block_on(app.owner.resolve_sports_reminder_tap(
        alarm.clone(),
        window,
        now,
        InspectionControl::default(),
    ))
    .unwrap()
    .unwrap();
    assert_eq!(from_tap.key, event.key);
    assert!(Rc::ptr_eq(&original_schedule, &app.owner.schedule()));
    block_on(app.owner.cancel_sports_reminder(edited.key)).unwrap();
    assert!(
        block_on(app.owner.resolve_sports_reminder_tap(
            alarm,
            window,
            now,
            InspectionControl::default(),
        ))
        .unwrap()
        .is_none(),
        "a canceled preference must retire old taps"
    );
}

#[test]
fn partial_espn_games_keep_exact_local_watch_and_name_only_hints_separate() {
    verify_partial_espn_fixture(
        "nba",
        "basketball",
        NBA_BASKETBALL,
        "NBA 7: Northport vs Lake City",
        ["LC", "Northport"],
    );
    verify_partial_espn_fixture(
        "nfl",
        "football",
        NFL_FOOTBALL,
        "NFL 7: Ridgefield vs High Plains",
        ["HP", "Ridgefield"],
    );
}

#[test]
fn espn_broadcasters_suggest_eligible_lineup_feeds_without_watch_authority() {
    use iptv_core::sports::{
        BroadcastOffer, Event, EventKey, EventStatus, FixtureRef, LeagueKey, Team,
    };
    use iptv_runtime::sports::fixtures::{
        FixtureConsent, FixtureCoverage, FixtureRecord, FixtureWindow, SyntheticProvider,
    };

    let mut app = App::new();
    let stations = [
        (ARENA[0], "Generated First Run", None),
        ("affiliate-hd", "US | Generated North English HD", None),
        ("affiliate-sd", "US | Generated North English SD", None),
        (
            "affiliate-other-language",
            "US | Generated North Español HD",
            None,
        ),
        (
            "affiliate-other-region",
            "US | Generated South English HD",
            None,
        ),
        ("spanish", "Generated Mundo Español HD", None),
        ("other-audio", "Generated Mundo English HD", None),
        (
            "dual-es",
            "Generated Dual HD",
            Some("Generated Dual Español"),
        ),
        (
            "dual-en",
            "Generated Dual HD",
            Some("Generated Dual English"),
        ),
        (
            "empty-event-slot",
            "Generated Mundo Event 7",
            Some("Generated Mundo Español"),
        ),
        ("home", "Generated Cast Home HD", None),
        ("away", "Generated Cast Away HD", None),
        ("conflicting-game", "Generated Conflict HD", None),
        ("conflicting-copy", "Generated Conflict SD", None),
        ("verified-copy", "Generated First Run UHD", None),
        (
            "local-market",
            "Generated Channel 11",
            Some("US | Generated Local"),
        ),
        ("other-market", "CA | Generated Local", None),
        (
            "named-event-slot",
            "Sports | NBA 8: Northport vs Lake City",
            None,
        ),
        (
            "hidden",
            "Generated Hidden Feed",
            Some("Generated Mundo Español"),
        ),
        (
            "blocked",
            "Generated Blocked Feed",
            Some("Generated Mundo Español"),
        ),
    ];
    app.catalog = common::catalog(stations.len(), 1, "generated");
    for (channel, (id, name, epg_name)) in app.catalog.channels.iter_mut().zip(stations) {
        channel.id = ContentId::from_stored(id);
        channel.name = name.into();
        channel.epg_id = Some(id.into());
        channel.epg_name = epg_name.map(str::to_owned);
    }
    common::replace(&mut app.store, app.source, &app.catalog);
    app.store
        .set_hidden(app.source, &ContentId::from_stored("hidden"), true)
        .unwrap();
    app.store
        .set_guide_block(app.source, BlockKind::Channel, "blocked", true)
        .unwrap();

    let kickoff = NOW + 15 * 60;
    app.publish(
        &[
            (ARENA[0], kickoff, Some(NOW + 2 * HOUR), FIRST),
            ("affiliate-hd", NOW, Some(kickoff), NON_SPORT),
            ("named-event-slot", NOW, Some(kickoff), NON_SPORT),
            ("conflicting-game", kickoff, Some(NOW + 2 * HOUR), NEXT),
        ],
        std::iter::repeat_n(MatchKind::TvgId, stations.len()),
        NOW,
    );
    let league = LeagueKey("nba".into());
    let key = EventKey("generated-broadcast-game".into());
    let record = FixtureRecord {
        identity: FixtureRef {
            provider: "espn".into(),
            sport: "basketball".into(),
            league: league.0.clone(),
            event: key.0.clone(),
        },
        event: Event {
            key: key.clone(),
            league: league.clone(),
            participants: [("northport", "Northport"), ("lake-city", "Lake City")]
                .map(|(id, name)| Team {
                    key: TeamKey(format!("nba:{id}")),
                    name: name.into(),
                    initials: String::new(),
                })
                .into(),
            interval: Interval::new(kickoff, NOW + 2 * HOUR),
            status: EventStatus::Live,
            scores: None,
        },
        event_label: None,
        roles: Vec::new(),
        season: None,
        edition: None,
        broadcasts: [
            (
                "Generated Arena Network",
                Some("Generated North"),
                "en",
                "Home",
            ),
            ("Generated Mundo", None, "es", "National"),
            ("Generated Dual", None, "en", "National"),
            ("Generated Dual", None, "es", "National"),
            ("Generated Cast", None, "en", "Home"),
            ("Generated Conflict", None, "en", "National"),
            ("Generated First Run", None, "en", "National"),
            ("Generated Local", None, "en", "United States"),
        ]
        .map(|(network, affiliate, language, region)| BroadcastOffer {
            network: network.into(),
            affiliate: affiliate.map(str::to_owned),
            language: Some(language.into()),
            region: Some(region.into()),
        })
        .into(),
        logos: Vec::new(),
        directory_logos: Vec::new(),
    };
    app.owner
        .set_synthetic_sports_provider(Some(Arc::new(SyntheticProvider::new(
            vec![record],
            FixtureCoverage::Partial,
        ))));
    app.owner
        .set_sports_fixture_consent(FixtureConsent::OptedIn);
    app.owner.set_sports_fixtures_visible(true);
    let scope = FixtureWindow::new(league, Interval::new(NOW, NOW + 2 * HOUR).unwrap()).unwrap();
    let now = kickoff + 1;
    block_on(app.owner.refresh_sports_fixtures(scope, now)).unwrap();

    let snapshot = app.query(now);
    let event = snapshot.links.canonical(&key).unwrap();
    let choices: Vec<_> = snapshot
        .options
        .iter()
        .filter(|choice| &choice.option.event == event)
        .collect();
    assert_eq!(choices[0].option.status, WatchStatus::Confirmed);
    assert_eq!(choices[0].option.channel.channel, ARENA[0]);
    let suggested: std::collections::BTreeSet<_> = choices[1..]
        .iter()
        .map(|choice| choice.option.channel.channel.as_str())
        .collect();
    assert_eq!(
        suggested,
        std::collections::BTreeSet::from([
            "affiliate-hd",
            "dual-en",
            "dual-es",
            "home",
            "local-market",
            "named-event-slot",
            "spanish",
        ])
    );
    assert_eq!(suggested.len(), choices.len() - 1);
    for choice in &choices[1..] {
        assert_eq!(choice.option.status, WatchStatus::Possible);
        assert!(!choice.can_dismiss());
        assert!(matches!(
            block_on(app.owner.revalidate_sports(
                (*choice).clone(),
                now,
                InspectionControl::default()
            )),
            Err(InspectionError::StaleEvidence)
        ));
    }
    let persisted = Store::open_encrypted(
        app.directory.path().join("iptv.sqlite"),
        &DatabaseKey::from_bytes(KEY),
    )
    .unwrap();
    let approvals = persisted.sports_fixture_approvals().unwrap();
    assert_eq!(approvals.len(), 1);
    assert_eq!(approvals[0].airing.channel.content.as_str(), ARENA[0]);

    app.owner
        .set_sports_fixture_consent(FixtureConsent::Disabled);
    let without_fixtures = app.query(now);
    assert!(without_fixtures.options.iter().all(|choice| {
        choice.option.channel.channel != "affiliate-hd"
            && choice.option.channel.channel != "named-event-slot"
    }));
}

#[test]
fn duplicate_guide_listings_share_a_game_without_verifying_a_feed() {
    let mut app = App::new();
    let later_game = NOW + 3 * 24 * HOUR;
    app.publish(
        &[
            (ARENA[0], NOW, Some(NOW + HOUR), FIRST),
            (ARENA[1], NOW, None, FIRST),
            (ARENA[0], NOW + 90 * 60, Some(NOW + 2 * HOUR), FIRST),
            (ARENA[1], NOW + HOUR, Some(NOW + 2 * HOUR), NON_SPORT),
            (ARENA[0], later_game, Some(later_game + HOUR), FIRST),
        ],
        [MatchKind::TvgId; 2],
        NOW,
    );

    let now = NOW + 60;
    let snapshot = block_on(app.owner.query_sports(
        Interval::new(NOW, later_game + 2 * HOUR).unwrap(),
        now,
        InspectionControl::default(),
    ))
    .unwrap();
    assert_eq!(snapshot.events.len(), 3, "keep the separate later listings");
    assert_eq!(snapshot.search("Northport").len(), 3);
    assert_eq!(snapshot.events[2].interval.unwrap().start(), later_game);
    let game = &snapshot.events[0];
    let choices: Vec<_> = snapshot
        .options
        .iter()
        .filter(|choice| choice.option.event == game.key)
        .collect();
    assert_eq!(choices.len(), 2);
    assert_eq!(choices[0].option.status, WatchStatus::Confirmed);
    let possible = choices
        .iter()
        .find(|choice| choice.option.channel.channel == ARENA[1])
        .unwrap();
    assert_eq!(possible.option.status, WatchStatus::Possible);
    assert!(
        block_on(app.owner.revalidate_sports(
            (*possible).clone(),
            now,
            InspectionControl::default()
        ))
        .is_err()
    );
    let verified = choices
        .iter()
        .find(|choice| choice.option.channel.channel == ARENA[0])
        .unwrap();
    assert_eq!(verified.option.status, WatchStatus::Confirmed);
}

fn verify_partial_espn_fixture(
    league: &str,
    sport: &str,
    airing_title: &str,
    channel_label: &str,
    aliases: [&str; 2],
) {
    use iptv_core::sports::{Event, EventKey, EventStatus, FixtureRef, LeagueKey, Team};
    use iptv_runtime::sports::fixtures::{
        FixtureConsent, FixtureCoverage, FixtureRecord, FixtureWindow, SyntheticProvider,
    };

    let mut app = App::new();
    app.catalog.channels[1].name = channel_label.to_owned();
    common::replace(&mut app.store, app.source, &app.catalog);
    app.publish(
        &[(ARENA[0], NOW, Some(NOW + 2 * HOUR), airing_title)],
        [MatchKind::TvgId; 2],
        NOW,
    );
    let now = NOW + 360;
    let prior = app.query(now);
    let local_choice = prior
        .options
        .iter()
        .find(|choice| choice.option.status == WatchStatus::Confirmed)
        .unwrap();
    let local_key = local_choice.option.event.clone();
    let league = LeagueKey(league.into());
    let fixture = |id: &str, offset| FixtureRecord {
        identity: FixtureRef {
            provider: "espn".into(),
            sport: sport.into(),
            league: league.0.clone(),
            event: id.into(),
        },
        event: Event {
            key: EventKey(id.into()),
            league: league.clone(),
            participants: ["provider-away", "provider-home"]
                .into_iter()
                .zip(aliases)
                .map(|(key, name)| Team {
                    key: TeamKey(key.into()),
                    name: name.into(),
                    initials: name.into(),
                })
                .collect(),
            interval: Interval::new(NOW + offset, NOW + 2 * HOUR + offset),
            status: EventStatus::Live,
            scores: Some([7, 12]),
        },
        event_label: None,
        roles: Vec::new(),
        season: None,
        edition: None,
        broadcasts: Vec::new(),
        logos: Vec::new(),
        directory_logos: Vec::new(),
    };
    let first = fixture("generated-first", 120);
    let remote_key = first.event.key.clone();
    let scope =
        FixtureWindow::new(league.clone(), Interval::new(NOW, NOW + 2 * HOUR).unwrap()).unwrap();
    let publish_fixtures = |owner: &Runtime, records| {
        owner.set_synthetic_sports_provider(Some(Arc::new(SyntheticProvider::new(
            records,
            FixtureCoverage::Partial,
        ))));
        owner.set_sports_fixture_consent(FixtureConsent::OptedIn);
        owner.set_sports_fixtures_visible(true);
        block_on(owner.refresh_sports_fixtures(scope.clone(), now)).unwrap();
    };
    publish_fixtures(&app.owner, vec![first.clone()]);
    let joined = app.query(now);
    assert_eq!(joined.fixture_coverage, FixtureCoverage::Partial);
    assert_eq!(joined.events.len(), 1);
    assert_eq!(joined.links.canonical(&remote_key), Some(&local_key));
    assert!(joined.fixture_event_keys().contains(&local_key));
    let game = joined
        .events
        .iter()
        .find(|event| event.key == local_key)
        .unwrap();
    assert_eq!(game.scores, Some([12, 7]));
    let confirmed = joined
        .options
        .iter()
        .find(|choice| {
            choice.option.event == local_key && choice.option.status == WatchStatus::Confirmed
        })
        .unwrap();
    assert!(confirmed.can_dismiss());
    assert_eq!(confirmed.option.airing.start(), NOW);
    let approval = block_on(app.owner.revalidate_sports(
        confirmed.clone(),
        now,
        InspectionControl::default(),
    ))
    .unwrap();
    assert!(app.owner.sports_live_row(&approval, now).is_ok());
    let hint = joined
        .options
        .iter()
        .find(|choice| {
            choice.option.event == local_key && choice.option.channel.channel == ARENA[1]
        })
        .unwrap();
    assert_eq!(hint.option.status, WatchStatus::Possible);
    assert!(!hint.can_dismiss());
    assert!(!app.owner.sports_can_start_over(hint, now));
    assert!(matches!(
        block_on(
            app.owner
                .revalidate_sports(hint.clone(), now, InspectionControl::default())
        ),
        Err(InspectionError::StaleEvidence)
    ));
    let persisted = Store::open_encrypted(
        app.directory.path().join("iptv.sqlite"),
        &DatabaseKey::from_bytes(KEY),
    )
    .unwrap();
    let saved = persisted.sports_fixture_approvals().unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].review_revision, "auto-espn-v1");
    assert_eq!(saved[0].airing.event, local_key.0);

    app.publish(
        &[
            (ARENA[0], NOW, Some(NOW + 2 * HOUR), airing_title),
            (ARENA[1], NOW + 60, None, airing_title),
            (ARENA[1], NOW + HOUR, Some(NOW + 2 * HOUR), NON_SPORT),
        ],
        [MatchKind::TvgId; 2],
        NOW,
    );
    let with_possible = app.query(now);
    assert_eq!(with_possible.events.len(), 1);
    assert!(with_possible.options.iter().any(|choice| {
        choice.option.event == local_key
            && choice.option.channel.channel == ARENA[1]
            && choice.option.status == WatchStatus::Possible
            && choice.can_dismiss()
    }));

    app.publish(
        &[
            (ARENA[0], NOW, Some(NOW + 2 * HOUR), airing_title),
            (ARENA[1], NOW + 60, Some(NOW + 2 * HOUR + 60), airing_title),
        ],
        [MatchKind::TvgId; 2],
        NOW,
    );
    let corroborated = app.query(now);
    assert_eq!(corroborated.events.len(), 1);
    let displayed = &corroborated.events[0].key;
    assert_eq!(corroborated.links.canonical(&local_key), Some(displayed));
    assert_eq!(corroborated.links.canonical(&remote_key), Some(displayed));
    assert_eq!(corroborated.events[0].scores, Some([12, 7]));
    assert_eq!(corroborated.options.len(), 2);
    for choice in corroborated.options {
        assert_eq!(&choice.option.event, displayed);
        assert_eq!(choice.option.status, WatchStatus::Confirmed);
        assert!(
            block_on(
                app.owner
                    .revalidate_sports(choice, now, InspectionControl::default())
            )
            .is_ok()
        );
    }

    let second = fixture("generated-second", 180);
    let second_key = second.event.key.clone();
    publish_fixtures(&app.owner, vec![first, second]);
    let ambiguous = app.query(now);
    assert_eq!(ambiguous.links.canonical(&remote_key), Some(&remote_key));
    assert_eq!(ambiguous.links.canonical(&second_key), Some(&second_key));
    assert!(
        !ambiguous.options.iter().any(|choice| {
            choice.option.event == remote_key || choice.option.event == second_key
        })
    );
    assert!(ambiguous.options.iter().any(|choice| {
        choice.option.event == local_key && choice.option.status == WatchStatus::Confirmed
    }));
}

#[test]
fn reviewed_fixture_link_is_reversible_and_never_transfers_a_local_dismissal() {
    use iptv_core::sports::{Event, EventKey, EventStatus, FixtureRef, LeagueKey, Team};
    use iptv_runtime::sports::fixtures::{
        FixtureConsent, FixtureCoverage, FixtureLinkApproval, FixtureRecord, FixtureWindow, Role,
        SyntheticProvider,
    };
    use iptv_runtime::{LocalTask, RuntimeEvent};
    use std::cell::RefCell;
    use std::collections::VecDeque;

    let mut app = App::new();
    let kickoff = NOW + HOUR;
    app.publish(
        &[
            (ARENA[0], kickoff, Some(NOW + 2 * HOUR), FIRST),
            (ARENA[1], NOW, Some(NOW + 2 * HOUR), NON_SPORT),
        ],
        [MatchKind::TvgId; 2],
        NOW,
    );
    let now = kickoff - 60;
    let window = Interval::new(NOW, NOW + 2 * HOUR).unwrap();
    let local = app.query(now);
    let choice = local.options[0].clone();
    let local_key = choice.option.event.clone();
    let remote_key = EventKey("generated-remote-fixture".into());
    let remote_teams = [
        TeamKey("generated-remote-a".into()),
        TeamKey("generated-remote-b".into()),
    ];
    let identity = FixtureRef {
        provider: "generated-reviewed-schedule".into(),
        sport: "basketball".into(),
        league: "nba".into(),
        event: "generated-record".into(),
    };
    let fixture = FixtureRecord {
        identity: identity.clone(),
        event: Event {
            key: remote_key.clone(),
            league: LeagueKey("nba".into()),
            participants: [
                Team {
                    key: remote_teams[1].clone(),
                    name: "Generated Overseas Name".into(),
                    initials: "GO".into(),
                },
                Team {
                    key: remote_teams[0].clone(),
                    name: "Generated Regional Name".into(),
                    initials: "GR".into(),
                },
            ]
            .into(),
            interval: Interval::new(kickoff, NOW + 2 * HOUR),
            status: EventStatus::Live,
            scores: Some([3, 0]),
        },
        event_label: None,
        roles: vec![Role::Away, Role::Home],
        season: None,
        edition: None,
        broadcasts: Vec::new(),
        logos: Vec::new(),
        directory_logos: Vec::new(),
    };
    app.owner
        .set_synthetic_sports_provider(Some(Arc::new(SyntheticProvider::new(
            vec![fixture],
            FixtureCoverage::Complete,
        ))));
    app.owner
        .set_sports_fixture_consent(FixtureConsent::OptedIn);
    app.owner.set_sports_fixtures_visible(true);
    let scope = FixtureWindow::new(
        LeagueKey("nba".into()),
        Interval::new(NOW, NOW + 2 * HOUR).unwrap(),
    )
    .unwrap();
    let executor = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    executor
        .block_on(app.owner.refresh_sports_fixtures(scope.clone(), now))
        .unwrap();
    let separate = app.query(now);
    assert_eq!(
        separate.events.len(),
        2,
        "the names and time alone cannot join records"
    );
    assert_eq!(separate.links.canonical(&remote_key), Some(&remote_key));
    let game = separate
        .events
        .iter()
        .find(|event| event.key == remote_key)
        .unwrap()
        .interval
        .unwrap();
    let reminder = block_on(
        app.owner
            .upsert_sports_reminder(remote_key.clone(), 120, game, now),
    )
    .unwrap();
    let tasks: Rc<RefCell<VecDeque<LocalTask>>> = Default::default();
    let enqueue = tasks.clone();
    app.owner.bind_tasks(
        move |task| enqueue.borrow_mut().push_back(task),
        |_| panic!("the generated alarm is already due"),
    );
    let delivered: Rc<RefCell<Vec<_>>> = Default::default();
    let seen = delivered.clone();
    app.owner.bind(move |event| {
        if let RuntimeEvent::SportsReminderDue(alarm) = event {
            seen.borrow_mut().push(alarm);
        }
    });

    let reviewed = FixtureLinkApproval::new(
        identity,
        &choice,
        remote_teams,
        "generated-review-v1".into(),
    )
    .unwrap();
    block_on(app.owner.replace_synthetic_sports_links(vec![reviewed])).unwrap();
    let joined = app.query(now);
    assert_eq!(joined.events.len(), 1);
    assert_eq!(joined.links.canonical(&remote_key), Some(&local_key));
    assert_eq!(joined.links.original_records().count(), 2);
    assert_eq!(
        joined.events[0].scores,
        Some([0, 3]),
        "display scores follow the local participant order"
    );
    assert_eq!(joined.search("overseas")[0].key, local_key);
    assert_eq!(joined.search("lake city")[0].key, local_key);

    let mut older_publication = joined.clone();
    older_publication.events[0].interval = Interval::new(kickoff - 1, NOW + 2 * HOUR);
    app.owner.schedule_sports_reminders(&older_publication, now);
    let timer = tasks.borrow_mut().pop_front().unwrap();
    block_on(timer);
    assert!(
        delivered.borrow().is_empty(),
        "the redirect cannot authorize an obsolete kickoff"
    );

    app.owner.schedule_sports_reminders(&joined, now);
    let timer = tasks.borrow_mut().pop_front().unwrap();
    block_on(timer);
    let delivered = delivered.borrow();
    assert_eq!(
        delivered.len(),
        1,
        "a persisted original reminder survives a verified redirect"
    );
    let alarm = delivered[0].clone();
    assert_eq!(alarm.key, reminder.key);
    assert_eq!(alarm.event, remote_key);
    assert_eq!(alarm.kickoff, kickoff);
    let tap = |alarm| {
        block_on(app.owner.resolve_sports_reminder_tap(
            alarm,
            window,
            now,
            InspectionControl::default(),
        ))
        .unwrap()
        .map(|event| event.key)
    };
    assert_eq!(tap(alarm.clone()), Some(local_key.clone()));
    block_on(app.owner.dismiss_sports_option(&joined.options[0])).unwrap();
    let dismissed = app.query(now);
    assert_eq!(dismissed.links.canonical(&remote_key), Some(&local_key));
    assert_eq!(dismissed.options[0].option.status, WatchStatus::Restricted);

    let archive = app
        .directory
        .path()
        .join("generated-reviewed-fixture-backup.sqlite");
    app.store.snapshot_to(&archive).unwrap();
    let backup = Store::open(archive).unwrap();
    let reviews = backup.sports_fixture_approvals().unwrap();
    assert_eq!(reviews.len(), 1);
    assert_eq!(reviews[0].airing.event, local_key.0);
    assert!(backup.sports_dismissed(&reviews[0].airing).unwrap());

    app.owner
        .set_sports_fixture_consent(FixtureConsent::Disabled);
    let offline = app.query(now);
    assert_eq!(offline.events.len(), 1);
    assert_eq!(offline.links.canonical(&remote_key), None);
    assert_eq!(
        tap(alarm.clone()),
        None,
        "inactive provider data cannot retain tap authority"
    );
    assert_eq!(offline.options[0].option.status, WatchStatus::Restricted);
    app.owner
        .set_sports_fixture_consent(FixtureConsent::OptedIn);
    executor
        .block_on(app.owner.refresh_sports_fixtures(scope, now))
        .unwrap();
    assert_eq!(
        app.query(now).links.canonical(&remote_key),
        Some(&local_key)
    );

    block_on(app.owner.replace_synthetic_sports_links(Vec::new())).unwrap();
    let split = app.query(now);
    assert_eq!(split.events.len(), 2);
    assert_eq!(split.links.canonical(&remote_key), Some(&remote_key));
    assert_eq!(split.options.len(), 1);
    assert_eq!(split.options[0].option.event, local_key);
    assert_eq!(split.options[0].option.status, WatchStatus::Restricted);
    assert_eq!(split.search("overseas")[0].key, remote_key);
    assert_eq!(
        tap(alarm),
        Some(remote_key.clone()),
        "the original event is reachable when its link is revoked"
    );
    let saved = block_on(app.owner.list_sports_reminders()).unwrap();
    assert_eq!(saved, vec![reminder]);
}

#[test]
fn broadcast_end_changes_leave_event_geometry_unchanged_and_invalidate_the_exact_watch_option() {
    let mut app = App::new();
    let publish = |app: &mut App, end| {
        app.publish(
            &[
                (ARENA[0], NOW, Some(end), FIRST),
                (ARENA[1], NOW, Some(NOW + 2 * HOUR), NON_SPORT),
            ],
            [MatchKind::TvgId; 2],
            NOW,
        );
    };
    publish(&mut app, NOW + HOUR);
    let earlier = app.query(NOW + 1);
    publish(&mut app, NOW + 2 * HOUR);
    let longer = app.query(NOW + 1);
    assert_eq!(earlier.events[0].key, longer.events[0].key);
    assert_eq!(earlier.events[0].interval, longer.events[0].interval);
    assert_ne!(
        earlier.options[0].option.airing,
        longer.options[0].option.airing
    );
    assert!(matches!(
        block_on(app.owner.revalidate_sports(
            earlier.options[0].clone(),
            NOW + 1,
            InspectionControl::default()
        )),
        Err(InspectionError::StaleEvidence)
    ));
}
