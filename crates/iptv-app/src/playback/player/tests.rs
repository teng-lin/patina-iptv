use std::rc::Rc;

use iptv_core::guide::Schedule;
use iptv_core::playback::PlayerState;
use iptv_epg::{
    ChannelKey, EpgRef, FeedId, GuideStore, MatchKind, ParseOptions, SourceBuilder, StoreOptions,
    format_xmltv_time, parse_xmltv,
};
use iptv_presentation::playback_health::Phase;
use nsh_core::element::create_root;
use nsh_core::prelude::*;

use super::{Playback, Stream, ready_session, surface_context, surface_session, target};
use crate::kit::tune_ticket::TuneGroup;
use crate::playback::{player_windows, tune_entry};
use crate::root::{player, player_windows as windows, window_wiring};
use crate::stores::fakes::playback_controllers_tests::run_headless_async;
use crate::stores::player_windows::WindowCommand;
use crate::stores::tune::TuneStore;
use crate::stores::window::FixtureStores;

#[test]
fn a_reused_player_surface_accepts_only_the_new_windows_archive_events() {
    run_headless_async(|runtime| {
        Box::pin(async move {
            let (schedule, replay) = archive_guide();
            let key = schedule.channel_key(0).expect("generated channel");
            runtime.set_test_schedule(Rc::new(schedule));

            let (host, (store, host_player, workspace)) = create_root(|| {
                let (store, host_player) = player::build_player_store();
                let workspace = windows::build_player_windows_store();
                FixtureStores::default()
                    .with(store)
                    .with(workspace)
                    .provide();
                (store, host_player, workspace)
            });
            let open_window = || {
                windows::command(host, WindowCommand::OpenIdle(key.clone()));
                let session = windows::sessions_untracked(host).pop().unwrap();
                let (owner, ()) = create_root(|| {
                    let owner = Owner::current();
                    let (store, _) = player::build_secondary_player_store_with(
                        host,
                        session.surface,
                        window_wiring::player_listener(owner),
                    );
                    FixtureStores::default()
                        .with(store)
                        .with(TuneStore::new(session.surface))
                        .with(workspace)
                        .provide();
                });
                (owner, session)
            };
            let send = store.hooks().on_native_event.clone();

            let (first, retired) = open_window();
            let surface = retired.surface;
            assert_ne!(surface, 0);
            let stream = host_player.stream(surface);
            let native_state = |state: PlayerState, token| {
                let (name, mut data) = iptv_player_mpv::PlayerEvent::State(state).wire();
                data["token"] = serde_json::json!(token);
                NativeEvent {
                    name: name.into(),
                    data,
                }
            };
            tune_entry::tune_channel(first, 0, Playback::Live, TuneGroup::Current);
            let old_token = published(stream).await;
            send(surface, &native_state(PlayerState::Ready, old_token));
            assert!(ready_session(first, surface).is_some());
            let late_end = native_state(PlayerState::Ended, old_token);

            player_windows::close(host, retired.id);
            first.dispose();
            assert_eq!(windows::session_count(host), 0);

            let (second, fresh) = open_window();
            assert_ne!(fresh.id, retired.id);
            assert_eq!(fresh.surface, surface);
            assert_eq!(surface_context(host, surface).unwrap().0, second);
            tune_entry::tune_channel(second, 0, replay, TuneGroup::Current);
            assert_eq!(target(second, surface), Some((0, replay)));
            assert_eq!(
                stream
                    .health
                    .with_untracked(|health| health.phase().clone()),
                Phase::Resolving,
                "the admitted archive must reach source preparation"
            );
            let token = published(stream).await;
            assert_ne!(token, old_token);

            // The native view is owned by the host. Its delayed EOF carries
            // the old source token even though the slot now resolves to B.
            send(surface, &late_end);
            assert!(
                !stream.finished.get_untracked(),
                "retired EOF ended the new archive"
            );
            assert_eq!(ready_session(second, surface), None);
            send(surface, &native_state(PlayerState::Ready, token));
            let session = surface_session(second, surface).expect("replacement session");
            assert_eq!(ready_session(second, surface), Some(session));
            send(surface, &native_state(PlayerState::Ended, token));
            assert!(
                stream.finished.get_untracked(),
                "the current EOF must reach the new window"
            );
            assert_eq!(target(host, 0), None, "the host's stream must stay idle");

            player_windows::close(host, fresh.id);
            second.dispose();
            host.dispose();
        })
    });
}

