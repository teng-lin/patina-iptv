//! Coordinates the main-window Sports destination with runtime and player services.

use std::{cell::RefCell, rc::Rc};

use iptv_core::capabilities::FormFactor;
use iptv_core::sports::{EventKey, Interval, LeagueKey, WatchOption, WatchStatus};
use iptv_import::CancelToken;
use iptv_presentation::search::SportsHit;
use iptv_runtime::inspection::InspectionControl;
use iptv_runtime::sports::fixtures::{FixtureCoverage, FixtureWindow};
use iptv_runtime::sports::{SportsOption, SportsSnapshot};
use nsh_core::prelude::*;

use crate::root::sports_tune::{
    SportsPlaybackAction, cancel as cancel_playback, playing_action, select,
};
use crate::stores::sports::{Choice, Hooks, PlaybackIntent, Snapshot, SportsStore};

const HOURS: i64 = 3600;
const DAYS: i64 = 24 * HOURS;

#[derive(Clone, Copy)]
struct SearchIndex(Signal<Option<Rc<SportsSnapshot>>>);

pub(crate) fn store(ui: Owner) -> Option<SportsStore> {
    ui.run(use_context::<SportsStore>)
}

pub(crate) fn offered(ui: Owner) -> bool {
    store(ui).is_some()
        && crate::root::player::surface(ui) == Some(0)
        && crate::root::shared::library_catalog_shown(ui)
        && landscape()
}

fn landscape() -> bool {
    let size = crate::kit::viewport::size();
    size.width.0 >= size.height.0
}

pub(crate) fn fixture_explore_offered(ui: Owner) -> bool {
    landscape()
        && store(ui).is_some()
        && crate::wiring::runtime_owner::runtime().sports_fixture_provider_supported()
}

pub(crate) fn exploring(ui: Owner) -> bool {
    store(ui).is_some_and(SportsStore::exploring)
}

pub(crate) fn explore(ui: Owner) {
    if fixture_explore_offered(ui)
        && let Some(store) = store(ui)
    {
        let runtime = crate::wiring::runtime_owner::runtime();
        store.configure_fixtures(
            runtime.sports_fixture_provider_supported(),
            runtime.sports_fixtures_enabled(),
        );
        restore_preview_mode(ui);
        store.explore();
    }
}

pub(crate) fn search_offered(ui: Owner) -> bool {
    offered(ui) || exploring(ui)
}

pub(crate) fn visible(ui: Owner) -> bool {
    store(ui).is_some_and(|store| store.is_open())
        && crate::root::chrome::mode(ui) == crate::ViewMode::Guide
}

pub(crate) fn restore_preview(ui: Owner) -> bool {
    if !store(ui).is_some_and(|store| store.is_open()) {
        return false;
    }
    restore_preview_mode(ui);
    true
}

pub(crate) fn open(ui: Owner) {
    if offered(ui)
        && let Some(store) = store(ui)
    {
        crate::guide::lists::forgo_preview(ui);
        let runtime = crate::wiring::runtime_owner::runtime();
        store.configure_fixtures(
            runtime.sports_fixture_provider_supported(),
            runtime.sports_fixtures_enabled(),
        );
        restore_preview_mode(ui);
        store.show();
    }
}

pub(crate) fn open_event(ui: Owner, event: &EventKey) -> bool {
    if !search_offered(ui) {
        return false;
    }
    if !exploring(ui) {
        open(ui);
    }
    store(ui).is_some_and(|store| store.open_event(event))
}

pub(crate) fn search_matches(ui: Owner, query: &str) -> Vec<SportsHit> {
    let Some(SearchIndex(index)) = ui.run(use_context::<SearchIndex>) else {
        return Vec::new();
    };
    index.with(|index| {
        let Some(index) = index else {
            return Vec::new();
        };
        index
            .search(query)
            .into_iter()
            .take(200)
            .map(|event| {
                let watch = index
                    .options
                    .iter()
                    .filter(|choice| choice.option.event == event.key)
                    .map(|choice| choice.option.status)
                    .max_by_key(|status| match status {
                        WatchStatus::Confirmed => 3,
                        WatchStatus::Possible => 2,
                        WatchStatus::Stale => 1,
                        WatchStatus::Restricted => 0,
                    });
                SportsHit {
                    event: event.clone(),
                    watch,
                }
            })
            .collect()
    })
}

fn restore_preview_mode(ui: Owner) {
    crate::root::chrome::apply(
        ui,
        crate::root::chrome::ChromeCommand::ApplyMode(crate::kit::mode::Action::Restore(
            crate::ViewMode::Guide,
        )),
    );
}

fn enabled() -> bool {
    let host = crate::wiring::device::host();
    (cfg!(feature = "sports-hub")
        || std::env::var_os("PATINA_SPORTS_HUB").is_some_and(|value| value == "1"))
        && !crate::host::is_tui_mode()
        && (crate::host::DESKTOP || crate::host::ANDROID && host.form_factor == FormFactor::Tv)
}

