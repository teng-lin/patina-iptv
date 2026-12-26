//! Retained playback through the rendered shell and its native player contract.
use crate::AppHeadlessExt;
use crate::{headless::Headless, personalization::step};
use iptv_core::{
    on_demand::Progress,
    recording::{JobId, Request, Status},
};
use iptv_providers::{
    SecretUrl,
    model::{M3uSourceConfig, Source, SourceConfig},
};
use iptv_settings::{Settings, Value as Setting};
use nsh_core::{
    EventKind, EventPayload, MountItem, Point, Size, element::Root, platform::Idiom, prelude::*,
};
use nsh_engine::EngineConfig;
use serde_json::{Value, json};
use std::{path::Path, time::Duration};

#[derive(Clone, Debug, Default)]
struct Playback {
    source: Value,
    source_changes: usize,
    resumes: usize,
    seek: Value,
    paused: Value,
}

impl Playback {
    fn observe_source(&mut self, value: &Value) {
        // Count transitions before overwriting the value, even within one batch.
        self.source_changes += usize::from(self.source != *value);
        self.source = value.clone();
    }
}

/// Replay the same source reducer used by the player observer. The fixture
/// queues completion behind every prop for this action. A worker finishing
/// alone leaves the queue, and therefore the observation, incomplete.
#[test]
fn negative_observer_replays_source_changes() {
    enum Event {
        Source(Value),
        Finished,
    }
    const TRACES: &str = include_str!("../../../../contracts/stability/observer-traces.tsv");
    let negative = TRACES.lines().filter(|line| line.starts_with('N'));
    assert_eq!(negative.clone().count(), 18);
    for line in negative {
        let (prefix, expected) = line.split_once('\t').unwrap();
        let playing = json!({"token": 1});
        let mut state = Playback {
            source: playing.clone(),
            ..Playback::default()
        };
        let mut queue = Vec::new();
        let mut acknowledged = false;
        for event in prefix[1..].chars() {
            match event {
                'C' => queue.push(Event::Source(Value::Null)),
                'R' => queue.push(Event::Source(playing.clone())),
                'F' => queue.push(Event::Finished),
                'D' => {
                    for message in queue.drain(..) {
                        match message {
                            Event::Source(value) => state.observe_source(&value),
                            Event::Finished => acknowledged = true,
                        }
                    }
                }
                _ => panic!("unknown negative observer event {event}"),
            }
        }
        let visible = u8::from(state.source == playing);
        let changes = state.source_changes;
        let accepted = u8::from(acknowledged && changes == 0);
        assert_eq!(
            format!("{visible}\t{changes}\t{accepted}"),
            expected,
            "after {prefix}"
        );
    }
}

type Observed = crate::recorded::Recorded<Playback>;

