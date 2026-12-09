//! Baseline pins for `playback/player/watch_time.rs`.

use std::any::Any;
use std::cell::RefCell;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::rc::Rc;
use std::sync::Mutex;
use std::task::{Poll, Waker};
use std::time::{Duration, SystemTime};

use iptv_core::organization::Sort;
use iptv_core::playback::PlayerState;
use iptv_library::{OrganizationScope, SourceId};
use iptv_providers::model::{M3uSourceConfig, Source, SourceConfig};
use iptv_providers::secret::SecretUrl;
use iptv_runtime::data::{Job, Purpose, Update};
use iptv_runtime::model::DatabaseKey;
use nsh_core::prelude::*;

use super::{FixtureStores, HOST_WAIT};
use crate::Playback;
use crate::playback::player::watch_time;
use crate::root::{self, chrome::ChromeCommand, player::PlayerCommand};
use crate::wiring::runtime_owner::with_runtime;

const TEST_DB_KEY: [u8; 32] = [0x58; 32];

async fn import_two_channel_source(rt: &Rc<iptv_runtime::Runtime>) -> (SourceId, String) {
    let document = rt
        .keep_picked_file(
            "wt.m3u",
            concat!(
                "#EXTM3U\n",
                "#EXTINF:-1 group-title=\"News\",Alpha\nhttp://stream.example.test/alpha.ts\n",
                "#EXTINF:-1 group-title=\"News\",Beta\nhttp://stream.example.test/beta.ts\n",
            )
            .as_bytes(),
        )
        .await
        .expect("keep_picked_file");
    let done = Rc::new(RefCell::new(false));
    let waker: Rc<RefCell<Option<Waker>>> = Rc::new(RefCell::new(None));
    let d = Rc::clone(&done);
    let w = Rc::clone(&waker);
    let job = Job {
        source: Source {
            name: "WatchTime".to_owned(),
            config: SourceConfig::M3u(M3uSourceConfig {
                location: SecretUrl::new(&document),
                user_agent: None,
                referrer: None,
                origin: None,
            }),
        },
        epg_url: None,
        stored: None,
        purpose: Purpose::Add,
        edit: false,
    };
    let _cancel = iptv_runtime::data::start_import(rt, job, move |update| {
        if let Update::Done(result) = update {
            result.expect("synthetic M3U import");
            *d.borrow_mut() = true;
            if let Some(waker) = w.borrow_mut().take() {
                waker.wake();
            }
        }
    });
    std::future::poll_fn(|cx| {
        if *done.borrow() {
            Poll::Ready(())
        } else {
            *waker.borrow_mut() = Some(cx.waker().clone());
            Poll::Pending
        }
    })
    .await;

    let playlists = iptv_runtime::data::playlists(rt).expect("playlists");
    let source_id = playlists.first().expect("imported playlist").id;
    let beta_key = rt.schedule().channel_key(1).expect("Beta channel key");
    (source_id, beta_key)
}

async fn most_watched_names(rt: &Rc<iptv_runtime::Runtime>, source: SourceId) -> Vec<String> {
    let items = iptv_runtime::commands::organization_editor(
        rt,
        source,
        OrganizationScope::Channels,
        vec![],
        Some(Sort::MostWatched),
    )
    .await
    .expect("organization_editor");
    items.rows.into_iter().map(|row| row.name).collect()
}

fn arm_beta_live(fx: &FixtureStores, beta_key: &str) {
    let ui = fx.owner;
    let main = fx.player.main();
    main.key.set(Some(beta_key.to_owned()));
    main.token.set(42);
    main.health.update(|h| {
        h.start(true, 1_000);
        h.resolved(1_000);
        h.on_state(PlayerState::Ready, 1_000);
    });
    root::chrome::apply(
        ui,
        ChromeCommand::ApplyMode(crate::kit::mode::Action::EnterFullscreen),
    );
    root::player::command(ui, PlayerCommand::SetPlayback(Playback::Live));
    root::player::command(ui, PlayerCommand::SetPlaying(Some(1)));
}

#[derive(Clone, Copy)]
enum Scenario {
    ObserveAndFlush,
    IgnoredPaths,
}