/// Wait for the actual source publication, using the engine's reactive
/// acknowledgement. The harness bounds the wait with app time paused.
async fn published(stream: Stream) -> u64 {
    let (ready, reply) = futures_channel::oneshot::channel();
    let ready = stored(Some(ready));
    effect(move || {
        if stream.native_published()
            && let Some(ready) = ready.replace(None)
        {
            let _ = ready.send(stream.token.get_untracked());
        }
    });
    reply.await.expect("source publication")
}

fn archive_guide() -> (iptv_guide::EpgSchedule, Playback) {
    let now = crate::kit::clock::wall_unix().div_euclid(60) * 60;
    let start = now - 3_600;
    let end = now - 1_800;
    let playlist = iptv_providers::m3u::parse_m3u(concat!(
        "#EXTM3U\n",
        "#EXTINF:-1 tvg-id=\"generated\" catchup=\"shift\" catchup-days=\"3\",Generated channel\n",
        "https://stream.example.test/generated.ts\n",
    ));
    let xml = format!(
        "<tv><channel id=\"generated\"><display-name>Generated channel</display-name></channel>\
         <programme channel=\"generated\" start=\"{}\" stop=\"{}\"><title>Generated archive</title></programme></tv>",
        format_xmltv_time(start),
        format_xmltv_time(end)
    );
    let parsed = parse_xmltv(xml.as_bytes(), ParseOptions::default()).unwrap();
    let feed = FeedId(1);
    let mut builder = SourceBuilder::new(feed, 0, StoreOptions::default(), now);
    for channel in parsed.channels {
        builder.push_channel(channel);
    }
    for program in parsed.programs {
        builder.push_program(program);
    }
    let mut epg = GuideStore::new();
    epg.replace_source(builder.finish());
    epg.set_matches(
        [(
            ChannelKey::new(playlist.channels.items[0].id.as_str()),
            vec![EpgRef {
                source: feed,
                epg_id: "generated".into(),
                kind: MatchKind::TvgId,
            }],
        )]
        .into(),
    );
    let schedule =
        iptv_guide::EpgSchedule::from_catalog(&playlist.groups, &playlist.channels.items, epg, now);
    let window = schedule.archive_at(0, start).expect("generated airing");
    assert_eq!((window.start, window.end), (start, end));
    let playback = Playback::CatchUp {
        start: schedule.minute(start),
        offset: 0,
        window: Some(window),
    };
    (schedule, playback)
}

fn synthetic_guide(channels: &[(&str, &str)]) -> iptv_guide::EpgSchedule {
    let now = crate::kit::clock::wall_unix().div_euclid(60) * 60;
    let mut m3u = String::from("#EXTM3U\n");
    for (id, name) in channels {
        m3u.push_str(&format!(
            "#EXTINF:-1 tvg-id=\"{id}\",{name}\nhttps://stream.example.test/{id}.ts\n"
        ));
    }
    let playlist = iptv_providers::m3u::parse_m3u(&m3u);
    iptv_guide::EpgSchedule::from_catalog(
        &playlist.groups,
        &playlist.channels.items,
        GuideStore::new(),
        now,
    )
}

