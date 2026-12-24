//! Feature store for the search screen (channels, programs, movies/shows, and
//! sports tabs, recent searches, debounced queries, multiview "Search and add"
//! picker, and the shared cross-window program index).

include!("search/vod.rs");

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;
use std::time::Duration;

use crate::Playback;
use iptv_epg::UnixTime;
use iptv_nav::Action;
use iptv_presentation::menu::Origin;
use iptv_presentation::search::{
    Focus, Phase, ResultId, ResultPolicy, ResultSelection as Outcome, SearchAction, SearchEffect,
    SearchState, SportsHit, Tab, select_result,
};
use iptv_search::{ChannelHit, ChannelId, ProgramHit, ProgramIndex, SearchHistory};
use nsh_core::prelude::*;

use crate::stores::ports::{BoxFuture, KeyboardPort, NoticePort, StoreNotice, TaskPort};
use crate::stores::surfaces::{Surface, SurfacesStore};

/// Typing pause before a search runs.
const DEBOUNCE: Duration = Duration::from_millis(200);
pub(crate) const LIMIT: usize = 200;

/// Whether program search can run on the current guide data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ProgramSearch {
    /// No readable EPG behind the current schedule.
    Unavailable,
    Building,
    Ready,
}

/// View projection for the Movies & Shows search tab and result list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct VodView {
    pub(crate) offered: bool,
    pub(crate) active: bool,
    pub(crate) count: usize,
    pub(crate) focused_index: Option<usize>,
}

/// The open search screen state.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SearchScreen {
    pub(crate) state: SearchState,
    #[cfg(feature = "mixed-screens")]
    pub(crate) clear_revision: u32,
    // Only explicit interaction since the last save, never the displayed
    // snapshot. One clear invalidates pending edits in every window.
    history_epoch: (u64, u64),
    edits: SearchHistory,
    replay: Option<Rc<()>>,
    pub(crate) programs: ProgramSearch,
    /// Movie and show title search results and tab focus.
    pub(crate) vod: VodResultsState,
    /// Picking a channel for multiview (Search and add).
    pub(crate) pick: bool,
    scope: SearchScope,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SearchScope {
    Library,
    Sports,
}

/// Shared registry of every live window's [`SearchStore`] (keyed by player
/// surface: 0 is the main window), coordinating the one shared program index.
#[derive(Clone, Default)]
pub(crate) struct SearchRegistry(Rc<RefCell<Vec<(usize, SearchStore)>>>);

impl SearchRegistry {
    #[cfg(test)]
    pub(crate) fn new() -> Self {
        Self::default()
    }

    fn register(&self, surface: usize, store: SearchStore) {
        let mut windows = self.0.borrow_mut();
        windows.retain(|(s, _)| *s != surface);
        windows.push((surface, store));
    }

    /// A window's late cleanup keeps the store that took over its surface.
    fn unregister(&self, surface: usize, owner: Owner) {
        self.0
            .borrow_mut()
            .retain(|(s, store)| *s != surface || store.owner != owner);
    }

    // A merge can supersede a pending startup load. Whichever response
    // first establishes the baseline can fill untouched screens.
    fn fill_empty_history(&self, port: &dyn SearchPort) {
        let epoch = port.search_history_epoch();
        for store in self.open_stores() {
            if store.owner.is_live() && untracked(|| store.show_history()) {
                store.screen.update(|screen| {
                    if let Some(screen) = screen
                        && screen.history_epoch == epoch
                        && screen.state.history().is_empty()
                    {
                        *screen.state.history_mut() = SearchHistory::from_list(
                            port.search_history(),
                            SearchHistory::DEFAULT_CAPACITY,
                        );
                    }
                });
            }
        }
    }

    fn open_stores(&self) -> Vec<SearchStore> {
        self.0
            .borrow()
            .iter()
            .map(|(_, store)| *store)
            .filter(|store| store.is_mounted_untracked())
            .collect()
    }
}

/// The remote's action on the search screen.
fn key_action(state: &SearchState, action: Action) -> Option<SearchAction> {
    Some(match action {
        Action::MoveUp => SearchAction::Up,
        Action::MoveDown => SearchAction::Down,
        Action::MoveLeft => SearchAction::Left,
        Action::MoveRight => SearchAction::Right,
        Action::Select
            if *state.focus() == Focus::Input
                && (state.phase() == Phase::Idle || !state.keyboard_visible()) =>
        {
            SearchAction::ShowKeyboard
        }
        Action::Select => SearchAction::Ok,
        Action::Back => SearchAction::Back,
        Action::Digit(d) => SearchAction::Type(format!("{}{d}", state.query())),
        _ => return None,
    })
}

/// The guide minute a time is displayed at (as the guide rounds).
pub(crate) fn display_minute(t: UnixTime, epoch: UnixTime) -> i32 {
    iptv_core::guide::minute_in(epoch, t)
}

