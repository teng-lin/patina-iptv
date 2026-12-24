//! Coordinates the main-window Sports destination with runtime and player services.

mod artwork;
mod reminder_permission;

use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
    time::Duration,
};

use futures_util::{FutureExt, StreamExt, stream::FuturesUnordered};
use iptv_core::sports::leagues::Schedule;
use iptv_core::sports::reminders::Reminder;
use iptv_core::sports::{EventKey, EventStatus, Interval, LeagueKey, WatchOption};
use iptv_import::CancelToken;
use iptv_presentation::search::{SportsHit, SportsWatch};
use iptv_presentation::sports::channel_row::{self, Press};
use iptv_presentation::sports::{GroupKey, Panel, Scores};
use iptv_runtime::inspection::InspectionControl;
use iptv_runtime::sports::fixtures::{FixtureConsent, FixtureError, FixtureScope, FixtureWindow};
use iptv_runtime::sports::{ReminderTime, SportsOption, SportsSnapshot};
use iptv_settings::{Value, keys::SPORTS_ESPN_FIXTURES};
use nsh_core::prelude::*;

use crate::kit::i18n::tr;
use crate::root::sports_tune::{
    SportsPlaybackAction, can_add_to_multiview, playing_action, select_multiview,
};
use crate::stores::sports::{
    Choice, FixtureRequests, Hooks, OpenEventFrom, PlaybackIntent, REMINDER_LEAD_MINUTES,
    ReminderEdit, Snapshot, SportsStore,
};
use crate::stores::surfaces::{Surface, SurfacesStore};
use crate::stores::window::WindowSet;
#[cfg(feature = "test-support")]
use crate::test_support::sports_premier_league_fixture as pl_fixture_probe;

#[derive(Clone, Copy)]
struct SearchIndex(Signal<Option<Rc<SportsSnapshot>>>);

/// The main window, for a player window whose protection questions about
/// playback the main window answers.
#[derive(Clone, Copy)]
struct MainWindow(Owner);

/// Makes `local` a player window of `main`: its protection questions about
/// playback are answered by the main window.
#[cfg(test)]
pub(crate) fn follow_main_window(local: Owner, main: Owner) {
    local.run(|| provide_context(MainWindow(main)));
}

/// The main window's owner, asked from a player window. The main window
/// itself has none: it is the owner of the answer.
pub(crate) fn main_window(ui: Owner) -> Option<Owner> {
    ui.run(use_context::<MainWindow>).map(|main| main.0)
}

pub(crate) fn has_own_hub(ui: Owner) -> bool {
    #[cfg(test)]
    if matches!(
        ui.run(WindowSet::lookup),
        crate::stores::window::WindowLookup::Ready(_, WindowSet::Secondary(_))
    ) {
        return false;
    }
    main_window(ui).is_none() && crate::root::player::surface(ui).is_some()
}

#[derive(Clone, Copy)]
struct SportsPreference {
    enabled: Signal<bool>,
    watch_enabled: bool,
}

pub(crate) fn mappings_changed(ui: Owner) {
    if let Some(store) = ui.run(use_context::<SportsStore>) {
        store.restore_organization(None, true);
        store.reload();
    }
}

pub(crate) fn store(ui: Owner) -> Option<SportsStore> {
    let preference = ui.run(use_context::<SportsPreference>)?;
    preference
        .enabled
        .get()
        .then(|| ui.run(use_context::<SportsStore>))
        .flatten()
}

pub(crate) fn offered(ui: Owner) -> bool {
    store(ui).is_some() && has_own_hub(ui) && crate::root::shared::library_catalog_shown(ui)
}

pub(crate) fn fixture_explore_offered(ui: Owner) -> bool {
    store(ui).is_some()
        && crate::wiring::runtime_owner::runtime().sports_fixture_provider_supported()
}

/// The hub's left panel has the focus, where Back is the guide rail's: it
/// leaves the app. Not so for a hub that is a layer on a search or the
/// settings explorer, where Back returns (the same cases as
/// `SportsStore::back`, which the Back prediction must agree with).
pub(crate) fn in_panel(ui: Owner) -> bool {
    // A custom screen opens a dismissible drawer over the selected event.
    if crate::kit::layout::sports_drawer() {
        return false;
    }
    let searching = ui
        .run(crate::stores::window::WindowSet::lookup)
        .regular(|main| main.surfaces)
        .is_some_and(|surfaces| surfaces.contains(&Surface::Search));
    store(ui).is_some_and(|store| {
        store.is_open()
            && !store.exploring()
            && !searching
            && matches!(store.pane(), crate::stores::sports::Pane::Rail(_))
    })
}

pub(crate) fn exploring(ui: Owner) -> bool {
    store(ui).is_some_and(SportsStore::exploring)
}

/// Handles a Sports panel row choice for `ui`, including exhausted-candidate
/// cleanup or Live Games handoff before delegating to [`SportsStore::panel_choose`].
pub(crate) fn panel_choose(
    ui: Owner,
    panel: &Panel,
    item: iptv_presentation::menu::SportsItem,
) -> iptv_presentation::sports::PanelOutcome {
    if let Panel::CandidatesExhausted(event) = panel {
        use iptv_presentation::menu::SportsItem;
        match item {
            SportsItem::Guide => {
                crate::root::sports_watch::stop_rejected_candidate(ui, event);
            }
            SportsItem::LiveGames => crate::root::play_bar::open_live_games(ui),
            _ => {}
        }
    }
    store(ui).map_or(iptv_presentation::sports::PanelOutcome::Close, |store| {
        store.panel_choose(panel, item)
    })
}

pub(crate) fn explore(ui: Owner) {
    if fixture_explore_offered(ui)
        && let Some(store) = store(ui)
    {
        let runtime = crate::wiring::runtime_owner::runtime();
        sync_fixture_preference(store, &runtime, ui.run(use_context::<SportsPreference>));
        sync_entry_time(store, crate::kit::clock::wall_unix());
        restore_preview_mode(ui);
        store.explore();
    }
}

/// Search offers Sports in windows that own a Sports hub: a display-only
/// secondary player window never acts on another window's hub.
pub(crate) fn search_offered(ui: Owner) -> bool {
    has_own_hub(ui) && (offered(ui) || exploring(ui))
}

fn notice_allowed_on(store: SportsStore) -> bool {
    use crate::stores::sports::Pane;
    !matches!(store.pane(), Pane::StartOver(..) | Pane::FixtureConsent(..))
}

pub(crate) fn watch_notice_allowed(ui: Owner) -> bool {
    store(ui).is_some_and(notice_allowed_on)
}

/// An actionable watch notice gets first refusal before the Sports hub.
fn input_target(ui: Owner, action: iptv_nav::Action) -> Option<SportsStore> {
    let store = store(ui)?;
    if notice_allowed_on(store) && crate::kit::toast::sports_key(action) {
        return None;
    }
    Some(store)
}

pub(crate) fn key(ui: Owner, action: iptv_nav::Action) {
    if let Some(store) = input_target(ui, action) {
        store.key(action);
    }
}

/// Back is consumed when Sports is absent or the notice took it.
pub(crate) fn back(ui: Owner) -> bool {
    input_target(ui, iptv_nav::Action::Back).is_none_or(|store| store.back())
}

fn live_banner_channel(ui: Owner) -> Option<usize> {
    if crate::root::chrome::mode(ui) != crate::ViewMode::Fullscreen
        || crate::playback::on_demand::replay_controls(ui)
    {
        return None;
    }
    crate::root::player::playing(ui)
}

/// The ordinary player banner's current listing carries verified Sports evidence.
pub(crate) fn verified_live_listing(ui: Owner) -> bool {
    let (Some(preference), Some(channel), Some(SearchIndex(index))) = (
        ui.run(use_context::<SportsPreference>),
        live_banner_channel(ui),
        ui.run(use_context::<SearchIndex>),
    ) else {
        return false;
    };
    if !preference.enabled.get()
        || !preference.watch_enabled
        || crate::playback::browse_playback::pending_channel(ui).is_some_and(|to| to != channel)
    {
        return false;
    }
    crate::root::shared::guide_data(ui);
    let minute = crate::root::guide::focus_now(ui);
    index.with(|snapshot| {
        snapshot.as_ref().is_some_and(|snapshot| {
            crate::wiring::runtime_owner::runtime().sports_has_verified_live_listing(
                snapshot,
                channel,
                minute,
                now_unix(),
            )
        })
    })
}

/// The hub is on screen in this window. A display-only player window
/// sharing another window's store never counts that window's hub as its own.
pub(crate) fn visible(ui: Owner) -> bool {
    has_own_hub(ui)
        && store(ui).is_some_and(|store| store.is_open())
        && crate::root::chrome::mode(ui) == crate::ViewMode::Guide
}

/// Whether Back from the video goes to the Sports hub: the hub is open under
/// it, or the video was started there and stays the hub's through a switch of
/// channel, until the viewer chooses Live TV (#1231).
pub(crate) fn preview_waits(ui: Owner) -> bool {
    // Back in a display-only player window never follows another window's hub.
    has_own_hub(ui)
        && store(ui).is_some_and(|store| {
            store.is_open() || (crate::root::sports_watch::hub_owns_video(ui) && offered(ui))
        })
}

/// Back from full screen: to the Sports hub, with the video carrying on
/// in its preview, while the hub is open or a game started from it plays
/// (`sports_watch`). The hub focuses the game playing.
pub(crate) fn restore_preview(ui: Owner) -> bool {
    if !preview_waits(ui) {
        return false;
    }
    let Some(store) = store(ui) else {
        return false;
    };
    let playing = crate::root::sports_watch::returns_to_hub(ui);
    if !store.is_open() {
        open_hub(ui, false);
    }
    crate::root::sports_watch::abandon(ui);
    restore_preview_mode(ui);
    if let Some(event) = playing {
        store.focus_event(None, &event);
    }
    true
}

/// Reopens the game and its panel after browsing its guide listings.
pub(crate) fn return_from_game_guide(ui: Owner, event: EventKey) {
    open_hub(ui, false);
    if let Some(store) = store(ui)
        && store.focus_event(None, &event)
    {
        store.show_details(event, false);
    }
}

pub(crate) fn open(ui: Owner) {
    open_hub(ui, true);
}