#[test]
fn reconcile_playing_channel_preserves_follow_and_row_dropped_contracts() {
    use std::cell::Cell;

    use iptv_presentation::multiview::Limits;

    use crate::ViewMode;
    use crate::kit::facts::SettingsFacts;
    use crate::kit::mode;
    use crate::root::chrome::{self, ChromeCommand};
    use crate::root::multiview;
    use crate::root::player::PlayerCommand;
    use crate::stores::multiview::MultiviewCommand;

    run_headless_async(|runtime| {
        Box::pin(async move {
            let initial = synthetic_guide(&[("alpha", "Alpha"), ("beta", "Beta")]);
            let reordered = synthetic_guide(&[("beta", "Beta"), ("alpha", "Alpha")]);
            let alpha_only = synthetic_guide(&[("alpha", "Alpha")]);
            let beta_key = initial.channel_key(1).expect("beta channel key");
            runtime.set_test_schedule(Rc::new(initial));

            let (owner, (host_player, multiview_store)) = create_root(|| {
                let ui = Owner::current();
                let (store, host_player) = player::build_player_store();
                let chrome_store = chrome::build_chrome_store(ui, SettingsFacts::new(signal(0)));
                let multiview_store = multiview::build_multiview_store(ui);
                FixtureStores::default()
                    .with(store)
                    .with(chrome_store)
                    .with(multiview_store)
                    .provide();
                (host_player, multiview_store)
            });

            // 1. row_dropped remaps by committed key and keeps the stable key.
            player::command(owner, PlayerCommand::SetPlaying(Some(1)));
            host_player.main().key.set(Some(beta_key.clone()));
            chrome::apply(
                owner,
                ChromeCommand::ApplyMode(mode::Action::EnterFullscreen),
            );
            super::row_dropped(owner, &reordered);
            assert_eq!(player::playing_untracked(owner), Some(0));
            assert_eq!(
                host_player.main().key.get_untracked(),
                Some(beta_key.clone())
            );
            assert_eq!(chrome::mode_untracked(owner), ViewMode::Fullscreen);

            // 2. follow_playing avoids redundant SetPlaying writes when the row already matches.
            runtime.set_test_schedule(Rc::new(reordered));
            let reads = Rc::new(Cell::new(0));
            let seen = Rc::clone(&reads);
            owner.run(move || {
                effect(move || {
                    player::playing(owner);
                    seen.set(seen.get() + 1);
                });
            });
            let before = reads.get();
            super::follow_playing(owner);
            assert_eq!(
                reads.get(),
                before,
                "unchanged row must not rewrite playing"
            );

            // 3. Negative control: follow_playing does nothing when stopped, even with a stale key.
            player::command(owner, PlayerCommand::SetPlaying(None));
            host_player.main().key.set(Some("missing-key".to_owned()));
            super::follow_playing(owner);
            assert_eq!(player::playing_untracked(owner), None);
            assert_eq!(
                host_player.main().key.get_untracked().as_deref(),
                Some("missing-key"),
                "stopped playback must not trigger gone()"
            );
            assert_eq!(chrome::mode_untracked(owner), ViewMode::Fullscreen);

            // 4. row_dropped with a missing channel during multiview clears playing without gone().
            multiview_store.command(MultiviewCommand::Open {
                channel: 0,
                limits: Limits { decoders: 4 },
                windows: Vec::new(),
            });
            player::command(owner, PlayerCommand::SetPlaying(Some(1)));
            host_player.main().key.set(Some(beta_key.clone()));
            super::row_dropped(owner, &alpha_only);
            assert_eq!(player::playing_untracked(owner), None);
            assert_eq!(
                host_player.main().key.get_untracked(),
                Some(beta_key.clone()),
                "multiview missing-row branch clears the row without forgetting the key"
            );
            assert!(multiview::session(owner));

            // 5. row_dropped with a missing channel outside multiview stops to guide and forgets key.
            multiview_store.command(MultiviewCommand::Clear { keep: 0 });
            player::command(owner, PlayerCommand::SetPlaying(Some(1)));
            host_player.main().key.set(Some(beta_key));
            super::row_dropped(owner, &alpha_only);
            assert_eq!(player::playing_untracked(owner), None);
            assert_eq!(host_player.main().key.get_untracked(), None);
            assert_eq!(chrome::mode_untracked(owner), ViewMode::Guide);

            owner.dispose();
        })
    });
}