fn saved_fixture(home: &crate::isolated::Home) -> (Headless, std::path::PathBuf, JobId, Observed) {
    saved_fixture_with_protection(home, false)
}
fn saved_fixture_with_protection(
    home: &crate::isolated::Home,
    protected: bool,
) -> (Headless, std::path::PathBuf, JobId, Observed) {
    saved_fixture_with_settings(home, protected, |_| {})
}
fn saved_fixture_with_settings(
    home: &crate::isolated::Home,
    protected: bool,
    adjust: impl FnOnce(&mut Settings),
) -> (Headless, std::path::PathBuf, JobId, Observed) {
    let root = home.data_dir();
    std::fs::create_dir_all(&root).unwrap();
    let mut settings = Settings::new();
    settings
        .set("general.resume_last_channel", Setting::Bool(false))
        .unwrap();
    settings
        .set("guide.autoplay", Setting::Bool(false))
        .unwrap();
    settings
        .set("parental.live_enabled", Setting::Bool(protected))
        .unwrap();
    adjust(&mut settings);
    std::fs::write(root.join("settings.json"), settings.to_json_string()).unwrap();
    let database = root.join("iptv.sqlite");
    let mut store = crate::isolated::open_database(&database).unwrap();
    let source = store
        .add_source(&Source {
            name: "Generated playback source".into(),
            config: SourceConfig::M3u(M3uSourceConfig {
                location: SecretUrl::new("https://example.test/generated.m3u"),
                user_agent: None,
                referrer: None,
                origin: None,
            }),
        })
        .unwrap();
    let parsed = iptv_providers::m3u::parse_m3u(
        "#EXTM3U\n#EXTINF:-1 group-title=\"Generated group\",Generated channel\nhttps://example.test/generated.ts\n",
    );
    store
        .replace_catalog(source, &parsed.groups, &parsed.channels.items, &[], &[])
        .unwrap();
    store
        .set_source_policy(
            source,
            iptv_store_sqlite::SourcePolicy {
                refresh_on_start: false,
                ..Default::default()
            },
        )
        .unwrap();
    if protected {
        store
            .set_parental_credential(&crate::parental::pin_2468())
            .unwrap();
        store
            .set_parental_blocked(
                &iptv_core::parental::Target::live(source.0, parsed.channels.items[0].id.as_str()),
                true,
            )
            .unwrap();
    }
    let id = store
        .schedule_recording(
            JobId(97),
            &Request {
                source: source.0,
                channel: parsed.channels.items[0].id.as_str().into(),
                channel_name: "Generated channel".into(),
                title: "Generated saved program".into(),
                start: 1800000000,
                end: 1800000120,
            },
            1790000000,
        )
        .unwrap();
    store
        .transition_recording(
            id,
            Status::Scheduled,
            Status::Completed,
            18800,
            "Recording completed",
        )
        .unwrap();
    store
        .save_recording_progress(
            id,
            Progress::observed(30_000, Some(120_000), false),
            1790000000,
        )
        .unwrap();
    drop(store);
    let media = iptv_runtime::recordings::media_directory(&root);
    std::fs::create_dir_all(&media).unwrap();
    std::fs::write(media.join("97.ts"), vec![0x47; 18800]).unwrap();
    let mut config = EngineConfig {
        viewport: Size::new(px(1920.), px(1080.)),
        ..EngineConfig::new(Root::of::<iptv_app::App>())
    };
    config.environment.idiom = Idiom::Tv;
    let mut app = Headless::start_controlled(config).unwrap();
    let props = Observed::default();
    let observed = props.clone();
    let mut player = None;
    app.observe(move |_, batch| {
        observed.record(|state| {
            for item in &batch.items {
                match item {
                    MountItem::Component { id, name } if name.as_ref() == "tv.player" => {
                        player = Some(*id);
                    }
                    MountItem::ComponentProps { id, props } if Some(*id) == player => {
                        for (name, value) in props {
                            let value = value.as_ref().unwrap_or(&Value::Null);
                            match name.as_ref() {
                                "source" => state.observe_source(value),
                                "seek" => state.seek = value.clone(),
                                "paused" => {
                                    state.resumes +=
                                        usize::from(state.paused == true && *value != true);
                                    state.paused = value.clone();
                                }
                                _ => {}
                            }
                        }
                    }
                    _ => {}
                }
            }
        });
    });
    step(app.wait_for_within("text:Generated group", Duration::from_secs(20)));
    step(app.open_guide_groups());
    step(app.press("label:Recordings"));
    step(app.wait_for("id:recording-job"));
    (app, database, id, props)
}

fn wait_for_source(app: &mut Headless, props: &Observed) -> Value {
    props
        .wait(
            app,
            "recording source published",
            Duration::from_secs(5),
            |state| !state.source.is_null(),
        )
        .source
}

#[track_caller]
fn wait_for_seek(app: &mut Headless, props: &Observed, ms: u64) -> Value {
    props
        .wait(
            app,
            &format!("recording seeks to {ms} ms"),
            Duration::from_secs(5),
            |state| state.seek["ms"] == ms,
        )
        .seek
}