/// Narrow runtime and host port for [`SearchStore`].
pub(crate) trait SearchPort {
    fn is_desktop(&self) -> bool;
    fn search_history(&self) -> Vec<String>;
    fn search_history_epoch(&self) -> (u64, u64);
    fn load_search_history(&self) -> BoxFuture<Result<bool, ()>>;
    fn clear_search_history(&self) -> BoxFuture<Result<(), ()>>;
    /// True if the merge or its readback supplied a previously unknown history.
    fn merge_search_history(&self, edits: SearchHistory) -> BoxFuture<bool>;
    fn prepare_search_channels(&self, version: u64);
    fn has_program_source(&self) -> bool;
    fn has_program_index(&self) -> bool;
    fn has_program_entries(&self) -> bool {
        self.has_program_index()
    }
    fn begin_program_index(&self, version: u64) -> bool;
    fn finish_program_index(&self, version: u64) -> bool;
    fn build_program_index(&self) -> BoxFuture<Result<ProgramIndex, ()>>;
    fn install_program_index(&self, index: ProgramIndex);
    fn release_program_index(&self);
    fn search_channels(
        &self,
        query: &str,
        favorites: &BTreeSet<usize>,
        limit: usize,
    ) -> Vec<ChannelHit>;
    fn search_programs(
        &self,
        query: &str,
        favorites: &BTreeSet<usize>,
        past_without_replay: bool,
        limit: usize,
    ) -> Vec<ProgramHit>;
    fn resolve_result_channel(&self, id: &ChannelId) -> Option<usize>;
    /// Current wall time and archive days for a freshly resolved guide row.
    fn program_timing(&self, channel: usize) -> (UnixTime, u8);
    /// The channel, its number and its name.
    fn channel_info(&self, id: &ChannelId) -> Option<(usize, u32, String)>;
    /// Human-readable playlist/group label for a channel result (never raw keys).
    fn channel_detail(&self, _id: &ChannelId) -> Option<String> {
        None
    }
    fn channel_name(&self, channel: usize) -> String;
    fn guide_epoch(&self) -> UnixTime;
    fn format_clock_minute(&self, minute: i32, now_minute: i32) -> String;
    /// Whether movie/show title search is offered in Library search.
    fn vod_search_offered(&self) -> bool {
        false
    }
    /// Whether a movie/show title is currently visible under active playlist
    /// and parental visibility rules.
    fn vod_title_visible(&self, _key: &iptv_core::vod::Key) -> bool {
        true
    }
    /// Searches visible movie and show titles matching `query`, up to `limit`.
    fn search_vod_titles(
        &self,
        _query: &str,
        _limit: usize,
    ) -> BoxFuture<Result<Vec<VodTitleHit>, ()>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    /// Opens details for a visible movie or show title via existing VOD
    /// authorization and playback flows.
    fn open_vod_title(&self, _key: iptv_core::vod::Key) {}
}

/// Cross-feature hooks needed by [`SearchStore`].
#[derive(Clone)]
#[allow(clippy::type_complexity)]
pub(crate) struct SearchHooks {
    pub(crate) data_version: Rc<dyn Fn() -> u64>,
    pub(crate) show_history: Rc<dyn Fn() -> bool>,
    /// Channels show their numbers (`guide.show_channel_numbers`), observed.
    pub(crate) channel_numbers_shown: Rc<dyn Fn() -> bool>,
    pub(crate) favorites: Rc<dyn Fn() -> BTreeSet<usize>>,
    pub(crate) playing_channel: Rc<dyn Fn() -> Option<usize>>,
    pub(crate) now_minute: Rc<dyn Fn() -> i32>,
    pub(crate) return_to_browse: Rc<dyn Fn()>,
    pub(crate) multiview_list_closed: Rc<dyn Fn()>,
    pub(crate) multiview_picked: Rc<dyn Fn(usize) -> bool>,
    pub(crate) watch: Rc<dyn Fn(usize, Playback)>,
    pub(crate) open_description: Rc<dyn Fn(Origin)>,
    pub(crate) sports_offered: Rc<dyn Fn() -> bool>,
    pub(crate) sports_matches: Rc<dyn Fn(&str) -> Vec<SportsHit>>,
}

struct SearchDeps {
    registry: SearchRegistry,
    port: Rc<dyn SearchPort>,
    tasks: Rc<dyn TaskPort>,
    notices: Rc<dyn NoticePort>,
    keyboard: Rc<dyn KeyboardPort>,
    surfaces: SurfacesStore,
    hooks: SearchHooks,
}

/// Per-window store for the search screen.
#[derive(Clone, Copy)]
pub(crate) struct SearchStore {
    owner: Owner,
    screen: Signal<Option<SearchScreen>>,
    debounce_generation: Stored<u64>,
    vod_generation: Stored<u64>,
    #[cfg(feature = "mixed-screens")]
    clear_revision: Stored<u32>,
    /// Whether the screen is open under another surface, so that being on
    /// top again is a return to resume, not a first opening.
    covered: Stored<bool>,
    deps: Stored<SearchDeps>,
    /// Times the window's data-changed effect has called `on_data_changed`.
    #[cfg(test)]
    data_checks: Stored<usize>,
}