#[test]
fn continue_surface_reopen_respects_opener_refusal_aborts_and_report_scope() {
    use crate::root::player::{PlayerListener, PlayerReport, build_player_store_with};
    use crate::stores::shared::SharedStore;
    use crate::stores::window::FixtureStores;
    use iptv_presentation::playback::Reopen;
    use std::cell::{Cell, RefCell};

    run_headless_async(|_runtime| {
        Box::pin(async move {
            let reports = Rc::new(RefCell::new(Vec::new()));
            let reopen_claims: Rc<Cell<bool>> = Rc::new(Cell::new(true));
            let seen_reopens: Rc<RefCell<Vec<(usize, u64, Reopen)>>> = Rc::default();

            let (owner, host_player) = create_root(|| {
                let reports_cb = Rc::clone(&reports);
                let claim = Rc::clone(&reopen_claims);
                let seen = Rc::clone(&seen_reopens);
                let listener = PlayerListener {
                    report: Rc::new(move |report| {
                        if let PlayerReport::SessionContinued {
                            surface,
                            previous,
                            next,
                            kind,
                        } = report
                        {
                            reports_cb
                                .borrow_mut()
                                .push((surface, previous, next, kind));
                        }
                    }),
                    reopen: Rc::new(move |surface, session, kind| {
                        seen.borrow_mut().push((surface, session, kind));
                        claim.get()
                    }),
                    ..PlayerListener::default()
                };
                let (store, host_player) = build_player_store_with(listener);
                let shared = SharedStore::new();
                FixtureStores::default().with(store).with(shared).provide();
                host_player
            });

            let stream = host_player.main();
            let mut initial = 0;
            stream.health.update(|h| initial = h.start(false, 100));

            // 1. Opener claims reopen: mint_session is skipped and no SessionContinued is emitted.
            let minted = Cell::new(false);
            let next =
                super::continue_surface_reopen(owner, 0, stream, Reopen::Reauthorize, || {
                    minted.set(true);
                    Some(999)
                });
            assert_eq!(next, None);
            assert!(!minted.get(), "opener refusal must bypass generic mint");
            assert!(reports.borrow().is_empty());
            assert_eq!(
                seen_reopens.borrow().as_slice(),
                &[(0, initial, Reopen::Reauthorize)]
            );

            // 2. Opener declines, mint_session aborts (None): no SessionContinued report.
            reopen_claims.set(false);
            let next = super::continue_surface_reopen(owner, 0, stream, Reopen::Retry, || None);
            assert_eq!(next, None);
            assert!(reports.borrow().is_empty());

            // 3. Non-zero surface Reauthorize suppresses SessionContinued (Reauthorize scope is surface 0).
            let aux = host_player.stream(1);
            let mut aux_initial = 0;
            aux.health.update(|h| aux_initial = h.start(false, 100));
            let next = super::continue_surface_reopen(owner, 1, aux, Reopen::Reauthorize, || {
                let mut s = 0;
                aux.health.update(|h| s = h.retry_now(200));
                Some(s)
            });
            let s1 = next.expect("minted auxiliary session");
            assert_ne!(s1, aux_initial);
            assert!(
                reports.borrow().is_empty(),
                "Reauthorize on non-zero surface must not emit SessionContinued"
            );

            // 4. Primary Retry emits SessionContinued with exact (surface, previous, next, kind).
            let next = super::continue_surface_reopen(owner, 0, stream, Reopen::Retry, || {
                let mut s = 0;
                stream.health.update(|h| s = h.retry_now(300));
                Some(s)
            });
            let s2 = next.expect("minted primary session");
            assert_eq!(
                reports.borrow().as_slice(),
                &[(0, initial, s2, Reopen::Retry)]
            );

            owner.dispose();
        })
    });
}