#[test]
fn saved_recording_resumes_seeks_paused_and_starts_again_without_changing_surfaces() {
    let Some(home) = isolated!() else { return };
    let (mut app, database, id, props) = saved_fixture(&home);
    step(app.long_press("id:recording-job"));
    step(app.wait_for("text:Resume recording"));
    step(app.wait_for("text:Play from beginning"));
    step(app.wait_for("text:Delete recording"));
    step(app.press("text:Resume recording"));
    step(app.wait_for_gone("id:recordings-screen", Duration::from_secs(10)));
    let source = wait_for_source(&mut app, &props);
    assert_eq!(source["live"], false);
    let token = source["token"].as_u64().unwrap();
    let player = app
        .screen()
        .layout_nodes()
        .into_iter()
        .find(|n| n.test_id.as_deref() == Some("video-player"))
        .unwrap()
        .id;
    let send = |app: &mut Headless, name: &str, data: Value| {
        app.engine().control().dispatch_event(
            player,
            EventKind::NativeEvent,
            EventPayload::Native {
                name: name.into(),
                data,
            },
        );
        app.settle();
    };
    send(&mut app, "state", json!({"state":"ready"}));
    send(
        &mut app,
        "timeline",
        json!({"token":token,"seekId":0,"ms":0,"durationMs":120000,"seekable":true}),
    );
    wait_for_seek(&mut app, &props, 30_000);
    send(
        &mut app,
        "timeline",
        json!({"token":token,"seekId":1,"ms":30000,"durationMs":120000,"seekable":true}),
    );
    let before = iptv_app::player_opens(0);
    step(app.press_key("space"));
    let paused = props.wait(
        &mut app,
        "the recording pauses",
        Duration::from_secs(5),
        |state| state.paused == true,
    );
    step(app.press_key("left"));
    let seek = wait_for_seek(&mut app, &props, 0);
    step(app.wait_for("id:player-time-line"));
    step(app.wait_for("text:0:00"));
    step(app.wait_for("text:2:00"));
    assert_eq!(
        iptv_app::player_opens(0),
        before,
        "native seek keeps the open stream"
    );
    props.never("seek resumed playback", |state| {
        state.resumes != paused.resumes || state.paused != true
    });
    send(
        &mut app,
        "timeline",
        json!({"token":token,"seekId":seek["id"],"ms":0,"durationMs":120000,"seekable":true}),
    );
    send(
        &mut app,
        "timeline",
        json!({"token":token-1,"seekId":99,"ms":99000,"durationMs":120000,"seekable":true}),
    );
    send(&mut app, "state", json!({"state":"ended"}));
    step(app.wait_for("text:Playback finished"));
    step(app.press("text:Play again"));
    // The open counts before its batch comes: wait for the new source too.
    let reopened = props.wait(
        &mut app,
        "recording reopened",
        Duration::from_secs(10),
        |state| {
            iptv_app::player_opens(0) == before + 1
                && state.source["token"]
                    .as_u64()
                    .is_some_and(|next| next != token)
                && state.paused == false
        },
    );
    let next_token = reopened.source["token"].as_u64().unwrap();
    assert_ne!(next_token, token);
    assert_eq!(reopened.paused, false, "Play again resumes playback");
    send(&mut app, "state", json!({"state":"ready"}));
    send(
        &mut app,
        "timeline",
        json!({"token":next_token,"seekId":0,"ms":0,"durationMs":120000,"seekable":true}),
    );
    // Touch users get the same recording timeline and can seek without reopening.
    step(app.press_key("space"));
    let paused = props.wait(
        &mut app,
        "the recording pauses",
        Duration::from_secs(5),
        |state| state.paused == true,
    );
    step(app.set_environment("a tablet", |e| {
        e.idiom = Idiom::Pad;
        e.window = Size::new(px(1920.), px(1080.));
    }));
    step(app.press("label:Video"));
    step(app.wait_for("id:play-bar-time-line >> text:2:00"));
    let touch_opens = iptv_app::player_opens(0);
    step(app.drag("id:play-bar-seek", Point::new(px(0.0), px(0.0))));
    let touch_seek = wait_for_seek(&mut app, &props, 60_000);
    props.never("seek resumed playback", |state| {
        state.resumes != paused.resumes || state.paused != true
    });
    assert_eq!(iptv_app::player_opens(0), touch_opens);
    send(
        &mut app,
        "timeline",
        json!({"token":next_token,"seekId":touch_seek["id"],"ms":60000,"durationMs":120000,"seekable":true}),
    );
    send(
        &mut app,
        "timeline",
        json!({"token":token,"seekId":99,"ms":99000,"durationMs":120000,"seekable":true}),
    );
    step(app.press_remote(nsh_tv::RemoteKey::Stop));
    step(
        app.wait_outside("recording source stopped", Duration::from_secs(10), || {
            !iptv_app::player_has_source(0)
        }),
    );
    step(app.wait_for_within("text:Generated group", Duration::from_secs(10)));
    assert_eq!(
        app.screen()
            .layout_nodes()
            .into_iter()
            .filter(|node| node.test_id.as_deref() == Some("video-player"))
            .map(|node| node.id)
            .collect::<Vec<_>>(),
        [player],
        "recording Stop preserves the native surface"
    );
    step(app.wait_outside(
        "final recording position persisted",
        Duration::from_secs(10),
        || {
            crate::isolated::open_database(&database)
                .ok()
                .and_then(|store| store.recording_progress(id).ok())
                .is_some_and(|saved| saved.position_ms == 60_000)
        },
    ));
    let saved = crate::isolated::open_database(&database)
        .unwrap()
        .recording_progress(id)
        .unwrap();
    assert_eq!(
        saved.position_ms, 60_000,
        "stale source events cannot replace the final position"
    );
    assert!(!saved.completed);
}