impl SearchStore {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        surface: usize,
        registry: SearchRegistry,
        port: impl SearchPort + 'static,
        tasks: impl TaskPort + 'static,
        notices: impl NoticePort + 'static,
        keyboard: impl KeyboardPort + 'static,
        surfaces: SurfacesStore,
        hooks: SearchHooks,
    ) -> Self {
        let store = Self {
            owner: Owner::current(),
            screen: signal(None),
            debounce_generation: stored(0),
            vod_generation: stored(0),
            #[cfg(feature = "mixed-screens")]
            clear_revision: stored(0),
            covered: stored(false),
            #[cfg(test)]
            data_checks: stored(0),
            deps: stored(SearchDeps {
                registry: registry.clone(),
                port: Rc::new(port),
                tasks: Rc::new(tasks),
                notices: Rc::new(notices),
                keyboard: Rc::new(keyboard),
                surfaces,
                hooks,
            }),
        };
        registry.register(surface, store);
        effect(move || store.observe_surfaces());
        let cleanup_port = store.port();
        let cleanup_registry = registry;
        cleanup(move || {
            cleanup_registry.unregister(surface, store.owner);
            if surface != 0 && cleanup_registry.open_stores().is_empty() {
                cleanup_port.release_program_index();
            }
        });
        store
    }

    fn port(&self) -> Rc<dyn SearchPort> {
        self.deps.with(|d| Rc::clone(&d.port))
    }

    fn tasks(&self) -> Rc<dyn TaskPort> {
        self.deps.with(|d| Rc::clone(&d.tasks))
    }

    fn notices(&self) -> Rc<dyn NoticePort> {
        self.deps.with(|d| Rc::clone(&d.notices))
    }

    fn keyboard(&self) -> Rc<dyn KeyboardPort> {
        self.deps.with(|d| Rc::clone(&d.keyboard))
    }

    fn surfaces(&self) -> SurfacesStore {
        self.deps.with(|d| d.surfaces)
    }

    /// The screen follows its place in the open surfaces: opened by a push
    /// (from the Sports hub), closed when removed, and back where it was when
    /// what covered it is gone.
    fn observe_surfaces(&self) {
        let surfaces = self.surfaces();
        let listed = surfaces.contains(&Surface::Search);
        let on_top = surfaces.is_top(&Surface::Search);
        let from_sports = surfaces.below(&Surface::Search) == Some(Surface::Sports);
        untracked(|| {
            if !self.owner.is_live() {
                return;
            }
            let mounted = self.screen.with_untracked(Option::is_some);
            match (mounted, listed) {
                (false, true) => {
                    self.covered.replace(false);
                    self.open_scoped(if from_sports {
                        SearchScope::Sports
                    } else {
                        SearchScope::Library
                    });
                }
                (true, false) => {
                    self.covered.replace(false);
                    self.close();
                }
                (true, true) if !on_top => {
                    self.covered.replace(true);
                }
                (true, true) => {
                    if self.covered.replace(false) {
                        self.resume();
                    }
                }
                (false, false) => {
                    self.covered.replace(false);
                }
            }
        });
    }

    fn hooks(&self) -> SearchHooks {
        self.deps.with(|d| d.hooks.clone())
    }

    pub(crate) fn registry(&self) -> SearchRegistry {
        self.deps.with(|d| d.registry.clone())
    }

    fn is_mounted_untracked(&self) -> bool {
        self.owner.is_live() && self.screen.with_untracked(Option::is_some)
    }

    fn load_history(&self) -> SearchHistory {
        let list = self.port().search_history();
        SearchHistory::from_list(list, SearchHistory::DEFAULT_CAPACITY)
    }

    fn release_unless_open(&self) {
        if self.registry().open_stores().is_empty() {
            self.port().release_program_index();
        }
    }

    fn set_programs(&self, status: ProgramSearch) {
        if !self.owner.is_live() {
            return;
        }
        self.screen.update(|s| {
            if let Some(s) = s {
                s.programs = status;
                let offered = !s.pick
                    && s.scope == SearchScope::Library
                    && status != ProgramSearch::Unavailable;
                s.state.set_filter_offered(offered);
            }
        });
    }

    /// Reads the recent searches from the store on startup.
    pub(crate) fn load_saved_history(&self) {
        let fut = self.refresh_saved_history();
        self.tasks().spawn(fut);
    }

    pub(crate) fn refresh_saved_history(&self) -> BoxFuture<()> {
        let port = self.port();
        let registry = self.registry();
        let loaded = port.load_search_history();
        Box::pin(async move {
            if !matches!(loaded.await, Ok(true)) {
                return;
            }
            registry.fill_empty_history(&*port);
        })
    }

    pub(crate) fn clear_history(&self) {
        let notices = self.notices();
        let saved = self.port().clear_search_history();
        self.screen.update(|screen| {
            if let Some(screen) = screen {
                *screen.state.history_mut() = SearchHistory::default();
                screen.edits.clear();
            }
        });
        let store = *self;
        self.tasks().spawn(Box::pin(async move {
            if saved.await.is_err() && store.owner.is_live() {
                notices.notify(StoreNotice::SearchHistoryClearFailed);
            }
        }));
    }

    fn save_history(&self) {
        let port = self.port();
        let epoch = port.search_history_epoch();
        let mut edits = SearchHistory::default();
        self.screen.update(|screen| {
            if let Some(screen) = screen {
                let pending = std::mem::take(&mut screen.edits);
                if screen.history_epoch == epoch {
                    edits = pending;
                }
            }
        });
        if !edits.is_empty() {
            let saved = port.merge_search_history(edits);
            let registry = self.registry();
            self.tasks().spawn(Box::pin(async move {
                if saved.await {
                    registry.fill_empty_history(&*port);
                }
            }));
        }
    }

    fn prepare(&self) {
        if !self.owner.is_live() {
            return;
        }
        if untracked(|| self.sports_only()) {
            return;
        }
        let version = untracked(|| (self.hooks().data_version)());
        let port = self.port();
        port.prepare_search_channels(version);
        if !port.has_program_source() {
            self.set_programs(ProgramSearch::Unavailable);
            return;
        }
        if port.has_program_index() {
            self.set_programs(if port.has_program_entries() {
                ProgramSearch::Ready
            } else {
                ProgramSearch::Unavailable
            });
            return;
        }
        self.set_programs(ProgramSearch::Building);
        let registry = self.registry();
        self.tasks().spawn(Box::pin(async move {
            timer(Duration::from_millis(30)).await;
            if !port.begin_program_index(version) {
                return;
            }
            let index = port.build_program_index().await;
            let current = port.finish_program_index(version);
            let open = registry.open_stores();
            if !current || open.is_empty() {
                return;
            }
            let ready = match index {
                Ok(index) => {
                    let has_entries = index.program_count() > 0;
                    port.install_program_index(index);
                    if has_entries {
                        ProgramSearch::Ready
                    } else {
                        ProgramSearch::Unavailable
                    }
                }
                Err(()) => ProgramSearch::Unavailable,
            };
            for store in open {
                store.set_programs(ready);
                store.search_again();
            }
        }));
    }

    fn run_search(&self, query: &str) {
        if !self.owner.is_live() {
            return;
        }
        let still_current = self.screen.with_untracked(|s| {
            s.as_ref()
                .is_some_and(|s| s.state.phase() != Phase::Idle && s.state.query() == query)
        });
        if !still_current {
            return;
        }
        let (channels, programs) = if untracked(|| self.sports_only()) {
            (Vec::new(), Vec::new())
        } else {
            let favorites = untracked(|| (self.hooks().favorites)());
            let past_without_replay = self
                .screen
                .with_untracked(|s| s.as_ref().is_some_and(|s| s.state.past_without_replay()));
            let port = self.port();
            (
                port.search_channels(query, &favorites, LIMIT),
                port.search_programs(query, &favorites, past_without_replay, LIMIT),
            )
        };
        let sports = if untracked(|| self.sports_offered()) {
            (self.hooks().sports_matches)(query)
        } else {
            Vec::new()
        };
        let vod_offered = untracked(|| self.vod_offered());
        let vod_ticket = self.invalidate_vod_search();
        let mut accepted = false;
        self.screen.update(|s| {
            if let Some(s) = s {
                accepted = s
                    .state
                    .set_results_with_sports(query, channels, programs, sports);
                if !accepted {
                    return;
                }
                if vod_offered {
                    s.vod.begin_search(true);
                } else {
                    s.vod.clear();
                }
            }
        });
        if accepted && vod_offered && !query.trim().is_empty() {
            let query_owned = query.to_owned();
            let port = self.port();
            let search = port.search_vod_titles(&query_owned, LIMIT);
            let store = *self;
            self.tasks().spawn(Box::pin(async move {
                let result = search.await;
                if !store.owner.is_live()
                    || store.vod_generation.with(|current| *current != vod_ticket)
                {
                    return;
                }
                if !port.vod_search_offered() {
                    store.screen.update(|s| {
                        if let Some(s) = s {
                            s.vod.clear();
                        }
                    });
                    return;
                }
                match result {
                    Ok(raw_hits) => {
                        let prepared = prepare_vod_hits(raw_hits, &query_owned, LIMIT, |key| {
                            port.vod_title_visible(key)
                        });
                        store.screen.update(|s| {
                            let Some(s) = s else {
                                return;
                            };
                            if s.pick
                                || s.scope != SearchScope::Library
                                || s.state.phase() == Phase::Idle
                                || s.state.query() != query_owned
                            {
                                return;
                            }
                            let other_tabs_empty = s.state.count(Tab::Channels) == 0
                                && s.state.count(Tab::Programs) == 0
                                && s.state.count(Tab::Sports) == 0;
                            let entered = s.vod.finish_search(prepared, other_tabs_empty);
                            if entered {
                                s.state.apply(SearchAction::KeyboardHidden);
                            }
                        });
                    }
                    Err(()) => {
                        store.screen.update(|s| {
                            if let Some(s) = s
                                && s.state.query() == query_owned
                                && s.state.phase() != Phase::Idle
                            {
                                s.vod.fail_search();
                            }
                        });
                    }
                }
            }));
        }
    }

    pub(crate) fn search_again(&self) {
        if !self.owner.is_live() {
            return;
        }
        let query = self.screen.with_untracked(|s| {
            s.as_ref()
                .filter(|s| s.state.phase() != Phase::Idle)
                .map(|s| s.state.query().to_owned())
        });
        if let Some(q) = query {
            self.run_search(&q);
        }
    }

    // Windows share indexes and history, but only this window can supersede
    // its pending query. Closing also retires it before the screen can reopen.
    fn invalidate_debounce(&self) -> u64 {
        self.debounce_generation.with(|generation| {
            *generation = generation.wrapping_add(1);
            *generation
        })
    }

    fn invalidate_vod_search(&self) -> u64 {
        self.vod_generation.with(|generation| {
            *generation = generation.wrapping_add(1);
            *generation
        })
    }

    #[cfg(feature = "mixed-screens")]
    fn next_clear_revision(&self) -> u32 {
        self.clear_revision.with(|revision| {
            *revision = revision.checked_add(1).expect("search revision exhausted");
            *revision
        })
    }

    fn debounce(&self, query: String) {
        let ticket = self.invalidate_debounce();
        let store = *self;
        self.tasks().spawn(Box::pin(async move {
            timer(DEBOUNCE).await;
            if store.owner.is_live() && store.debounce_generation.with(|current| *current == ticket)
            {
                store.run_search(&query);
            }
        }));
    }

    /// Opens the search screen (or resumes a suspended one).
    pub(crate) fn open(&self) {
        self.open_scoped(SearchScope::Library);
    }

    fn open_scoped(&self, scope: SearchScope) {
        if self
            .screen
            .with_untracked(|screen| screen.as_ref().is_some_and(|screen| screen.scope != scope))
        {
            self.close();
        }
        let mounted = self.screen.with_untracked(Option::is_some);
        if mounted {
            // Back on top: the observer resumes it if it was covered.
            self.surfaces().close(&Surface::Fullscreen);
            self.surfaces().open(Surface::Search);
        } else {
            let history = if untracked(|| self.show_history()) {
                self.load_history()
            } else {
                SearchHistory::default()
            };
            let state = SearchState::new(history);
            self.screen.set(Some(SearchScreen {
                #[cfg(feature = "mixed-screens")]
                clear_revision: self.next_clear_revision(),
                history_epoch: self.port().search_history_epoch(),
                edits: SearchHistory::default(),
                state: if scope == SearchScope::Library {
                    state.with_filter()
                } else {
                    state
                },
                replay: None,
                programs: ProgramSearch::Building,
                vod: VodResultsState::default(),
                pick: false,
                scope,
            }));
            self.surfaces().open(Surface::Search);
            self.prepare();
        }
        (self.hooks().return_to_browse)();
    }

    /// Opens a fresh search screen picking a channel for multiview.
    pub(crate) fn open_to_pick(&self) {
        if self.screen.with_untracked(Option::is_some) {
            self.close();
        }
        let history = if untracked(|| self.show_history()) {
            self.load_history()
        } else {
            SearchHistory::default()
        };
        log::info!("iptv search: picking for multiview");
        self.screen.set(Some(SearchScreen {
            #[cfg(feature = "mixed-screens")]
            clear_revision: self.next_clear_revision(),
            history_epoch: self.port().search_history_epoch(),
            edits: SearchHistory::default(),
            state: SearchState::new(history),
            replay: None,
            programs: ProgramSearch::Building,
            vod: VodResultsState::default(),
            pick: true,
            scope: SearchScope::Library,
        }));
        self.surfaces().open(Surface::Search);
        self.prepare();
    }

    pub(crate) fn close(&self) {
        let picking = self
            .screen
            .with_untracked(|s| s.as_ref().is_some_and(|s| s.pick));
        if picking {
            (self.hooks().multiview_list_closed)();
        }
        self.invalidate_debounce();
        self.invalidate_vod_search();
        self.save_history();
        self.screen.set(None);
        // The screen first: the observer reopens a listed one with no screen.
        self.surfaces().close(&Surface::Search);
        self.surfaces().close(&Surface::Fullscreen);
        self.release_unless_open();
        self.keyboard().dismiss_keyboard();
    }

    pub(crate) fn is_open(&self) -> bool {
        self.screen.with(Option::is_some) && self.surfaces().is_top(&Surface::Search)
    }

    pub(crate) fn picking(&self) -> bool {
        self.screen.with(|s| s.as_ref().is_some_and(|s| s.pick))
    }

    pub(crate) fn sports_only(&self) -> bool {
        self.screen.with(|screen| {
            screen
                .as_ref()
                .is_some_and(|screen| screen.scope == SearchScope::Sports)
        })
    }

    /// A delayed replay belongs to this opening and this selection only.
    pub(crate) fn replay_ticket(&self) -> std::rc::Weak<()> {
        let ticket = Rc::new(());
        self.screen.update(|s| {
            if let Some(s) = s {
                s.replay = Some(ticket.clone());
            }
        });
        Rc::downgrade(&ticket)
    }

    pub(crate) fn replay_admitted(&self) {
        self.cover_with_fullscreen();
    }

    /// Resumes a covered search screen when playback leaves fullscreen.
    pub(crate) fn on_left_fullscreen(&self) {
        if self.owner.is_live() {
            self.surfaces().close(&Surface::Fullscreen);
        }
    }

    pub(crate) fn sports_offered(&self) -> bool {
        !self.picking() && (self.hooks().sports_offered)()
    }

    fn vod_offered(&self) -> bool {
        !self.picking() && !self.sports_only() && self.port().vod_search_offered()
    }

    /// View projection for the Movies & Shows search tab and result list.
    pub(crate) fn vod_view(&self) -> VodView {
        let offered = self.vod_offered();
        if !offered {
            return VodView::default();
        }
        let (active, count, focused_index) = self
            .read_screen(|s| {
                (
                    s.vod.active,
                    s.vod.hits.len(),
                    s.vod.active.then(|| s.vod.focus_index()).flatten(),
                )
            })
            .unwrap_or((false, 0, None));
        VodView {
            offered,
            active,
            count,
            focused_index,
        }
    }

    /// Switches to the Movies & Shows tab when it has visible results.
    pub(crate) fn show_vod_tab(&self) {
        if !untracked(|| self.vod_offered()) {
            return;
        }
        self.screen.update(|s| {
            if let Some(s) = s
                && s.state.phase() != Phase::Idle
                && s.vod.has_results()
            {
                let in_results =
                    matches!(s.state.focus(), Focus::Result(_)) || s.vod.focused.is_some();
                s.vod.activate_tab(in_results);
                s.state.apply(SearchAction::KeyboardHidden);
            }
        });
    }

    /// Picks a visible movie or show title by key and opens it via existing
    /// VOD authorization.
    pub(crate) fn pick_vod_result(&self, key: iptv_core::vod::Key) {
        if !untracked(|| self.vod_offered()) {
            return;
        }
        let port = self.port();
        let mut chosen = None;
        self.screen.update(|s| {
            if let Some(s) = s
                && s.state.phase() != Phase::Idle
            {
                if let Some(selected) = s.vod.pick(&key, |k| port.vod_title_visible(k)) {
                    let query = s.state.query().to_owned();
                    if s.state.history_mut().push(&query) {
                        let epoch = port.search_history_epoch();
                        if s.history_epoch != epoch {
                            s.edits.clear();
                            s.history_epoch = epoch;
                        }
                        s.edits.push(query.trim());
                    }
                    s.state.apply(SearchAction::KeyboardHidden);
                    chosen = Some(selected);
                } else {
                    s.vod.reconcile_visibility(|k| port.vod_title_visible(k));
                }
            }
        });
        if let Some(key) = chosen {
            self.open_vod(key);
        }
    }

    fn open_vod(&self, key: iptv_core::vod::Key) {
        if !self.port().vod_title_visible(&key) {
            self.screen.update(|s| {
                if let Some(s) = s {
                    let port = self.port();
                    s.vod.reconcile_visibility(|k| port.vod_title_visible(k));
                }
            });
            return;
        }
        self.forget_replay();
        self.save_history();
        self.close();
        self.port().open_vod_title(key);
    }

    /// Refreshes indexes and re-runs the query when guide data changes while open.
    pub(crate) fn on_data_changed(&self) {
        #[cfg(test)]
        self.data_checks.with(|checks| *checks += 1);
        if self.owner.is_live() && self.screen.with_untracked(Option::is_some) {
            self.prepare();
            self.search_again();
        }
    }

    pub(crate) fn key(&self, action: Action) {
        let mapped = self.screen.with_untracked(|s| {
            let s = s.as_ref()?;
            if matches!(action, Action::Select) && (s.vod.focused.is_some() || s.vod.tabs_focused) {
                return Some(SearchAction::Ok);
            }
            key_action(&s.state, action)
        });
        if let Some(a) = mapped {
            self.apply(a);
        }
    }

    pub(crate) fn apply(&self, action: SearchAction) {
        let vod_offered = untracked(|| self.vod_offered());
        let mut effect = SearchEffect::None;
        let mut open_vod_key: Option<iptv_core::vod::Key> = None;
        let mut cancel_vod = false;
        let mut cancel_debounce = false;
        self.screen.update(|s| {
            let Some(s) = s else {
                return;
            };
            s.replay = None;
            #[cfg(feature = "mixed-screens")]
            let query = s.state.query().to_owned();
            let port = self.port();
            let record_history =
                |edits: &mut SearchHistory, history_epoch: &mut (u64, u64), text: &str| {
                    let epoch = port.search_history_epoch();
                    if *history_epoch != epoch {
                        edits.clear();
                        *history_epoch = epoch;
                    }
                    edits.push(text);
                };

            let handled = if vod_offered && s.state.phase() != Phase::Idle {
                match &action {
                    SearchAction::ShowTab(_) => {
                        s.vod.deactivate_tab();
                        false
                    }
                    SearchAction::ShowKeyboard => {
                        s.vod.focused = None;
                        s.vod.tabs_focused = false;
                        false
                    }
                    SearchAction::Left | SearchAction::Right
                        if s.vod.focused.is_some()
                            || s.vod.tabs_focused
                            || matches!(s.state.focus(), Focus::Tabs | Focus::Result(_)) =>
                    {
                        let in_results =
                            s.vod.focused.is_some() || matches!(s.state.focus(), Focus::Result(_));
                        let mut tabs: Vec<Option<Tab>> = Vec::with_capacity(4);
                        if s.state.count(Tab::Channels) > 0 {
                            tabs.push(Some(Tab::Channels));
                        }
                        if s.state.count(Tab::Programs) > 0 {
                            tabs.push(Some(Tab::Programs));
                        }
                        if s.vod.has_results() {
                            tabs.push(None); // Movies & Shows
                        }
                        if s.state.count(Tab::Sports) > 0 {
                            tabs.push(Some(Tab::Sports));
                        }
                        if tabs.len() > 1 {
                            let current = if s.vod.active {
                                None
                            } else {
                                Some(s.state.tab())
                            };
                            let idx = tabs.iter().position(|&t| t == current).unwrap_or(0) as isize;
                            let dir = if action == SearchAction::Left { -1 } else { 1 };
                            let next = tabs[(idx + dir).rem_euclid(tabs.len() as isize) as usize];
                            match next {
                                None => {
                                    s.vod.activate_tab(in_results);
                                }
                                Some(tab) => {
                                    s.vod.deactivate_tab();
                                    s.state.apply(SearchAction::ShowTab(tab));
                                    if in_results && !matches!(s.state.focus(), Focus::Result(_)) {
                                        s.state.apply(SearchAction::Ok);
                                    }
                                }
                            }
                            true
                        } else {
                            s.vod.active
                        }
                    }
                    SearchAction::Down if s.vod.active => {
                        if s.vod.focused.is_some() {
                            s.vod.step(1);
                            true
                        } else if s.vod.tabs_focused || *s.state.focus() == Focus::Tabs {
                            s.vod.tabs_focused = false;
                            s.vod.enter_results();
                            true
                        } else if *s.state.focus() == Focus::Input && s.vod.has_results() {
                            s.vod.tabs_focused = true;
                            s.vod.focused = None;
                            true
                        } else {
                            false
                        }
                    }
                    SearchAction::Up if s.vod.active => {
                        if s.vod.focused.is_some() {
                            if s.vod.step(-1) == VodStepOutcome::FocusTabs {
                                s.vod.tabs_focused = true;
                            }
                            true
                        } else if s.vod.tabs_focused || *s.state.focus() == Focus::Tabs {
                            s.vod.tabs_focused = false;
                            s.vod.focused = None;
                            s.state.apply(SearchAction::KeyboardHidden);
                            if *s.state.focus() != Focus::Input {
                                s.state.apply(SearchAction::Back);
                            }
                            true
                        } else {
                            false
                        }
                    }
                    SearchAction::Ok => {
                        if let Some(key) = s.vod.focused.clone() {
                            if port.vod_title_visible(&key) {
                                let q = s.state.query().to_owned();
                                if s.state.history_mut().push(&q) {
                                    record_history(&mut s.edits, &mut s.history_epoch, q.trim());
                                }
                                open_vod_key = Some(key);
                            } else {
                                s.vod.reconcile_visibility(|k| port.vod_title_visible(k));
                            }
                            true
                        } else if s.vod.active
                            && (s.vod.tabs_focused || *s.state.focus() == Focus::Tabs)
                        {
                            s.vod.tabs_focused = false;
                            s.vod.enter_results();
                            true
                        } else if *s.state.focus() == Focus::Input
                            && s.state.phase() != Phase::Typing
                            && s.vod.active
                            && s.vod.has_results()
                        {
                            let q = s.state.query().to_owned();
                            if s.state.history_mut().push(&q) {
                                record_history(&mut s.edits, &mut s.history_epoch, q.trim());
                            }
                            s.state.apply(SearchAction::KeyboardHidden);
                            s.vod.enter_results();
                            true
                        } else {
                            if *s.state.focus() == Focus::Input
                                && s.state.phase() != Phase::Results
                                && s.vod.is_searching()
                            {
                                s.vod.enter_on_results = true;
                            }
                            false
                        }
                    }
                    SearchAction::Back if s.vod.focused.is_some() || s.vod.tabs_focused => {
                        s.vod.focused = None;
                        s.vod.tabs_focused = false;
                        s.state.apply(SearchAction::KeyboardHidden);
                        if *s.state.focus() != Focus::Input {
                            s.state.apply(SearchAction::Back);
                        }
                        true
                    }
                    _ => false,
                }
            } else {
                false
            };

            if !handled {
                let query_edit = matches!(action, SearchAction::Clear | SearchAction::Type(_));
                if query_edit {
                    s.vod.clear();
                    cancel_vod = true;
                }
                effect = s.state.apply_with_history(action, |text| {
                    record_history(&mut s.edits, &mut s.history_epoch, text);
                });
                if query_edit && s.state.phase() == Phase::Idle {
                    cancel_debounce = true;
                }
            }
            #[cfg(feature = "mixed-screens")]
            if s.state.query() != query {
                s.clear_revision = self.next_clear_revision();
            }
        });
        if cancel_debounce {
            self.invalidate_debounce();
        }
        if cancel_vod {
            self.invalidate_vod_search();
        }
        if let Some(key) = open_vod_key {
            self.open_vod(key);
            return;
        }
        match effect {
            SearchEffect::None => {}
            SearchEffect::Search(q) => self.debounce(q),
            SearchEffect::Play(id) => self.choose(id),
            SearchEffect::Close => self.close(),
        }
    }

    fn resume(&self) {
        let mut effect = SearchEffect::None;
        self.screen.update(|s| {
            if let Some(s) = s {
                effect = s.state.resume();
            }
        });
        self.prepare();
        if let SearchEffect::Search(q) = effect {
            self.run_search(&q);
        }
    }

    fn choose(&self, id: ResultId) {
        if let ResultId::Sports(event) = &id {
            if untracked(|| self.sports_offered()) {
                self.forget_replay();
                self.save_history();
                self.keyboard().dismiss_keyboard();
                // Sports opens the game, or closes this route and the screen
                // resumes where it was.
                self.surfaces().open(Surface::Game(event.clone()));
            }
            return;
        }
        let Some(identity) = id.channel() else { return };
        if untracked(|| self.picking()) {
            let Some(channel) = self.port().resolve_result_channel(identity) else {
                return;
            };
            if (self.hooks().multiview_picked)(channel) {
                self.close();
            }
            return;
        }
        let mut hit = self.screen.with_untracked(|s| {
            s.as_ref().and_then(|s| {
                s.state
                    .programs()
                    .iter()
                    .find(|h| id.matches_program(h))
                    .cloned()
            })
        });
        let port = self.port();
        let channel = port.resolve_result_channel(identity);
        // A result may cross a program boundary or outlive its archive
        // while Search stays open, without any catalog change.
        if let (Some(hit), Some(row)) = (hit.as_mut(), channel) {
            let (now, days) = port.program_timing(row);
            hit.refresh_timing(now, days);
        }
        let policy = ResultPolicy::Guide;
        let outcome = select_result(&id, hit.as_ref(), channel, policy);
        let epoch = port.guide_epoch();
        match outcome {
            Outcome::Live(channel) => self.watch(channel, Playback::Live),
            Outcome::CatchUp {
                channel,
                start,
                end,
            } => {
                self.watch(
                    channel,
                    Playback::CatchUp {
                        start: display_minute(start, epoch),
                        offset: 0,
                        window: Some(iptv_guide::playback::Archive { start, end }),
                    },
                );
            }
            Outcome::Details { channel, start } => {
                (self.hooks().open_description)(Origin {
                    channel,
                    program_start: display_minute(start, epoch),
                });
            }
            Outcome::Nothing => {}
        }
    }

    fn watch(&self, channel: usize, playback: Playback) {
        self.save_history();
        (self.hooks().watch)(channel, playback);
        if playback == Playback::Live {
            self.cover_with_fullscreen();
        }
    }

    fn cover_with_fullscreen(&self) {
        self.forget_replay();
        self.surfaces().open(Surface::Fullscreen);
    }

    fn forget_replay(&self) {
        self.screen.update(|s| {
            if let Some(s) = s {
                s.replay = None;
            }
        });
    }

    pub(crate) fn read_screen<R>(&self, f: impl FnOnce(&SearchScreen) -> R) -> Option<R> {
        self.screen.with(|s| s.as_ref().map(f))
    }

    pub(crate) fn result_at(&self, i: usize) -> Option<(ResultId, Option<ProgramHit>)> {
        let (id, mut hit) = self.screen.with(|s| {
            let s = s.as_ref()?;
            match s.state.tab() {
                Tab::Channels => s
                    .state
                    .channels()
                    .get(i)
                    .map(|h| (ResultId::Channel(h.identity.clone()), None)),
                Tab::Programs => s.state.programs().get(i).map(|h| {
                    let id = ResultId::program(h);
                    (id, Some(h.clone()))
                }),
                Tab::Sports => s
                    .state
                    .sports()
                    .get(i)
                    .map(|hit| (ResultId::Sports(hit.event.key.clone()), None)),
            }
        })?;
        if let Some(identity) = id.channel() {
            let channel = self.port().resolve_result_channel(identity)?;
            if let Some(hit) = hit.as_mut() {
                hit.channel = channel;
            }
        }
        Some((id, hit))
    }

    pub(crate) fn sports_result_at(&self, index: usize) -> Option<SportsHit> {
        self.read_screen(|screen| {
            if screen.state.tab() == Tab::Sports {
                screen.state.sports().get(index).cloned()
            } else {
                None
            }
        })
        .flatten()
    }

    pub(crate) fn is_desktop(&self) -> bool {
        self.port().is_desktop()
    }

    pub(crate) fn show_history(&self) -> bool {
        (self.hooks().show_history)()
    }

    pub(crate) fn channel_row_info(&self, id: &ChannelId) -> Option<(String, bool, bool)> {
        let (c, number, name) = self.port().channel_info(id)?;
        let star = (self.hooks().favorites)().contains(&c);
        let playing = (self.hooks().playing_channel)() == Some(c);
        let name = format!("{}{name}", if star { "★ " } else { "" });
        let line = if (self.hooks().channel_numbers_shown)() {
            format!("{number}   {name}")
        } else {
            name
        };
        Some((line, star, playing))
    }

    pub(crate) fn channel_row_detail(&self, id: &ChannelId, playing_label: &str) -> String {
        let port = self.port();
        let Some((c, _, name)) = port.channel_info(id) else {
            return String::new();
        };
        let playing = (self.hooks().playing_channel)() == Some(c);
        let label = port.channel_detail(id).unwrap_or_default();
        // Playlist and group distinguish the choices, but do not define the station name.
        let duplicate = self
            .read_screen(|screen| {
                feed_position(
                    id,
                    screen.state.channels().iter().filter_map(|hit| {
                        let candidate = &hit.identity;
                        let (_, _, candidate_name) = port.channel_info(candidate)?;
                        (candidate_name == name && port.resolve_result_channel(candidate).is_some())
                            .then_some(candidate)
                    }),
                )
            })
            .flatten()
            .map(|(rank, total)| {
                crate::kit::i18n::trf(
                    "Feed {rank} of {total}",
                    &[("rank", rank.into()), ("total", total.into())],
                )
            });
        let mut parts: Vec<&str> = Vec::new();
        // Keep the choice visible even if the source label is truncated.
        if let Some(dup) = duplicate.as_deref() {
            parts.push(dup);
        }
        if playing {
            parts.push(playing_label);
        } else if duplicate.is_some() && !self.picking() {
            parts.push(crate::kit::i18n::tr("Watch live"));
        }
        if !label.is_empty() {
            parts.push(&label);
        }
        parts.join(" · ")
    }

    pub(crate) fn program_row_line2(
        &self,
        channel: usize,
        start: UnixTime,
        end: UnixTime,
    ) -> String {
        let port = self.port();
        let epoch = port.guide_epoch();
        let now = (self.hooks().now_minute)();
        format!(
            "{} · {}–{}",
            port.channel_name(channel),
            port.format_clock_minute(display_minute(start, epoch), now),
            port.format_clock_minute(display_minute(end, epoch), now)
        )
    }
}

