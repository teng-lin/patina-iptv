//! Window-local Sports navigation, reading owner-published fixture and lineup snapshots.

mod options;

pub(crate) use options::{MenuChoice, OptionAction, OptionsTarget};

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use iptv_core::sports::identity::EventLinks;
use iptv_core::sports::reminders::{Delivery, Reminder, ReminderKey};
use iptv_core::sports::{
    BrowsePreferences, Event, EventKey, EventStatus, Interval, LeagueKey, TeamKey, WatchOption,
    WatchStatus,
};
use iptv_nav::Action;
use iptv_presentation::{
    browse::RailItem,
    guide::Move,
    sports::{self, Focus, GroupKey, RowKey, Scores},
};
use iptv_runtime::sports::SportsFollows;
pub(crate) use iptv_runtime::sports::fixtures::FixtureCoverage;
pub(crate) use iptv_runtime::sports::{FollowState, GuideCoverage, SportsFollow};
use nsh_core::element::ImageSrc;
use nsh_core::prelude::*;

use crate::stores::ports::BoxFuture;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Choice {
    pub option: WatchOption,
    pub source: String,
    pub in_schedule: bool,
    pub start_over: bool,
    pub dismissible: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Snapshot {
    pub events: Vec<Event>,
    pub links: EventLinks,
    pub options: Vec<Choice>,
    pub guide: GuideCoverage,
    pub complete_fixture_leagues: BTreeSet<LeagueKey>,
    pub fixture_leagues: BTreeSet<LeagueKey>,
    pub fixture_status: FixtureCoverage,
    pub reminder_events: std::collections::BTreeSet<EventKey>,
    pub fixture_events: BTreeSet<EventKey>,
    pub fixture_labels: BTreeMap<EventKey, String>,
    pub follows: SportsFollows,
}

impl Default for Snapshot {
    fn default() -> Self {
        Self {
            events: Vec::new(),
            links: EventLinks::default(),
            options: Vec::new(),
            guide: GuideCoverage::Unknown,
            complete_fixture_leagues: BTreeSet::new(),
            fixture_leagues: BTreeSet::new(),
            fixture_status: FixtureCoverage::Unsupported,
            reminder_events: Default::default(),
            fixture_events: BTreeSet::new(),
            fixture_labels: BTreeMap::new(),
            follows: SportsFollows::default(),
        }
    }
}

impl Snapshot {
    fn canonical<'a>(&'a self, original: &'a EventKey) -> &'a EventKey {
        self.links.canonical(original).unwrap_or(original)
    }

    fn guide_events(&self) -> impl Iterator<Item = &Event> {
        self.events.iter().filter(|event| {
            // A generic guide listing without participants is not a matchup.
            // Schedule sources can still supply real events without teams.
            !event.participants.is_empty() || self.fixture_events.contains(&event.key)
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PlaybackIntent {
    Live,
    StartOver,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SportsControl {
    Now,
    Search,
    Scores,
    AddPlaylist,
    Settings,
    Refresh,
    Next(EventKey),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Pane {
    Grid,
    Groups,
    Rail(RailItem),
    Options(OptionsTarget, Option<OptionAction>),
    Controls(SportsControl),
    Details(EventKey, Option<DetailsAction>, bool),
    StartOver(WatchOption, usize, bool),
    FixtureConsent(usize),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum DetailsAction {
    Watch(WatchOption),
    Switch(WatchOption),
    Follow(SportsFollow, FollowState),
    TeamOptions(TeamKey),
    Dismiss(WatchOption),
    Multiview(WatchOption),
    Record(WatchOption),
    Reminder(ReminderEdit),
    AddPlaylist,
    Guide,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DetailChoice {
    pub event: EventKey,
    pub action: DetailsAction,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ReminderEdit {
    Add(EventKey, Interval),
    Cancel(ReminderKey),
}

pub(crate) const REMINDER_LEAD_MINUTES: u32 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OpenEventFrom {
    Search(SearchOrigin),
    Reminder,
    Agenda(AgendaAction),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AgendaAction {
    Play,
    Details,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SearchOrigin {
    Library,
    Sports,
}

pub(crate) struct FixtureFacts {
    pub espn: bool,
    pub enabled: bool,
}

type PlayingGame = dyn Fn(&WatchOption) -> Option<PlaybackIntent>;
type TeamImage = dyn Fn(TeamKey, Memo<bool>) -> Signal<Option<ImageSrc>>;

pub(crate) struct Hooks {
    pub espn_fixtures: bool,
    pub team_image: Option<Rc<TeamImage>>,
    pub spawn: Rc<dyn Fn(BoxFuture<()>)>,
    pub play: Rc<dyn Fn(WatchOption, PlaybackIntent)>,
    pub switch: Rc<dyn Fn(WatchOption)>,
    pub playing: Rc<PlayingGame>,
    pub can_multiview: Rc<dyn Fn(&WatchOption) -> bool>,
    pub add_multiview: Rc<dyn Fn(WatchOption)>,
    pub can_record: Rc<dyn Fn(&WatchOption) -> bool>,
    pub record: Rc<dyn Fn(WatchOption)>,
    pub reminders: Rc<dyn Fn() -> Vec<Reminder>>,
    pub reminder_delivery: Rc<dyn Fn() -> Delivery>,
    pub edit_reminder: Rc<dyn Fn(ReminderEdit)>,
    pub cancel_play: Rc<dyn Fn()>,
    pub open_search: Rc<dyn Fn()>,
    pub return_search: Rc<dyn Fn()>,
    pub rail_items: Rc<dyn Fn() -> Vec<RailItem>>,
    pub open_destination: Rc<dyn Fn(RailItem)>,
    pub return_rail: Rc<dyn Fn()>,
    pub open_guide: Rc<dyn Fn()>,
    pub dismiss: Rc<dyn Fn(WatchOption) -> BoxFuture<bool>>,
    pub refresh_guide: Rc<dyn Fn()>,
    pub fixture_consent: Rc<dyn Fn() -> bool>,
    pub add_playlist: Rc<dyn Fn()>,
    pub fullscreen: Rc<dyn Fn()>,
    pub agenda: fn() -> bool,
    pub organization: Option<BrowsePreferences>,
    pub save_organization: Rc<dyn Fn(BrowsePreferences) -> BoxFuture<bool>>,
    pub follow: Rc<dyn Fn(SportsFollow, FollowState) -> BoxFuture<Option<SportsFollows>>>,
}

impl Default for Hooks {
    fn default() -> Self {
        Self {
            espn_fixtures: false,
            team_image: None,
            spawn: Rc::new(|task| drop(spawn(task))),
            play: Rc::new(|_, _| {}),
            switch: Rc::new(|_| {}),
            playing: Rc::new(|_| None),
            can_multiview: Rc::new(|_| false),
            add_multiview: Rc::new(|_| {}),
            can_record: Rc::new(|_| false),
            record: Rc::new(|_| {}),
            reminders: Rc::new(Vec::new),
            reminder_delivery: Rc::new(|| Delivery::Unavailable),
            edit_reminder: Rc::new(|_| {}),
            cancel_play: Rc::new(|| {}),
            open_search: Rc::new(|| {}),
            return_search: Rc::new(|| {}),
            rail_items: Rc::new(|| vec![RailItem::Tv, RailItem::Sports]),
            open_destination: Rc::new(|_| {}),
            return_rail: Rc::new(|| {}),
            open_guide: Rc::new(|| {}),
            dismiss: Rc::new(|_| Box::pin(async { false })),
            refresh_guide: Rc::new(|| {}),
            fixture_consent: Rc::new(|| true),
            add_playlist: Rc::new(|| {}),
            fullscreen: Rc::new(|| {}),
            agenda: || false,
            organization: Some(BrowsePreferences::default()),
            save_organization: Rc::new(|_| Box::pin(async { true })),
            follow: Rc::new(|_, _| Box::pin(async { None })),
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct SportsStore {
    hooks: Stored<Hooks>,
    open: Signal<bool>,
    panel: Signal<Pane>,
    focus: Signal<Focus>,
    now: Signal<i64>,
    window: Signal<Interval>,
    today: Signal<Interval>,
    agenda: Memo<bool>,
    scores: Signal<Scores>,
    snapshot: Signal<Rc<Snapshot>>,
    loading: Signal<bool>,
    failed: Signal<bool>,
    refresh: Signal<u64>,
    organization: Signal<Option<Rc<BrowsePreferences>>>,
    organization_pending: Signal<bool>,
    follow_pending: Signal<bool>,
    follow_revision: Signal<u64>,
    reset_pan: Signal<(u64, Option<i64>)>,
    fixture_only: Signal<bool>,
    fixture_supported: Signal<bool>,
    fixture_enabled: Signal<bool>,
    search_origin: Signal<Option<SearchOrigin>>,
}

impl SportsStore {
    pub(crate) fn new(hooks: Hooks, now: i64, today: Interval, window: Interval) -> Self {
        let organization = signal(hooks.organization.clone().map(Rc::new));
        let agenda = computed(hooks.agenda);
        let store = Self {
            hooks: stored(hooks),
            open: signal(false),
            panel: signal(Pane::Grid),
            focus: signal(Focus::new(GroupKey::Today, now)),
            now: signal(now),
            window: signal(window),
            today: signal(today),
            agenda,
            scores: signal(Scores::Hidden),
            snapshot: signal(Rc::new(Snapshot::default())),
            loading: signal(false),
            failed: signal(false),
            refresh: signal(0),
            organization,
            organization_pending: signal(false),
            follow_pending: signal(false),
            follow_revision: signal(0),
            reset_pan: signal((0, None)),
            fixture_only: signal(false),
            fixture_supported: signal(false),
            fixture_enabled: signal(false),
            search_origin: signal(None),
        };
        effect(move || {
            let _ = agenda.get();
            if store.open.get_untracked() {
                untracked(|| store.reconcile());
            }
        });
        store
    }

    pub(crate) fn show(self) {
        if !self.open.get_untracked() {
            batch(|| {
                self.reconcile();
                self.panel.set(Pane::Grid);
                self.open.set(true);
            });
        }
    }

    pub(crate) fn rail_items(self) -> Vec<RailItem> {
        self.hooks.with(|hooks| (hooks.rail_items)())
    }

    pub(crate) fn choose_destination(self, item: RailItem) {
        if !untracked(|| self.rail_items().contains(&item)) {
            return;
        }
        match item {
            RailItem::Sports => self.panel.set(Pane::Groups),
            RailItem::Search => self.control(SportsControl::Search),
            _ => {
                let open = self.hooks.with(|hooks| Rc::clone(&hooks.open_destination));
                batch(|| {
                    self.leave();
                    open(item);
                });
            }
        }
    }

    pub(crate) fn close(self) {
        self.leave();
        self.hooks.with(|hooks| (hooks.return_search)());
    }

    fn exit_browse(self) {
        if self.exploring() {
            self.close();
        } else {
            let return_rail = self.hooks.with(|hooks| Rc::clone(&hooks.return_rail));
            batch(|| {
                self.leave();
                return_rail();
            });
        }
    }

    fn leave(self) {
        self.hooks.with(|hooks| (hooks.cancel_play)());
        self.open.set(false);
        self.fixture_only.set(false);
        self.search_origin.set(None);
        self.panel.set(Pane::Grid);
    }

    pub(crate) fn is_open(self) -> bool {
        self.open.get()
    }

    pub(crate) fn exploring(self) -> bool {
        self.fixture_only.get()
    }

    pub(crate) fn fixtures(self) -> FixtureFacts {
        FixtureFacts {
            espn: self.hooks.with(|hooks| hooks.espn_fixtures),
            enabled: self.fixture_enabled.get(),
        }
    }

    pub(crate) fn team_image(
        self,
        team: TeamKey,
        dark: Memo<bool>,
    ) -> impl Fn() -> Option<ImageSrc> + use<> {
        let source = self
            .hooks
            .with(|hooks| hooks.team_image.as_ref().map(|image| image(team, dark)));
        move || source.and_then(|image| image.get())
    }

    fn fixture_supported(self) -> bool {
        self.fixture_supported.get()
    }

    fn fixture_enabled(self) -> bool {
        self.fixture_enabled.get()
    }

    pub(crate) fn configure_fixtures(self, supported: bool, enabled: bool) {
        self.fixture_supported.set(supported);
        if self.fixture_enabled.get_untracked() == enabled {
            return;
        }
        batch(|| {
            self.fixture_enabled.set(enabled);
            if self.exploring() {
                if !enabled {
                    self.panel.set(Pane::FixtureConsent(0));
                } else if matches!(self.panel.get_untracked(), Pane::FixtureConsent(_)) {
                    self.panel.set(Pane::Grid);
                }
            }
            if !enabled {
                // Never expose revoked fixture render data while the local query reloads.
                let follows = self
                    .snapshot
                    .with_untracked(|snapshot| snapshot.follows.clone());
                self.snapshot.set(Rc::new(Snapshot {
                    follows,
                    ..Snapshot::default()
                }));
            }
        });
    }

    pub(crate) fn explore(self) {
        if self.fixture_supported() {
            self.fixture_only.set(true);
            self.show();
            if !self.fixture_enabled() {
                self.panel.set(Pane::FixtureConsent(0));
            }
        }
    }

    pub(crate) fn enable_fixtures(self) {
        let save = self.hooks.with(|hooks| hooks.fixture_consent.clone());
        if !save() {
            return;
        }
        self.configure_fixtures(self.fixture_supported.get_untracked(), true);
        self.panel.set(Pane::Grid);
        self.reload();
    }

    pub(crate) fn controls(self) -> Vec<SportsControl> {
        let focus = self.focus();
        let mut controls = vec![
            SportsControl::Now,
            SportsControl::Search,
            SportsControl::Scores,
        ];
        if focus.event.is_none() {
            controls.insert(0, SportsControl::Refresh);
        }
        let exploring = self.exploring();
        if exploring {
            controls.push(SportsControl::Settings);
        }
        if let Some(event) = self
            .group_events(&focus.group)
            .into_iter()
            .filter(|event| is_upcoming(event, self.now()))
            .min_by_key(|event| event.interval.map(Interval::start))
        {
            if focus.group == GroupKey::Following {
                controls.insert(0, SportsControl::Next(event.key));
            } else {
                controls.push(SportsControl::Next(event.key));
            }
        }
        if exploring {
            controls.push(SportsControl::AddPlaylist);
        }
        controls
    }

    pub(crate) fn pane(self) -> Pane {
        self.panel.get()
    }

    pub(crate) fn focus(self) -> Focus {
        self.focus.get()
    }

    pub(crate) fn now(self) -> i64 {
        self.now.get()
    }

    pub(crate) fn scores(self) -> Scores {
        self.scores.get()
    }

    pub(crate) fn follow_revision(self) -> u64 {
        self.follow_revision.get_untracked()
    }

    pub(crate) fn restore_follows(self, revision: u64, follows: SportsFollows) {
        if self.follow_revision() == revision
            && self.snapshot.with(|snapshot| snapshot.follows != follows)
        {
            self.update_follows(follows);
        }
    }

    fn update_follows(self, follows: SportsFollows) {
        self.snapshot
            .update(|snapshot| Rc::make_mut(snapshot).follows = follows);
        self.reconcile();
    }

    pub(crate) fn pan_reset(self) -> (u64, Option<i64>) {
        self.reset_pan.get()
    }

    fn request_pan(self, instant: Option<i64>) {
        self.reset_pan.update(|(generation, prior)| {
            *generation = generation.wrapping_add(1);
            *prior = instant;
        });
    }

    pub(crate) fn window(self) -> Interval {
        self.window.get()
    }

    pub(crate) fn set_time(self, now: i64, today: Interval, window: Interval) {
        self.now.set(now);
        self.today.set(today);
        self.window.set(window);
    }

    pub(crate) fn refresh_id(self) -> u64 {
        self.refresh.get()
    }

    fn refresh_guide(self) {
        self.hooks.with(|hooks| (hooks.refresh_guide)());
        self.reload();
    }

    pub(crate) fn reload(self) {
        self.refresh.update(|id| *id = id.wrapping_add(1));
    }

    pub(crate) fn querying(self) {
        self.loading.set(true);
        self.failed.set(false);
    }

    pub(crate) fn publish(self, snapshot: Option<Snapshot>) {
        self.loading.set(false);
        self.failed.set(snapshot.is_none());
        if let Some(snapshot) = snapshot {
            batch(|| {
                self.snapshot.set(Rc::new(snapshot));
                self.reconcile();
            });
        } else {
            // Keep the last schedule visible while its choices lose authority.
            self.snapshot.update(|current| {
                let current = Rc::make_mut(current);
                current.guide = GuideCoverage::Stale;
                current.complete_fixture_leagues.clear();
                current.reminder_events.clear();
                if current.fixture_status == FixtureCoverage::Complete {
                    current.fixture_status = FixtureCoverage::Stale;
                }
                for choice in &mut current.options {
                    choice.start_over = false;
                    if choice.option.status == WatchStatus::Confirmed {
                        choice.option.status = WatchStatus::Stale;
                    }
                }
            });
        }
    }

    pub(crate) fn snapshot(self) -> Rc<Snapshot> {
        self.snapshot.get()
    }

    pub(crate) fn load_state(self) -> (bool, bool) {
        (self.loading.get(), self.failed.get())
    }

    fn league_keys(self) -> Vec<LeagueKey> {
        let snapshot = self.snapshot();
        let mut keys: BTreeSet<_> = snapshot.guide_events().map(|e| e.league.clone()).collect();
        keys.extend(snapshot.follows.leagues.iter().cloned());
        if self.fixture_enabled() {
            keys.extend(snapshot.fixture_leagues.iter().cloned());
        }
        let mut keys: Vec<_> = keys.into_iter().collect();
        self.organization.with(|preferences| {
            if let Some(preferences) = preferences {
                keys.retain(|league| !preferences.hidden_leagues.contains(league));
                keys.sort_by_cached_key(|league| {
                    options::position(&preferences.league_order, league)
                });
            }
        });
        keys
    }

    pub(crate) fn groups(self) -> Vec<GroupKey> {
        let mut groups = vec![GroupKey::Today, GroupKey::Following];
        groups.extend(self.league_keys().into_iter().map(GroupKey::League));
        groups
    }

    pub(crate) fn group_events(self, group: &GroupKey) -> Vec<Event> {
        let snapshot = self.snapshot();
        let today = self.today.get();
        let preferences = self.organization.get();
        let agenda = self.agenda.get();
        snapshot
            .guide_events()
            .filter(|event| {
                preferences.as_ref().is_none_or(|preferences| {
                    let visible = |team: &iptv_core::sports::Team| {
                        !preferences.hidden_teams.contains_key(&team.key)
                    };
                    let has_visible_team = if agenda {
                        event.participants.iter().all(visible)
                    } else {
                        event.participants.is_empty() || event.participants.iter().any(visible)
                    };
                    !preferences.hidden_leagues.contains(&event.league) && has_visible_team
                })
            })
            .filter(|event| match group {
                GroupKey::Today => event
                    .interval
                    .is_none_or(|interval| interval.overlaps(today)),
                GroupKey::Following => {
                    follows_event(&snapshot.follows, event, preferences.as_deref())
                }
                GroupKey::League(league) => &event.league == league,
                GroupKey::Edition(_) => false,
            })
            .cloned()
            .collect()
    }

    pub(crate) fn event(self, key: &EventKey) -> Option<Event> {
        self.snapshot.with(|snapshot| {
            let key = snapshot.canonical(key);
            snapshot
                .events
                .iter()
                .find(|event| &event.key == key)
                .cloned()
        })
    }

    pub(crate) fn schedule_only(self, key: &EventKey) -> bool {
        self.snapshot.with(|snapshot| {
            let key = snapshot.canonical(key);
            snapshot.fixture_events.contains(key)
                && !snapshot.options.iter().any(|choice| {
                    &choice.option.event == key && choice.option.status == WatchStatus::Confirmed
                })
        })
    }

    pub(crate) fn open_event(self, key: &EventKey, source: OpenEventFrom) -> bool {
        let Some(event) = self.event(key) else {
            return false;
        };
        self.show();
        let mut events = self.group_events(&self.focus().group);
        if !events.iter().any(|candidate| candidate.key == event.key) {
            let league = GroupKey::League(event.league.clone());
            let league_events = self.group_events(&league);
            if league_events
                .iter()
                .any(|candidate| candidate.key == event.key)
            {
                self.select_group(league);
                events = league_events;
            }
        }
        let focus = self.focus();
        let mut containing = self.rows(&events).into_iter().filter(|row| {
            row.events
                .iter()
                .any(|candidate| candidate.key == event.key)
        });
        let preferred = matches!(source, OpenEventFrom::Agenda(_))
            .then(|| {
                containing
                    .clone()
                    .find(|row| focus.row.as_ref() == Some(&row.key))
            })
            .flatten();
        if let Some(row) = preferred.or_else(|| containing.next()) {
            if focus.event.as_ref() != Some(&event.key) || focus.row.as_ref() != Some(&row.key) {
                self.focus.update(|focus| focus.select(&row, &event));
            }
        } else if matches!(source, OpenEventFrom::Agenda(_)) {
            return false;
        }
        match source {
            OpenEventFrom::Search(origin) => self.search_origin.set(Some(origin)),
            OpenEventFrom::Reminder => self.search_origin.set(None),
            OpenEventFrom::Agenda(_) => {}
        }
        if source == OpenEventFrom::Agenda(AgendaAction::Play) {
            self.activate_focused();
        } else {
            self.show_details(key.clone(), false);
        }
        true
    }

    pub(crate) fn restore_focus(self, origin: Focus) {
        self.focus.set(origin);
        self.reconcile();
    }

    pub(crate) fn select_group(self, group: GroupKey) {
        let events = self.group_events(&group);
        let anchor = group_anchor(&group, &events, self.now.get_untracked());
        self.focus_group(group, &events, anchor);
    }

    fn focus_group(self, group: GroupKey, events: &[Event], anchor: i64) {
        let mut focus = Focus::new(group, anchor);
        focus.reconcile(&self.rows(events));
        self.focus.set(focus);
        self.panel.set(Pane::Grid);
    }

    pub(crate) fn focus_event(self, row: &RowKey, key: &EventKey) -> bool {
        let events = self.group_events(&self.focus.get_untracked().group);
        if let Some(row) = self.rows(&events).into_iter().find(|r| &r.key == row)
            && let Some(event) = row.events.iter().find(|event| &event.key == key)
        {
            let already_focused = self.focus.with(|focus| {
                focus.row.as_ref() == Some(&row.key) && focus.event.as_ref() == Some(key)
            });
            if !already_focused {
                self.focus.update(|focus| focus.select(&row, event));
            }
            return true;
        }
        false
    }

    fn reconcile(self) {
        let mut focus = self.focus.get_untracked();
        if !self.groups().contains(&focus.group) {
            focus = Focus::new(GroupKey::Today, self.now.get_untracked());
        }
        let events = self.group_events(&focus.group);
        let reveal = focus.event.is_none() && matches!(focus.group, GroupKey::League(_));
        if reveal {
            focus.anchor = group_anchor(&focus.group, &events, self.now.get_untracked());
        }
        let snapshot = self.snapshot();
        focus.reconcile_with_links(&self.rows(&events), &snapshot.links);
        batch(|| {
            if reveal && focus.event.is_some() {
                self.request_pan(None);
            }
            self.focus.set(focus);
        });
    }

    fn move_game(self, direction: Move) {
        let mut focus = self.focus.get_untracked();
        let events = self.group_events(&focus.group);
        if focus.step(&self.rows(&events), direction) {
            self.focus.set(focus);
        } else if direction == Move::Up {
            if let Some(control) = self.controls().into_iter().next() {
                self.panel.set(Pane::Controls(control));
            }
        } else if direction == Move::Left {
            self.panel.set(Pane::Groups);
        }
    }

    pub(crate) fn control(self, control: SportsControl) {
        match control {
            SportsControl::Now => batch(|| {
                let group = self.focus.get_untracked().group;
                let events = self.group_events(&group);
                self.focus_group(group, &events, self.now.get_untracked());
                self.request_pan(None);
            }),
            SportsControl::Search => self.hooks.with(|hooks| (hooks.open_search)()),
            SportsControl::Scores => self.scores.update(|scores| {
                *scores = match scores {
                    Scores::Hidden => Scores::Visible,
                    Scores::Visible => Scores::Hidden,
                };
            }),
            SportsControl::AddPlaylist => {
                self.close();
                self.hooks.with(|hooks| (hooks.add_playlist)());
            }
            SportsControl::Settings => {
                let open = self.hooks.with(|hooks| Rc::clone(&hooks.open_destination));
                open(RailItem::Settings);
            }
            SportsControl::Refresh if self.exploring() => self.reload(),
            SportsControl::Refresh => self.refresh_guide(),
            SportsControl::Next(key) => self.jump_to_next(&key),
        }
    }

    fn jump_to_next(self, key: &EventKey) {
        let events = self.group_events(&self.focus.get_untracked().group);
        if let Some(row) = self
            .rows(&events)
            .into_iter()
            .find(|row| row.events.iter().any(|event| &event.key == key))
            && let Some(event) = self.event(key)
        {
            batch(|| {
                self.focus.update(|focus| focus.select(&row, &event));
                self.request_pan(event.interval.map(Interval::start));
                self.panel.set(Pane::Grid);
            });
        }
    }

    pub(crate) fn activate_focused(self) {
        let Some(event) = self.focus.get_untracked().event else {
            return;
        };
        let snapshot = self.snapshot();
        let now = self.now.get_untracked();
        let live = snapshot
            .options
            .iter()
            .find(|candidate| candidate.in_schedule && candidate.option.confirms_live(&event, now));
        if let Some((choice, action)) = snapshot
            .options
            .iter()
            .filter(|choice| choice.option.event == event)
            .find_map(|choice| {
                self.hooks
                    .with(|hooks| (hooks.playing)(&choice.option))
                    .map(|action| (choice, action))
            })
        {
            self.play(choice.option.clone(), action);
        } else if let Some(choice) = live {
            self.choose_live(choice, false);
        } else {
            self.show_details(event, false);
        }
    }

    pub(crate) fn show_details(self, event: EventKey, failed: bool) {
        if self.open.get_untracked() {
            self.hooks.with(|hooks| (hooks.cancel_play)());
            self.panel.set(Pane::Details(event, None, failed));
        }
    }

    pub(crate) fn choices(self, key: &EventKey) -> Vec<Choice> {
        self.snapshot.with(|snapshot| {
            let key = snapshot.canonical(key);
            snapshot
                .options
                .iter()
                .filter(|choice| &choice.option.event == key)
                .cloned()
                .collect()
        })
    }

    pub(crate) fn details_actions(self, key: &EventKey) -> Vec<DetailsAction> {
        let now = self.now();
        let snapshot = self.snapshot();
        let key = snapshot.canonical(key);
        let mut actions: Vec<_> = self
            .choices(key)
            .into_iter()
            .filter_map(|choice| {
                if choice.in_schedule
                    && (choice.option.confirms_live(key, now) || choice.start_over)
                {
                    Some(DetailsAction::Watch(choice.option))
                } else if !choice.in_schedule && choice.option.confirms_live(key, now) {
                    Some(DetailsAction::Switch(choice.option))
                } else {
                    None
                }
            })
            .collect();
        actions.extend(
            self.choices(key)
                .into_iter()
                .filter(|choice| {
                    choice.in_schedule
                        && choice.option.confirms_live(key, now)
                        && (!choice.start_over || self.scores() == Scores::Visible)
                        && self
                            .hooks
                            .with(|hooks| (hooks.can_multiview)(&choice.option))
                })
                .map(|choice| DetailsAction::Multiview(choice.option)),
        );
        actions.extend(
            self.choices(key)
                .into_iter()
                .filter(|choice| {
                    choice.in_schedule
                        && choice.option.confirms_live(key, now)
                        && self.hooks.with(|hooks| (hooks.can_record)(&choice.option))
                })
                .map(|choice| DetailsAction::Record(choice.option)),
        );
        if let Some(event) = self.event(key) {
            for team in &event.participants {
                let state = toggle_follow(snapshot.follows.teams.contains(&team.key));
                actions.push(DetailsAction::Follow(
                    SportsFollow::Team(team.key.clone()),
                    state,
                ));
                actions.push(DetailsAction::TeamOptions(team.key.clone()));
            }
            if let Some(reminder) = self
                .hooks
                .with(|hooks| (hooks.reminders)())
                .into_iter()
                .find(|reminder| snapshot.canonical(&reminder.event) == key)
            {
                actions.push(DetailsAction::Reminder(ReminderEdit::Cancel(reminder.key)));
            } else if is_upcoming(&event, now)
                && snapshot.reminder_events.contains(key)
                && self.hooks.with(|hooks| (hooks.reminder_delivery)()) != Delivery::Unavailable
                && let Some(game) = event.interval
            {
                actions.push(DetailsAction::Reminder(ReminderEdit::Add(
                    event.key.clone(),
                    game,
                )));
            }
            // Unidentified feed listings can be browsed but have no durable league target.
            if event.league.0 != "other" {
                let state = toggle_follow(snapshot.follows.leagues.contains(&event.league));
                actions.push(DetailsAction::Follow(
                    SportsFollow::League(event.league),
                    state,
                ));
            }
        }
        actions.extend(
            self.choices(key)
                .into_iter()
                .filter(|choice| {
                    choice.dismissible
                        && matches!(
                            choice.option.status,
                            WatchStatus::Confirmed | WatchStatus::Possible
                        )
                })
                .map(|choice| DetailsAction::Dismiss(choice.option)),
        );
        actions.push(if self.exploring() {
            DetailsAction::AddPlaylist
        } else {
            DetailsAction::Guide
        });
        actions
    }

    pub(crate) fn choose_detail(self, item: DetailChoice) {
        if let Pane::Details(event, _, _) = self.pane()
            && event == item.event
            && self.details_actions(&event).contains(&item.action)
        {
            self.details_action(item.action);
        }
    }

    fn details_action(self, action: DetailsAction) {
        match action {
            DetailsAction::Watch(option) => {
                let Some(choice) = self
                    .choices(&option.event)
                    .into_iter()
                    .find(|choice| choice.option == option)
                else {
                    return;
                };
                if choice
                    .option
                    .confirms_live(&option.event, self.now.get_untracked())
                {
                    self.choose_live(&choice, true);
                } else if choice.start_over {
                    self.play(option, PlaybackIntent::StartOver);
                }
            }
            DetailsAction::Switch(option) => {
                self.hooks.with(|hooks| (hooks.cancel_play)());
                self.hooks.with(|hooks| (hooks.switch)(option));
            }
            DetailsAction::Follow(follow, state) => {
                if self.follow_pending.get_untracked() {
                    return;
                }
                self.follow_pending.set(true);
                let (run, save) = self
                    .hooks
                    .with(|hooks| (Rc::clone(&hooks.spawn), Rc::clone(&hooks.follow)));
                run(Box::pin(async move {
                    let result = save(follow, state).await;
                    batch(|| {
                        if self.follow_pending.try_set(false)
                            && let Some(follows) = result
                        {
                            self.follow_revision
                                .update(|revision| *revision = revision.wrapping_add(1));
                            self.update_follows(follows);
                        }
                    });
                }));
            }
            DetailsAction::TeamOptions(team) => self.open_team_options(team),
            DetailsAction::Multiview(option) => {
                self.panel.set(Pane::Grid);
                self.hooks.with(|hooks| (hooks.add_multiview)(option));
            }
            DetailsAction::Record(option) => self.hooks.with(|hooks| (hooks.record)(option)),
            DetailsAction::Reminder(edit) => self.hooks.with(|hooks| (hooks.edit_reminder)(edit)),
            DetailsAction::Dismiss(option) => {
                self.hooks.with(|hooks| (hooks.cancel_play)());
                let key = option.event.clone();
                let (run, dismiss) = self
                    .hooks
                    .with(|hooks| (Rc::clone(&hooks.spawn), Rc::clone(&hooks.dismiss)));
                run(Box::pin(async move {
                    let dismissed = dismiss(option).await;
                    if self.open.try_get() == Some(true) {
                        if let Pane::Details(shown, _, _) = self.pane() {
                            let snapshot = self.snapshot();
                            if snapshot.canonical(&shown) == snapshot.canonical(&key) {
                                self.show_details(shown, !dismissed);
                            }
                        }
                        self.reload();
                    }
                }));
            }
            DetailsAction::Guide => {
                self.leave();
                self.hooks.with(|hooks| (hooks.open_guide)());
            }
            DetailsAction::AddPlaylist => self.control(SportsControl::AddPlaylist),
        }
    }

    fn choose_live(self, choice: &Choice, details: bool) {
        if choice.start_over && self.scores() == Scores::Hidden {
            self.hooks.with(|hooks| (hooks.cancel_play)());
            self.panel
                .set(Pane::StartOver(choice.option.clone(), 0, details));
        } else {
            self.play(choice.option.clone(), PlaybackIntent::Live);
        }
    }

    fn fullscreen(self) {
        self.hooks.with(|hooks| (hooks.fullscreen)());
    }

    pub(crate) fn play(self, option: WatchOption, intent: PlaybackIntent) {
        self.panel.set(Pane::Grid);
        self.hooks.with(|hooks| (hooks.play)(option, intent));
    }

    pub(crate) fn back(self) {
        self.hooks.with(|hooks| (hooks.cancel_play)());
        let search_origin = self.search_origin.get_untracked();
        match self.pane() {
            Pane::Grid | Pane::Details(..) if search_origin == Some(SearchOrigin::Library) => {
                self.close();
            }
            Pane::Grid | Pane::Details(..) if search_origin == Some(SearchOrigin::Sports) => {
                self.search_origin.set(None);
                self.panel.set(Pane::Grid);
                self.hooks.with(|hooks| (hooks.return_search)());
            }
            Pane::Grid | Pane::Controls(_) | Pane::Groups | Pane::Rail(_) => self.exit_browse(),
            Pane::Options(OptionsTarget::Group(_), _) => self.panel.set(Pane::Groups),
            Pane::Options(
                OptionsTarget::Team {
                    details: Some(event),
                    ..
                },
                _,
            ) => {
                self.show_details(event, false);
            }
            Pane::Options(..) | Pane::Details(..) | Pane::StartOver(_, _, false) => {
                self.panel.set(Pane::Grid);
            }
            Pane::StartOver(option, _, true) => self.show_details(option.event, false),
            Pane::FixtureConsent(_) => self.close(),
        }
    }

    pub(crate) fn key(self, action: Action) {
        let pane = self.pane();
        match (action, &pane) {
            (Action::Back, _) => return self.back(),
            (Action::ReturnToPlayer, _) => return self.fullscreen(),
            (Action::OpenSearch, Pane::Grid | Pane::Groups | Pane::Controls(_)) => {
                return self.control(SportsControl::Search);
            }
            (Action::JumpToNow, Pane::Grid | Pane::Groups | Pane::Controls(_)) => {
                return self.control(SportsControl::Now);
            }
            _ => {}
        }
        match pane {
            Pane::Grid => match action {
                Action::MoveLeft => self.move_game(Move::Left),
                Action::MoveRight => self.move_game(Move::Right),
                Action::MoveUp | Action::PageUp => self.move_game(Move::Up),
                Action::MoveDown | Action::PageDown => self.move_game(Move::Down),
                Action::ShowMenu => {
                    if let Some(event) = self.focus.get_untracked().event {
                        self.show_details(event, false);
                    }
                }
                Action::Select => self.activate_focused(),
                Action::ShowGroups | Action::ToggleGroups => self.panel.set(Pane::Groups),
                _ => {}
            },
            Pane::Groups => match action {
                Action::ShowMenu => self.open_group_options(self.focus().group),
                Action::MoveUp | Action::MoveDown => {
                    let groups = self.groups();
                    let group = self.focus.get_untracked().group;
                    if let Some(at) = groups.iter().position(|entry| entry == &group) {
                        self.select_group(
                            groups[neighbor(at, groups.len(), action == Action::MoveDown)].clone(),
                        );
                        self.panel.set(Pane::Groups);
                    }
                }
                Action::MoveRight | Action::Select | Action::ToggleGroups => {
                    self.panel.set(Pane::Grid)
                }
                Action::MoveLeft if self.exploring() => self.exit_browse(),
                Action::MoveLeft => self.panel.set(Pane::Rail(RailItem::Sports)),
                _ => {}
            },
            Pane::Rail(item) => match action {
                Action::MoveUp | Action::MoveDown => {
                    let items = self.rail_items();
                    if let Some(at) = items.iter().position(|candidate| *candidate == item) {
                        let next = neighbor(at, items.len(), action == Action::MoveDown);
                        self.panel.set(Pane::Rail(items[next]));
                    } else {
                        self.panel.set(Pane::Rail(RailItem::Sports));
                    }
                }
                Action::MoveRight | Action::Select => self.choose_destination(item),
                _ => {}
            },
            Pane::Controls(selected) => {
                let controls = self.controls();
                let at = controls
                    .iter()
                    .position(|control| control == &selected)
                    .unwrap_or(0);
                match action {
                    Action::MoveLeft | Action::MoveRight => {
                        let at = neighbor(at, controls.len(), action == Action::MoveRight);
                        if let Some(control) = controls.get(at) {
                            self.panel.set(Pane::Controls(control.clone()));
                        }
                    }
                    Action::MoveDown => self.panel.set(Pane::Grid),
                    Action::Select if controls.contains(&selected) => self.control(selected),
                    _ => {}
                }
            }
            Pane::Options(target, selected) => {
                let choices = self.menu_choices();
                let at = option_index(&choices, selected.as_ref());
                match action {
                    Action::MoveUp | Action::MoveDown => {
                        let next = at.map_or(0, |at| {
                            neighbor(at, choices.len(), action == Action::MoveDown)
                        });
                        let selected = choices.get(next).map(|choice| choice.action.clone());
                        self.panel.set(Pane::Options(target, selected));
                    }
                    Action::Select => {
                        if let Some(choice) = at.and_then(|at| choices.get(at)) {
                            self.apply_option(choice.clone());
                        }
                    }
                    Action::ShowMenu => self.back(),
                    _ => {}
                }
            }
            Pane::Details(event, selected, failed) => {
                let actions = self.details_actions(&event);
                let at = details_index(&actions, selected.as_ref());
                match action {
                    Action::MoveUp | Action::MoveDown => {
                        let at = neighbor(at, actions.len(), action == Action::MoveDown);
                        self.panel
                            .set(Pane::Details(event, actions.get(at).cloned(), failed));
                    }
                    Action::Select => {
                        if let Some(action) = actions.get(at) {
                            self.details_action(action.clone());
                        }
                    }
                    Action::ShowMenu => self.back(),
                    _ => {}
                }
            }
            Pane::StartOver(option, at, details) => match action {
                Action::MoveLeft | Action::MoveRight => self.panel.set(Pane::StartOver(
                    option,
                    neighbor(at, 2, action == Action::MoveRight),
                    details,
                )),
                Action::Select => self.play(
                    option,
                    if at == 0 {
                        PlaybackIntent::StartOver
                    } else {
                        PlaybackIntent::Live
                    },
                ),
                _ => {}
            },
            Pane::FixtureConsent(at) => match action {
                Action::MoveLeft | Action::MoveRight => self.panel.set(Pane::FixtureConsent(
                    neighbor(at, 2, action == Action::MoveRight),
                )),
                Action::Select if at == 0 => self.back(),
                Action::Select => self.enable_fixtures(),
                _ => {}
            },
        }
    }
}

fn group_anchor(group: &GroupKey, events: &[Event], now: i64) -> i64 {
    if !matches!(group, GroupKey::League(_)) {
        return now;
    }
    events
        .iter()
        .filter_map(|event| event.interval)
        .filter(|interval| interval.end() > now)
        .map(|interval| now.max(interval.start()))
        .min()
        .unwrap_or(now)
}

fn follows_event(
    follows: &SportsFollows,
    event: &Event,
    preferences: Option<&BrowsePreferences>,
) -> bool {
    follows.leagues.contains(&event.league)
        || event.participants.iter().any(|team| {
            follows.teams.contains(&team.key)
                && preferences
                    .is_none_or(|preferences| !preferences.hidden_teams.contains_key(&team.key))
        })
}

fn toggle_follow(followed: bool) -> FollowState {
    if followed {
        FollowState::Unfollowed
    } else {
        FollowState::Following
    }
}

/// Keep an exact menu choice by identity. A removed choice returns to the guide action.
pub(crate) fn details_index(actions: &[DetailsAction], selected: Option<&DetailsAction>) -> usize {
    match selected {
        Some(selected) => actions
            .iter()
            .position(|action| action == selected)
            .unwrap_or(actions.len().saturating_sub(1)),
        None => 0,
    }
}

fn option_index(choices: &[MenuChoice], selected: Option<&OptionAction>) -> Option<usize> {
    match selected {
        Some(action) => choices.iter().position(|choice| &choice.action == action),
        None => (!choices.is_empty()).then_some(0),
    }
}

fn neighbor(at: usize, count: usize, forward: bool) -> usize {
    let last = count.saturating_sub(1);
    if forward {
        at.saturating_add(1).min(last)
    } else {
        at.saturating_sub(1).min(last)
    }
}

fn is_upcoming(event: &Event, now: i64) -> bool {
    !matches!(
        event.status,
        EventStatus::Canceled | EventStatus::Final | EventStatus::Postponed
    ) && event
        .interval
        .is_some_and(|interval| interval.start() >= now)
}

#[cfg(test)]
mod tests;