#[test]
fn a_long_recording_stopped_five_minutes_from_the_end_is_saved_unfinished() {
    let Some(home) = isolated!() else { return };
    let (mut app, database, id, props) = saved_fixture(&home);
    step(app.long_press("id:recording-job"));
    step(app.wait_for("text:Resume recording"));
    step(app.press("text:Resume recording"));
    step(app.wait_for_gone("id:recordings-screen", Duration::from_secs(10)));
    let source = wait_for_source(&mut app, &props);
    let token = source["token"].as_u64().unwrap();
    let player = app
        .screen()
        .layout_nodes()
        .into_iter()
        .find(|n| n.test_id.as_deref() == Some("video-player"))
        .unwrap()
        .id;
    let send = |app: &mut Headless, name: &str, data: Value| {
        app.engine().control().dispatch_event(
            player,
            EventKind::NativeEvent,
            EventPayload::Native {
                name: name.into(),
                data,
            },
        );
        app.settle();
    };
    send(&mut app, "state", json!({"state":"ready"}));
    send(
        &mut app,
        "timeline",
        json!({"token":token,"seekId":0,"ms":0,"durationMs":7200000,"seekable":true}),
    );
    wait_for_seek(&mut app, &props, 30_000);
    // 5 minutes left of 2 hours: past a film's 95% line, outside a
    // recording's last minute.
    send(
        &mut app,
        "timeline",
        json!({"token":token,"seekId":1,"ms":6900000,"durationMs":7200000,"seekable":true}),
    );
    step(app.press_remote(nsh_tv::RemoteKey::Stop));
    step(app.wait_outside(
        "final recording position persisted",
        Duration::from_secs(10),
        || {
            crate::isolated::open_database(&database)
                .ok()
                .and_then(|store| store.recording_progress(id).ok())
                .is_some_and(|saved| saved.position_ms == 6_900_000)
        },
    ));
    let saved = crate::isolated::open_database(&database)
        .unwrap()
        .recording_progress(id)
        .unwrap();
    assert!(
        !saved.completed,
        "a recording is finished only in its last minute"
    );
    assert_eq!(saved.resume_ms(), 6_900_000);
}

#[test]
fn tv_saved_playback_returns_through_guide_preview_without_reopening_the_player() {
    let Some(home) = isolated!() else { return };
    let (mut app, _, _, props) = saved_fixture(&home);
    step(app.press("id:recording-job"));
    step(app.wait_for_gone("id:recordings-screen", Duration::from_secs(10)));
    let source = wait_for_source(&mut app, &props);
    let opens = iptv_app::player_opens(0);
    let player = app
        .screen()
        .layout_nodes()
        .into_iter()
        .find(|n| n.test_id.as_deref() == Some("video-player"))
        .unwrap()
        .id;
    step(app.press_key("m"));
    step(app.wait_for("id:play-bar-layer"));
    for _ in 0..16 {
        if app
            .screen()
            .accessibility_state("id:play-bar-guide")
            .is_ok_and(|s| s.selected)
        {
            break;
        }
        step(app.press_key("left"));
    }
    assert!(
        app.screen()
            .accessibility_state("id:play-bar-guide")
            .unwrap()
            .selected
    );
    step(app.press_key("enter"));
    step(app.wait_for_gone("id:play-bar-layer", Duration::from_secs(2)));
    step(app.wait_for("id:guide-preview"));
    // A recording also owns the preview when no live channel is playing.
    // Search remains a route to preview focus on TV and desktop.
    for idiom in [Idiom::Desktop, Idiom::Tv] {
        step(app.set_environment("saved preview navigation", |env| {
            env.idiom = idiom;
            env.os = if idiom == Idiom::Desktop {
                nsh_core::platform::Os::Linux
            } else {
                nsh_core::platform::Os::Android
            };
        }));
        let (w, h) = if idiom == Idiom::Tv {
            (960.0, 540.0)
        } else {
            (1280.0, 720.0)
        };
        step(app.set_viewport(Size::new(px(w), px(h))));
        step(app.open_guide_groups());
        step(app.press_key("left"));
        step(app.press_key("up"));
        assert!(
            app.screen()
                .accessibility_state("id:guide-preview")
                .unwrap()
                .selected
        );
        step(app.press_key("down"));
        step(app.press_key("enter"));
        step(app.wait_for("id:search-screen"));
        step(app.back());
        step(app.wait_for_gone("id:search-screen", Duration::from_secs(2)));
        step(app.press_key("right"));
        step(app.press("id:guide-groups >> text:Favorites"));
        step(app.press_key("up"));
        assert!(
            !app.screen()
                .accessibility_state("id:guide-preview")
                .unwrap()
                .selected,
            "Up wraps even with a recording playing in the preview"
        );
        step(app.press("id:guide-groups >> text:All channels"));
        step(app.press_key("right"));
        assert_eq!(iptv_app::player_opens(0), opens);
        props.never("recording source changed", |state| {
            state.source_changes != 1 || state.source != source
        });
    }
    step(app.press_key("tab"));
    step(app.press_key("left"));
    step(app.press_key("up"));
    assert!(
        app.screen()
            .accessibility_state("id:guide-preview")
            .is_ok_and(|s| s.selected && !s.disabled)
    );
    step(app.press_key("enter"));
    step(app.wait_for_gone("id:player-banner", Duration::from_secs(2)));
    step(app.wait_for("id:player-panels >> text:Generated saved program"));
    step(app.wait_for("id:player-time-line"));
    assert_eq!(iptv_app::player_opens(0), opens);
    props.never("recording source changed", |state| {
        state.source_changes != 1 || state.source != source
    });
    assert!(
        app.screen()
            .layout_nodes()
            .into_iter()
            .any(|n| n.id == player && !n.hidden)
    );
}