// Ordinals are display-only. Selection still resolves the full result identity.
fn feed_position<'a>(
    id: &ChannelId,
    candidates: impl Iterator<Item = &'a ChannelId>,
) -> Option<(usize, usize)> {
    let mut seen = std::collections::HashSet::new();
    let mut rank = None;
    for candidate in candidates {
        if seen.insert(candidate) && candidate == id {
            rank = Some(seen.len());
        }
    }
    (seen.len() > 1).then_some((rank?, seen.len()))
}

/// Test-only reads of what the window's bind steps did. They live in a
/// `#[cfg(test)]` module so the production public-function counts stay put.
#[cfg(test)]
mod bind_probe {
    use super::*;

    impl SearchStore {
        pub(crate) fn data_checks(&self) -> usize {
            self.data_checks.with(|checks| *checks)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iptv_core::guide::Airing;
    use iptv_guide::EpgSchedule;
    use iptv_guide::combined::{CombinedSchedule, SourceSchedule};
    use iptv_guide::playback::SourceAuthority;
    use iptv_providers::SecretUrl;
    use iptv_providers::model::{M3uSourceConfig, SourceConfig};
    use iptv_search::MatchQuality;

    #[test]
    fn feed_numbers_count_distinct_visible_identities_in_result_order() {
        let a = ChannelId::in_source(1, "current", "station");
        let b = ChannelId::in_source(2, "current", "station");
        let stale = ChannelId::in_source(2, "retired", "station");
        let rows = [&a, &a, &b];
        assert_eq!(feed_position(&b, rows.into_iter()), Some((2, 2)));
        assert_eq!(feed_position(&b, rows.into_iter().rev()), Some((1, 2)));
        assert_eq!(feed_position(&stale, rows.into_iter()), None);
        assert_eq!(feed_position(&a, [&a, &a].into_iter()), None);
    }

    #[test]
    fn feed_selection_requires_an_explicit_current_identity() {
        let hit = |source, incarnation| ChannelHit {
            identity: ChannelId::in_source(source, incarnation, "station"),
            channel: 7,
            score: MatchQuality::Exact,
        };
        let a = hit(1, "current");
        let b = hit(2, "current");
        let choice = ResultId::Channel(b.identity.clone());
        let mut state = SearchState::new(SearchHistory::default());
        state.apply(SearchAction::Type("station".into()));
        assert!(state.set_results("station", vec![a.clone(), b.clone()], vec![]));
        assert_eq!(state.apply(SearchAction::Ok), SearchEffect::None);
        assert_eq!(state.apply(SearchAction::Down), SearchEffect::None);
        assert!(state.set_results("station", vec![b, a.clone()], vec![]));
        assert_eq!(
            state.apply(SearchAction::Ok),
            SearchEffect::Play(choice.clone())
        );
        let tap = SearchAction::Pick(Focus::Result(choice.clone()));
        assert_eq!(state.apply(tap.clone()), SearchEffect::Play(choice));
        assert!(state.set_results("station", vec![hit(2, "replacement"), a], vec![]));
        assert_eq!(state.apply(tap), SearchEffect::None);
    }

    fn hit(airing: Airing, catchup: bool) -> ProgramHit {
        ProgramHit {
            identity: ChannelId::new(None, "synthetic-3"),
            channel: 3,
            start: 1_000,
            end: 2_800,
            title: "Synthetic".into(),
            airing,
            catchup,
            score: MatchQuality::Substring,
        }
    }

    #[test]
    fn select_result_uses_guide_policy() {
        let id = ResultId::Program {
            channel: ChannelId::new(None, "synthetic-3"),
            start: 1_000,
            end: 2_800,
        };
        assert_eq!(
            select_result(
                &id,
                Some(&hit(Airing::Live, false)),
                Some(3),
                ResultPolicy::Guide
            ),
            Outcome::Live(3)
        );
        assert_eq!(
            select_result(
                &id,
                Some(&hit(Airing::Ended, true)),
                Some(3),
                ResultPolicy::Guide
            ),
            Outcome::CatchUp {
                channel: 3,
                start: 1_000,
                end: 2_800,
            }
        );
    }

    fn part(source: i64, incarnation: &str, names: &[&str]) -> SourceSchedule {
        let mut playlist = String::from("#EXTM3U\n");
        for name in names {
            playlist.push_str(&format!(
                "#EXTINF:-1,Generated {name}\nhttps://media.example.test/{name}\n"
            ));
        }
        let catalog = iptv_providers::m3u::parse_m3u(&playlist);
        let authority = SourceAuthority::new(
            source,
            incarnation.into(),
            SourceConfig::M3u(M3uSourceConfig {
                location: SecretUrl::new(format!("https://playlist.example.test/{source}")),
                user_agent: None,
                referrer: None,
                origin: None,
            }),
        );
        SourceSchedule {
            id: source,
            name: format!("Generated source {source}"),
            schedule: Rc::new(
                EpgSchedule::from_catalog(
                    &catalog.groups,
                    &catalog.channels.items,
                    Default::default(),
                    1_800_000_000,
                )
                .with_source_authority(Some(std::sync::Arc::new(authority))),
            ),
        }
    }

    #[test]
    fn multiview_and_normal_selection_resolve_the_same_incarnation_qualified_identity() {
        let directory = tempfile::tempdir().unwrap();
        let owner = iptv_runtime::Runtime::new(iptv_runtime::Ports::new(
            directory.path().to_path_buf(),
            |_| panic!("synthetic search identity lookup must not open a database"),
        ));
        let before = CombinedSchedule::new(
            vec![
                part(1, "generated-original", &["A", "B"]),
                part(2, "generated-second", &["A"]),
            ],
            1_800_000_000,
        );
        owner.prepare_search_channels(1, &before);
        let hit = owner
            .search_channels("Generated A", &Default::default(), Default::default())
            .into_iter()
            .find(|hit| hit.identity.source == Some(1))
            .unwrap();
        let channel = ResultId::Channel(hit.identity.clone());
        let program = ResultId::Program {
            channel: hit.identity.clone(),
            start: 1_800_000_000,
            end: 1_800_001_800,
        };
        let after = CombinedSchedule::new(
            vec![
                part(2, "generated-second", &["A"]),
                part(1, "generated-original", &["B", "A"]),
            ],
            1_800_000_000,
        );
        assert_eq!(
            owner.resolve_search_channel(channel.channel().unwrap(), &after),
            Some(2)
        );
        assert_eq!(
            owner.resolve_search_channel(program.channel().unwrap(), &after),
            Some(2)
        );
    }
}
