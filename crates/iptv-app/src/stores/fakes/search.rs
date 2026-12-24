use std::{
    cell::{Cell, RefCell},
    collections::BTreeSet,
    future::Future,
    pin::Pin,
    rc::Rc,
    task::{Context, Poll},
};

use iptv_core::vod::Key as VodKey;
use iptv_epg::UnixTime;
use iptv_search::{ChannelHit, ChannelId, ProgramHit, ProgramIndex};

use crate::stores::{
    ports::BoxFuture,
    search::{SearchHooks, SearchPort, VodTitleHit},
};

type PendingVodSlot = Rc<RefCell<Option<Result<Vec<VodTitleHit>, ()>>>>;

struct ManualVodFuture {
    slot: PendingVodSlot,
}

impl Future for ManualVodFuture {
    type Output = Result<Vec<VodTitleHit>, ()>;

    fn poll(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<Self::Output> {
        match self.slot.borrow_mut().take() {
            Some(result) => Poll::Ready(result),
            None => Poll::Pending,
        }
    }
}

/// The search repositories of multiple windows can share one history.
#[derive(Clone, Default)]
pub(crate) struct FakeSearchPort {
    /// What every channel result resolves to.
    pub(crate) channel: Option<(usize, u32, String)>,
    channels: Rc<RefCell<Vec<ChannelHit>>>,
    program: Option<ProgramHit>,
    resolve_override: Rc<Cell<Option<Option<usize>>>>,
    timing: Rc<Cell<(UnixTime, u8)>>,
    history: Rc<RefCell<Option<Vec<String>>>>,
    clear: Rc<Cell<u64>>,
    vod_offered: Rc<Cell<bool>>,
    vod_blocked: Rc<RefCell<BTreeSet<VodKey>>>,
    vod_pending: Rc<RefCell<Vec<(String, PendingVodSlot)>>>,
    vod_opened: Rc<RefCell<Vec<VodKey>>>,
}

impl FakeSearchPort {
    pub(crate) fn new(history: Vec<String>) -> Self {
        let port = Self::default();
        port.history.replace(Some(history));
        port
    }

    /// Every query finds this one program.
    #[cfg(all(test, feature = "mixed-pilot"))]
    pub(crate) fn with_program(hit: ProgramHit) -> Self {
        Self {
            program: Some(hit),
            ..Self::default()
        }
    }
}

impl SearchPort for FakeSearchPort {
    fn is_desktop(&self) -> bool {
        true
    }

    fn search_history(&self) -> Vec<String> {
        self.history.borrow().clone().unwrap_or_default()
    }

    fn search_history_epoch(&self) -> (u64, u64) {
        (0, self.clear.get())
    }

    fn load_search_history(&self) -> BoxFuture<Result<bool, ()>> {
        Box::pin(async { Ok(true) })
    }

    fn clear_search_history(&self) -> BoxFuture<Result<(), ()>> {
        self.clear.set(self.clear.get() + 1);
        self.history.replace(Some(Vec::new()));
        Box::pin(async { Ok(()) })
    }

    fn merge_search_history(&self, edits: iptv_search::SearchHistory) -> BoxFuture<bool> {
        use iptv_search::SearchHistory;
        let loading = self.history.borrow().is_none();
        let mut history =
            SearchHistory::from_list(self.search_history(), SearchHistory::DEFAULT_CAPACITY);
        history.merge(&edits);
        self.history.replace(Some(history.to_list()));
        Box::pin(async move { loading })
    }

    fn prepare_search_channels(&self, _version: u64) {}

    fn has_program_source(&self) -> bool {
        self.program.is_some()
    }

    fn has_program_index(&self) -> bool {
        self.program.is_some()
    }

    fn begin_program_index(&self, _version: u64) -> bool {
        false
    }

    fn finish_program_index(&self, _version: u64) -> bool {
        false
    }

    fn build_program_index(&self) -> BoxFuture<Result<ProgramIndex, ()>> {
        Box::pin(async { Err(()) })
    }

    fn install_program_index(&self, _index: ProgramIndex) {}

    fn release_program_index(&self) {}

    fn search_channels(
        &self,
        _query: &str,
        _favorites: &BTreeSet<usize>,
        _limit: usize,
    ) -> Vec<ChannelHit> {
        self.channels.borrow().clone()
    }

    fn search_programs(
        &self,
        _query: &str,
        _favorites: &BTreeSet<usize>,
        _past_without_replay: bool,
        _limit: usize,
    ) -> Vec<ProgramHit> {
        self.program.clone().into_iter().collect()
    }

    fn resolve_result_channel(&self, id: &ChannelId) -> Option<usize> {
        if let Some(override_row) = self.resolve_override.get() {
            return override_row;
        }
        self.program
            .as_ref()
            .filter(|hit| &hit.identity == id)
            .map(|hit| hit.channel)
    }