/// Back from a recording goes to Recordings, the guide and out: never back
/// into the recording it left.
fn recording_walks_out(home: &crate::isolated::Home, layout: &str) {
    let (mut app, _, _, props) = saved_fixture_with_settings(home, false, |settings| {
        settings
            .set("guide.browse_mode", Setting::choice(layout))
            .unwrap();
    });
    step(app.set_environment("TV remote", |env| env.idiom = Idiom::Tv));
    step(app.press("id:recording-job"));
    step(app.wait_for_gone("id:recordings-screen", Duration::from_secs(10)));
    wait_for_source(&mut app, &props);
    crate::back_prediction::walks_out(&mut app, layout);
}

#[test]
fn back_from_a_recording_walks_out_in_the_preview_layout() {
    let Some(home) = isolated!() else { return };
    recording_walks_out(&home, "preview");
}

#[test]
fn back_from_a_recording_walks_out_in_the_overlay_layout() {
    let Some(home) = isolated!() else { return };
    recording_walks_out(&home, "overlay");
}

#[test]
fn back_returns_to_the_library_and_delete_handles_the_playing_file_after_consent() {
    let Some(home) = isolated!() else { return };
    let (mut app, database, id, props) = saved_fixture(&home);
    step(app.set_environment("a tablet", |e| {
        e.idiom = Idiom::Pad;
        e.window = Size::new(px(1920.), px(1080.));
    }));
    step(app.press("id:recording-job"));
    step(app.wait_for_gone("id:recordings-screen", Duration::from_secs(10)));
    let source = wait_for_source(&mut app, &props);
    let opens = iptv_app::player_opens(0);
    let player = app
        .screen()
        .layout_nodes()
        .into_iter()
        .find(|n| n.test_id.as_deref() == Some("video-player"))
        .unwrap()
        .id;
    step(app.press("id:video"));
    crate::tablet_journey::back_says(&app, "Recordings");
    step(app.press("id:play-bar-back"));
    step(app.wait_for("id:recordings-screen"));
    step(app.wait_for("id:recording-return-to-player"));
    props.never("recording source changed", |state| {
        state.source_changes != 1 || state.source != source
    });
    step(app.press("id:recording-return-to-player"));
    step(app.wait_for_gone("id:recordings-screen", Duration::from_secs(2)));
    assert_eq!(iptv_app::player_opens(0), opens);
    step(app.press("label:TV guide"));
    // The preview is mounted behind the full-screen player.
    step(app.wait_for_gone("label:TV guide", Duration::from_secs(2)));
    assert!(
        !app.screen()
            .matches("id:guide-preview >> text:Nothing playing")
            .unwrap()
    );
    step(app.press("id:guide-preview"));
    step(app.press("id:video"));
    assert_eq!(iptv_app::player_opens(0), opens);
    step(app.press("id:play-bar-back"));
    step(app.wait_for("id:recordings-screen"));
    // Deleting a different retained file never stops the current recording's playback.
    seed_other_recording(&database, id);
    // Pick up the externally inserted job on the library's next refresh.
    step(app.run_for(Duration::from_secs(1)));
    step(app.wait_for_within(
        "label:/^Delete recording · Generated other program/",
        Duration::from_secs(10),
    ));
    step(app.press("label:/^Delete recording · Generated other program/"));
    step(app.press("id:recording-delete-confirmation >> text:Delete recording"));
    step(app.wait_for_gone(
        "label:/^Delete recording · Generated other program/",
        Duration::from_secs(10),
    ));
    props.never("recording source changed", |state| {
        state.source_changes != 1 || state.source != source
    });
    assert_eq!(iptv_app::player_opens(0), opens);
    step(app.press("label:/^Delete recording · Generated saved program/"));
    step(app.wait_for("id:recording-delete-confirmation"));
    step(app.wait_for(
        "id:recording-delete-confirmation >> text:Deleting this recording will stop its playback.",
    ));
    step(app.press("id:recording-delete-confirmation >> text:Cancel"));
    step(app.wait_for_gone("id:recording-delete-confirmation", Duration::from_secs(2)));
    props.never("recording source changed", |state| {
        state.source_changes != 1 || state.source != source
    });
    assert!(
        crate::isolated::open_database(&database)
            .unwrap()
            .recording_job(id)
            .unwrap()
            .is_some()
    );
    step(app.press("label:/^Delete recording · Generated saved program/"));
    step(app.press("id:recording-delete-confirmation >> text:Delete recording"));
    step(app.wait_for_within("text:/No recordings here/", Duration::from_secs(10)));
    props.wait(
        &mut app,
        "deletion clears the player source",
        Duration::from_secs(10),
        |state| state.source.is_null(),
    );
    assert!(
        !iptv_runtime::recordings::media_directory(&home.data_dir())
            .join("97.ts")
            .exists()
    );
    assert!(
        crate::isolated::open_database(&database)
            .unwrap()
            .recording_job(id)
            .unwrap()
            .is_none()
    );
    assert!(
        app.screen()
            .layout_nodes()
            .iter()
            .any(|n| n.test_id.as_deref() == Some("video-player") && n.id == player)
    );
}