/// Installs owner-bound Sports state only on an opted-in main window.
pub(crate) fn install(ui: Owner, runtime: Rc<iptv_runtime::Runtime>) -> Option<SportsStore> {
    if !enabled() {
        return None;
    }
    #[cfg(feature = "test-support")]
    crate::test_support::sports_setup_fixture::install(&runtime);
    let watch_enabled = std::env::var_os("PATINA_SPORTS_WATCH").is_none_or(|value| value != "0");
    let index = signal(None::<Rc<SportsSnapshot>>);
    provide_context(SearchIndex(index));
    let owner = stored(None::<SportsStore>);
    let cancel = Rc::new(RefCell::new(None::<CancelToken>));
    let now = now_unix();
    let (today, window) = limits(now)?;
    let follows_runtime = Rc::clone(&runtime);
    let guide_runtime = Rc::clone(&runtime);
    let switch_runtime = Rc::clone(&runtime);
    let dismiss_runtime = Rc::clone(&runtime);
    let fixture_runtime = Rc::clone(&runtime);
    let hooks = Hooks {
        spawn: Rc::new(|task| crate::wiring::tasks::spawn_in_app(task)),
        play: Rc::new(move |option, action| {
            let rejected_key = option.event.clone();
            let origin = owner.with(|store| store.map(SportsStore::focus));
            let rejected = move || {
                if let Some(Some(store)) = owner.try_with(|value| *value) {
                    if let Some(origin) = origin {
                        store.restore_focus(origin);
                    }
                    store.show_details(rejected_key, true);
                    store.reload();
                }
            };
            let choice = find_choice(index, &option);
            if watch_enabled && let Some(choice) = choice {
                select(
                    ui,
                    choice,
                    match action {
                        PlaybackIntent::Live => SportsPlaybackAction::WatchLive,
                        PlaybackIntent::StartOver => SportsPlaybackAction::StartOver,
                    },
                    rejected,
                );
            } else {
                rejected();
            }
        }),
        switch: Rc::new(move |option| {
            let known = find_choice(index, &option).is_some();
            if known && option.confirms_live(&option.event, now_unix()) {
                iptv_runtime::data::switch_to(
                    &switch_runtime,
                    iptv_runtime::model::SourceId(option.channel.source),
                );
            }
        }),
        playing: Rc::new(move |option| {
            find_choice(index, option)
                .and_then(|choice| playing_action(ui, &choice))
                .map(|action| match action {
                    SportsPlaybackAction::WatchLive => PlaybackIntent::Live,
                    SportsPlaybackAction::StartOver => PlaybackIntent::StartOver,
                })
        }),
        cancel_play: Rc::new(move || cancel_playback(ui)),
        open_search: Rc::new(move || crate::root::search::open(ui)),
        return_search: Rc::new(move || {
            if crate::root::shared::library_catalog_shown_untracked(ui) {
                crate::root::search::return_from_sports(ui);
            } else {
                crate::root::search::close(ui);
            }
        }),
        dismiss: Rc::new(move |option| {
            let runtime = Rc::clone(&dismiss_runtime);
            let choice = find_choice(index, &option);
            Box::pin(async move {
                if let Some(choice) = choice {
                    runtime.dismiss_sports_option(&choice).await.is_ok()
                } else {
                    false
                }
            })
        }),
        refresh_guide: Rc::new(move || {
            if !iptv_runtime::data::update_guide_now(&guide_runtime, Box::new(|| {})) {
                crate::wiring::navigation::guide_sources(
                    ui,
                    crate::root::shared::library_shown_untracked(ui),
                );
            }
        }),
        fixture_consent: Rc::new(move |consent| {
            fixture_runtime.set_sports_fixture_consent(consent);
            if consent == iptv_runtime::sports::fixtures::FixtureConsent::Disabled {
                index.set(None);
                crate::root::search::refresh_sports(ui);
            }
        }),
        add_playlist: Rc::new(move || {
            if let Some(wizard) = ui
                .run(crate::stores::window::WindowSet::lookup)
                .main(|main| main.wizard)
            {
                wizard.send(iptv_presentation::wizard::WizardEvent::Tap(
                    iptv_presentation::wizard::Target::AddPlaylist,
                ));
            }
        }),
        follow: Rc::new(move |follow, state| {
            let runtime = Rc::clone(&follows_runtime);
            Box::pin(async move { runtime.set_sports_follow(follow, state).await.ok() })
        }),
    };
    let store = SportsStore::new(hooks, now, today, window);
    owner.with(|value| *value = Some(store));
    store.configure_fixtures(
        runtime.sports_fixture_provider_supported(),
        runtime.sports_fixtures_enabled(),
    );
    provide_context(store);

    // The token must outlive disposal of UI-owned signals and handles.
    cleanup({
        let cancel = Rc::clone(&cancel);
        let runtime = Rc::clone(&runtime);
        move || {
            runtime.set_sports_fixtures_visible(false);
            if let Some(token) = cancel.borrow_mut().take() {
                token.cancel();
            }
        }
    });
    let query_bucket = computed(move || {
        crate::root::guide::focus_now(ui);
        now_unix().div_euclid(300)
    });
    let foreground = computed(|| lifecycle() != nsh_core::platform::Lifecycle::Background);
    let fixture_visible = computed(move || visible(ui) && foreground.get());
    effect({
        let runtime = Rc::clone(&runtime);
        move || runtime.set_sports_fixtures_visible(fixture_visible.get())
    });
    let active = computed(move || {
        let browsing =
            visible(ui) || crate::root::search::is_open(ui) && !crate::root::search::picking(ui);
        browsing && foreground.get() && search_offered(ui)
    });
    effect(move || {
        let is_active = active.get();
        if let Some(token) = cancel.borrow_mut().take() {
            token.cancel();
        }
        if !is_active {
            return;
        }
        let _ = (
            query_bucket.get(),
            crate::root::shared::data_version(ui),
            store.refresh_id(),
            store.fixture_enabled(),
        );
        let now = now_unix();
        let Some((today, window)) = limits(now) else {
            return;
        };
        let token = CancelToken::new();
        *cancel.borrow_mut() = Some(token.clone());
        let follow_revision = store.follow_revision();
        untracked(|| {
            store.set_time(now, today, window);
            store.querying();
        });
        let runtime = Rc::clone(&runtime);
        let fetch_fixtures = fixture_visible.get() && store.fixture_enabled();
        crate::wiring::tasks::spawn_in_app(async move {
            let control = || InspectionControl {
                cancel: token.clone(),
                ..InspectionControl::default()
            };
            let publish = |result: iptv_runtime::inspection::InspectionResult<SportsSnapshot>| {
                if token.is_canceled() || !ui.is_live() {
                    return;
                }
                ui.run(|| {
                    match result {
                        Ok(mut snapshot) => {
                            let options = snapshot
                                .options
                                .iter()
                                .map(|choice| Choice {
                                    option: choice.option.clone(),
                                    source: choice.source_name().to_owned(),
                                    in_schedule: watch_enabled
                                        && runtime.sports_option_in_current_schedule(choice),
                                    start_over: watch_enabled
                                        && runtime.sports_can_start_over(choice, now),
                                })
                                .collect();
                            if follow_revision != store.follow_revision() {
                                snapshot.follows = store.snapshot().follows.clone();
                            }
                            store.publish(Some(Snapshot {
                                events: snapshot.events.clone(),
                                options,
                                guide: snapshot.coverage,
                                fixture_coverage: if snapshot.fixture_coverage
                                    == FixtureCoverage::Complete
                                {
                                    iptv_presentation::sports::Coverage::FreshComplete(window)
                                } else {
                                    iptv_presentation::sports::Coverage::Unverified
                                },
                                fixture_status: snapshot.fixture_coverage,
                                follows: snapshot.follows.clone(),
                            }));
                            index.set(Some(Rc::new(snapshot)));
                        }
                        Err(_) => {
                            index.set(None);
                            store.publish(None);
                        }
                    }
                    crate::root::search::refresh_sports(ui);
                });
            };

            // Publish local and cached discovery first. The request below is
            // optional, and cache policy handles coalescing and freshness.
            publish(runtime.query_sports(window, now, control()).await);
            if fetch_fixtures
                && !token.is_canceled()
                && ui.is_live()
                && let Some(fixture_window) =
                    FixtureWindow::new(LeagueKey("nba".to_owned()), window)
            {
                let _ = runtime.refresh_sports_fixtures(fixture_window, now).await;
                if !token.is_canceled() && ui.is_live() {
                    publish(runtime.query_sports(window, now, control()).await);
                }
            }
        });
    });
    Some(store)
}