fn run_watch_time_scenario(scenario: Scenario) -> Vec<String> {
    static LOCK: Mutex<()> = Mutex::new(());
    static SCENARIO: Mutex<Option<Scenario>> = Mutex::new(None);
    static RESULT: Mutex<Option<Vec<String>>> = Mutex::new(None);
    static PANIC: Mutex<Option<Box<dyn Any + Send>>> = Mutex::new(None);

    fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
        m.lock().unwrap_or_else(|e| e.into_inner())
    }

    #[component]
    fn WatchTimeHost() -> impl IntoElement {
        let host_owner = Owner::current();
        let stage = signal("init");
        crate::wiring::tasks::bind_owner(host_owner);
        drop(spawn(async move {
            let Some(scenario) = lock(&SCENARIO).take() else {
                return;
            };
            let dir = tempfile::tempdir().unwrap();
            let runtime = Rc::new(iptv_runtime::Runtime::new(iptv_runtime::Ports::new(
                dir.path().to_path_buf(),
                |_| Ok(DatabaseKey::from_bytes(TEST_DB_KEY)),
            )));
            runtime.bind_tasks(
                |task| {
                    drop(spawn(task));
                },
                |duration| Box::pin(timer(duration)),
            );
            runtime.start_services();
            let refreshed = runtime.parental_refresh().await;
            let (source_id, beta_key) = import_two_channel_source(&runtime).await;
            let initial_order = most_watched_names(&runtime, source_id).await;

            let outcome = catch_unwind(AssertUnwindSafe(|| {
                refreshed.expect("parental_refresh");
                assert_eq!(initial_order, vec!["Alpha", "Beta"]);
                with_runtime(Rc::clone(&runtime), || {
                    let fx = FixtureStores::new(Rc::clone(&runtime));
                    let ui = fx.owner;
                    ui.run(move || watch_time::bind(ui));
                    arm_beta_live(&fx, &beta_key);

                    match scenario {
                        Scenario::ObserveAndFlush => {
                            watch_time::observe(ui, 0, 1_000);
                            let rt_step = Rc::clone(&runtime);
                            drop(set_timeout(Duration::from_secs(2), move || {
                                with_runtime(Rc::clone(&rt_step), || {
                                    watch_time::observe(ui, 0, 3_000);
                                    watch_time::flush(ui);
                                });
                                drop(spawn(async move {
                                    let _ = rt_step.flush_favorites().await;
                                    let order = most_watched_names(&rt_step, source_id).await;
                                    *lock(&RESULT) = Some(order);
                                    with_runtime(Rc::clone(&rt_step), || {
                                        fx.dispose();
                                        watch_time::flush(ui);
                                    });
                                    drop(dir);
                                    stage.set("done");
                                }));
                            }));
                            stage.set("armed");
                        }
                        Scenario::IgnoredPaths => {
                            // 1. Surface 1 observe is ignored (flushed without reset).
                            watch_time::observe(ui, 1, 1_000);
                            let rt_step = Rc::clone(&runtime);
                            drop(set_timeout(Duration::from_secs(2), move || {
                                with_runtime(Rc::clone(&rt_step), || {
                                    watch_time::observe(ui, 1, 3_000);
                                    watch_time::flush(ui);
                                });
                                // Run outside the timer batch so watch_time::bind's effect runs
                                // synchronously while `with_runtime` is active.
                                drop(spawn(async move {
                                    with_runtime(Rc::clone(&rt_step), || {
                                        fx.player.main().token.set(43);
                                        watch_time::observe(ui, 0, 4_000);
                                    });
                                    let rt_step2 = Rc::clone(&rt_step);
                                    drop(set_timeout(Duration::from_secs(2), move || {
                                        with_runtime(Rc::clone(&rt_step2), || {
                                            watch_time::observe(ui, 0, 6_000);
                                            watch_time::reset(ui);
                                            watch_time::flush(ui);
                                        });
                                        drop(spawn(async move {
                                            with_runtime(Rc::clone(&rt_step2), || {
                                                fx.player.main().token.set(44);
                                                root::player::command(
                                                    ui,
                                                    PlayerCommand::SetPaused(true),
                                                );
                                                watch_time::observe(ui, 0, 7_000);
                                            });
                                            let rt_step3 = Rc::clone(&rt_step2);
                                            drop(set_timeout(Duration::from_secs(2), move || {
                                                with_runtime(Rc::clone(&rt_step3), || {
                                                    watch_time::observe(ui, 0, 9_000);
                                                    watch_time::flush(ui);
                                                });
                                                drop(spawn(async move {
                                                    let _ = rt_step3.flush_favorites().await;
                                                    let order =
                                                        most_watched_names(&rt_step3, source_id)
                                                            .await;
                                                    *lock(&RESULT) = Some(order);
                                                    with_runtime(Rc::clone(&rt_step3), || {
                                                        fx.dispose();
                                                        watch_time::reset(ui);
                                                    });
                                                    drop(dir);
                                                    stage.set("done");
                                                }));
                                            }));
                                            stage.set("step3");
                                        }));
                                    }));
                                    stage.set("step2");
                                }));
                            }));
                            stage.set("armed");
                        }
                    }
                });
            }));
            if let Err(payload) = outcome {
                *lock(&PANIC) = Some(payload);
                stage.set("done");
            }
        }));
        view().child(text(move || stage.get()))
    }

    let _guard = lock(&LOCK);
    *lock(&SCENARIO) = Some(scenario);
    *lock(&RESULT) = None;
    *lock(&PANIC) = None;

    let root = nsh_testing::windowed_root::<WatchTimeHost>();
    let mut config = nsh_engine::EngineConfig::new(root);
    config.environment.idiom = nsh_core::platform::Idiom::Desktop;
    config.environment.os = nsh_core::platform::Os::Linux;
    config.environment.window = nsh_core::geometry::Size::new(
        nsh_core::geometry::Points(1280.0),
        nsh_core::geometry::Points(720.0),
    );
    config.clock = nsh_core::time::Clock::manual(SystemTime::UNIX_EPOCH);
    let mut app = crate::test_support::headless::Headless::start_controlled(config).unwrap();
    super::seeded::wait_for_seeded(&mut app, "text:armed", HOST_WAIT);
    app.fast_forward(Duration::from_secs(2)).unwrap();
    if matches!(scenario, Scenario::IgnoredPaths) {
        app.wait_for_within("text:step2", HOST_WAIT).unwrap();
        app.fast_forward(Duration::from_secs(2)).unwrap();
        app.wait_for_within("text:step3", HOST_WAIT).unwrap();
        app.fast_forward(Duration::from_secs(2)).unwrap();
    }
    app.wait_for_within("text:done", HOST_WAIT).unwrap();
    if let Some(payload) = lock(&PANIC).take() {
        resume_unwind(payload);
    }
    lock(&RESULT).take().expect("watch_time result")
}

#[test]
fn watch_time_observe_and_flush_persists_to_runtime_and_reorders_most_watched() {
    assert_eq!(
        run_watch_time_scenario(Scenario::ObserveAndFlush),
        vec!["Beta", "Alpha"]
    );
}

#[test]
fn watch_time_surface_one_reset_and_pause_do_not_accumulate() {
    assert_eq!(
        run_watch_time_scenario(Scenario::IgnoredPaths),
        vec!["Alpha", "Beta"]
    );
}