pub(super) fn seed_other_recording(database: &Path, id: JobId) {
    let mut store = crate::isolated::open_database(database).unwrap();
    let mut other = store.recording_job(id).unwrap().unwrap().request;
    other.title = "Generated other program".into();
    other.start += 200;
    other.end += 200;
    store
        .schedule_recording(JobId(98), &other, 1790000000)
        .unwrap();
    store
        .transition_recording(
            JobId(98),
            Status::Scheduled,
            Status::Completed,
            18800,
            "Recording completed",
        )
        .unwrap();
    std::fs::write(
        iptv_runtime::recordings::media_directory(database.parent().unwrap()).join("98.ts"),
        vec![0x47; 18800],
    )
    .unwrap();
    drop(store);
}

#[test]
fn tablet_recording_delete_preserves_new_playback() {
    let Some(home) = isolated!() else { return };
    let (mut app, database, id, props) = saved_fixture_with_protection(&home, true);
    step(app.set_environment("a tablet", |env| {
        env.idiom = Idiom::Pad;
        env.os = nsh_core::platform::Os::Ios;
    }));
    seed_other_recording(&database, id);
    // Trigger the library refresh after the second job's committed write.
    step(app.run_for(Duration::from_secs(1)));
    play_during_recording_delete(
        &mut app,
        &database,
        0,
        [
            (id, "Generated saved program"),
            (JobId(98), "Generated other program"),
        ],
        DeleteReplacement::ProtectedKeep,
    );
    props.wait(
        &mut app,
        "the authorized replacement is playing unpaused",
        Duration::from_secs(5),
        |state| !state.source.is_null() && state.paused == false && state.source_changes >= 2,
    );
}