/// Live TV chosen in another section's rail (Movies, Shows, ...): the remote
/// goes to Live TV's groups, not back to that section's place in the guide's
/// rail. A hub the section was opened over goes with it, as when Live TV is
/// chosen in the hub's own panel (#1231).
pub(crate) fn live_tv_chosen(ui: Owner) {
    if let Some(store) = store(ui)
        && untracked(|| store.is_open() && !store.exploring())
    {
        store.choose_destination(iptv_presentation::browse::RailItem::Tv);
        return;
    }
    // A full-view layout has no rail or groups beside its guide.
    #[cfg(feature = "mixed-screens")]
    if crate::wiring::navigation::guide_backdrop() {
        return;
    }
    crate::guide::lists::open_groups(ui);
}

fn open_hub(ui: Owner, focus_followed: bool) {
    if offered(ui)
        && let Some(store) = store(ui)
    {
        crate::guide::lists::forgo_preview(ui);
        let runtime = crate::wiring::runtime_owner::runtime();
        sync_fixture_preference(store, &runtime, ui.run(use_context::<SportsPreference>));
        if focus_followed {
            sync_entry_time(store, now_unix());
        }
        restore_preview_mode(ui);
        store.show(focus_followed);
    }
}

fn sync_entry_time(store: SportsStore, now: i64) {
    if !store.is_open()
        && let Some((today, window)) = crate::kit::clock::sports_windows(now, Schedule::overview())
    {
        batch(|| store.set_time(now, today, window));
    }
}

fn sync_fixture_preference(
    store: SportsStore,
    runtime: &iptv_runtime::Runtime,
    preference: Option<SportsPreference>,
) -> bool {
    let supported = runtime.sports_fixture_provider_supported();
    let enabled = supported
        && preference.is_some_and(|pref| pref.enabled.get_untracked())
        && runtime.setting_flag(SPORTS_ESPN_FIXTURES);
    let consent = if enabled {
        FixtureConsent::OptedIn
    } else {
        FixtureConsent::Disabled
    };
    let revoked = !enabled && store.fixtures().enabled;
    runtime.set_sports_fixture_consent(consent);
    store.configure_fixtures(supported, enabled);
    revoked
}

/// Opens the game a search result named, once its route is pushed. A hub
/// opened only to host the game goes with it on Back. Returns `false` when
/// the game cannot be opened: the caller closes the route and the search
/// resumes where it was.
fn open_game_from_search(ui: Owner, surfaces: SurfacesStore, event: &EventKey) -> bool {
    let Some(store) = store(ui).filter(|store| search_offered(ui) && store.event(event).is_some())
    else {
        return false;
    };
    if !store.is_open() {
        open_hub(ui, false);
        if !store.is_open() {
            return false;
        }
        surfaces.open_together([Surface::Sports, Surface::Game(event.clone())]);
    }
    store.open_event(event, OpenEventFrom::Search)
}

/// Opens the game of each `Game` route pushed, once.
fn open_games_from_search(ui: Owner, surfaces: SurfacesStore) {
    let handled = stored(None::<EventKey>);
    effect(move || {
        let game = surfaces.game();
        untracked(|| {
            if handled.replace(game.clone()) == game {
                return;
            }
            if let Some(event) = game
                && !open_game_from_search(ui, surfaces, &event)
            {
                surfaces.close_game();
            }
        });
    });
}

/// Opens the event supplied by the notification handler's current owner query.
pub(crate) fn open_reminder(ui: Owner, snapshot: SportsSnapshot, event: &EventKey) {
    let Some(store) = store(ui) else { return };
    let runtime = crate::wiring::runtime_owner::runtime();
    if offered(ui) {
        open_hub(ui, false);
    } else if fixture_explore_offered(ui) && runtime.sports_fixtures_enabled() {
        explore(ui);
    } else {
        return;
    }
    let Some(SearchIndex(index)) = ui.run(use_context::<SearchIndex>) else {
        return;
    };
    let now = crate::kit::clock::wall_unix();
    let Some((today, window)) = crate::kit::clock::sports_windows(now, Schedule::overview()) else {
        return;
    };
    store.set_time(now, today, window);
    let mut snapshot = snapshot;
    if snapshot.guide_read_failed() || store.follow_revision() > 0 {
        snapshot.follows = store.snapshot().follows.clone();
    }
    let available = std::env::var_os("PATINA_SPORTS_WATCH").is_none_or(|value| value != "0");
    publish_snapshot(
        store,
        index,
        &runtime,
        snapshot,
        window,
        now,
        PublishMode {
            watch_enabled: available,
            keep_known_options: false,
            request: 0,
        },
    );
    store.open_event(event, OpenEventFrom::Reminder);
}

/// Fills the Search index the windows share, as a published snapshot does.
#[cfg(test)]
pub(crate) fn set_search_index_for_test(ui: Owner, snapshot: SportsSnapshot) {
    let SearchIndex(index) = ui
        .run(use_context::<SearchIndex>)
        .expect("a window with Sports has a search index");
    index.set(Some(Rc::new(snapshot)));
}

/// The saved reminders on the same game as the one with `key`: the key of
/// every preference whose event is shown as that game, `key` included. `None`
/// when no saved reminder has `key`.
fn reminders_on_one_game(
    links: &iptv_core::sports::identity::EventLinks,
    prefs: &[Reminder],
    key: &iptv_core::sports::reminders::ReminderKey,
) -> Option<Vec<iptv_core::sports::reminders::ReminderKey>> {
    let game = links.game_of(&prefs.iter().find(|pref| &pref.key == key)?.event);
    Some(
        prefs
            .iter()
            .filter(|pref| links.game_of(&pref.event) == game)
            .map(|pref| pref.key.clone())
            .collect(),
    )
}

