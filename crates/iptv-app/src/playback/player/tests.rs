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