#[test]
fn tablet_delete_releases_grant_when_replacement_is_canceled_afterward() {
    let Some(home) = isolated!() else { return };
    let (mut app, database, id, _) = saved_fixture_with_protection(&home, true);
    step(app.set_environment("a tablet", |env| {
        env.idiom = Idiom::Pad;
        env.os = nsh_core::platform::Os::Ios;
    }));
    seed_other_recording(&database, id);
    step(app.run_for(Duration::from_secs(1)));
    play_during_recording_delete(
        &mut app,
        &database,
        0,
        [
            (id, "Generated saved program"),
            (JobId(98), "Generated other program"),
        ],
        DeleteReplacement::CancelAfter,
    );
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum DeleteReplacement {
    Keep,
    ProtectedKeep,
    CancelBefore,
    CancelAfter,
}

fn unlock_recording(app: &mut Headless) {
    step(app.wait_for("id:parental-layer >> text:Continue"));
    for digit in ["2", "4", "6", "8"] {
        step(app.press_key(digit));
    }
    step(app.press("id:parental-layer >> text:Continue"));
}

pub(super) fn play_during_recording_delete(
    app: &mut Headless,
    database: &Path,
    surface: usize,
    [(a, a_title), (b, b_title)]: [(JobId, &str); 2],
    behavior: DeleteReplacement,
) {
    use iptv_runtime::boundary_delay::hold_next;

    let root = if surface == 0 {
        "id:app-ui".to_owned()
    } else {
        format!("id:auxiliary-player-{surface}")
    };
    let play = |title| format!("{root} >> label:/^[^·]+ · {title} ·/");
    let remove = |title| format!("{root} >> label:/^Delete recording · {title}/");
    let library = format!("{root} >> id:recordings-screen");
    let dialog = format!("{library} >> id:recording-delete-confirmation");
    let deadline = Duration::from_secs(10);
    step(app.wait_for_within(&play(b_title), deadline));
    let opens = iptv_app::player_opens(surface);
    step(app.press(&play(a_title)));
    if behavior != DeleteReplacement::Keep {
        unlock_recording(app);
    }
    step(app.wait_for_gone(&library, deadline));
    step(app.wait_outside("the first recording opens", deadline, || {
        iptv_app::player_has_source(surface) && iptv_app::player_opens(surface) > opens
    }));
    let playing_a = iptv_app::player_opens(surface);
    let return_to_library = |app: &mut Headless, title| {
        step(app.press(&format!("{root} >> label:Video")));
        step(app.press(&format!("{root} >> id:play-bar-back")));
        step(app.wait_for(&format!(
            "{library} >> id:recording-return-to-player >> text:{title}"
        )));
    };
    if behavior == DeleteReplacement::ProtectedKeep {
        step(app.press_key("space"));
    }
    return_to_library(app, a_title);
    step(app.press(&remove(a_title)));
    step(app.wait_for(&format!("{dialog} >> text:{a_title}")));
    let deletion = hold_next("recording_delete", "media_locked");
    step(app.press(&format!("{dialog} >> role:button[Delete recording]")));
    step(app.wait_outside(
        "the confirmed delete holds media admission",
        deadline,
        || deletion.is_entered(),
    ));

    let opening = hold_next("recording_playback", "ticket_issued");
    step(app.press(&play(b_title)));
    step(app.wait_outside(
        "the second recording has a newer playback ticket",
        deadline,
        || opening.is_entered(),
    ));
    assert!(iptv_app::player_has_source(surface));
    assert_eq!(iptv_app::player_opens(surface), playing_a);
    if behavior == DeleteReplacement::CancelBefore {
        step(app.press(&format!("{library} >> role:button[Close]")));
        step(app.wait_for_gone(&library, deadline));
    }
    deletion.release();
    let media = iptv_runtime::recordings::media_directory(database.parent().unwrap());
    step(app.wait_outside(
        "the first recording's row and media are deleted",
        deadline,
        || {
            crate::isolated::open_database(database)
                .unwrap()
                .recording_job(a)
                .unwrap()
                .is_none()
                && !media.join(format!("{}.ts", a.0)).exists()
        },
    ));
    if behavior == DeleteReplacement::CancelAfter {
        step(app.press(&format!("{library} >> role:button[Close]")));
        step(app.wait_for_gone(&library, deadline));
    }
    opening.release();
    if matches!(
        behavior,
        DeleteReplacement::CancelBefore | DeleteReplacement::CancelAfter
    ) {
        step(app.wait_outside(
            "the deleted recording leaves no player source",
            deadline,
            || !iptv_app::player_has_source(surface),
        ));
        step(app.wait_for(&format!("{root} >> id:guide-ui")));
        assert_eq!(iptv_app::player_opens(surface), playing_a);
        crate::desktop_workflows::open_window_rail_item(app, &root, "Recordings");
        step(app.press(&play(b_title)));
        unlock_recording(app);
    }
    let failed = format!("{root} >> text:/^Recording action failed/");
    step(app.wait_until(
        "the second recording's playback completes after deletion",
        deadline,
        |screen| {
            (iptv_app::player_has_source(surface) && iptv_app::player_opens(surface) > playing_a)
                || screen.matches(&failed).unwrap()
        },
    ));
    assert_eq!(
        iptv_app::player_opens(surface),
        playing_a + 1,
        "the second recording must open exactly once"
    );
    step(app.wait_for_gone(&library, deadline));
    return_to_library(app, b_title);
    let survivor = crate::isolated::open_database(database)
        .unwrap()
        .recording_job(b)
        .unwrap()
        .unwrap();
    assert_eq!(survivor.request.title, b_title);
    assert_eq!(
        std::fs::metadata(media.join(format!("{}.ts", b.0)))
            .unwrap()
            .len(),
        18800
    );
}

#[test]
fn a_saved_recording_grant_revoked_during_preparation_never_reaches_the_native_player() {
    let Some(home) = isolated!() else { return };
    let (mut app, _database, _id, props) = saved_fixture_with_protection(&home, true);
    let before = iptv_app::player_opens(0);
    let preparation = iptv_app::hold_source_preparation();
    step(app.press("id:recording-job"));
    step(app.wait_for("id:parental-layer >> text:Continue"));
    for digit in ["2", "4", "6", "8"] {
        step(app.press_key(digit));
    }
    step(app.press("id:parental-layer >> text:Continue"));
    // Gate entry is an external worker acknowledgement and need not produce a
    // UI batch after the PIN/library transition has finished rendering.
    step(crate::isolated::wait_outside(
        &mut app,
        "authorized saved source waiting for retirement",
        Duration::from_secs(20),
        || preparation.wait_entered(Duration::ZERO),
    ));
    // The playback task reaches preparation before the recording action's
    // follow-up jobs read has closed its busy library overlay. Back belongs
    // to that overlay until it acknowledges the move to full-screen playback.
    step(app.wait_for_gone("id:parental-continue", Duration::from_secs(10)));
    step(app.wait_for_gone("id:recordings-screen", Duration::from_secs(10)));
    assert_eq!(iptv_app::player_opens(0), before, "source is still held");
    step(app.back());
    step(app.wait_for("id:recording-return-to-player"));
    let surface = app
        .screen()
        .layout_nodes()
        .into_iter()
        .find(|node| node.test_id.as_deref() == Some("video-player"))
        .unwrap()
        .id;
    app.engine().control().dispatch_event(
        surface,
        EventKind::NativeEvent,
        EventPayload::Native {
            name: "test.parental.lock".into(),
            data: Value::Null,
        },
    );
    app.settle();
    preparation.release();
    // The selected playback is cleared by final admission. This follows the
    // actual unlock dialog, so the test revokes a real verified content grant.
    step(app.wait_for_gone("id:recording-return-to-player", Duration::from_secs(5)));
    assert_eq!(
        iptv_app::player_opens(0),
        before,
        "no native source may be submitted after revocation"
    );
    // A later clear must not erase evidence of a transient publication.
    props.never("revoked recording was published", |state| {
        state.source_changes != 0
    });
}

#[test]
fn foreground_before_ready_reauthorizes_retained_recording_without_transport_error() {
    let Some(home) = isolated!() else { return };
    let (mut app, _, _, props) = saved_fixture(&home);
    step(app.long_press("id:recording-job"));
    step(app.wait_for("text:Resume recording"));
    step(app.press("text:Resume recording"));
    step(app.wait_for_gone("id:recordings-screen", Duration::from_secs(10)));
    let source = wait_for_source(&mut app, &props);
    let token = source["token"].as_u64().unwrap();
    let player = app
        .screen()
        .layout_nodes()
        .into_iter()
        .find(|node| node.test_id.as_deref() == Some("video-player"))
        .unwrap()
        .id;
    let before = iptv_app::player_opens(0);
    app.engine().control().dispatch_event(
        player,
        EventKind::NativeEvent,
        EventPayload::Native {
            name: "reauthorize".into(),
            data: json!({"token":token,"allowed":true}),
        },
    );
    // The open counts before its batch comes: wait for the new token too.
    let renewed = props.wait(
        &mut app,
        "foreground publishes a newly authorized token",
        Duration::from_secs(10),
        |state| {
            iptv_app::player_opens(0) > before
                && state.source["token"]
                    .as_u64()
                    .is_some_and(|next| next != token)
        },
    );
    let next = renewed.source["token"].as_u64().unwrap();
    assert_ne!(next, token);
    assert!(
        !app.screen()
            .matches("text:On-demand playback unavailable")
            .unwrap()
    );
    let opens = iptv_app::player_opens(0);
    let rejected = iptv_app::watch_playback_continuation(
        0,
        iptv_app::PlaybackContinuation::ReauthorizationRejected { token },
    );
    app.engine().control().dispatch_event(
        player,
        EventKind::NativeEvent,
        EventPayload::Native {
            name: "reauthorize".into(),
            data: json!({"token":token,"allowed":true}),
        },
    );
    // Rejection returns before any preparation worker can be scheduled.
    step(app.wait_outside(
        "the native event handler rejected the old recording token",
        Duration::from_secs(5),
        || rejected.load(std::sync::atomic::Ordering::Acquire),
    ));
    assert_eq!(
        iptv_app::player_opens(0),
        opens,
        "stale token reopened playback"
    );
    props.never("old foreground event reopened a newer source", |state| {
        state.source_changes != renewed.source_changes
            || state.source["token"].as_u64() != Some(next)
    });
}
