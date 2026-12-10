//! Coordinates the main-window Sports destination with runtime and player services.

use std::{cell::RefCell, rc::Rc};

use iptv_core::capabilities::FormFactor;
use iptv_core::sports::{EventKey, Interval, WatchOption, WatchStatus};
use iptv_import::CancelToken;
use iptv_presentation::search::SportsHit;
use iptv_runtime::inspection::InspectionControl;
use iptv_runtime::sports::{SportsOption, SportsSnapshot};
use nsh_core::prelude::*;

use crate::root::sports_tune::{self, SportsPlaybackAction};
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
        && crate::kit::viewport::size().width.0 >= crate::kit::viewport::size().height.0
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
        restore_preview_mode(ui);
        store.show();
    }
}

pub(crate) fn open_event(ui: Owner, event: &EventKey) -> bool {
    if !offered(ui) {
        return false;
    }
    open(ui);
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
                sports_tune::select(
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
                .and_then(|choice| sports_tune::playing_action(ui, &choice))
                .map(|action| match action {
                    SportsPlaybackAction::WatchLive => PlaybackIntent::Live,
                    SportsPlaybackAction::StartOver => PlaybackIntent::StartOver,
                })
        }),
        cancel_play: Rc::new(move || sports_tune::cancel(ui)),
        open_search: Rc::new(move || crate::root::search::open(ui)),
        return_search: Rc::new(move || crate::root::search::return_from_sports(ui)),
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
        follow: Rc::new(move |follow, state| {
            let runtime = Rc::clone(&follows_runtime);
            Box::pin(async move { runtime.set_sports_follow(follow, state).await.ok() })
        }),
    };
    let store = SportsStore::new(hooks, now, today, window);
    owner.with(|value| *value = Some(store));
    provide_context(store);

    // The token must outlive disposal of UI-owned signals and handles.
    cleanup({
        let cancel = Rc::clone(&cancel);
        move || {
            if let Some(token) = cancel.borrow_mut().take() {
                token.cancel();
            }
        }
    });
    let query_bucket = computed(move || {
        crate::root::guide::focus_now(ui);
        now_unix().div_euclid(300)
    });
    let active = computed(move || {
        let browsing =
            visible(ui) || crate::root::search::is_open(ui) && !crate::root::search::picking(ui);
        browsing && offered(ui)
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
        crate::wiring::tasks::spawn_in_app(async move {
            let result = runtime
                .query_sports(
                    window,
                    now,
                    InspectionControl {
                        cancel: token.clone(),
                        ..InspectionControl::default()
                    },
                )
                .await;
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
                            fixture_coverage: iptv_presentation::sports::Coverage::Unverified,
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