    fn program_timing(&self, _channel: usize) -> (UnixTime, u8) {
        self.timing.get()
    }

    fn channel_info(&self, _id: &ChannelId) -> Option<(usize, u32, String)> {
        self.channel.clone()
    }

    fn channel_name(&self, _channel: usize) -> String {
        String::new()
    }

    fn guide_epoch(&self) -> UnixTime {
        0
    }

    fn format_clock_minute(&self, _minute: i32, _now_minute: i32) -> String {
        String::new()
    }

    fn vod_search_offered(&self) -> bool {
        self.vod_offered.get()
    }

    fn vod_title_visible(&self, key: &VodKey) -> bool {
        !self.vod_blocked.borrow().contains(key)
    }

    fn search_vod_titles(
        &self,
        query: &str,
        _limit: usize,
    ) -> BoxFuture<Result<Vec<VodTitleHit>, ()>> {
        let slot: PendingVodSlot = Rc::new(RefCell::new(None));
        self.vod_pending
            .borrow_mut()
            .push((query.to_owned(), Rc::clone(&slot)));
        Box::pin(ManualVodFuture { slot })
    }

    fn open_vod_title(&self, key: VodKey) {
        self.vod_opened.borrow_mut().push(key);
    }
}

/// Callbacks for a window with no active playback or search results.
pub(crate) fn hooks() -> SearchHooks {
    SearchHooks {
        data_version: Rc::new(|| 0),
        show_history: Rc::new(|| true),
        channel_numbers_shown: Rc::new(|| true),
        favorites: Rc::new(BTreeSet::new),
        playing_channel: Rc::new(|| None),
        now_minute: Rc::new(|| 0),
        return_to_browse: Rc::new(|| {}),
        multiview_list_closed: Rc::new(|| {}),
        multiview_picked: Rc::new(|_| false),
        watch: Rc::new(|_, _| {}),
        open_description: Rc::new(|_| {}),
        sports_offered: Rc::new(|| false),
        sports_matches: Rc::new(|_| Vec::new()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stores::{
        ports::{KeyboardPort, NoticePort, StoreNotice, TaskPort},
        search::{SearchRegistry, SearchStore},
    };
    use iptv_presentation::search::SearchAction;
    use nsh_core::element::{Runtime, create_root};
    use nsh_core::prelude::*;

    /// Drops what the store schedules: this test watches its reads only.
    struct Quiet;

    impl TaskPort for Quiet {
        fn spawn(&self, _task: BoxFuture<()>) {}
    }

    impl NoticePort for Quiet {
        fn notify(&self, _notice: StoreNotice) {}
    }

    impl KeyboardPort for Quiet {
        fn dismiss_keyboard(&self) {}
    }

    #[cfg(feature = "mixed-screens")]
    #[test]
    fn search_clear_rejects_replaced_queries_and_openings() {
        use crate::kit::facts::TouchHook;
        use crate::screens::search_view::model::{Affordances, Control, HeaderLayout, HeaderModel};
        use iptv_presentation::search::{Phase, Tab};

        let runtime = Runtime::default();
        let _entered = runtime.enter();
        let touched = Rc::new(Cell::new(0));
        let touches = Rc::clone(&touched);
        let (owner, model_test) = create_root(|| {
            let search = SearchStore::new(
                0,
                SearchRegistry::new(),
                FakeSearchPort::default(),
                Quiet,
                Quiet,
                Quiet,
                crate::stores::surfaces::SurfacesStore::new(),
                hooks(),
            );
            let touch = TouchHook::new(move || touches.set(touches.get() + 1));
            let covered = signal(false);
            let controls = signal(true);
            let back_controls = signal(true);
            let keys_shown = signal(true);
            let model = HeaderModel::new(
                search,
                touch,
                computed(move || covered.get()),
                Affordances {
                    controls: computed(move || controls.get()),
                    results: computed(|| true),
                    back: computed(move || back_controls.get()),
                },
                computed(move || HeaderLayout {
                    scale: 1.0,
                    button_text_size: 16.0,
                    caption_text_size: 15.0,
                    title_text_size: 22.0,
                    section_text_size: 18.0,
                    compact: false,
                    keys_shown: keys_shown.get(),
                    accent: 0,
                }),
            );
            (search, model, covered, controls, back_controls, keys_shown)
        });
        let (search, model, covered, controls, back_controls, keys_shown) = model_test;
        let query = || search.read_screen(|screen| screen.state.query().to_owned());
        let type_query = |text: &str| search.apply(SearchAction::Type(text.into()));
        let actions = || model.actions().unwrap();

        search.open();
        type_query("first");
        let first = actions();
        type_query("replacement");
        model.dispatch(Control::Clear, first);
        model.dispatch(Control::Tab(Tab::Programs), first);
        model.dispatch(Control::Filter, first);
        assert_eq!(query().as_deref(), Some("replacement"));
        type_query("first");
        model.dispatch(Control::Clear, first);
        assert_eq!(query().as_deref(), Some("first"), "same text is a new edit");
        assert_eq!(touched.get(), 0);

        let before_close = actions();
        search.close();
        assert!(model.header().is_none());
        search.open();
        type_query("first");
        model.dispatch(Control::Clear, before_close);
        model.dispatch(Control::Close, before_close);
        assert_eq!(
            query().as_deref(),
            Some("first"),
            "same text is a new opening"
        );

        let current = actions();
        assert!(model.header().unwrap().layout.keys_shown);
        keys_shown.set(false);
        assert!(!model.header().unwrap().layout.keys_shown);
        assert_eq!(
            actions(),
            current,
            "pointer mode only changes the visual frame"
        );
        model.dispatch(Control::Clear, current);
        assert_eq!(query().as_deref(), Some(""));
        assert_eq!(
            search.read_screen(|screen| screen.state.phase()),
            Some(Phase::Idle)
        );
        assert_eq!(touched.get(), 1);

        let current = actions();
        // An idle screen has no actionable tabs or filter.
        model.dispatch(Control::Tab(Tab::Programs), current);
        model.dispatch(Control::Filter, current);
        covered.set(true);
        model.dispatch(Control::Close, current);
        covered.set(false);
        controls.set(false);
        model.dispatch(Control::Close, current);
        controls.set(true);
        back_controls.set(false);
        assert!(model.header().unwrap().close.is_none());
        model.dispatch(Control::Close, current);
        assert!(search.is_open());
        assert_eq!(touched.get(), 1);

        back_controls.set(true);
        model.dispatch(Control::Close, current);
        assert!(!search.is_open());
        assert_eq!(touched.get(), 2);
        owner.dispose();
    }

    #[test]
    fn tap_and_remote_recheck_the_program_clock_before_playback() {
        use crate::Playback;
        use iptv_core::guide::Airing;
        use iptv_nav::Action;
        use iptv_presentation::search::{Focus, ResultId};

        let rt = Runtime::default();
        let _entered = rt.enter();
        // A one-minute airing starts 45 seconds into its guide cell.
        // Rounding up for playback would select the following occurrence.
        let start = 1_245;
        let end = start + 60;
        let replay = Playback::CatchUp {
            start: 20,
            offset: 0,
            window: Some(iptv_guide::playback::Archive { start, end }),
        };
        for tap in [false, true] {
            for (airing, now, expected) in [
                (Airing::Upcoming, start, Some(Playback::Live)),
                (Airing::Live, end, Some(replay)),
                (Airing::Ended, start + iptv_epg::DAY, Some(replay)),
                (Airing::Ended, start + iptv_epg::DAY + 1, None),
            ] {
                let identity = ChannelId::new(None, "generated");
                let port = FakeSearchPort {
                    program: Some(ProgramHit {
                        identity: identity.clone(),
                        channel: 3,
                        start,
                        end,
                        title: "Generated".into(),
                        airing,
                        catchup: airing != Airing::Upcoming,
                        score: iptv_search::MatchQuality::Exact,
                    }),
                    ..Default::default()
                };
                let timing = port.timing.clone();
                let actions = Rc::new(RefCell::new(Vec::new()));
                let mut callbacks = hooks();
                let watches = actions.clone();
                let descriptions = actions.clone();
                callbacks.watch = Rc::new(move |c, p| watches.borrow_mut().push((c, Some(p))));
                callbacks.open_description = Rc::new(move |origin| {
                    assert_eq!(origin.program_start, 20);
                    descriptions.borrow_mut().push((origin.channel, None))
                });
                let (owner, store) = create_root(|| {
                    SearchStore::new(
                        0,
                        SearchRegistry::new(),
                        port,
                        Quiet,
                        Quiet,
                        Quiet,
                        crate::stores::surfaces::SurfacesStore::new(),
                        callbacks,
                    )
                });
                store.open();
                store.apply(SearchAction::Type("Generated".into()));
                store.search_again();
                let focus = Focus::Result(ResultId::Program {
                    channel: identity,
                    start,
                    end,
                });
                store.key(Action::Select);
                assert_eq!(
                    store.read_screen(|s| s.state.focus().clone()),
                    Some(focus.clone())
                );
                timing.set((now, 1));
                if tap {
                    store.apply(SearchAction::Pick(focus));
                } else {
                    store.key(Action::Select);
                }
                assert_eq!(*actions.borrow(), [(3, expected)], "tap={tap}, now={now}");
                if expected == Some(replay) {
                    // A request without admission must leave the results usable.
                    assert!(store.is_open());
                    let original = store.replay_ticket();
                    store.close();
                    store.open();
                    assert!(original.upgrade().is_none());
                    let fresh = store.replay_ticket();
                    assert!(fresh.upgrade().is_some());
                    store.replay_admitted();
                    assert!(!store.is_open());
                    assert!(fresh.upgrade().is_none());
                }
                owner.dispose();
            }
        }
    }

    #[test]
    fn a_guide_refresh_while_search_is_open_follows_only_the_data_version() {
        let rt = Runtime::default();
        let _entered = rt.enter();
        let (owner, (store, version, runs)) = create_root(|| {
            let store = SearchStore::new(
                0,
                SearchRegistry::new(),
                FakeSearchPort::default(),
                Quiet,
                Quiet,
                Quiet,
                crate::stores::surfaces::SurfacesStore::new(),
                hooks(),
            );
            let version = signal(0_u64);
            let runs = Rc::new(Cell::new(0));
            let counted = Rc::clone(&runs);
            // As the shell does: refresh Search whenever the guide data changes.
            effect(move || {
                let _ = version.get();
                counted.set(counted.get() + 1);
                store.on_data_changed();
            });
            (store, version, runs)
        });
        store.open();
        version.set(1);
        let refreshed = runs.get();
        store.apply(SearchAction::Type("Generated".into()));
        assert_eq!(
            runs.get(),
            refreshed,
            "typing must not re-run the data-change refresh"
        );
        version.set(2);
        assert_eq!(runs.get(), refreshed + 1);
        owner.dispose();
    }

    #[test]
    fn late_cleanup_on_a_reused_surface_keeps_the_replacement_registered() {
        use std::task::{Context, Poll, Waker};

        let rt = Runtime::default();
        let _entered = rt.enter();
        let registry = SearchRegistry::new();
        let port = FakeSearchPort::default();
        let window = || {
            create_root(|| {
                SearchStore::new(
                    1,
                    registry.clone(),
                    port.clone(),
                    Quiet,
                    Quiet,
                    Quiet,
                    crate::stores::surfaces::SurfacesStore::new(),
                    hooks(),
                )
            })
        };
        let (old, _) = window();
        let (new, store) = window();
        store.open();
        let history = || store.read_screen(|screen| screen.state.history().to_list());
        assert_eq!(history(), Some(Vec::new()));

        old.dispose();
        // A history load reaches only registered windows.
        port.history.replace(Some(vec!["generated".into()]));
        let mut load = store.refresh_saved_history();
        assert_eq!(
            load.as_mut().poll(&mut Context::from_waker(Waker::noop())),
            Poll::Ready(())
        );
        assert_eq!(history(), Some(vec!["generated".into()]));
        new.dispose();
    }

    #[test]
    fn search_follows_its_place_in_the_open_surfaces() {
        use crate::stores::surfaces::{Surface, SurfacesStore};
        use iptv_core::sports::EventKey;

        let rt = Runtime::default();
        let _entered = rt.enter();
        let surfaces = SurfacesStore::new();
        let (owner, store) = create_root(|| {
            SearchStore::new(
                0,
                SearchRegistry::new(),
                FakeSearchPort::default(),
                Quiet,
                Quiet,
                Quiet,
                surfaces,
                hooks(),
            )
        });
        let query = |store: &SearchStore| store.read_screen(|s| s.state.query().to_owned());
        store.open();
        store.apply(SearchAction::Type("Generated".into()));
        assert!(store.is_open());

        // A game opened over it covers it; the query is kept, and it is on
        // top again when the game goes.
        let keyboard = |store: &SearchStore| {
            store
                .read_screen(|s| s.state.keyboard_visible())
                .unwrap_or_default()
        };
        assert!(keyboard(&store));
        surfaces.open(Surface::Game(EventKey("game".into())));
        assert!(!store.is_open());
        assert_eq!(query(&store).as_deref(), Some("Generated"));
        surfaces.close_game();
        assert!(store.is_open());
        assert_eq!(query(&store).as_deref(), Some("Generated"));
        assert!(!keyboard(&store), "it resumed, as from playback");

        // Full-screen video covers it the same way.
        surfaces.open(Surface::Fullscreen);
        assert!(!store.is_open());
        store.on_left_fullscreen();
        assert!(store.is_open());

        // Removing its route closes the screen.
        surfaces.close(&Surface::Search);
        assert_eq!(query(&store), None);
        assert!(!surfaces.contains_untracked(&Surface::Fullscreen));
        owner.dispose();
    }

    #[test]
    fn regular_windows_apply_the_same_refreshed_catchup_policy() {
        use crate::Playback;
        use iptv_core::guide::Airing;
        use iptv_presentation::search::{Focus, ResultId};

        let rt = Runtime::default();
        let _entered = rt.enter();
        let start = 1_245;
        let end = start + 60;
        let replay = Playback::CatchUp {
            start: 20,
            offset: 0,
            window: Some(iptv_guide::playback::Archive { start, end }),
        };

        // Main (surface 0) vs secondary (surface 1) across refreshed timing states
        // and an unavailable channel.
        let cases = [
            // Upcoming -> refreshed to Live: both surfaces play live.
            (
                "upcoming-refreshed-to-live",
                Airing::Upcoming,
                false,
                start,
                Some(3),
                Some(Some(Playback::Live)),
                Some(Some(Playback::Live)),
            ),
            // Live -> refreshed to Ended with archive: both replay.
            (
                "live-refreshed-to-ended-catchup",
                Airing::Live,
                true,
                end,
                Some(3),
                Some(Some(replay)),
                Some(Some(replay)),
            ),
            // Ended with archive: both replay.
            (
                "ended-with-catchup",
                Airing::Ended,
                true,
                start + iptv_epg::DAY,
                Some(3),
                Some(Some(replay)),
                Some(Some(replay)),
            ),
            // Ended past archive expiry: both open Details.
            (
                "ended-archive-expired",
                Airing::Ended,
                true,
                start + iptv_epg::DAY + 1,
                Some(3),
                Some(None),
                Some(None),
            ),
            // Still upcoming: both open Details.
            (
                "upcoming-stays-upcoming",
                Airing::Upcoming,
                false,
                start - 10,
                Some(3),
                Some(None),
                Some(None),
            ),
            // Channel disappeared after search: neither surface acts.
            (
                "channel-unavailable",
                Airing::Ended,
                true,
                start + iptv_epg::DAY,
                None,
                None,
                None,
            ),
        ];

        for (label, airing, catchup, now, resolved, expected_main, expected_secondary) in cases {
            for (surface, expected) in [(0usize, expected_main), (1usize, expected_secondary)] {
                let identity = ChannelId::new(None, "generated");
                let port = FakeSearchPort {
                    program: Some(ProgramHit {
                        identity: identity.clone(),
                        channel: 3,
                        start,
                        end,
                        title: "Generated".into(),
                        airing,
                        catchup,
                        score: iptv_search::MatchQuality::Exact,
                    }),
                    ..Default::default()
                };
                let timing = port.timing.clone();
                let resolve_override = port.resolve_override.clone();
                let actions = Rc::new(RefCell::new(Vec::new()));
                let mut callbacks = hooks();
                let watches = actions.clone();
                let descriptions = actions.clone();
                callbacks.watch = Rc::new(move |c, p| watches.borrow_mut().push((c, Some(p))));
                callbacks.open_description = Rc::new(move |origin| {
                    assert_eq!(origin.program_start, 20);
                    descriptions.borrow_mut().push((origin.channel, None));
                });
                let (owner, store) = create_root(|| {
                    SearchStore::new(
                        surface,
                        SearchRegistry::new(),
                        port,
                        Quiet,
                        Quiet,
                        Quiet,
                        crate::stores::surfaces::SurfacesStore::new(),
                        callbacks,
                    )
                });
                store.open();
                store.apply(SearchAction::Type("Generated".into()));
                store.search_again();
                timing.set((now, 1));
                resolve_override.set(Some(resolved));
                let focus = Focus::Result(ResultId::Program {
                    channel: identity,
                    start,
                    end,
                });
                store.apply(SearchAction::Pick(focus));
                let expected_vec: Vec<_> = expected.into_iter().map(|p| (3, p)).collect();
                assert_eq!(
                    *actions.borrow(),
                    expected_vec,
                    "case={label}, surface={surface}"
                );
                owner.dispose();
            }
        }
    }

    #[derive(Clone, Default)]
    struct ManualTasks {
        tasks: Rc<RefCell<Vec<BoxFuture<()>>>>,
    }

    impl ManualTasks {
        fn poll_all(&self) {
            use std::task::{Context, Poll, Waker};
            let waker = Waker::noop();
            let mut cx = Context::from_waker(waker);
            let mut active = std::mem::take(&mut *self.tasks.borrow_mut());
            active.retain_mut(|fut| matches!(fut.as_mut().poll(&mut cx), Poll::Pending));
            self.tasks.borrow_mut().extend(active);
        }
    }

    impl TaskPort for ManualTasks {
        fn spawn(&self, task: BoxFuture<()>) {
            self.tasks.borrow_mut().push(task);
        }
    }

    fn vod_hit(source: i64, kind: iptv_core::vod::Kind, id: &str, name: &str) -> VodTitleHit {
        VodTitleHit {
            key: VodKey {
                source,
                kind,
                id: id.into(),
            },
            name: name.into(),
            source_name: format!("Synthetic Source {source}"),
            year: Some(2025),
            rating_x10: Some(85),
            duration_secs: Some(5400),
        }
    }

    #[tokio::test(flavor = "current_thread")]
    async fn closed_and_cleared_title_search_drops_in_flight_results_and_prevents_stale_status() {
        use crate::stores::search::{VodSearchStatus, VodView};
        use iptv_core::vod::Kind;
        use iptv_presentation::search::Phase;

        let rt = Runtime::default();
        let _entered = rt.enter();
        let port = FakeSearchPort::default();
        port.vod_offered.set(true);
        let tasks = ManualTasks::default();
        let (owner, store) = create_root(|| {
            SearchStore::new(
                0,
                SearchRegistry::new(),
                port.clone(),
                tasks.clone(),
                Quiet,
                Quiet,
                crate::stores::surfaces::SurfacesStore::new(),
                hooks(),
            )
        });

        // 1. Close while async VOD title search is in flight.
        store.open();
        store.apply(SearchAction::Type("starlight".into()));
        store.search_again();
        assert_eq!(port.vod_pending.borrow().len(), 1);
        let (query, slot) = port.vod_pending.borrow_mut().remove(0);
        assert_eq!(query, "starlight");
        store.close();
        slot.borrow_mut().replace(Ok(vec![vod_hit(
            1,
            Kind::Movie,
            "m-closed",
            "Starlight Closed",
        )]));
        tasks.poll_all();
        assert!(!store.is_open());
        assert!(port.vod_opened.borrow().is_empty());

        // Reopening must be completely clean.
        store.open();
        assert_eq!(
            store.read_screen(|s| (s.state.phase(), s.vod.status, s.vod.hits.len())),
            Some((Phase::Idle, VodSearchStatus::Idle, 0))
        );

        // 2. Clear while async VOD title search is in flight.
        store.apply(SearchAction::Type("starlight".into()));
        store.search_again();
        let (_, slot) = port.vod_pending.borrow_mut().remove(0);
        store.apply(SearchAction::Clear);
        slot.borrow_mut().replace(Ok(vec![vod_hit(
            1,
            Kind::Movie,
            "m-cleared",
            "Starlight Cleared",
        )]));
        tasks.poll_all();
        assert_eq!(
            store.read_screen(|s| (
                s.state.phase(),
                s.vod.status,
                s.vod.hits.len(),
                s.vod.active,
                s.vod.remembered.clone(),
            )),
            Some((Phase::Idle, VodSearchStatus::Idle, 0, false, None))
        );
        assert_eq!(
            store.vod_view(),
            VodView {
                offered: true,
                active: false,
                count: 0,
                focused_index: None,
            }
        );

        // 3. Re-running search while idle must not start VOD search or leave Searching status.
        store.search_again();
        assert!(port.vod_pending.borrow().is_empty());
        assert_eq!(
            store.read_screen(|s| s.vod.status),
            Some(VodSearchStatus::Idle)
        );
        owner.dispose();
    }

    #[tokio::test(flavor = "current_thread")]
    async fn blocked_title_results_are_filtered_and_evicted_on_keyboard_and_pointer_toctou() {
        use iptv_core::vod::Kind;

        let rt = Runtime::default();
        let _entered = rt.enter();
        let port = FakeSearchPort::default();
        port.vod_offered.set(true);
        let ok = vod_hit(1, Kind::Movie, "m-ok", "Aurora");
        let preblocked = vod_hit(1, Kind::Movie, "m-preblocked", "Aurora Restricted");
        let toctou = vod_hit(1, Kind::Series, "s-toctou", "Aurora Late Block");
        port.vod_blocked.borrow_mut().insert(preblocked.key.clone());

        let tasks = ManualTasks::default();
        let (owner, store) = create_root(|| {
            SearchStore::new(
                0,
                SearchRegistry::new(),
                port.clone(),
                tasks.clone(),
                Quiet,
                Quiet,
                crate::stores::surfaces::SurfacesStore::new(),
                hooks(),
            )
        });

        store.open();
        store.apply(SearchAction::Type("aurora".into()));
        store.search_again();
        let (_, slot) = port.vod_pending.borrow_mut().remove(0);
        slot.borrow_mut()
            .replace(Ok(vec![ok.clone(), preblocked.clone(), toctou.clone()]));
        tasks.poll_all();

        let listed_ids = || {
            store
                .read_screen(|s| {
                    s.vod
                        .hits
                        .iter()
                        .map(|h| h.key.id.clone())
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default()
        };
        assert_eq!(listed_ids(), vec!["m-ok", "s-toctou"]);

        // Pointer TOCTOU: block `toctou` after results arrived and tap it.
        port.vod_blocked.borrow_mut().insert(toctou.key.clone());
        store.pick_vod_result(toctou.key.clone());
        assert!(port.vod_opened.borrow().is_empty());
        assert_eq!(
            listed_ids(),
            vec!["m-ok"],
            "pointer TOCTOU must evict newly blocked title from visible hits"
        );
        assert_ne!(
            store.read_screen(|s| s.vod.remembered.clone()).flatten(),
            Some(toctou.key.clone())
        );

        // Keyboard TOCTOU: focus `ok`, then block it and press Ok.
        store.apply(SearchAction::Ok);
        assert_eq!(
            store.read_screen(|s| s.vod.focused.clone()).flatten(),
            Some(ok.key.clone())
        );
        port.vod_blocked.borrow_mut().insert(ok.key.clone());
        store.apply(SearchAction::Ok);
        assert!(port.vod_opened.borrow().is_empty());
        assert!(listed_ids().is_empty());
        assert_eq!(
            store.read_screen(|s| (
                s.vod.active,
                s.vod.focused.clone(),
                s.vod.remembered.clone()
            )),
            Some((false, None, None))
        );
        owner.dispose();
    }

    #[tokio::test(flavor = "current_thread")]
    async fn title_search_supersession_and_offer_withdrawal_leave_no_hidden_data() {
        use crate::stores::search::VodView;
        use iptv_core::vod::Kind;

        let rt = Runtime::default();
        let _entered = rt.enter();
        let port = FakeSearchPort::default();
        port.vod_offered.set(true);
        let tasks = ManualTasks::default();
        let (owner, store) = create_root(|| {
            SearchStore::new(
                0,
                SearchRegistry::new(),
                port.clone(),
                tasks.clone(),
                Quiet,
                Quiet,
                crate::stores::surfaces::SurfacesStore::new(),
                hooks(),
            )
        });

        // 1. Populate results for "alpha", then supersede with "beta".
        store.open();
        store.apply(SearchAction::Type("alpha".into()));
        store.search_again();
        let (_, alpha_slot) = port.vod_pending.borrow_mut().remove(0);
        alpha_slot
            .borrow_mut()
            .replace(Ok(vec![vod_hit(1, Kind::Movie, "m-alpha", "Alpha")]));
        tasks.poll_all();
        assert_eq!(store.vod_view().count, 1);
        assert!(store.vod_view().active);

        store.apply(SearchAction::Type("beta".into()));
        assert_eq!(
            store.read_screen(|s| (s.vod.hits.len(), s.vod.active, s.vod.remembered.clone())),
            Some((0, false, None)),
            "superseding query must immediately clear prior VOD hits, active tab and remembered key"
        );

        // 2. Start in-flight search #1 for "beta", supersede with "gamma", edit back to "beta".
        store.search_again();
        let (_, stale_beta_slot) = port.vod_pending.borrow_mut().remove(0);
        store.apply(SearchAction::Type("gamma".into()));
        store.apply(SearchAction::Type("beta".into()));
        stale_beta_slot.borrow_mut().replace(Ok(vec![vod_hit(
            1,
            Kind::Movie,
            "m-stale-beta",
            "Beta Stale",
        )]));
        tasks.poll_all();
        assert_eq!(
            store.vod_view().count,
            0,
            "superseded in-flight VOD search must stay retired even if query text returns"
        );

        // 3. Withdraw vod_search_offered while a fresh search is in flight.
        store.search_again();
        let (_, withdrawn_slot) = port.vod_pending.borrow_mut().remove(0);
        port.vod_offered.set(false);
        withdrawn_slot.borrow_mut().replace(Ok(vec![vod_hit(
            1,
            Kind::Movie,
            "m-hidden",
            "Beta Hidden",
        )]));
        tasks.poll_all();
        assert_eq!(store.vod_view(), VodView::default());
        assert_eq!(
            store.read_screen(|s| (s.vod.hits.len(), s.vod.active)),
            Some((0, false))
        );
        owner.dispose();
    }

    #[tokio::test(flavor = "current_thread")]
    async fn back_from_vod_tab_returns_focus_to_input_without_playing_hidden_channel() {
        use iptv_core::vod::Kind;
        use iptv_nav::Action;
        use iptv_presentation::search::Focus;

        let rt = Runtime::default();
        let _entered = rt.enter();
        let port = FakeSearchPort::default();
        port.vod_offered.set(true);
        let ch_id = ChannelId::new(None, "ch-starlight");
        port.channels.borrow_mut().push(ChannelHit {
            identity: ch_id.clone(),
            channel: 0,
            score: iptv_search::MatchQuality::Exact,
        });
        port.resolve_override.set(Some(Some(0)));

        let watched = Rc::new(RefCell::new(Vec::new()));
        let watched_cb = Rc::clone(&watched);
        let mut callbacks = hooks();
        callbacks.watch = Rc::new(move |c, p| watched_cb.borrow_mut().push((c, p)));

        let tasks = ManualTasks::default();
        let (owner, store) = create_root(|| {
            SearchStore::new(
                0,
                SearchRegistry::new(),
                port.clone(),
                tasks.clone(),
                Quiet,
                Quiet,
                crate::stores::surfaces::SurfacesStore::new(),
                callbacks,
            )
        });

        store.open();
        store.apply(SearchAction::Type("starlight".into()));
        store.search_again();
        let (_, slot) = port.vod_pending.borrow_mut().remove(0);
        slot.borrow_mut()
            .replace(Ok(vec![vod_hit(1, Kind::Movie, "m-star", "Starlight")]));
        tasks.poll_all();

        // Enter channel results, switch right to Movies & Shows, then press Back.
        store.key(Action::Select);
        assert_eq!(
            store.read_screen(|s| s.state.focus().clone()),
            Some(Focus::Result(iptv_presentation::search::ResultId::Channel(
                ch_id
            )))
        );
        store.key(Action::MoveRight);
        assert!(store.vod_view().active);
        assert_eq!(store.vod_view().focused_index, Some(0));

        store.key(Action::Back);
        assert_eq!(
            store.read_screen(|s| (
                s.state.focus().clone(),
                s.vod.focused.clone(),
                s.vod.tabs_focused
            )),
            Some((Focus::Input, None, false))
        );

        // Select must re-open keyboard on Input, never play the hidden channel.
        store.key(Action::Select);
        assert!(watched.borrow().is_empty());
        assert_eq!(
            store.read_screen(|s| s.state.keyboard_visible()),
            Some(true)
        );

        // Back hides keyboard, second Back closes Search.
        store.key(Action::Back);
        assert!(store.is_open());
        store.key(Action::Back);
        assert!(!store.is_open());
        owner.dispose();
    }

    #[cfg(feature = "mixed-screens")]
    #[tokio::test(flavor = "current_thread")]
    async fn mixed_title_search_chrome_retires_stale_vod_commands_across_supersession_and_blocks() {
        use crate::kit::facts::TouchHook;
        use crate::screens::search_view::model::{Affordances, Control, HeaderLayout, HeaderModel};
        use iptv_core::vod::Kind;

        let rt = Runtime::default();
        let _entered = rt.enter();
        let port = FakeSearchPort::default();
        port.vod_offered.set(true);
        let ch_id = ChannelId::new(None, "ch-aurora");
        port.channels.borrow_mut().push(ChannelHit {
            identity: ch_id,
            channel: 0,
            score: iptv_search::MatchQuality::Exact,
        });
        let tasks = ManualTasks::default();
        let touched = Rc::new(Cell::new(0));
        let touches = Rc::clone(&touched);

        let (owner, (store, model)) = create_root(|| {
            let store = SearchStore::new(
                0,
                SearchRegistry::new(),
                port.clone(),
                tasks.clone(),
                Quiet,
                Quiet,
                crate::stores::surfaces::SurfacesStore::new(),
                hooks(),
            );
            let model = HeaderModel::new(
                store,
                TouchHook::new(move || touches.set(touches.get() + 1)),
                computed(|| false),
                Affordances {
                    controls: computed(|| true),
                    results: computed(|| true),
                    back: computed(|| true),
                },
                computed(|| HeaderLayout {
                    scale: 1.0,
                    button_text_size: 16.0,
                    caption_text_size: 15.0,
                    title_text_size: 22.0,
                    section_text_size: 18.0,
                    compact: false,
                    keys_shown: true,
                    accent: 0,
                }),
            );
            (store, model)
        });

        store.open();
        store.apply(SearchAction::Type("aurora".into()));
        store.search_again();
        let allowed = vod_hit(1, Kind::Movie, "m-ok", "Aurora");
        let blocked = vod_hit(1, Kind::Series, "s-block", "Aurora Blocked");
        let (_, slot) = port.vod_pending.borrow_mut().remove(0);
        slot.borrow_mut()
            .replace(Ok(vec![allowed.clone(), blocked.clone()]));
        tasks.poll_all();

        let header = model.header().unwrap();
        assert!(
            header
                .tabs
                .iter()
                .any(|c| c.control == Control::VodTab && c.label.contains("2")),
            "mixed header must project Movies & Shows tab count"
        );
        let before_block = model.actions().unwrap();
        assert!(before_block.offers(Control::VodTab));

        // Block one title and trigger pointer TOCTOU eviction: ActionState must change
        // and retire the pre-eviction command.
        port.vod_blocked.borrow_mut().insert(blocked.key.clone());
        store.pick_vod_result(blocked.key.clone());
        let after_block = model.actions().unwrap();
        assert_ne!(before_block, after_block);
        model.dispatch(Control::VodTab, before_block);
        assert_eq!(
            touched.get(),
            0,
            "stale pre-eviction VodTab command rejected"
        );
        assert!(!store.vod_view().active);

        // Fresh VodTab command succeeds.
        model.dispatch(Control::VodTab, after_block);
        assert_eq!(touched.get(), 1);
        assert!(store.vod_view().active);

        // Superseding query retires VodTab command captured for previous query.
        let before_supersede = model.actions().unwrap();
        store.apply(SearchAction::Type("aurora 2".into()));
        model.dispatch(Control::VodTab, before_supersede);
        assert_eq!(touched.get(), 1, "stale pre-supersession command rejected");
        assert!(!store.vod_view().active);
        owner.dispose();
    }
}