pub(crate) fn search_matches(ui: Owner, query: &str) -> Vec<SportsHit> {
    if !has_own_hub(ui) {
        return Vec::new();
    }
    let Some(SearchIndex(index)) = ui.run(use_context::<SearchIndex>) else {
        return Vec::new();
    };
    let (runtime, now) = ui.run(|| (crate::wiring::runtime_owner::runtime(), now_unix()));
    index.with(|index| {
        let Some(index) = index else {
            return Vec::new();
        };
        let events: Vec<_> = index.search(query).into_iter().take(200).collect();
        let mut watches = BTreeMap::new();
        for event in &events {
            watches.insert(&event.key, (*event, SportsWatch::Unlisted));
        }
        for choice in &index.options {
            if let Some((event, watch)) = watches.get_mut(&choice.option.event) {
                *watch = watch.consider(event, &choice.option, now, || {
                    runtime.sports_can_start_over(choice, now)
                });
            }
        }
        let mut aliases = index.links.aliases_by_game();
        aliases.retain(|game, _| watches.contains_key(game));
        events
            .into_iter()
            .map(|event| SportsHit {
                event: event.clone(),
                event_label: index
                    .fixture_event_label(&event.key)
                    .filter(|label| !iptv_presentation::sports::looks_scored(label))
                    .map(str::to_owned),
                aliases: aliases
                    .remove(&event.key)
                    .map(|originals| originals.into_iter().cloned().collect())
                    .unwrap_or_default(),
                roles: index.venue_roles(&event.key).try_into().unwrap_or_default(),
                watch: watches
                    .get(&event.key)
                    .map(|(_, watch)| *watch)
                    .unwrap_or_default(),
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

/// Installs dormant owner-bound Sports state on supported main windows.
pub(crate) fn install(
    ui: Owner,
    parent: Option<Owner>,
    runtime: Rc<iptv_runtime::Runtime>,
) -> Option<SportsStore> {
    if !crate::host::sports_supported() {
        return None;
    }
    let surfaces = ui
        .run(WindowSet::lookup)
        .regular(|stores| stores.surfaces)
        .expect("the main window provides its surfaces before Sports installs");
    #[cfg(feature = "test-support")]
    let espn_fixtures = if std::env::var("PATINA_TEST_SPORTS_FIXTURES").as_deref() == Ok("0") {
        // The disclosure journey supplies a saved off preference.
        runtime.configure_espn_sports()
    } else {
        crate::test_support::sports_setup_fixture::install(&runtime);
        false
    };
    #[cfg(not(feature = "test-support"))]
    let espn_fixtures = runtime.configure_espn_sports();
    let artwork = if espn_fixtures {
        artwork::Artwork::configured(Rc::clone(&runtime))
    } else {
        None
    };
    let watch_enabled = std::env::var_os("PATINA_SPORTS_WATCH").is_none_or(|value| value != "0");
    let index = signal(None::<Rc<SportsSnapshot>>);
    provide_context(SearchIndex(index));
    let preference = SportsPreference {
        enabled: signal(crate::host::sports_enabled(&runtime.settings())),
        watch_enabled,
    };
    provide_context(preference);
    let refresh_search = move || crate::root::search::refresh_sports(ui);
    let last_good_query = stored(None::<QueryKey>);
    let clear_fixture_search = move || {
        last_good_query.replace(None);
        index.set(None);
        refresh_search();
    };
    let owner = stored(None::<SportsStore>);
    let reminders = signal(Vec::<Reminder>::new());
    let reminder_permission = reminder_permission::Permission::new(ui, preference.enabled);
    let editing_reminder = stored(false);
    let reminder_revision = stored(0_u64);
    let cancel = Rc::new(RefCell::new(None::<CancelToken>));
    let now = now_unix();
    let (today, window) = crate::kit::clock::sports_windows(now, Schedule::overview())?;
    let follows_runtime = Rc::clone(&runtime);
    let organization_runtime = Rc::clone(&runtime);
    let guide_runtime = Rc::clone(&runtime);
    let switch_runtime = Rc::clone(&runtime);
    let favorite_runtime = Rc::clone(&runtime);
    let guide_runtime_for_answers = Rc::clone(&runtime);
    let fixture_runtime = Rc::clone(&runtime);
    let reminder_runtime = Rc::clone(&runtime);
    let delivery_runtime = Rc::clone(&runtime);
    let channel_runtime = Rc::clone(&runtime);
    let retained_final_cutoff = signal(None);
    let hooks = Hooks {
        score_peer: parent.and_then(store),
        final_cutoff_changed: Some(Rc::new(move |cutoff| retained_final_cutoff.set(cutoff))),
        fixture_directory: iptv_core::sports::leagues::LEAGUES
            .iter()
            .filter(|league| iptv_runtime::sports::league_enabled(league.key))
            .map(|league| {
                let key = iptv_core::sports::LeagueKey(league.key.to_owned());
                let teams = iptv_runtime::sports::listed_teams(&key, league.schedule.empty_rows);
                (key, teams)
            })
            .filter(|(_, teams)| !teams.is_empty())
            .collect(),
        agenda: crate::kit::layout::sports_agenda,
        espn_fixtures,
        team_image: artwork.clone().map(|artwork| {
            Rc::new(move |team, dark| artwork.source(SearchIndex(index), team, dark)) as Rc<_>
        }),
        spawn: Rc::new(crate::wiring::tasks::spawn_in_app),
        play: Rc::new(move |option, action, fullscreen| {
            let rejected_key = option.event.clone();
            let origin = owner.with(|store| store.map(SportsStore::focus));
            let rejected = move || {
                if let Some(Some(store)) = owner.try_with(|value| *value) {
                    if crate::kit::layout::sports_custom() {
                        if store.is_open() && store.focus().event.as_ref() == Some(&rejected_key) {
                            crate::kit::toast::notify(tr("Channel unavailable"));
                        }
                    } else {
                        if let Some(origin) = origin {
                            store.restore_focus(origin);
                        }
                        store.show_details(rejected_key, true);
                    }
                    store.reload();
                }
            };
            let choice = find_choice(index, &option);
            if watch_enabled
                && crate::kit::layout::sports_custom()
                && action == PlaybackIntent::Live
                && option.status == iptv_core::sports::WatchStatus::Possible
            {
                // Recheck the airing against the playback clock. A saved
                // guide-only answer has no indexed SportsOption.
                let now = now_unix();
                if !option.airing.contains(now) {
                    rejected();
                } else if choice.is_none() {
                    if !watch_saved_listing(ui, option, now) {
                        rejected();
                    }
                } else if !crate::root::sports_watch::watch_possible(
                    ui,
                    option,
                    crate::root::sports_watch::From::Hub { fullscreen },
                ) {
                    rejected();
                }
                return;
            }
            if watch_enabled && let Some(choice) = choice {
                crate::root::sports_watch::watch(
                    ui,
                    choice,
                    match action {
                        PlaybackIntent::Live => SportsPlaybackAction::WatchLive,
                        PlaybackIntent::StartOver => SportsPlaybackAction::StartOver,
                    },
                    crate::root::sports_watch::From::Hub { fullscreen },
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
        hide_playback_results: Rc::new(move || super::sports_watch::game_panel_hides_results(ui)),
        replay_event: Rc::new(move || super::sports_watch::protected_replay_event(ui)),
        playing: Rc::new(move |option| {
            // The admission facts are read synchronously. Watch the player's
            // publication too so the hub hint changes when the preview plays.
            let player = crate::root::player::try_player(ui)?;
            player.main().health.with(|_| ());
            find_choice(index, option)
                .and_then(|choice| playing_action(ui, &choice))
                .map(|action| match action {
                    SportsPlaybackAction::WatchLive => PlaybackIntent::Live,
                    SportsPlaybackAction::StartOver => PlaybackIntent::StartOver,
                })
        }),
        can_multiview: Rc::new(move |option| {
            find_choice(index, option).is_some_and(|choice| can_add_to_multiview(ui, &choice))
        }),
        add_multiview: Rc::new(move |option| {
            let Some(choice) = find_choice(index, &option) else {
                return;
            };
            let event = option.event;
            let origin = owner.with(|store| store.map(SportsStore::focus));
            select_multiview(ui, choice, move || {
                if let Some(Some(store)) = owner.try_with(|store| *store) {
                    if let Some(origin) = origin {
                        store.restore_focus(origin);
                    }
                    store.show_details(event, true);
                    store.reload();
                }
            });
        }),
        can_record: Rc::new(move |option| {
            find_choice(index, option).is_some_and(|choice| sports_recordable(ui, &choice))
        }),
        record: Rc::new(move |option| {
            if let Some(choice) = find_choice(index, &option) {
                record_sports(ui, choice);
            }
        }),
        reminders: Rc::new(move || reminders.get()),
        reminder_delivery: Rc::new(move || delivery_runtime.sports_reminder_delivery()),
        reminder_permission: Rc::new(move || reminder_permission.status()),
        enable_reminder_notifications: Rc::new(move || reminder_permission.enable(ui)),
        edit_reminder: Rc::new(move |edit| {
            if editing_reminder.with(|busy| std::mem::replace(busy, true)) {
                return;
            }
            reminder_revision.with(|revision| *revision = revision.wrapping_add(1));
            let runtime = Rc::clone(&reminder_runtime);
            crate::wiring::tasks::spawn_in_app(async move {
                let saved = match edit {
                    ReminderEdit::Add(event, league, time) => runtime
                        .upsert_sports_reminder(
                            event,
                            REMINDER_LEAD_MINUTES * 60,
                            time.interval(),
                            now_unix(),
                        )
                        .await
                        .map(|reminder| ReminderOutcome::Added(reminder, league, time)),
                    ReminderEdit::Cancel(key) => {
                        let keys = index
                            .with(|snapshot| {
                                let snapshot = snapshot.as_ref()?;
                                reminders.with(|prefs| {
                                    reminders_on_one_game(&snapshot.links, prefs, &key)
                                })
                            })
                            .unwrap_or_else(|| vec![key]);
                        runtime
                            .cancel_sports_reminders(keys.clone())
                            .await
                            .map(|()| ReminderOutcome::Canceled(keys))
                    }
                };
                if !ui.is_live() {
                    return;
                }
                ui.run(|| {
                    editing_reminder.with(|busy| *busy = false);
                    apply_reminder_edit(ui, reminders, reminder_permission, saved);
                });
            });
        }),
        cancel_play: Rc::new(move || crate::root::sports_watch::abandon_unstarted(ui)),
        library_catalog_shown: Rc::new(move || {
            crate::root::shared::library_catalog_shown_untracked(ui)
        }),
        rail_items: Rc::new(move || crate::guide::lists::rail(ui)),
        video_is_the_hubs: Rc::new(move || {
            untracked(|| crate::root::sports_watch::hub_owns_video(ui))
        }),
        open_destination: Rc::new(move |item| {
            if item == iptv_presentation::browse::RailItem::Settings && exploring(ui) {
                crate::root::settings_screen::open_sports(ui);
                return;
            }
            surfaces.close(&Surface::Search);
            if item == iptv_presentation::browse::RailItem::Tv {
                crate::guide::lists::open_groups(ui);
                #[cfg(feature = "mixed-screens")]
                if crate::wiring::navigation::guide_backdrop()
                    && let Some(store) = crate::root::guide::store(ui)
                {
                    use crate::stores::guide::{GuideCommand, Shelf};
                    store.command(GuideCommand::CloseColumns { clear_hint: true });
                    store.command(GuideCommand::JumpToNow);
                    if store.facts().shelf.is_some() {
                        store.command(GuideCommand::Shelf(Some(Shelf::Home)));
                    } else {
                        store.command(GuideCommand::TimelinePage(false));
                    }
                }
                crate::root::sports_watch::release(ui);
            } else {
                crate::guide::lists::open(ui, item);
            }
        }),
        open_guide: Rc::new(move |event| {
            surfaces.close(&Surface::Search);
            // From a game's panel over full-screen video: the guide over
            // the video, as the play bar's TV guide opens it.
            if untracked(|| crate::root::chrome::mode(ui)) == crate::ViewMode::Fullscreen {
                crate::playback::player_keys::press_quick(
                    ui,
                    iptv_presentation::panels::QuickAction::Guide,
                );
            }
            let snapshot = index.get_untracked();
            crate::guide::lists::look_for_game(ui, event, snapshot.as_deref(), now_unix());
        }),
        forget_answer: Rc::new(move |option| {
            crate::root::sports_watch::unconfirm(ui, &option.event, &option.channel);
        }),
        favorite_channel: Rc::new(move |option| {
            crate::root::shared::with_favorites(ui, |_| ());
            favorite_runtime.sports_channel_favorite(&option.channel)
        }),
        confirmed_guide_channels: Rc::new(move |event| {
            let runtime = &guide_runtime_for_answers;
            index.with(|snapshot| {
                let Some(snapshot) = snapshot.as_ref() else {
                    return Vec::new();
                };
                let now = now_unix();
                let Some(window) = event.interval.and_then(|interval| {
                    Interval::new(interval.start(), interval.end().max(now.saturating_add(1)))
                }) else {
                    return Vec::new();
                };
                let confirmed = crate::root::sports_watch::confirmed_channels(ui, &event.key);
                if confirmed.is_empty() {
                    return Vec::new();
                }
                let schedule = runtime.schedule();
                let mut candidates = snapshot.sports_guide_options(event, window);
                candidates.retain(|candidate| confirmed.contains(&candidate.option.channel));
                candidates.sort_by_key(|candidate| !candidate.option.airing.contains(now));
                candidates
                    .into_iter()
                    .map(|candidate| candidate.option)
                    .filter_map(|option| {
                        let row = runtime.sports_guide_channel(&option, &*schedule)?;
                        if !schedule.channel_usable(row) {
                            return None;
                        }
                        Some(Choice {
                            number: Some(schedule.channel_number(row)),
                            plays: snapshot.channel_plays(&option.channel),
                            option,
                            source: String::new(),
                            in_schedule: true,
                            start_over: false,
                            listing: None,
                        })
                    })
                    .collect()
            })
        }),
        confirmed: Rc::new(move |option| {
            crate::root::sports_watch::is_confirmed(ui, &option.event, &option.channel)
        }),
        refresh_guide: Rc::new(move || {
            if !iptv_runtime::data::update_guide_now(&guide_runtime, Box::new(|| {})) {
                crate::wiring::navigation::guide_sources(
                    ui,
                    crate::root::shared::library_shown_untracked(ui),
                );
            }
        }),
        fixture_consent: Rc::new(move || {
            if let Err(error) =
                fixture_runtime.set_setting(SPORTS_ESPN_FIXTURES.as_str(), Value::Bool(true))
            {
                let message = if matches!(error, iptv_runtime::model::SaveError::ParentalLocked) {
                    crate::kit::i18n::tr("Unlock parental controls before changing settings")
                } else {
                    crate::kit::settings_words::save_failure(
                        iptv_runtime::model::SaveFailure::NotPublished,
                    )
                };
                crate::kit::toast::notify(message);
                return false;
            }
            if let Some(store) = owner.with(|value| *value)
                && sync_fixture_preference(store, &fixture_runtime, Some(preference))
            {
                clear_fixture_search();
            }
            true
        }),
        add_playlist: Rc::new(move || {
            if let Some(wizard) = ui
                .run(crate::stores::window::WindowSet::lookup)
                .regular(|main| main.wizard)
            {
                wizard.send(iptv_presentation::wizard::WizardEvent::Tap(
                    iptv_presentation::wizard::Target::AddPlaylist,
                ));
            }
        }),
        organization: None,
        watch_cup: Rc::new(move |cup| crate::root::sports_watch::watch_club_listing(ui, cup)),
        channel_available: Rc::new(move |channel| {
            let _ = crate::root::shared::data_version(ui);
            if !channel_runtime.parental_allowed(&iptv_core::parental::Target::live(
                channel.source,
                &channel.channel,
            )) {
                return Some(false);
            }
            let schedule = channel_runtime.schedule();
            let identity = iptv_search::ChannelId::in_source(
                channel.source,
                &channel.incarnation,
                &channel.channel,
            );
            if let Some(row) = channel_runtime.resolve_search_channel(&identity, &*schedule) {
                return Some(schedule.channel_usable(row));
            }
            // Only choices from another playlist can offer a playlist switch.
            channel_runtime
                .shown_sources()
                .iter()
                .any(|source| source.0 == channel.source)
                .then_some(false)
        }),
        watch: Rc::new(move |option, action| {
            watch_now(ui, owner, index, watch_enabled, option, action);
        }),
        fullscreen: Rc::new(move || {
            crate::root::sports_watch::leave_pending(
                ui,
                crate::root::sports_watch::Next::ReturnToVideo,
            );
        }),
        save_organization: Rc::new(move |preferences| {
            let runtime = Rc::clone(&organization_runtime);
            Box::pin(async move {
                let saved = runtime
                    .save_sports_browse_preferences(preferences)
                    .await
                    .is_ok();
                if !saved && ui.is_live() {
                    ui.run(|| crate::kit::toast::notify(tr("Could not save Sports layout")));
                }
                saved
            })
        }),
        follow: Rc::new(move |follow, state| {
            let runtime = Rc::clone(&follows_runtime);
            Box::pin(async move { runtime.set_sports_follow(follow, state).await.ok() })
        }),
    };
    let store = SportsStore::new(hooks, surfaces, now, today, window);
    owner.with(|value| *value = Some(store));
    provide_context(store);
    open_games_from_search(ui, surfaces);
    // After the store: the games over video read it.
    crate::root::sports_watch::provide(ui, Rc::clone(&runtime));
    crate::kit::listing_labels::provide_sports_scores(
        move |event| store.scores(Some(event)),
        move || crate::root::sports_watch::score_privacy(ui),
        move |title| store.snapshot().programme_teams.hides(title),
    );
    effect({
        let runtime = Rc::clone(&runtime);
        move || {
            crate::root::shared::settings_version(ui);
            untracked(|| {
                batch(|| {
                    let enabled = crate::host::sports_enabled(&runtime.settings());
                    if enabled != preference.enabled.get_untracked() {
                        preference.enabled.set(enabled);
                        if !enabled {
                            crate::root::sports_watch::leave_pending(
                                ui,
                                crate::root::sports_watch::Next::Disabled,
                            );
                            if store.is_open() {
                                store.close();
                            }
                        }
                        crate::wiring::runtime_events::sports_reminders::refresh(ui);
                    }
                    if sync_fixture_preference(store, &runtime, Some(preference)) {
                        clear_fixture_search();
                    }
                })
            });
        }
    });

    let guide_minute = computed(move || crate::root::guide::focus_now(ui));
    effect(move || {
        guide_minute.get();
        crate::root::shared::guide_data(ui);
        if let Some(snapshot) = index.get() {
            untracked(|| crate::guide::lists::refresh_game_guide(ui, &snapshot, now_unix()));
        }
    });

    // The token must outlive disposal of UI-owned signals and handles.
    cleanup({
        let cancel = Rc::clone(&cancel);
        let runtime = Rc::clone(&runtime);
        let artwork = artwork.clone();
        move || {
            runtime.set_sports_fixtures_visible(false);
            if let Some(artwork) = artwork {
                artwork.retire();
            }
            if let Some(token) = cancel.borrow_mut().take() {
                token.cancel();
            }
        }
    });
    let query_bucket = computed(move || {
        crate::root::guide::focus_now(ui);
        let live_fixtures = store.fixtures().espn
            && store.fixtures().enabled
            && store
                .snapshot()
                .events
                .iter()
                .any(|event| event.status == iptv_core::sports::EventStatus::Live);
        let interval = if live_fixtures { 60 } else { 300 };
        (interval, now_unix().div_euclid(interval))
    });
    let foreground = computed(|| lifecycle() != nsh_core::platform::Lifecycle::Background);
    let sports_now = move || {
        if store.exploring() {
            crate::kit::clock::wall_unix()
        } else {
            now_unix()
        }
    };
    let final_cutoff = computed(move || {
        if visible(ui) && foreground.get() {
            retained_final_cutoff.get()
        } else {
            None
        }
    });
    let wake = stored(None::<Spawned<()>>);
    effect(move || {
        if let Some(task) = wake.replace(None) {
            task.cancel();
        }
        let Some(cutoff) = final_cutoff.get() else {
            return;
        };
        let delay = untracked(|| {
            if store.exploring() || crate::wiring::runtime_owner::schedule().follows_wall_clock() {
                Duration::from_secs(cutoff.max(0) as u64)
                    .saturating_sub(crate::kit::clock::wall_time())
            } else {
                Duration::from_secs(cutoff.saturating_sub(sports_now()).max(0) as u64)
            }
        });
        // The retained row changes on the clock boundary without a provider refresh.
        wake.replace(Some(set_timeout(delay, move || {
            wake.replace(None);
            let now = sports_now();
            if let Some((today, window)) =
                crate::kit::clock::sports_windows(now, Schedule::overview())
            {
                store.set_time(now, today, window);
            }
        })));
    });
    let game_guide_league = computed(move || {
        crate::root::guide::facts(ui)?
            .game_guide
            .map(|guide| guide.event.league.clone())
    });
    // Over video, the strip's live games and a game's banner read the same
    // snapshot: it stays fresh while a game plays or the strip is open.
    let over_video = computed(move || {
        crate::root::sports_watch::playing(ui)
            || crate::root::play_bar::strip_open(ui)
            || ui
                .run(WindowSet::lookup)
                .menu()
                .is_some_and(|menu| menu.sports_panel().is_some())
    });
    let fixture_visible = computed(move || {
        (visible(ui) || game_guide_league.get().is_some() || over_video.get())
            && foreground.get()
            && !crate::root::settings_screen::is_open(ui)
    });
    // Video uses the overview scope, regardless of the last league browsed
    // in the hub. A playing game or its open panel keeps its own league fresh.
    let fixture_group = computed(move || visible(ui).then(|| store.focus().group));
    let video_leagues = computed(move || {
        let playing = crate::root::sports_watch::details_event(ui);
        let details = ui
            .run(WindowSet::lookup)
            .menu()
            .and_then(|menu| menu.sports_panel())
            .and_then(|(panel, _)| match panel {
                Panel::Game { event, .. }
                | Panel::Team {
                    game: Some(event), ..
                } => Some(event),
                _ => None,
            });
        playing
            .into_iter()
            .chain(details)
            .filter_map(|key| store.event(&key).map(|event| event.league))
            .chain(game_guide_league.get())
            .collect::<BTreeSet<_>>()
    });
    // Score opt-in can also refresh the focused game's league in a hub overview.
    let score_league = computed(move || match fixture_group.get()? {
        GroupKey::League(_) => None,
        _ if store.scores(None) == Scores::Visible => {
            store.event(&store.focus().event?).map(|event| event.league)
        }
        _ => None,
    });
    let follows = computed(move || store.snapshot().follows.clone());
    let search_open = computed(move || surfaces.is_top(&Surface::Search));
    if let Some(artwork) = artwork {
        effect(move || {
            let visible = visible(ui) && fixture_visible.get() && !search_open.get();
            artwork.update(store.fixtures().enabled, visible);
        });
    }
    let active = computed(move || {
        let browsing = visible(ui)
            || game_guide_league.get().is_some()
            || search_open.get() && !crate::root::search::picking(ui)
            || over_video.get();
        browsing && foreground.get() && search_offered(ui)
    });
    // The TV banner needs the same listing evidence during ordinary live video.
    let live_banner = computed(move || {
        watch_enabled
            && live_banner_channel(ui).is_some()
            && crate::shell::keymap::strip_offered()
            && foreground.get()
            && offered(ui)
    });
    // Saved clubs can warm the fixture cache before the hub or guide opens.
    effect({
        let runtime = Rc::clone(&runtime);
        move || {
            if store.fixtures().enabled {
                let runtime = Rc::clone(&runtime);
                let revision = store.follow_revision();
                crate::wiring::tasks::spawn_in_app(async move {
                    if let Ok(follows) = runtime.list_sports_follows().await
                        && ui.is_live()
                    {
                        store.restore_follows(revision, follows);
                        #[cfg(feature = "test-support")]
                        untracked(|| {
                            pl_fixture_probe::record_follows_restored(
                                true,
                                &store.snapshot().follows,
                            )
                        });
                    }
                });
            }
        }
    });
    effect({
        let runtime = Rc::clone(&runtime);
        move || {
            if active.get() {
                let runtime = Rc::clone(&runtime);
                let refresh = store.refresh_id();
                let request_revision = reminder_revision.with(|revision| *revision);
                let follow_revision = store.follow_revision();
                crate::wiring::tasks::spawn_in_app(async move {
                    let follows = runtime.list_sports_follows();
                    let saved = runtime.list_sports_reminders();
                    let preferences = runtime.sports_browse_preferences().await.ok();
                    if ui.is_live() && refresh == store.refresh_id() {
                        store.restore_organization(preferences, false);
                    }
                    if let Ok(follows) = follows.await
                        && ui.is_live()
                    {
                        store.restore_follows(follow_revision, follows);
                        #[cfg(feature = "test-support")]
                        untracked(|| {
                            pl_fixture_probe::record_follows_restored(
                                false,
                                &store.snapshot().follows,
                            )
                        });
                    }
                    if let Ok(saved) = saved.await
                        && ui.is_live()
                        && !editing_reminder.with(|busy| *busy)
                        && reminder_revision.with(|revision| *revision == request_revision)
                    {
                        reminders.set(saved);
                    }
                });
            }
        }
    });
    let fixture_scope = RefCell::new((false, Vec::new()));
    let startup_fixtures_started = stored(false);
    let reads = std::cell::Cell::new(0u64);
    effect(move || {
        let is_active = active.get();
        let needs_snapshot = live_banner.get() || is_active;
        let fixture_enabled = store.fixtures().enabled;
        if let Some(token) = cancel.borrow_mut().take() {
            token.cancel();
        }
        let query_state = needs_snapshot.then(|| {
            (
                query_bucket.get(),
                crate::root::shared::data_version(ui),
                store.refresh_id(),
            )
        });
        let now = sports_now();
        // Keep the request envelope shared with reminder revalidation. The store
        // applies each league's display and next-game horizons within it.
        let Some((today, window)) = crate::kit::clock::sports_windows(now, Schedule::overview())
        else {
            return;
        };
        let browse_fixtures = fixture_visible.get();
        let warm_startup = !browse_fixtures && !startup_fixtures_started.with(|started| *started);
        let windows = if fixture_enabled && foreground.get() && (browse_fixtures || warm_startup) {
            let saved = follows.get();
            if browse_fixtures {
                let group = fixture_group.get();
                let score = score_league.get();
                let scope = match &group {
                    Some(GroupKey::League(league)) => FixtureScope::League(league),
                    _ => FixtureScope::Overview {
                        score_league: score.as_ref(),
                        follows: &saved,
                    },
                };
                runtime.sports_fixture_windows_for(
                    window,
                    FixtureScope::WithVideo {
                        browse: &scope,
                        leagues: &video_leagues.get(),
                    },
                )
            } else {
                runtime.sports_fixture_windows_for(window, FixtureScope::Startup(&saved))
            }
        } else {
            Vec::new()
        };
        #[cfg(feature = "test-support")]
        pl_fixture_probe::record_fixture_scope(browse_fixtures, &windows);
        let warm_saved_fixtures = warm_startup && !windows.is_empty();
        if warm_saved_fixtures {
            startup_fixtures_started.replace(true);
        }
        let scope_changed = {
            let (was_browsing, previous_windows) = &*fixture_scope.borrow();
            *was_browsing != browse_fixtures || *previous_windows != windows
        };
        if scope_changed {
            // New fixture scopes must not queue behind the old requests,
            // including when opening a hub while its startup request is pending.
            runtime.set_sports_fixtures_visible(false);
            runtime.set_sports_fixtures_visible(!windows.is_empty());
            fixture_scope.replace((browse_fixtures, windows.clone()));
        }
        if !needs_snapshot && windows.is_empty() {
            #[cfg(feature = "test-support")]
            pl_fixture_probe::record_fixture_fetch_plan(browse_fixtures, fixture_enabled, &[]);
            untracked(|| {
                store.querying(
                    FixtureRequests {
                        generation: reads.get(),
                        ..Default::default()
                    },
                    false,
                )
            });
            return;
        }
        // Returning to Sports may have ended the previous handoff while its
        // observations were still fresh. Restore grace for this cycle before
        // checking freshness or letting a tune race the guide read.
        runtime.preserve_sports_fixture_handoff(&windows, now);
        let follow_revision = store.follow_revision();
        let initial_stale: Vec<_> = windows
            .iter()
            .filter(|w| runtime.sports_fixture_needs_refresh(w, now))
            .cloned()
            .collect();
        let cached_key = query_state.map(|(bucket, data_version, refresh_id)| {
            query_key(
                &runtime,
                window,
                now,
                bucket,
                data_version,
                refresh_id,
                fixture_enabled,
                follow_revision,
            )
        });
        // A league may still need its schedule even when the channel matches
        // are current. Keep those matches while fetching the missing fixtures.
        let reuse_matches = !warm_saved_fixtures
            && index.get_untracked().is_some()
            && cached_key.is_some()
            && last_good_query.with(|saved| *saved == cached_key);
        if reuse_matches && initial_stale.is_empty() {
            #[cfg(feature = "test-support")]
            pl_fixture_probe::record_fixture_fetch_plan(browse_fixtures, fixture_enabled, &[]);
            untracked(|| {
                store.set_time(now, today, window);
                store.querying(
                    FixtureRequests {
                        generation: reads.get(),
                        ..Default::default()
                    },
                    false,
                );
            });
            #[cfg(feature = "test-support")]
            if untracked(|| visible(ui)) {
                crate::test_support::playback::acknowledge_now(
                    0,
                    crate::PlaybackContinuation::SportsHubCacheHit,
                );
            }
            return;
        }
        #[cfg(feature = "test-support")]
        if untracked(|| visible(ui)) {
            crate::test_support::playback::acknowledge_now(
                0,
                crate::PlaybackContinuation::SportsHubRead,
            );
        }
        let token = CancelToken::new();
        *cancel.borrow_mut() = Some(token.clone());
        // Each read has a number; a result carries its read's number.
        let generation = reads.get() + 1;
        reads.set(generation);
        #[cfg(feature = "test-support")]
        let request_refresh = untracked(|| store.refresh_id());
        let mut requests = FixtureRequests {
            pending: initial_stale
                .iter()
                .map(|window| window.league().clone())
                .collect(),
            generation,
            ..Default::default()
        };
        untracked(|| {
            store.set_time(now, today, window);
            store.querying(requests.clone(), !reuse_matches || store.exploring());
        });
        let runtime = Rc::clone(&runtime);
        crate::wiring::tasks::spawn_in_app(async move {
            let control = || InspectionControl {
                cancel: token.clone(),
                ..InspectionControl::default()
            };
            let current_query_key = || {
                query_state.map(|(bucket, data_version, refresh_id)| {
                    query_key(
                        &runtime,
                        window,
                        now,
                        bucket,
                        data_version,
                        refresh_id,
                        fixture_enabled,
                        follow_revision,
                    )
                })
            };
            let publish = |result: iptv_runtime::inspection::InspectionResult<SportsSnapshot>,
                           requests: &FixtureRequests,
                           last: bool,
                           dispatched_key: Option<QueryKey>|
             -> bool {
                if token.is_canceled() || !ui.is_live() {
                    return false;
                }
                // A read that did not finish (it passed its cutoff, truncated
                // its channel scan, or the store was busy or failed) says
                // nothing complete about the viewer's channels, whether it
                // comes back as an error or as a snapshot that carries only
                // the fixtures. The first such read keeps the options the last
                // read gave, and the hub re-reads in the background (newest
                // answer wins: a later read replaces them, and a read of an
                // older request is canceled before it lands). If the re-read
                // fails too, the options lose their authority as they always
                // did (stale), so they never outlive a change they have not
                // been checked against.
                //
                // A very large playlist that always truncates will therefore
                // read twice on a fresh hub open or fixture refresh: the first
                // truncated pass cannot be distinguished from a transient load
                // spike, while the second pass (`last = true`) is accepted and
                // cached so subsequent hub round-trips within the bucket avoid
                // further scans.
                let slow = match &result {
                    Ok(snapshot) => snapshot.guide_read_failed() || snapshot.guide_read_truncated(),
                    Err(error) => matches!(
                        error,
                        iptv_runtime::inspection::InspectionError::Deadline
                            | iptv_runtime::inspection::InspectionError::Busy
                            | iptv_runtime::inspection::InspectionError::Storage
                    ),
                };
                let known = untracked(|| !store.snapshot().options.is_empty());
                let keep = slow && !last && known;
                // On a cold open, show verified live channels from the first
                // partial scan while the retry fills in the rest. An empty or
                // speculative answer must not look like a completed search.
                let partial_live = slow
                    && !last
                    && !known
                    && result.as_ref().is_ok_and(|snapshot| {
                        !snapshot.guide_read_failed()
                            && snapshot.options.iter().any(|choice| {
                                let option = &choice.option;
                                option.confirms_live(&option.event, now)
                            })
                    });
                if slow && !last && !known && !partial_live {
                    return true;
                }
                let cache_this = match &result {
                    Ok(snapshot) => {
                        !snapshot.guide_read_failed() && (!snapshot.guide_read_truncated() || last)
                    }
                    Err(_) => false,
                };
                // Store the snapshot under the key captured at dispatch so a
                // parental lock/unlock or fixture update that lands while the
                // read is in flight cannot mark a stale snapshot current.
                #[cfg(feature = "test-support")]
                let current_read = cache_this
                    && dispatched_key.as_ref().is_some_and(|key| {
                        key.parental_revision == runtime.parental_access_revision()
                    });
                let key_if_cached = cache_this.then_some(dispatched_key).flatten();
                ui.run(|| {
                    batch(|| {
                        match result {
                            Ok(mut snapshot) => {
                                if snapshot.guide_read_failed()
                                    || follow_revision != store.follow_revision()
                                {
                                    snapshot.follows = store.snapshot().follows.clone();
                                }
                                if warm_saved_fixtures
                                    || (is_active && reminders.with(|prefs| !prefs.is_empty()))
                                {
                                    runtime.schedule_sports_reminders(&snapshot, now);
                                }
                                publish_snapshot(
                                    store,
                                    index,
                                    &runtime,
                                    snapshot,
                                    window,
                                    now,
                                    PublishMode {
                                        watch_enabled,
                                        keep_known_options: keep,
                                        request: generation,
                                    },
                                );
                                if let Some(key) = key_if_cached {
                                    last_good_query.replace(Some(key));
                                } else if !keep {
                                    last_good_query.replace(None);
                                }
                            }
                            Err(_) if keep => {
                                store.publish(Some(Snapshot::clone(&store.snapshot())))
                            }
                            Err(_) => {
                                last_good_query.replace(None);
                                index.set(None);
                                store.publish(None);
                            }
                        }
                        store.querying(
                            requests.clone(),
                            partial_live || (!requests.pending.is_empty() && store.exploring()),
                        );
                        if is_active {
                            refresh_search();
                        }
                    });
                    #[cfg(feature = "test-support")]
                    {
                        if current_read {
                            crate::test_support::playback::record_sports_hub_current_read();
                        }
                        crate::test_support::playback::record_sports_hub_landed(request_refresh);
                    }
                });
                slow
            };

            // Restore public fixtures before deciding which requests are still needed.
            runtime.restore_sports_fixtures(&windows, now).await;
            if token.is_canceled() || !ui.is_live() {
                return;
            }
            let mut refresh_windows: Vec<_> = windows
                .into_iter()
                .filter(|w| runtime.sports_fixture_needs_refresh(w, now))
                .collect();
            #[cfg(feature = "test-support")]
            pl_fixture_probe::record_fixture_fetch_plan(
                browse_fixtures,
                fixture_enabled,
                &refresh_windows,
            );
            requests.pending = refresh_windows.iter().map(|w| w.league().clone()).collect();
            let run_read = async |requests: &FixtureRequests, last: bool| {
                let dispatched_key = current_query_key();
                let result = runtime.query_sports(window, now, control()).await;
                publish(result, requests, last, dispatched_key)
            };
            // Restoring saved fixtures can change the matching inputs. Check
            // again after the await before skipping the local guide scan.
            let reuse = reuse_matches && current_query_key() == cached_key;
            let refresh = |window: FixtureWindow| {
                let league = window.league().clone();
                let fetch = runtime.refresh_sports_fixtures(window, now);
                async move { (league, fetch.await.err()) }
            };
            let mut in_flight = FuturesUnordered::new();
            // Start one targeted fetch alongside a cold guide read. Leave the
            // other slot for live leagues discovered by that read. Poll just
            // once to start the worker without waiting for the provider.
            // Keep the guide-first handoff on later reads, including expiry.
            if browse_fixtures
                && !reuse
                && !refresh_windows.is_empty()
                && last_good_query.with(|key| key.is_none())
            {
                let snapshot = untracked(|| store.snapshot());
                if snapshot.fixture_events.is_empty()
                    && (refresh_windows.len() == 1
                        || follows_league(&snapshot, refresh_windows[0].league()))
                {
                    in_flight.push(refresh(refresh_windows.remove(0)));
                    if let Some(Some((league, error))) = in_flight.next().now_or_never() {
                        // Even an immediate answer is covered by the scan below.
                        finish_refresh(&mut requests, league, error, &snapshot);
                    }
                }
            }
            if reuse {
                ui.run(|| {
                    store.querying(
                        requests.clone(),
                        !requests.pending.is_empty() && store.exploring(),
                    );
                });
            } else if run_read(&requests, false).await && !token.is_canceled() {
                run_read(&requests, true).await;
            }
            if token.is_canceled() || !ui.is_live() {
                return;
            }
            if refresh_windows.len() > 1 {
                prioritize_refreshes(&mut refresh_windows, &untracked(|| store.snapshot()), now);
            }
            let mut remaining = refresh_windows.into_iter();
            while !token.is_canceled() && ui.is_live() {
                while in_flight.len() < 2 {
                    let Some(window) = remaining.next() else {
                        break;
                    };
                    in_flight.push(refresh(window));
                }
                // One scan covers both answers if they're already available.
                // Never wait for a slower sibling to publish the first match.
                let Some(answers) = in_flight
                    .by_ref()
                    .take_until(token.canceled())
                    .ready_chunks(2)
                    .next()
                    .await
                else {
                    break;
                };
                if token.is_canceled() || !ui.is_live() {
                    break;
                }
                let snapshot = untracked(|| store.snapshot());
                let mut changed = false;
                for (league, error) in answers {
                    changed |= finish_refresh(&mut requests, league, error, &snapshot);
                }
                if !changed {
                    ui.run(|| {
                        store.querying(
                            requests.clone(),
                            !requests.pending.is_empty() && store.exploring(),
                        );
                    });
                    continue;
                }
                if run_read(&requests, false).await && !token.is_canceled() {
                    run_read(&requests, true).await;
                }
            }
        });
    });
    Some(store)
}

fn follows_league(snapshot: &Snapshot, league: &LeagueKey) -> bool {
    snapshot.follows.leagues.contains(league)
        || snapshot
            .follows
            .teams
            .iter()
            .any(|team| team.league() == Some(league.0.as_str()))
}

fn prioritize_refreshes(windows: &mut [FixtureWindow], snapshot: &Snapshot, now: i64) {
    let mut live = BTreeSet::new();
    let mut live_clubs = BTreeSet::new();
    for event in &snapshot.events {
        if iptv_presentation::sports::live_now(event.status, event.interval, now) {
            live.insert(&event.league);
            if event
                .participants
                .iter()
                .any(|team| snapshot.follows.teams.contains(&team.key))
            {
                live_clubs.insert(&event.league);
            }
        }
    }
    // Keep runtime order for ties and for all leagues without live games.
    windows.sort_by_key(|window| {
        let league = window.league();
        let playing = live.contains(league);
        (
            !playing,
            !live_clubs.contains(league),
            playing && !follows_league(snapshot, league),
        )
    });
}

/// Whether this completion can change guide matching, including lost coverage.
fn finish_refresh(
    requests: &mut FixtureRequests,
    league: LeagueKey,
    error: Option<FixtureError>,
    snapshot: &Snapshot,
) -> bool {
    requests.pending.remove(&league);
    match error {
        None => true,
        Some(FixtureError::Canceled) => false,
        Some(error) => {
            // A failed poll can end live proof grace even when coverage
            // was already Stale at dispatch. Recheck affected matches.
            let changed = error == FixtureError::Unsupported
                || snapshot.events.iter().any(|event| {
                    event.league == league && snapshot.fresh_fixture_events.contains(&event.key)
                });
            requests.failed.insert(league);
            changed
        }
    }
}

/// Cache key for the last complete Sports hub snapshot.
///
/// Secondary inputs (`live_play_count` option ranking, `sports_reminder_projections`,
/// and time-expired `UnlockWindow::Minutes` grants that bump no revision) are
/// intentionally omitted: their staleness is bounded by one 60 s / 300 s
/// `query_bucket` (the same as staying on the hub), and tune-time parental
/// checks always gate playback independently.
#[derive(Clone, PartialEq, Eq)]
struct QueryKey {
    bucket: (i64, i64),
    data_version: u64,
    refresh_id: u64,
    window: Interval,
    fixture_enabled: bool,
    follow_revision: u64,
    parental_revision: (u64, u64, u64),
    fixtures: Vec<(
        LeagueKey,
        Option<i64>,
        iptv_runtime::sports::fixtures::FixtureCoverage,
    )>,
}

#[allow(clippy::too_many_arguments)]
fn query_key(
    runtime: &iptv_runtime::Runtime,
    window: Interval,
    now: i64,
    bucket: (i64, i64),
    data_version: u64,
    refresh_id: u64,
    fixture_enabled: bool,
    follow_revision: u64,
) -> QueryKey {
    let fixtures = if fixture_enabled {
        runtime
            .sports_fixture_windows(window)
            .into_iter()
            .map(|fixture_window| {
                let snap = runtime.cached_sports_fixtures(&fixture_window, now);
                (
                    fixture_window.league().clone(),
                    snap.observed_at,
                    snap.coverage,
                )
            })
            .collect()
    } else {
        Vec::new()
    };
    QueryKey {
        bucket,
        data_version,
        refresh_id,
        window,
        fixture_enabled,
        follow_revision,
        parental_revision: runtime.parental_access_revision(),
        fixtures,
    }
}

/// How a snapshot is published.
#[derive(Clone, Copy)]
struct PublishMode {
    watch_enabled: bool,
    /// The guide read passed its cutoff: keep the options already known.
    keep_known_options: bool,
    /// The read that gave the snapshot; 0 when it belongs to none.
    request: u64,
}

fn publish_snapshot(
    store: SportsStore,
    index: Signal<Option<Rc<SportsSnapshot>>>,
    runtime: &iptv_runtime::Runtime,
    snapshot: SportsSnapshot,
    window: Interval,
    now: i64,
    mode: PublishMode,
) {
    let watch_enabled = mode.watch_enabled;
    let mut replay_until = std::collections::BTreeMap::new();
    let options = snapshot
        .options
        .iter()
        .map(|choice| {
            let in_schedule = watch_enabled && runtime.sports_option_in_current_schedule(choice);
            let replay = if in_schedule {
                runtime.sports_replay_until(choice, now)
            } else {
                None
            };
            if let Some(until) = replay {
                replay_until
                    .entry(choice.option.event.clone())
                    .or_insert_with(Vec::new)
                    .push((choice.option.channel.clone(), choice.option.airing, until));
            }
            Choice {
                option: choice.option.clone(),
                source: choice.source_name().to_owned(),
                in_schedule,
                start_over: replay.is_some(),
                plays: snapshot.channel_plays(&choice.option.channel),
                number: runtime
                    .sports_option_current_row(choice)
                    .map(|row| runtime.schedule().channel_number(row)),
                listing: choice.listing_title().map(str::to_owned),
            }
        })
        .collect();
    let published = Snapshot {
        events: snapshot.events.clone(),
        programme_teams: Default::default(),
        links: snapshot.links.clone(),
        options,
        request: mode.request,
        guide: snapshot.coverage,
        complete_fixture_windows: snapshot.complete_fixture_windows().clone(),
        fixture_leagues: runtime
            .sports_fixture_windows(window)
            .into_iter()
            .map(|window| window.league().clone())
            .collect(),
        fixture_status: snapshot.fixture_coverage,
        reminder_events: snapshot
            .reminder_event_keys()
            .into_iter()
            .cloned()
            .collect(),
        official_reminder_times: snapshot
            .events
            .iter()
            .filter_map(|event| match snapshot.reminder_time(event) {
                Some(ReminderTime::Kickoff(time)) => Some((event.key.clone(), time)),
                _ => None,
            })
            .collect(),
        fixture_events: snapshot.fixture_event_keys().clone(),
        fresh_fixture_events: snapshot.fresh_fixture_event_keys().clone(),
        fixture_completions: snapshot
            .events
            .iter()
            .filter_map(|event| Some((event.key.clone(), snapshot.fixture_completion(&event.key)?)))
            .collect(),
        replay_until,
        cup_airings: snapshot
            .follows
            .teams
            .iter()
            .filter_map(|team| {
                let airings = snapshot.guide_cup_airings(team);
                (!airings.is_empty()).then(|| (team.clone(), airings.to_vec()))
            })
            .collect(),
        suppressed_fixtures: snapshot.suppressed_fixtures().to_vec(),
        feed_rules: snapshot.feed_rules.clone(),
        detected_channels: snapshot.detected_team_channels(),
        team_feeds: snapshot.team_feeds.clone(),
        broadcast_networks: snapshot
            .events
            .iter()
            .filter_map(|event| {
                let names = snapshot
                    .broadcast_networks(&event.key)
                    .iter()
                    .filter(|name| !iptv_presentation::sports::looks_scored(name))
                    .map(String::as_str)
                    .collect::<Vec<_>>();
                (!names.is_empty()).then(|| (event.key.clone(), names.join(" · ")))
            })
            .collect(),
        fixture_labels: snapshot
            .events
            .iter()
            .filter_map(|event| {
                snapshot
                    .fixture_event_label(&event.key)
                    .map(|label| (event.key.clone(), label.to_owned()))
            })
            .collect(),
        venue_roles: snapshot
            .events
            .iter()
            .filter_map(|event| {
                let roles = snapshot.venue_roles(&event.key).try_into().ok()?;
                Some((event.key.clone(), roles))
            })
            .collect(),
        follows: snapshot.follows.clone(),
        directory: store.snapshot().directory.clone(),
    };
    let mut published = published;
    let mut snapshot = snapshot;
    if mode.keep_known_options {
        // The read passed its cutoff or truncated its scan: the options, links,
        // replays, and any guide-only events from unscanned channels stay until
        // a newer read replaces them, and SearchIndex keeps the backing
        // SportsOptions so OK/Watch still works.
        let known = store.snapshot();
        for event in &known.events {
            if !published.events.iter().any(|e| e.key == event.key) {
                published.events.push(event.clone());
            }
        }
        published.events.sort_by(|a, b| {
            (a.interval.is_none(), a.interval, &a.key).cmp(&(
                b.interval.is_none(),
                b.interval,
                &b.key,
            ))
        });
        published.options = known.options.clone();
        published.replay_until = known.replay_until.clone();
        published.links = known.links.clone();
        if let Some(previous) = index.get_untracked() {
            for event in &previous.events {
                if !snapshot.events.iter().any(|e| e.key == event.key) {
                    snapshot.events.push(event.clone());
                }
            }
            snapshot.events.sort_by(|a, b| {
                (a.interval.is_none(), a.interval, &a.key).cmp(&(
                    b.interval.is_none(),
                    b.interval,
                    &b.key,
                ))
            });
            snapshot.options = previous.options.clone();
            snapshot.links = previous.links.clone();
        }
    } else if snapshot.guide_read_failed() {
        // The background re-read failed too: keep the known channel rows visible
        // with Stale status (matching `store.publish(None)` without fixtures)
        // instead of wiping them to "Not on your channels", while leaving
        // `snapshot.options` empty so unverified options cannot admit playback.
        let known = store.snapshot();
        if !known.options.is_empty() {
            published.links = known.links.clone();
            published.options = known
                .options
                .iter()
                .cloned()
                .map(|mut choice| {
                    choice.start_over = false;
                    if matches!(
                        choice.option.status,
                        iptv_core::sports::WatchStatus::Confirmed
                            | iptv_core::sports::WatchStatus::Possible
                    ) {
                        choice.option.status = iptv_core::sports::WatchStatus::Stale;
                    }
                    choice
                })
                .collect();
        }
    }
    store.publish(Some(published));
    index.set(Some(Rc::new(snapshot)));
}

enum ReminderOutcome {
    Added(Reminder, LeagueKey, ReminderTime),
    Canceled(Vec<iptv_core::sports::reminders::ReminderKey>),
}

fn apply_reminder_edit(
    ui: Owner,
    reminders: Signal<Vec<Reminder>>,
    permission: reminder_permission::Permission,
    saved: Result<ReminderOutcome, iptv_runtime::Error>,
) {
    use crate::wiring::runtime_events::sports_reminders::{close, refresh};

    match saved {
        Ok(ReminderOutcome::Added(reminder, league, time)) => {
            let key = reminder.key.clone();
            let lead = reminder.lead_seconds;
            reminders.update(|prefs| {
                prefs.retain(|pref| pref.key != reminder.key);
                prefs.push(reminder);
            });
            if !crate::wiring::runtime_events::sports_reminders::saved_in_app(&league, time, lead) {
                permission.saved(ui, reminders, key, league, time);
            }
            refresh(ui);
        }
        Ok(ReminderOutcome::Canceled(keys)) => {
            for key in &keys {
                close(key);
            }
            reminders.update(|prefs| prefs.retain(|pref| !keys.contains(&pref.key)));
            refresh(ui);
        }
        Err(error) => {
            use crate::kit::i18n::tr;
            let message = if error.sports_reminder_limit() {
                tr("You have 128 active Sports reminders. Remove one to add another.")
            } else {
                tr("Could not save Sports reminder")
            };
            crate::kit::toast::notify(message);
        }
    }
}

/// The published choice behind `option`, with its evidence, for
/// admission (`sports_tune`). None once a newer snapshot dropped it.
pub(crate) fn choice_for(ui: Owner, option: &WatchOption) -> Option<SportsOption> {
    let SearchIndex(index) = ui.run(use_context::<SearchIndex>)?;
    untracked(|| find_choice(index, option))
}

/// A viewer's answer to a guide listing doesn't create guide proof.
fn watch_saved_listing(ui: Owner, option: WatchOption, now: i64) -> bool {
    if !option.airing.contains(now)
        || !untracked(|| {
            crate::root::sports_watch::is_confirmed(ui, &option.event, &option.channel)
        })
    {
        return false;
    }
    let runtime = crate::wiring::runtime_owner::runtime();
    let Some(row) = runtime.sports_guide_channel(&option, &*runtime.schedule()) else {
        return false;
    };
    crate::root::sports_watch::watch_guide_listing(ui, option, row, None);
    true
}

/// Watches a panel's channel row full screen at once, through the one
/// path a game takes (`sports_watch`): a verified airing goes through the
/// Sports admission; a channel that may be showing the game tunes like any
/// Live TV channel, PIN and all, and the "Is this…?" card asks about it.
fn watch_now(
    ui: Owner,
    owner: Stored<Option<SportsStore>>,
    index: Signal<Option<Rc<SportsSnapshot>>>,
    watch_enabled: bool,
    option: WatchOption,
    action: PlaybackIntent,
) {
    use crate::root::sports_watch::{From, watch, watch_possible};
    if !watch_enabled {
        return;
    }
    let Some(choice) = find_choice(index, &option) else {
        if action == PlaybackIntent::Live {
            watch_saved_listing(ui, option, now_unix());
        }
        return;
    };
    // By the fixture, not the channel's listing, which may already have
    // started.
    let now = now_unix();
    let (event, kickoff) = index.with(|index| {
        index
            .as_ref()
            .and_then(|index| index.events.iter().find(|event| event.key == option.event))
            .map_or((EventStatus::Unknown, None), |event| {
                (event.status, event.interval.map(Interval::start))
            })
    });
    let press = channel_row::press(
        action == PlaybackIntent::Live,
        option.status,
        option.confirms_live(&option.event, now),
        event,
        kickoff,
        now,
    );
    match press {
        Press::BeforeKickoff | Press::ChannelOnly => {
            // The channel now, as any channel plays (PIN and all). The game
            // is not on it, so it is not watched as one.
            let runtime = crate::wiring::runtime_owner::runtime();
            if let Some(row) = runtime.sports_option_current_row(&choice) {
                crate::root::sports_watch::leave_pending(
                    ui,
                    crate::root::sports_watch::Next::HandOffThenTune(row),
                );
            }
        }
        Press::Game => {
            let key = option.event.clone();
            watch(
                ui,
                choice,
                match action {
                    PlaybackIntent::Live => SportsPlaybackAction::WatchLive,
                    PlaybackIntent::StartOver => SportsPlaybackAction::StartOver,
                },
                From::Panel,
                move || {
                    if let Some(Some(store)) = owner.try_with(|value| *value) {
                        store.show_details(key, true);
                        store.reload();
                    }
                },
            );
        }
        Press::Possible => {
            watch_possible(ui, option, From::Panel);
        }
    }
}

/// Opens a game's panel over whatever is showing, video included. Returns
/// `false` when Sports is off or the game is no longer listed.
///
/// The full-screen Sports controls call this for the playing game.
pub(crate) fn open_game_panel(ui: Owner, event: &EventKey) -> bool {
    let Some(store) = store(ui) else {
        return false;
    };
    if store.event(event).is_none() {
        return false;
    }
    crate::root::menu::open_sports(
        ui,
        iptv_presentation::sports::Panel::Game {
            event: event.clone(),
            team: None,
            channel_page: 0,
        },
        true,
    )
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

/// Offers recording only for a verified program airing on the current guide.
fn sports_recordable(ui: Owner, choice: &SportsOption) -> bool {
    let owner = crate::wiring::runtime_owner::runtime();
    let at = crate::kit::clock::wall_unix();
    let Some((origin, now)) = sports_origin(&owner, choice, at) else {
        return false;
    };
    crate::root::recordings::details_can_record(ui, origin, now)
}

/// Whether the Sports origin that started a recording is still active on `ui`
/// (live owner, and either the Sports hub is visible or the same fullscreen
/// session still has an enabled Sports store).
fn sports_recording_still_here(ui: Owner, fullscreen_session: Option<u64>) -> bool {
    if !ui.is_live() {
        return false;
    }
    ui.run(|| match fullscreen_session {
        Some(session) => {
            crate::root::chrome::mode_untracked(ui) == crate::ViewMode::Fullscreen
                && store(ui).is_some()
                && crate::playback::player::main_session(ui) == Some(session)
        }
        None => visible(ui),
    })
}

/// Sends a verified game to the regular recorder and keeps its airing check
/// attached to the existing parental continuation.
fn record_sports(ui: Owner, choice: SportsOption) {
    let fullscreen_session = if crate::root::menu::is_sports_program_details(ui) {
        let Some(session) = crate::playback::player::main_session(ui) else {
            return;
        };
        Some(session)
    } else {
        None
    };
    let owner = crate::wiring::runtime_owner::runtime();
    let now = crate::kit::clock::wall_unix();
    let Some(target) = owner.sports_recording_target(&choice) else {
        crate::kit::toast::notify(tr("Channel unavailable"));
        return;
    };
    let request = owner.revalidate_sports(choice.clone(), now, InspectionControl::default());
    crate::wiring::tasks::spawn_in_app(async move {
        let Ok(admission) = request.await else {
            if ui.is_live() {
                ui.run(|| crate::kit::toast::notify(tr("Channel unavailable")));
            }
            return;
        };
        #[cfg(feature = "test-support")]
        let test_owner = Rc::clone(&owner);
        let valid_origin = move || {
            if !sports_recording_still_here(ui, fullscreen_session) {
                return None;
            }
            let now = crate::kit::clock::wall_unix();
            let (origin, minute) = sports_origin(&owner, &choice, now)?;
            (owner.sports_live_row(&admission, now).ok() == Some(origin.channel)
                && crate::root::recordings::details_can_record(ui, origin, minute))
            .then_some(origin)
        };
        if let Some(origin) = valid_origin() {
            ui.run(|| {
                crate::root::recordings::record_airing(
                    ui,
                    target,
                    Rc::new(move || valid_origin() == Some(origin)),
                );
            });
        } else {
            // Let a retune test observe the refusal before checking the job store.
            #[cfg(feature = "test-support")]
            test_owner
                .wait_boundary_hold("sports_recording", "origin_declined")
                .await;
        }
    });
}

fn sports_origin(
    owner: &iptv_runtime::Runtime,
    choice: &SportsOption,
    now: i64,
) -> Option<(iptv_presentation::menu::Origin, i32)> {
    let occurrence =
        owner.sports_recording_occurrence(choice, now, crate::kit::clock::shown_secs)?;
    Some((
        iptv_presentation::menu::Origin {
            channel: occurrence.row,
            program_start: occurrence.program_start,
        },
        occurrence.now_minute,
    ))
}

#[cfg(test)]
mod watch_now_tests;

#[cfg(test)]
pub(super) fn provide_test_hub(store: SportsStore) {
    provide_context(SportsPreference {
        enabled: signal(true),
        watch_enabled: true,
    });
    provide_context(store);
}

#[cfg(test)]
mod one_game_tests {
    use super::*;
    use iptv_core::sports::EventKey;
    use iptv_core::sports::identity::EventLinks;
    use iptv_core::sports::reminders::ReminderKey;

    #[test]
    fn live_saved_club_precedes_other_live_leagues_and_ties_stay_stable() {
        use iptv_core::sports::{Event, Team, TeamKey};

        let slot = Interval::new(100, 200).unwrap();
        let mut snapshot = Snapshot::default();
        snapshot.follows.teams.insert(TeamKey("club:red".into()));
        snapshot.follows.leagues.insert(LeagueKey("saved".into()));
        snapshot.follows.leagues.insert(LeagueKey("final".into()));
        let mut windows = Vec::new();
        for name in ["first", "final", "second", "saved", "club"] {
            let league = LeagueKey(name.into());
            windows.push(FixtureWindow::new(league.clone(), slot).unwrap());
            snapshot.events.push(Event {
                key: EventKey(name.into()),
                league,
                participants: vec![Team {
                    key: TeamKey(format!("{name}:red")),
                    name: "Red".into(),
                    initials: "R".into(),
                    short_name: None,
                }],
                interval: Some(slot),
                status: if name == "final" {
                    EventStatus::Final
                } else {
                    EventStatus::Scheduled
                },
                scores: None,
            });
        }
        prioritize_refreshes(&mut windows, &snapshot, 100);
        assert_eq!(
            windows
                .iter()
                .map(|w| w.league().0.as_str())
                .collect::<Vec<_>>(),
            ["club", "saved", "first", "second", "final"]
        );
    }

    fn reminder(key: &str, event: &str) -> Reminder {
        Reminder {
            key: ReminderKey(key.into()),
            event: EventKey(event.into()),
            lead_seconds: 120,
            revision: 1,
        }
    }

    /// Cancelling one reminder on a merged game cancels every reminder on it,
    /// whichever listing it was saved on, and none on another game. Pure table
    /// (no clock, wait or shared state: docs/test-stability.md categories
    /// 1-11 do not apply).
    #[test]
    fn cancelling_a_reminder_takes_every_reminder_on_the_same_game() {
        let prefs = [
            reminder("pref-other", "game-other"),
            reminder("pref-alias", "game-alias"),
            reminder("pref-canonical", "game-canonical"),
        ];
        let links = EventLinks::default().with_projection(
            [(
                EventKey("game-alias".into()),
                EventKey("game-canonical".into()),
            )]
            .into(),
        );
        let both = Some(vec![
            ReminderKey("pref-alias".into()),
            ReminderKey("pref-canonical".into()),
        ]);
        for asked in ["pref-alias", "pref-canonical"] {
            assert_eq!(
                reminders_on_one_game(&links, &prefs, &ReminderKey(asked.into())),
                both,
                "asked as {asked}"
            );
        }
        assert_eq!(
            reminders_on_one_game(&links, &prefs, &ReminderKey("pref-other".into())),
            Some(vec![ReminderKey("pref-other".into())])
        );
        assert_eq!(
            reminders_on_one_game(&links, &prefs, &ReminderKey("pref-missing".into())),
            None
        );
    }

    #[test]
    fn absent_or_disabled_sports_preserves_key_and_back_defaults() {
        use nsh_core::element::{Runtime, create_root};

        let rt = Runtime::default();
        let _entered = rt.enter();
        let (owner, ()) = create_root(|| {
            let ui = Owner::current();
            // No SportsPreference or SportsStore installed.
            assert!(!watch_notice_allowed(ui));
            assert!(back(ui));
            key(ui, iptv_nav::Action::MoveDown);

            // SportsPreference present but disabled: store(ui) stays None.
            provide_context(SportsPreference {
                enabled: signal(false),
                watch_enabled: false,
            });
            assert!(!watch_notice_allowed(ui));
            assert!(back(ui));
            key(ui, iptv_nav::Action::Back);
            assert_eq!(
                panel_choose(
                    ui,
                    &Panel::CandidatesExhausted(EventKey("disabled-event".into())),
                    iptv_presentation::menu::SportsItem::Guide,
                ),
                iptv_presentation::sports::PanelOutcome::Close
            );
            assert_eq!(
                panel_choose(
                    ui,
                    &Panel::CandidatesExhausted(EventKey("disabled-event".into())),
                    iptv_presentation::menu::SportsItem::LiveGames,
                ),
                iptv_presentation::sports::PanelOutcome::Close
            );
        });
        owner.dispose();
    }

    #[test]
    fn panel_choose_exhausted_guards_stale_event_and_routes_live_games_without_stopping() {
        use iptv_presentation::menu::SportsItem;
        use iptv_presentation::sports::PanelOutcome;

        crate::stores::fakes::playback_controllers_tests::with_fixture(|fx| {
            let ui = fx.owner;
            let event = EventKey("exhausted-game".into());
            let other = EventKey("other-game".into());
            crate::root::player::command(
                ui,
                crate::root::player::PlayerCommand::SetPlaying(Some(0)),
            );

            // Stale/unmatched event on Guide must not stop surface 0.
            assert_eq!(
                panel_choose(ui, &Panel::CandidatesExhausted(other), SportsItem::Guide),
                PanelOutcome::Close
            );
            assert_eq!(crate::root::player::playing_untracked(ui), Some(0));

            // LiveGames must not stop surface 0 and still returns Close.
            assert_eq!(
                panel_choose(
                    ui,
                    &Panel::CandidatesExhausted(event),
                    SportsItem::LiveGames,
                ),
                PanelOutcome::Close
            );
            assert_eq!(crate::root::player::playing_untracked(ui), Some(0));
            fx.dispose();
        });
    }

    #[test]
    fn sports_recording_still_here_checks_owner_liveness_and_enabled_sports_store() {
        use crate::stores::fakes::playback_controllers_tests::{
            FixtureStores,
            seeded::{SeedOptions, run_seeded_async},
        };
        use crate::stores::sports::Hooks;

        run_seeded_async(SeedOptions::default(), |env| {
            Box::pin(async move {
                let fx = FixtureStores::new(Rc::clone(&env.runtime));
                let ui = fx.owner;
                // Enter Fullscreen and start a main player session.
                crate::root::chrome::apply(
                    ui,
                    crate::root::chrome::ChromeCommand::ApplyMode(
                        crate::kit::mode::Action::EnterFullscreen,
                    ),
                );
                let mut session = 0;
                fx.player
                    .main()
                    .health
                    .update(|h| session = h.start(true, 1_000));
                assert_eq!(crate::playback::player::main_session(ui), Some(session));

                // Missing SportsStore on the same fullscreen session -> false.
                assert!(
                    !sports_recording_still_here(ui, Some(session)),
                    "missing SportsStore on same fullscreen session must decline"
                );

                // Provide SportsStore with enabled=true -> positive control true.
                let enabled = ui.run(|| {
                    let enabled = signal(true);
                    let sports_store = SportsStore::new(
                        Hooks::default(),
                        SurfacesStore::new(),
                        0,
                        Interval::new(0, 1).unwrap(),
                        Interval::new(0, 1).unwrap(),
                    );
                    provide_context(SportsPreference {
                        enabled,
                        watch_enabled: true,
                    });
                    provide_context(sports_store);
                    enabled
                });
                assert!(
                    sports_recording_still_here(ui, Some(session)),
                    "positive control: same fullscreen session with enabled SportsStore is valid"
                );

                // Disabling Sports on the exact same fullscreen session -> false.
                enabled.set(false);
                assert!(
                    !sports_recording_still_here(ui, Some(session)),
                    "disabled SportsStore on same fullscreen session must decline"
                );

                // Re-enable, then dispose Owner -> both fullscreen and hub return false
                // without panicking or touching disposed UI state.
                enabled.set(true);
                assert!(sports_recording_still_here(ui, Some(session)));
                fx.dispose();
                assert!(!ui.is_live());
                assert!(!sports_recording_still_here(ui, Some(session)));
                assert!(!sports_recording_still_here(ui, None));
            })
        });
    }
}