fn find_choice(
    index: Signal<Option<Rc<SportsSnapshot>>>,
    option: &WatchOption,
) -> Option<SportsOption> {
    index.with(|index| {
        index
            .as_ref()?
            .options
            .iter()
            .find(|choice| &choice.option == option)
            .cloned()
    })
}

fn now_unix() -> i64 {
    let schedule = crate::wiring::runtime_owner::schedule();
    if schedule.follows_wall_clock() {
        crate::kit::clock::wall_unix()
    } else {
        iptv_core::guide::unix_of(&*schedule, crate::kit::clock::now_minute_in(&*schedule))
    }
}

/// Local-day boundaries are evaluated at the boundary's own UTC offset so
/// the current day's search spans a DST fold or gap in full.
fn limits(now: i64) -> Option<(Interval, Interval)> {
    let offset = i64::from(crate::kit::clock::offset_minutes(now)) * 60;
    let local_midnight = (now + offset).div_euclid(DAYS) * DAYS;
    let midnight = |local: i64| {
        let near = local - offset;
        local - i64::from(crate::kit::clock::offset_minutes(near)) * 60
    };
    let today = Interval::new(midnight(local_midnight), midnight(local_midnight + DAYS))?;
    let browsable = Interval::new(today.start() - DAYS, midnight(local_midnight + 7 * DAYS))?;
    Some((today, browsable))
}
