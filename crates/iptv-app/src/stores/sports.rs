//! Window-local Sports navigation, reading owner-published fixture and lineup snapshots.

mod options;

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use iptv_core::live::Identity;
use iptv_core::sports::identity::EventLinks;
use iptv_core::sports::leagues::{EmptyRows, Schedule};
use iptv_core::sports::reminders::{Delivery, Reminder, ReminderKey};
use iptv_core::sports::{
    BrowsePreferences, Event, EventKey, EventStatus, Interval, LeagueKey, Team, TeamKey, VenueRole,
    WatchOption, WatchStatus,
};
use iptv_nav::Action;
use iptv_presentation::sports::channel_row;
use iptv_presentation::sports::score_privacy::{
    EventFacts, HubFacts, event_scores, feed_names_shown, preview_caption_generic, reveal_offered,
};
use iptv_presentation::{
    browse::RailItem,
    guide::Move,
    menu::{MenuItem, Row, SportsItem},
    sports::{self, Absence, AbsenceReason, Focus, GroupKey, Panel, RowKey, Scores},
};
pub(crate) use iptv_runtime::sports::fixtures::FixtureCoverage;
use iptv_runtime::sports::{
    FixtureEvidence, GuideCupAiring, ReminderTime, SportsFollows, schedule_team_key,
};
pub(crate) use iptv_runtime::sports::{FollowState, GuideCoverage, SportsFollow};
use nsh_core::element::ImageSrc;
use nsh_core::prelude::*;

use crate::kit::listing_labels::ProgrammeTeams;
use crate::stores::ports::BoxFuture;
use crate::stores::surfaces::{Surface, SurfacesStore};

// Maximum time a followed team's final stays in Today after the fixture ends.
const FINAL_RETENTION_SECONDS: i64 = 24 * 60 * 60;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Choice {
    pub option: WatchOption,
    pub source: String,
    pub in_schedule: bool,
    pub start_over: bool,
    pub plays: u32,
    /// The channel's number in the current guide, while it lists the channel.
    pub number: Option<u32>,
    /// The guide listing's own title for this airing.
    pub listing: Option<String>,
}

pub(crate) struct ChannelFacts {
    pub candidates: usize,
    pub notice: Option<ChannelNotice>,
    pub finished: Option<String>,
    pub replay_retention: Option<String>,
    pub first: Option<(String, &'static str)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct ChoiceOrder(bool);

impl ChoiceOrder {
    pub(crate) const SNAPSHOT: Self = Self(false);
    pub(crate) const PANEL: Self = Self(true);
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Snapshot {
    pub events: Vec<Event>,
    /// Team names derived from the published events for score-hidden listings.
    pub programme_teams: ProgrammeTeams,
    pub links: EventLinks,
    pub options: Vec<Choice>,
    /// The read that produced this snapshot (see `FixtureRequests::generation`).
    /// 0 is a snapshot that belongs to no read, which is always current.
    pub request: u64,
    pub guide: GuideCoverage,
    pub complete_fixture_windows: BTreeMap<LeagueKey, Interval>,
    pub fixture_leagues: BTreeSet<LeagueKey>,
    pub fixture_status: FixtureCoverage,
    pub reminder_events: std::collections::BTreeSet<EventKey>,
    pub official_reminder_times: BTreeMap<EventKey, Interval>,
    pub fixture_events: BTreeSet<EventKey>,
    pub fresh_fixture_events: BTreeSet<EventKey>,
    pub fixture_completions: BTreeMap<EventKey, i64>,
    pub replay_until: BTreeMap<EventKey, Vec<(Identity, Interval, i64)>>,
    pub cup_airings: BTreeMap<TeamKey, Vec<GuideCupAiring>>,
    pub suppressed_fixtures: Vec<Event>,
    pub feed_rules: std::collections::HashMap<Identity, Vec<iptv_core::sports::mappings::Binding>>,
    pub team_feeds: Vec<iptv_runtime::sports::TeamFeed>,
    pub detected_channels: BTreeMap<TeamKey, Identity>,
    pub broadcast_networks: BTreeMap<EventKey, String>,
    pub fixture_labels: BTreeMap<EventKey, String>,
    pub venue_roles: BTreeMap<EventKey, [VenueRole; 2]>,
    pub follows: SportsFollows,
    /// Known roster teams for leagues that can display empty rows.
    pub directory: BTreeMap<LeagueKey, Vec<Team>>,
}

impl Default for Snapshot {
    fn default() -> Self {
        Self {
            events: Vec::new(),
            programme_teams: ProgrammeTeams::default(),
            links: EventLinks::default(),
            options: Vec::new(),
            request: 0,
            guide: GuideCoverage::Unknown,
            complete_fixture_windows: BTreeMap::new(),
            fixture_leagues: BTreeSet::new(),
            fixture_status: FixtureCoverage::Unsupported,
            reminder_events: Default::default(),
            official_reminder_times: BTreeMap::new(),
            fixture_events: BTreeSet::new(),
            fresh_fixture_events: BTreeSet::new(),
            fixture_completions: BTreeMap::new(),
            replay_until: BTreeMap::new(),
            cup_airings: BTreeMap::new(),
            suppressed_fixtures: Vec::new(),
            feed_rules: Default::default(),
            team_feeds: Vec::new(),
            detected_channels: BTreeMap::new(),
            broadcast_networks: BTreeMap::new(),
            fixture_labels: BTreeMap::new(),
            venue_roles: BTreeMap::new(),
            directory: BTreeMap::new(),
            follows: SportsFollows::default(),
        }
    }
}

impl Snapshot {
    fn final_expiry(&self, event: &Event, game: Interval) -> i64 {
        self.fixture_completions
            .get(&event.key)
            .copied()
            .unwrap_or_else(|| game.end())
            .saturating_add(FINAL_RETENTION_SECONDS)
    }

    fn canonical<'a>(&'a self, original: &'a EventKey) -> &'a EventKey {
        self.links.game_of(original)
    }

    fn evidence(&self) -> FixtureEvidence<'_> {
        FixtureEvidence {
            events: &self.events,
            fixture_events: &self.fixture_events,
            suppressed_fixtures: &self.suppressed_fixtures,
            official_times: &self.official_reminder_times,
            complete_windows: &self.complete_fixture_windows,
        }
    }

    fn reminder_time(&self, event: &Event) -> Option<ReminderTime> {
        self.evidence().reminder_time(event)
    }

    fn guide_events(&self) -> impl Iterator<Item = &Event> {
        self.evidence().guide_events()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HubHint {
    WatchOrReplay,
    Preview,
    FullScreen,
    Channels,
    Reminder,
    ClubOptions,
    ClubGuide,
    WatchCup,
    Replay,
}

/// The time tabs share the cross-league feed. They are not synthetic leagues.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum SpotlightTime {
    #[default]
    Today,
    Live,
    Upcoming,
}

pub(crate) struct SportsNavigation {
    pub groups: Vec<GroupKey>,
    pub rail_items: Vec<RailItem>,
    #[cfg(feature = "mixed-screens")]
    pub tabs: Vec<(GroupKey, SpotlightTime)>,
    #[cfg(feature = "mixed-screens")]
    pub time: SpotlightTime,
    #[cfg(feature = "mixed-screens")]
    pub back_leaves_layer: bool,
}

pub(crate) struct GroupSelection {
    pub group: GroupKey,
    pub time: SpotlightTime,
}

impl From<GroupKey> for GroupSelection {
    fn from(group: GroupKey) -> Self {
        Self {
            group,
            time: SpotlightTime::Today,
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct HubHeader {
    pub event: Option<Event>,
    pub club: Option<Team>,
    pub absence_line: Option<String>,
    pub absence_next: Option<String>,
    pub load: HubLoad,
    pub channel: Option<(String, &'static str)>,
    pub replay_retention: Option<String>,
    pub channel_notice: Option<ChannelNotice>,
    pub candidate_count: usize,
    pub hint: Option<HubHint>,
    pub next_schedule: Option<(LeagueKey, Event)>,
    /// The preview caption reads "Current preview": scores are hidden, or a
    /// Sports replay plays in the preview (a channel's name can carry a score).
    pub generic_caption: bool,
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct ClubRowText {
    pub title: String,
    pub status: String,
    pub next: Option<String>,
    pub reminder: Option<String>,
    pub cup: Option<(String, bool)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct TimelineFacts {
    pub window: Interval,
    pub pan_generation: u64,
    pub pan_target: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct HubLoad {
    pub reading_guide: bool,
    pub guide_failed: bool,
    pub fixtures_failed: bool,
    pub empty_favorites: bool,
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

/// Where the Sports hub's keys go. A game's panel and the team and group
/// options are the shared context menu's (`stores/menu.rs`), not panes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Pane {
    Grid,
    ClubGuide,
    Groups,
    Rail(RailItem),
    Controls(SportsControl),
    /// The question before watching a live game with hidden scores; `true`
    /// when Back returns to the game's panel.
    StartOver(Rc<WatchOption>, usize, bool, String),
    FixtureConsent(ConsentOpening, usize),
}

/// The particular question the viewer was shown, independent of its focus.
#[derive(Clone, Debug)]
pub(crate) struct ConsentOpening(Rc<()>);

impl PartialEq for ConsentOpening {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for ConsentOpening {}

/// What a game's panel offers, in its order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum DetailsAction {
    /// Watches this channel full screen: the game live, or the channel now
    /// before an upcoming game.
    Watch(WatchOption),
    /// Watches from kickoff, from the channel's catch-up.
    FromKickoff(WatchOption),
    Switch(WatchOption),
    Follow(SportsFollow, FollowState),
    TeamOptions(TeamKey),
    Multiview(WatchOption),
    Record(WatchOption),
    Reminder(ReminderEdit),
    /// Shows or hides this game's score only.
    Score(EventKey),
    AddPlaylist,
    Guide(EventKey),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ReminderEdit {
    Add(EventKey, LeagueKey, ReminderTime),
    Cancel(ReminderKey),
}

pub(crate) const REMINDER_LEAD_MINUTES: u32 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OpenEventFrom {
    Search,
    Reminder,
    Agenda(AgendaAction),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AgendaAction {
    Play,
    Details,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ChannelNotice {
    ListingEnded,
    NoChannel,
    Possible,
}

pub(crate) struct FixtureFacts {
    pub espn: bool,
    pub enabled: bool,
}

type ChannelAvailability = dyn Fn(&Identity) -> Option<bool>;
type ConfirmedGuideChannels = dyn Fn(&Event) -> Vec<Choice>;
type PlayingGame = dyn Fn(&WatchOption) -> Option<PlaybackIntent>;
type TeamImage = dyn Fn(TeamKey, Memo<bool>) -> Signal<Option<ImageSrc>>;
type FinalCutoffChanged = dyn Fn(Option<i64>);

pub(crate) struct Hooks {
    /// Share the score preference while keeping navigation and replay local.
    pub score_peer: Option<SportsStore>,
    pub espn_fixtures: bool,
    pub team_image: Option<Rc<TeamImage>>,
    pub final_cutoff_changed: Option<Rc<FinalCutoffChanged>>,
    pub spawn: Rc<dyn Fn(BoxFuture<()>)>,
    /// Plays from the hub. The late-join chooser requests full screen.
    pub play: Rc<dyn Fn(WatchOption, PlaybackIntent, bool)>,
    pub switch: Rc<dyn Fn(WatchOption)>,
    pub playing: Rc<PlayingGame>,
    pub hide_playback_results: Rc<dyn Fn() -> bool>,
    /// The game a Sports replay or Watch from kickoff is playing. Its score
    /// stays hidden wherever the hub or Search shows it, whatever Show
    /// scores says.
    pub replay_event: Rc<dyn Fn() -> Option<EventKey>>,
    pub can_multiview: Rc<dyn Fn(&WatchOption) -> bool>,
    pub add_multiview: Rc<dyn Fn(WatchOption)>,
    pub can_record: Rc<dyn Fn(&WatchOption) -> bool>,
    pub record: Rc<dyn Fn(WatchOption)>,
    pub reminders: Rc<dyn Fn() -> Vec<Reminder>>,
    pub reminder_delivery: Rc<dyn Fn() -> Delivery>,
    pub reminder_permission:
        Rc<dyn Fn() -> Option<nsh_core::notifications::NotificationPermission>>,
    pub enable_reminder_notifications: Rc<dyn Fn()>,
    pub edit_reminder: Rc<dyn Fn(ReminderEdit)>,
    pub cancel_play: Rc<dyn Fn()>,
    /// Whether the library catalog is shown, so a search opened over it has
    /// something to return to.
    pub library_catalog_shown: Rc<dyn Fn() -> bool>,
    pub rail_items: Rc<dyn Fn() -> Vec<RailItem>>,
    pub open_destination: Rc<dyn Fn(RailItem)>,
    /// The hub's own game is the video playing.
    pub video_is_the_hubs: Rc<dyn Fn() -> bool>,
    pub open_guide: Rc<dyn Fn(Event)>,
    pub forget_answer: Rc<dyn Fn(&WatchOption)>,
    pub favorite_channel: Rc<dyn Fn(&WatchOption) -> bool>,
    pub confirmed_guide_channels: Rc<ConfirmedGuideChannels>,
    /// Whether the viewer said Yes to this channel for its game, on this
    /// TV (tracked).
    pub confirmed: Rc<dyn Fn(&WatchOption) -> bool>,
    pub refresh_guide: Rc<dyn Fn()>,
    pub fixture_consent: Rc<dyn Fn() -> bool>,
    pub add_playlist: Rc<dyn Fn()>,
    pub fullscreen: Rc<dyn Fn()>,
    /// Watches a channel full screen at once, from a panel's row.
    pub watch: Rc<dyn Fn(WatchOption, PlaybackIntent)>,
    pub watch_cup: Rc<dyn Fn(GuideCupAiring)>,
    /// Current access, or None for an allowed channel in another playlist.
    pub channel_available: Rc<ChannelAvailability>,
    pub agenda: fn() -> bool,
    pub fixture_directory: BTreeMap<LeagueKey, Vec<Team>>,
    pub organization: Option<BrowsePreferences>,
    pub save_organization: Rc<dyn Fn(BrowsePreferences) -> BoxFuture<bool>>,
    pub follow: Rc<dyn Fn(SportsFollow, FollowState) -> BoxFuture<Option<SportsFollows>>>,
}

impl Default for Hooks {
    fn default() -> Self {
        Self {
            score_peer: None,
            espn_fixtures: false,
            team_image: None,
            final_cutoff_changed: None,
            spawn: Rc::new(|task| drop(spawn(task))),
            play: Rc::new(|_, _, _| {}),
            switch: Rc::new(|_| {}),
            playing: Rc::new(|_| None),
            hide_playback_results: Rc::new(|| false),
            replay_event: Rc::new(|| None),
            can_multiview: Rc::new(|_| false),
            add_multiview: Rc::new(|_| {}),
            can_record: Rc::new(|_| false),
            record: Rc::new(|_| {}),
            reminders: Rc::new(Vec::new),
            reminder_delivery: Rc::new(|| Delivery::Unavailable),
            reminder_permission: Rc::new(|| None),
            enable_reminder_notifications: Rc::new(|| {}),
            edit_reminder: Rc::new(|_| {}),
            cancel_play: Rc::new(|| {}),
            library_catalog_shown: Rc::new(|| false),
            rail_items: Rc::new(|| vec![RailItem::Tv, RailItem::Sports]),
            video_is_the_hubs: Rc::new(|| false),
            open_destination: Rc::new(|_| {}),
            open_guide: Rc::new(|_| {}),
            forget_answer: Rc::new(|_| {}),
            favorite_channel: Rc::new(|_| false),
            confirmed_guide_channels: Rc::new(|_| Vec::new()),
            confirmed: Rc::new(|_| false),
            refresh_guide: Rc::new(|| {}),
            fixture_consent: Rc::new(|| true),
            add_playlist: Rc::new(|| {}),
            fullscreen: Rc::new(|| {}),
            watch: Rc::new(|_, _| {}),
            watch_cup: Rc::new(|_| {}),
            channel_available: Rc::new(|_| Some(true)),
            agenda: || false,
            fixture_directory: BTreeMap::new(),
            organization: Some(BrowsePreferences::default()),
            save_organization: Rc::new(|_| Box::pin(async { true })),
            follow: Rc::new(|_, _| Box::pin(async { None })),
        }
    }
}

#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct FixtureRequests {
    pub pending: BTreeSet<LeagueKey>,
    pub failed: BTreeSet<LeagueKey>,
    /// Which read of the hub these requests belong to. A later read has a
    /// higher number; 0 is a store that was never given one.
    pub generation: u64,
}

#[derive(Clone, Copy)]
pub(crate) struct SportsStore {
    hooks: Stored<Hooks>,
    surfaces: SurfacesStore,
    /// The game route as the store last saw it, and whether the hub was
    /// open then: what tells a game that went from one it closed itself.
    game_seen: Stored<Option<(EventKey, bool)>>,
    panel: Signal<Pane>,
    drawer_return: Signal<Pane>,
    focus: Signal<Focus>,
    entry_focus_pending: Stored<bool>,
    /// The read that was newest when the entry-focus wish was made. Only a
    /// result of a later read can spend the wish: an older result is about
    /// the state the hub had before it was reopened.
    entry_focus_after: Stored<u64>,
    /// The hub was left through its left panel with its game playing:
    /// choosing Sports again shows it as it was, the tab or league and the
    /// game that had the focus.
    place_kept: Stored<bool>,
    now: Signal<i64>,
    window: Signal<Interval>,
    today: Signal<Interval>,
    schedule_day: Signal<Option<Interval>>,
    spotlight_time: Signal<SpotlightTime>,
    agenda: Memo<bool>,
    scores: Signal<Scores>,
    /// Games whose score the viewer chose to see, until they leave Sports.
    revealed: Signal<BTreeSet<EventKey>>,
    unscheduled_reminders: Signal<BTreeMap<ReminderKey, EventKey>>,
    /// The game whose chosen airing could not play.
    failed_game: Signal<Option<EventKey>>,
    /// That game as the hub knew it when the airing failed. The hub's next
    /// rebuild may no longer list it (its channel is still locked: the PIN
    /// counts at the commit the failure prevented), and the notice that says
    /// so must outlast the rebuild.
    failed_event: Signal<Option<Event>>,
    snapshot: Signal<Rc<Snapshot>>,
    loading: Signal<bool>,
    failed: Signal<bool>,
    refresh: Signal<u64>,
    organization: Signal<Option<Rc<BrowsePreferences>>>,
    organization_loaded: Stored<bool>,
    organization_pending: Signal<bool>,
    follow_pending: Signal<bool>,
    follow_revision: Signal<u64>,
    reset_pan: Signal<(u64, Option<i64>)>,
    fixture_only: Signal<bool>,
    fixture_supported: Signal<bool>,
    fixture_requests: Signal<FixtureRequests>,
    fixture_enabled: Signal<bool>,
}

impl SportsStore {
    pub(crate) fn new(
        mut hooks: Hooks,
        surfaces: SurfacesStore,
        now: i64,
        today: Interval,
        window: Interval,
    ) -> Self {
        let final_cutoff_changed = hooks.final_cutoff_changed.take();
        let scores = hooks
            .score_peer
            .take()
            .map(|p| p.scores)
            .unwrap_or_else(|| signal(Scores::Hidden));
        let organization_loaded = stored(hooks.organization.is_some());
        let organization = signal(hooks.organization.clone().map(Rc::new));
        let agenda = computed(hooks.agenda);
        let snapshot = Snapshot {
            directory: std::mem::take(&mut hooks.fixture_directory),
            ..Snapshot::default()
        };
        let store = Self {
            hooks: stored(hooks),
            surfaces,
            game_seen: stored(None),
            panel: signal(Pane::Grid),
            drawer_return: signal(Pane::Grid),
            focus: signal(Focus::new(GroupKey::Today, now)),
            entry_focus_pending: stored(false),
            entry_focus_after: stored(0),
            place_kept: stored(false),
            now: signal(now),
            window: signal(window),
            today: signal(today),
            schedule_day: signal(None),
            spotlight_time: signal(SpotlightTime::Today),
            agenda,
            scores,
            revealed: signal(BTreeSet::new()),
            unscheduled_reminders: signal(BTreeMap::new()),
            failed_game: signal(None),
            failed_event: signal(None),
            snapshot: signal(Rc::new(snapshot)),
            loading: signal(false),
            failed: signal(false),
            refresh: signal(0),
            organization,
            organization_loaded,
            organization_pending: signal(false),
            follow_pending: signal(false),
            follow_revision: signal(0),
            reset_pan: signal((0, None)),
            fixture_only: signal(false),
            fixture_supported: signal(false),
            fixture_requests: signal(FixtureRequests::default()),
            fixture_enabled: signal(false),
        };
        effect(move || {
            let _ = agenda.get();
            if store.is_open_untracked() {
                untracked(|| store.reconcile());
            }
        });
        let game = computed(move || surfaces.game());
        effect(move || {
            let game = game.get();
            untracked(|| store.follow_game(game));
        });
        if let Some(changed) = final_cutoff_changed {
            let cutoff = computed(move || {
                if store.is_open() {
                    store.next_final_cutoff()
                } else {
                    None
                }
            });
            effect(move || changed(cutoff.get()));
        }
        store
    }

    /// Opens the hub, optionally starting at a followed team once its row is available.
    pub(crate) fn show(self, focus_followed: bool) {
        if !self.is_open_untracked() {
            let focus_followed = focus_followed && !self.place_kept.replace(false);
            batch(|| {
                if focus_followed {
                    // A fresh visit starts at Now. Returns from a game keep their destination.
                    let group = self.focus.get_untracked().group;
                    self.focus.set(Focus::new(group, self.now.get_untracked()));
                    self.request_pan(None);
                }
                self.entry_focus_pending.replace(focus_followed);
                // What the hub already holds may spend the wish now. What is
                // still missing waits for a read made after this opening.
                self.entry_focus_after.replace(0);
                self.panel.set(Pane::Grid);
                self.reconcile();
                self.entry_focus_after
                    .replace(self.fixture_requests.get_untracked().generation);
                self.surfaces.open(Surface::Sports);
            });
        }
    }

    fn rail_items(self) -> Vec<RailItem> {
        self.hooks.with(|hooks| (hooks.rail_items)())
    }

    pub(crate) fn choose_destination(self, item: RailItem) {
        if !untracked(|| self.rail_items().contains(&item)) {
            return;
        }
        match item {
            RailItem::Sports if crate::kit::layout::sports_matchday() => {
                self.panel.set(self.drawer_return.get_untracked())
            }
            RailItem::Sports => self.panel.set(Pane::Groups),
            RailItem::Search => self.control(SportsControl::Search),
            _ => {
                let open = self.hooks.with(|hooks| Rc::clone(&hooks.open_destination));
                if item == RailItem::Tv {
                    let keep = self.hooks.with(|hooks| (hooks.video_is_the_hubs)());
                    batch(|| {
                        self.leave();
                        self.place_kept.replace(keep);
                        open(item);
                    });
                } else {
                    // A section chosen in the panel opens over the hub, which
                    // stays below it: Back returns to the hub's page, and Live
                    // TV is only what the viewer chooses (#1231).
                    open(item);
                }
            }
        }
    }

    pub(crate) fn close(self) {
        self.drop_search_without_library();
        self.leave();
    }

    /// A search under Sports returns when Sports goes, unless the library it
    /// was opened over is not shown: then it goes too.
    fn drop_search_without_library(self) {
        if !self.hooks.with(|hooks| (hooks.library_catalog_shown)()) {
            self.surfaces.close(&Surface::Search);
        }
    }

    fn cancel_playback(self) {
        let cancel = self.hooks.with(|hooks| Rc::clone(&hooks.cancel_play));
        cancel();
    }

    fn leave(self) {
        self.cancel_playback();
        // Leaving closes the game as well: nothing is left to follow.
        self.game_seen.replace(None);
        batch(|| {
            self.surfaces.close_panel_alone();
            self.surfaces.close(&Surface::Sports);
            self.surfaces.close_game();
        });
        self.entry_focus_pending.replace(false);
        self.fixture_only.set(false);
        self.schedule_day.set(None);
        self.panel.set(Pane::Grid);
        // Per-game reveals end here. The session preference survives.
        self.clear_score_reveals();
        self.failed_game.set(None);
        self.failed_event.set(None);
    }

    pub(crate) fn is_open(self) -> bool {
        self.surfaces.contains(&Surface::Sports)
    }

    #[cfg(test)]
    fn surfaces(self) -> SurfacesStore {
        self.surfaces
    }

    fn is_open_untracked(self) -> bool {
        self.surfaces.contains_untracked(&Surface::Sports)
    }

    #[cfg(feature = "mixed-screens")]
    fn back_leaves_layer(self) -> bool {
        self.exploring()
            || self.surfaces.contains(&Surface::Search)
            || (self.pane() == Pane::Grid && self.surfaces.game().is_some())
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
                    self.ask_fixture_consent();
                } else if matches!(self.panel.get_untracked(), Pane::FixtureConsent(..)) {
                    self.panel.set(Pane::Grid);
                }
            }
            if !enabled {
                self.fixture_requests.set(FixtureRequests {
                    generation: self.fixture_requests.get_untracked().generation,
                    ..FixtureRequests::default()
                });
                // Never expose revoked fixture render data while the local query reloads.
                let (follows, directory) = self.snapshot.with_untracked(|snapshot| {
                    (snapshot.follows.clone(), snapshot.directory.clone())
                });
                self.snapshot.set(Rc::new(Snapshot {
                    follows,
                    directory,
                    ..Snapshot::default()
                }));
            }
        });
    }

    pub(crate) fn explore(self) {
        if self.fixture_supported() {
            self.fixture_only.set(true);
            self.show(true);
            if !self.fixture_enabled() {
                self.ask_fixture_consent();
            }
        }
    }

    fn ask_fixture_consent(self) {
        self.panel
            .set(Pane::FixtureConsent(ConsentOpening(Rc::new(())), 0));
    }

    pub(crate) fn answer_fixture_consent(self, opening: &ConsentOpening, enable: bool) -> bool {
        if !matches!(untracked(|| self.panel.try_get()),
            Some(Pane::FixtureConsent(current, _)) if &current == opening)
            || !self.is_open_untracked()
        {
            return false;
        }
        if !enable {
            return self.back();
        }
        if !self.fixture_supported.get_untracked() || self.fixture_enabled.get_untracked() {
            return false;
        }

        let save = self.hooks.with(|hooks| hooks.fixture_consent.clone());
        if !save() {
            return false;
        }
        self.configure_fixtures(self.fixture_supported.get_untracked(), true);
        self.panel.set(Pane::Grid);
        self.reload();
        true
    }

    fn empty_favorites(self) -> bool {
        self.focus().group == GroupKey::Following
            && self.snapshot.with(|snapshot| {
                snapshot.follows.teams.is_empty() && snapshot.follows.leagues.is_empty()
            })
    }

    pub(crate) fn controls(self) -> Vec<SportsControl> {
        if self.empty_favorites() {
            return vec![SportsControl::Search];
        }
        let focus = self.focus();
        let mut controls = vec![
            SportsControl::Now,
            SportsControl::Search,
            SportsControl::Scores,
        ];
        if focus.event.is_none() || self.saved_matchday_row(&focus) {
            controls.insert(0, SportsControl::Refresh);
        }
        let exploring = self.exploring();
        if exploring {
            controls.push(SportsControl::Settings);
        }
        if let Some((_, event)) = self.next_schedule_day() {
            controls.insert(
                usize::from(self.fixture_failure()),
                SportsControl::Next(event.key),
            );
        } else if let Some(event) = self
            .group_events(&focus.group)
            .into_iter()
            .filter(|event| is_upcoming(event, self.now()))
            .min_by_key(|event| event.interval.map(Interval::start))
        {
            if focus.group == GroupKey::Following {
                let first = usize::from(self.fixture_failure());
                controls.insert(first, SportsControl::Next(event.key));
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

    /// The session's Show scores choice (`None`), or whether one game's score
    /// shows (`Some`): that choice, withheld for the game a Sports replay is
    /// playing and while playback hides results.
    pub(crate) fn scores(self, event: Option<&EventKey>) -> Scores {
        event.map_or_else(|| self.scores.get(), |event| self.scores_for(event))
    }

    /// The hub's score-privacy facts. The one place the playback shield and
    /// the replay hooks are read (`score_privacy_stays_with_its_owner`).
    fn hub_facts(self) -> HubFacts {
        let (hide_playback, any_replay) = self.hooks.with(|hooks| {
            (
                (hooks.hide_playback_results)(),
                (hooks.replay_event)().is_some(),
            )
        });
        HubFacts {
            session: self.scores.get(),
            hide_playback,
            any_replay,
        }
    }

    /// The score-privacy facts of one game. A Sports replay playing this game
    /// keeps its score hidden wherever it shows, including in the hub after
    /// Back and in Search.
    fn event_facts(self, event: &EventKey) -> EventFacts {
        let replay = self.hooks.with(|hooks| (hooks.replay_event)());
        EventFacts {
            replayed: replay.is_some_and(|replay| {
                self.snapshot
                    .with(|snapshot| snapshot.canonical(&replay) == snapshot.canonical(event))
            }),
            revealed: self.revealed.with(|revealed| {
                revealed.contains(event)
                    || self
                        .snapshot
                        .with(|snapshot| revealed.contains(snapshot.canonical(event)))
            }),
        }
    }

    /// Whether this game's score shows: every score, or this one alone. The
    /// same game panel opens from the hub and over playback; only playback
    /// shields the replay, without changing the hub preference.
    fn scores_for(self, event: &EventKey) -> Scores {
        event_scores(&self.hub_facts(), &self.event_facts(event))
    }

    /// Shows or hides one game's score.
    fn toggle_score(self, event: &EventKey) {
        let event = self
            .snapshot
            .with(|snapshot| snapshot.canonical(event).clone());
        self.revealed.update(|revealed| {
            if !revealed.remove(&event) {
                revealed.insert(event);
            }
        });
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

    /// The visible schedule range and its latest navigation request.
    pub(crate) fn timeline_facts(self) -> TimelineFacts {
        let (pan_generation, pan_target) = self.pan_reset();
        TimelineFacts {
            window: self.window(),
            pan_generation,
            pan_target,
        }
    }

    fn pan_reset(self) -> (u64, Option<i64>) {
        self.reset_pan.get()
    }

    fn request_pan(self, instant: Option<i64>) {
        self.reset_pan.update(|(generation, prior)| {
            *generation = generation.wrapping_add(1);
            *prior = instant;
        });
    }

    /// The displayed interval for the active Sports group.
    fn window(self) -> Interval {
        let schedule = match self.focus().group {
            GroupKey::League(league) => Schedule::for_league(&league.0),
            _ => Schedule::overview(),
        };
        if let Some(day) = self.schedule_day.get() {
            return day;
        }
        let window = self.displayed_window(schedule);
        let snapshot = self.snapshot();
        let retained = self.retained_finals(&snapshot);
        let first = snapshot
            .events
            .iter()
            .filter(|event| retained.values().any(|key| *key == &event.key))
            .filter_map(|event| event.interval.map(Interval::start))
            .min();
        first
            .and_then(|first| Interval::new(first.min(window.start()), window.end()))
            .unwrap_or(window)
    }

    fn displayed_window(self, schedule: Schedule) -> Interval {
        let window = self.window.get();
        let shown = crate::kit::clock::local_days_after(
            self.today.get().end(),
            schedule.displayed_days_after_today,
        )
        .unwrap_or(window.end());
        Interval::new(window.start(), window.end().min(shown)).unwrap_or(window)
    }

    pub(crate) fn set_time(self, now: i64, today: Interval, window: Interval) {
        let day_changed = self.today.get_untracked() != today;
        let before = self.focus.get_untracked();
        let retains_focus = || {
            let (Some(RowKey::Team(team)), Some(key)) = (&before.row, &before.event) else {
                return false;
            };
            self.snapshot
                .with(|snapshot| self.retained_finals(snapshot).get(team) == Some(&key))
        };
        let kept_final = self.is_open_untracked() && retains_focus();
        batch(|| {
            self.now.set(now);
            self.today.set(today);
            self.window.set(window);
            if !kept_final {
                return;
            }
            let expired = !retains_focus();
            if expired && !self.focus_after_next_kickoff(&before) {
                let moved = if before.group == GroupKey::Today {
                    self.focus_on_entry()
                } else {
                    self.focus_followed_on_entry(before.group.clone(), false)
                };
                if moved {
                    return;
                }
            }
            if expired || day_changed {
                self.reconcile();
                let focus = self.focus.get_untracked();
                if focus.event.is_some() {
                    self.request_pan(Some(focus.anchor));
                }
            }
        });
    }

    fn focus_after_next_kickoff(self, before: &Focus) -> bool {
        let Some(previous) = before.event.as_ref().and_then(|key| self.event(key)) else {
            return false;
        };
        let Some(previous) = previous.interval else {
            return false;
        };
        let Some(row) = before.row.as_ref() else {
            return false;
        };
        let events = self.group_events(&before.group);
        let rows = self.rows(&events, &[]);
        let Some(row) = rows.iter().find(|candidate| &candidate.key == row) else {
            return false;
        };
        if let Some(event) = row
            .events
            .iter()
            .copied()
            .filter(|event| counts_as_kickoff(event))
            .filter(|event| {
                event.interval.is_some_and(|game| {
                    game.start() > previous.start() && game.start() <= self.now()
                })
            })
            .max_by_key(|event| event.interval)
        {
            self.focus.update(|focus| focus.select(row, event));
            return true;
        }
        false
    }

    pub(crate) fn refresh_id(self) -> u64 {
        self.refresh.get()
    }

    fn refresh_guide(self) {
        let refresh = self.hooks.with(|hooks| Rc::clone(&hooks.refresh_guide));
        refresh();
        self.reload();
    }

    pub(crate) fn reload(self) {
        self.refresh.update(|id| *id = id.wrapping_add(1));
        #[cfg(feature = "test-support")]
        crate::test_support::playback::record_sports_hub_reload(self.refresh.get_untracked());
    }

    pub(crate) fn querying(self, requests: FixtureRequests, reading_guide: bool) {
        if requests.generation < self.fixture_requests.get_untracked().generation {
            // The answer of a read the hub has since replaced.
            return;
        }
        batch(|| {
            self.loading.set(reading_guide);
            if reading_guide {
                self.failed.set(false);
            }
            if self.fixture_requests.get_untracked() != requests {
                self.fixture_requests.set(requests);
                self.reconcile();
            }
        });
    }

    pub(crate) fn publish(self, snapshot: Option<Snapshot>) {
        batch(|| {
            self.loading.set(false);
            self.failed.set(snapshot.is_none());
            if let Some(mut snapshot) = snapshot {
                let old = self.snapshot();
                let finals = self.retained_finals(&old);
                let carry = old
                    .events
                    .iter()
                    .filter(|event| {
                        finals.values().any(|key| *key == &event.key)
                            && event
                                .interval
                                .is_some_and(|game| game.end() <= self.window.get().start())
                            && event.participants.iter().any(|team| {
                                snapshot
                                    .follows
                                    .teams
                                    .contains(&schedule_team_key(&event.league, team))
                            })
                    })
                    .filter(|event| {
                        !snapshot
                            .events
                            .iter()
                            .any(|current| current.key == event.key)
                    })
                    .cloned()
                    .collect::<Vec<_>>();
                for event in &carry {
                    if let Some(end) = old.fixture_completions.get(&event.key) {
                        snapshot.fixture_completions.insert(event.key.clone(), *end);
                    }
                }
                snapshot.events.extend(carry);
                snapshot.programme_teams = ProgrammeTeams::from_events(&snapshot.events);
                self.snapshot.set(Rc::new(snapshot));
            } else {
                // Keep the last schedule visible while its choices lose authority.
                self.snapshot.update(|current| {
                    let current = Rc::make_mut(current);
                    current.guide = GuideCoverage::Stale;
                    current.team_feeds.clear();
                    current.feed_rules.clear();
                    current.detected_channels.clear();
                    current.broadcast_networks.clear();
                    current.complete_fixture_windows.clear();
                    current.reminder_events.clear();
                    current.fresh_fixture_events.clear();
                    current.replay_until.clear();
                    current.cup_airings.clear();
                    current.official_reminder_times.clear();
                    if current.fixture_status == FixtureCoverage::Complete {
                        current.fixture_status = FixtureCoverage::Stale;
                    }
                    for choice in &mut current.options {
                        choice.start_over = false;
                        if matches!(
                            choice.option.status,
                            WatchStatus::Confirmed | WatchStatus::Possible
                        ) {
                            choice.option.status = WatchStatus::Stale;
                        }
                    }
                });
            }
            self.reconcile();
        });
    }

    pub(crate) fn snapshot(self) -> Rc<Snapshot> {
        self.snapshot.get()
    }

    fn load_state(self) -> HubLoad {
        HubLoad {
            reading_guide: self.loading.get(),
            guide_failed: self.failed.get()
                || (self.focus().row.is_none() && self.failed_game.get().is_some()),
            fixtures_failed: self.fixture_failure(),
            empty_favorites: self.empty_favorites(),
        }
    }

    /// A failed active matchday request needs a retry if it left no usable row.
    fn fixture_failure(self) -> bool {
        let group = self.focus().group;
        self.focused_absence()
            .is_some_and(|absence| self.fixture_row_failed(&absence))
            || self.focus().row.is_none()
                && self.fixture_requests.with(|requests| {
                    requests.failed.iter().any(|league| {
                        Schedule::for_league(&league.0).followed_matchday
                            && match &group {
                                GroupKey::League(selected) => selected == league,
                                GroupKey::Today | GroupKey::Following => true,
                                GroupKey::Edition(_) => false,
                            }
                    })
                })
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

    pub(crate) fn navigation(self) -> SportsNavigation {
        let groups = self.groups();
        SportsNavigation {
            #[cfg(feature = "mixed-screens")]
            tabs: Self::group_tabs(groups.iter().cloned()),
            groups,
            rail_items: self.rail_items(),
            #[cfg(feature = "mixed-screens")]
            time: self.spotlight_time(),
            #[cfg(feature = "mixed-screens")]
            back_leaves_layer: self.back_leaves_layer(),
        }
    }

    fn groups(self) -> Vec<GroupKey> {
        let mut groups = vec![GroupKey::Today, GroupKey::Following];
        groups.extend(self.league_keys().into_iter().map(GroupKey::League));
        groups
    }

    fn spotlight_time(self) -> SpotlightTime {
        if self.focus().group == GroupKey::Today {
            self.spotlight_time.get()
        } else {
            SpotlightTime::Today
        }
    }

    fn tabs(self) -> Vec<(GroupKey, SpotlightTime)> {
        Self::group_tabs(self.groups().into_iter())
    }

    fn group_tabs(groups: impl Iterator<Item = GroupKey>) -> Vec<(GroupKey, SpotlightTime)> {
        let mut tabs: Vec<_> = groups.map(|g| (g, SpotlightTime::Today)).collect();
        if crate::kit::layout::sports_spotlight() {
            tabs.insert(0, (GroupKey::Today, SpotlightTime::Live));
            tabs.insert(2, (GroupKey::Today, SpotlightTime::Upcoming));
        }
        tabs
    }

    fn select_tab(self, group: GroupKey, time: SpotlightTime) {
        batch(|| {
            self.spotlight_time.set(time);
            self.schedule_day.set(None);
            let events = self.group_events(&group);
            let anchor = group_anchor(&group, &events, self.now.get_untracked());
            self.focus_group(
                group,
                &events,
                anchor,
                time == SpotlightTime::Today && !crate::kit::layout::sports_spotlight(),
            );
            if crate::kit::layout::sports_spotlight() {
                let rows = self.rows(&events, &[]);
                if let Some((row, event)) = Self::spotlight_games(&rows).first() {
                    self.focus.update(|f| f.select(row, event));
                }
            }
        });
    }

    pub(crate) fn group_events(self, group: &GroupKey) -> Vec<Event> {
        let snapshot = self.snapshot();
        let today = self.today.get();
        let preferences = self.organization.get();
        let schedule_day = self.schedule_day.get();
        let retained = self.retained_finals(&snapshot);
        let period = if *group == GroupKey::Today {
            self.spotlight_time.get()
        } else {
            SpotlightTime::Today
        };
        let now = self.now();
        snapshot
            .guide_events()
            .filter(|event| {
                period != SpotlightTime::Today
                    || event.interval.is_none_or(|interval| {
                        schedule_day.map_or_else(
                            || {
                                interval.start()
                                    < self
                                        .displayed_window(Schedule::for_league(&event.league.0))
                                        .end()
                            },
                            |day| interval.overlaps(day),
                        )
                    })
            })
            .filter(|event| {
                preferences.as_ref().is_none_or(|preferences| {
                    let visible = |team: &iptv_core::sports::Team| {
                        !preferences.hidden_teams.contains_key(&team.key)
                    };
                    // Hidden only when all its teams are (owner decision 24, in
                    // every layout).
                    let has_visible_team =
                        event.participants.is_empty() || event.participants.iter().any(visible);
                    !preferences.hidden_leagues.contains(&event.league) && has_visible_team
                })
            })
            .filter(|event| match group {
                GroupKey::Today if period == SpotlightTime::Live => {
                    sports::live_now(event.status, event.interval, now)
                }
                GroupKey::Today if period == SpotlightTime::Upcoming => {
                    is_upcoming(event, now) && event.interval.is_some_and(|i| i.start() > now)
                }
                GroupKey::Today => {
                    event
                        .interval
                        .is_none_or(|interval| interval.overlaps(today))
                        || (!crate::kit::layout::sports_spotlight()
                            && retained.values().any(|key| *key == &event.key))
                }
                GroupKey::Following => {
                    follows_event(&snapshot.follows, event, preferences.as_deref())
                }
                GroupKey::League(league) => &event.league == league,
                GroupKey::Edition(_) => false,
            })
            .cloned()
            .collect()
    }

    // A more recent kickoff supersedes the final even before it is marked live.
    fn retained_finals(self, snapshot: &Snapshot) -> BTreeMap<&TeamKey, &EventKey> {
        let now = self.now();
        let mut latest = BTreeMap::new();
        for event in snapshot.guide_events() {
            let Some(game) = event.interval.filter(|game| game.start() <= now) else {
                continue;
            };
            if !counts_as_kickoff(event) {
                continue;
            }
            for participant in &event.participants {
                let key = schedule_team_key(&event.league, participant);
                if let Some(team) = snapshot.follows.teams.get(&key) {
                    let entry = latest.entry(team).or_insert((game, event));
                    if (game.start(), &event.key) > (entry.0.start(), &entry.1.key) {
                        *entry = (game, event);
                    }
                }
            }
        }
        latest
            .into_iter()
            .filter_map(|(team, (game, event))| {
                (event.status == EventStatus::Final && now < snapshot.final_expiry(event, game))
                    .then_some((team, &event.key))
            })
            .collect()
    }

    /// Earliest instant when a kept final can expire or a newer game can supersede it.
    fn next_final_cutoff(self) -> Option<i64> {
        self.snapshot.with(|snapshot| {
            let retained = self.retained_finals(snapshot);
            if retained.is_empty() {
                return None;
            }
            let kept: BTreeSet<_> = retained.values().copied().collect();
            let now = self.now();
            snapshot
                .guide_events()
                .filter_map(|event| {
                    let game = event.interval?;
                    if kept.contains(&event.key) {
                        Some(snapshot.final_expiry(event, game))
                    } else if game.start() > now
                        && counts_as_kickoff(event)
                        && event.participants.iter().any(|team| {
                            retained.contains_key(&schedule_team_key(&event.league, team))
                        })
                    {
                        Some(game.start())
                    } else {
                        None
                    }
                })
                .min()
        })
    }

    fn retained_final(self, event: &EventKey) -> bool {
        self.snapshot.with(|snapshot| {
            self.retained_finals(snapshot)
                .values()
                .any(|key| *key == event)
        })
    }

    fn replay_until(self, option: &WatchOption) -> Option<i64> {
        self.snapshot.with(|snapshot| {
            snapshot
                .replay_until
                .get(snapshot.canonical(&option.event))?
                .iter()
                .find_map(|(channel, airing, until)| {
                    (channel == &option.channel && *airing == option.airing).then_some(*until)
                })
        })
    }

    /// The next fixture day beyond a fully covered empty league week.
    fn next_schedule_day(self) -> Option<(LeagueKey, Event)> {
        if self.schedule_day.get().is_some() {
            return None;
        }
        let group = self.focus().group;
        let snapshot = self.snapshot();
        let league = match &group {
            GroupKey::League(league) => league.clone(),
            GroupKey::Today | GroupKey::Following => {
                let RowKey::Team(team) = self.focus().row? else {
                    return None;
                };
                LeagueKey(team.league()?.to_owned())
            }
            GroupKey::Edition(_) => return None,
        };
        let schedule = Schedule::for_league(&league.0);
        let week = self.league_week(schedule)?;
        if !schedule.jump_to_next_fixture_day || !snapshot.evidence().certifies_empty(&league, week)
        {
            return None;
        }
        snapshot
            .guide_events()
            .filter(|event| {
                event.league == league
                    && snapshot.fresh_fixture_events.contains(&event.key)
                    && is_upcoming(event, self.now())
                    && event
                        .interval
                        .is_some_and(|game| game.start() >= week.end())
            })
            .min_by_key(|event| (event.interval, &event.key))
            .map(|event| (league, event.clone()))
    }

    fn league_week(self, schedule: Schedule) -> Option<Interval> {
        Interval::new(
            self.today.get().start(),
            self.displayed_window(schedule).end(),
        )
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

    fn channel_notice(self, event: &Event) -> Option<ChannelNotice> {
        if event.status == EventStatus::Postponed {
            return None;
        }
        let now = self.now();
        self.snapshot.with(|snapshot| {
            let key = snapshot.canonical(&event.key);
            let mut choices = snapshot
                .options
                .iter()
                .filter(|choice| &choice.option.event == key && self.choice_available(choice));
            if sports::live_now(event.status, event.interval, now) {
                let mut listings = choices
                    .clone()
                    .filter_map(|choice| choice.listing.is_some().then_some(choice.option.airing));
                if listings.clone().any(|airing| airing.end() <= now)
                    && !listings.any(|airing| airing.contains(now))
                {
                    return Some(ChannelNotice::ListingEnded);
                }
            }
            if !snapshot.fixture_events.contains(key)
                || choices
                    .clone()
                    .any(|choice| choice.option.status == WatchStatus::Confirmed)
            {
                return None;
            }
            let possible = choices.any(|choice| {
                choice.in_schedule
                    && choice.option.status == WatchStatus::Possible
                    && choice.option.airing.contains(now)
            });
            Some(if possible {
                ChannelNotice::Possible
            } else {
                ChannelNotice::NoChannel
            })
        })
    }

    pub(crate) fn open_event(self, key: &EventKey, source: OpenEventFrom) -> bool {
        let Some(event) = self.event(key) else {
            return false;
        };
        self.show(false);
        if !self.select_event(&event, matches!(source, OpenEventFrom::Agenda(_)))
            && matches!(source, OpenEventFrom::Agenda(_))
        {
            return false;
        }
        if source == OpenEventFrom::Agenda(AgendaAction::Play) {
            self.activate_focused();
        } else {
            self.open_details(event.key, false, None);
        }
        true
    }

    /// Moves the focus to `event`, keeping the row it is on when
    /// `keep_row` and the row holds it. Returns whether a row holds it.
    fn select_event(self, event: &Event, keep_row: bool) -> bool {
        self.entry_focus_pending.replace(false);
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
        let absences = self.absences(&focus.group);
        let mut containing = self.rows(&events, &absences).into_iter().filter(|row| {
            row.events
                .iter()
                .any(|candidate| candidate.key == event.key)
        });
        let preferred = keep_row
            .then(|| {
                containing
                    .clone()
                    .find(|row| focus.row.as_ref() == Some(&row.key))
            })
            .flatten();
        let Some(row) = preferred.or_else(|| containing.next()) else {
            return false;
        };
        if focus.event.as_ref() != Some(&event.key) || focus.row.as_ref() != Some(&row.key) {
            self.focus.update(|focus| focus.select(&row, event));
        }
        true
    }

    pub(crate) fn restore_focus(self, origin: Focus) {
        self.entry_focus_pending.replace(false);
        self.focus.set(origin);
        self.reconcile();
    }

    pub(crate) fn select_group(self, selection: impl Into<GroupSelection>) {
        let GroupSelection { group, time } = selection.into();
        self.select_tab(group, time);
    }

    fn focus_group(self, group: GroupKey, events: &[Event], anchor: i64, prefer_final: bool) {
        self.entry_focus_pending.replace(false);
        let absences = self.absences(&group);
        let mut focus = Focus::new(group, anchor);
        let rows = self.rows(events, &absences);
        let kept = prefer_final && self.select_kept_final(&mut focus, &rows, &self.snapshot());
        if !kept {
            focus.reconcile(&rows);
        }
        batch(|| {
            if kept {
                self.request_pan(Some(focus.anchor));
            }
            self.focus.set(focus);
            self.panel.set(Pane::Grid);
        });
    }

    /// Focuses `key` on `row` of the group shown. Without a row (the game
    /// playing, as Back from full screen returns to the hub), the first
    /// row holding it, in its league's group when the group shown lacks it.
    /// Returns whether a row holds it.
    pub(crate) fn focus_event(self, row: Option<&RowKey>, key: &EventKey) -> bool {
        let Some(row) = row else {
            return self
                .event(key)
                .is_some_and(|event| self.select_event(&event, false));
        };
        let group = self.focus.get_untracked().group;
        let (events, absences) = (self.group_events(&group), self.absences(&group));
        if let Some(row) = self
            .rows(&events, &absences)
            .into_iter()
            .find(|r| &r.key == row)
            && let Some(event) = row.events.iter().find(|event| &event.key == key)
        {
            self.entry_focus_pending.replace(false);
            if crate::kit::layout::sports_spotlight()
                && matches!(
                    self.pane(),
                    Pane::Groups | Pane::Controls(_) | Pane::Rail(_) | Pane::ClubGuide
                )
            {
                self.panel.set(Pane::Grid);
            }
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

    fn select_kept_final(
        self,
        focus: &mut Focus,
        rows: &[sports::Row<'_>],
        snapshot: &Snapshot,
    ) -> bool {
        let Some((row, team)) = rows.iter().find_map(|row| {
            let team = row
                .key
                .team()
                .filter(|team| snapshot.follows.teams.contains(*team))?;
            Some((row, team))
        }) else {
            return false;
        };
        let retained = self.retained_finals(snapshot);
        let Some(event) = retained
            .get(team)
            .and_then(|key| row.events.iter().copied().find(|event| &event.key == *key))
        else {
            return false;
        };
        focus.select(row, event);
        true
    }

    fn focus_on_entry(self) -> bool {
        self.focus_followed_on_entry(GroupKey::Following, true)
    }

    fn focus_followed_on_entry(self, group: GroupKey, open_hub: bool) -> bool {
        let snapshot = self.snapshot();
        if !self.organization_loaded.get() || snapshot.follows.teams.is_empty() {
            return false;
        }
        let now = self.now.get_untracked();
        let events = self.group_events(&group);
        let absences = self.absences(&group);
        let mut focus = Focus::new(group, now);
        let rows = self.rows(&events, &absences);
        let kept = self.select_kept_final(&mut focus, &rows, &snapshot);
        if !kept && !focus.select_followed(&rows, &snapshot.follows.teams, now) {
            return false;
        }
        let loading = if let Some(key) = focus.event.as_ref() {
            open_hub
                && events.iter().any(|event| {
                    &event.key == key && self.fixture_event_awaiting_entry(event, &snapshot)
                })
        } else {
            absences.iter().any(|row| {
                focus.row.as_ref() == Some(&row.row_key()) && self.fixture_row_awaiting_entry(row)
            })
        };
        let today = self.today.get_untracked();
        if open_hub
            && (kept
                || focus.event.is_none()
                || events.iter().any(|event| {
                    Some(&event.key) == focus.event.as_ref()
                        && event
                            .interval
                            .is_some_and(|interval| interval.overlaps(today))
                }))
        {
            focus.group = GroupKey::Today;
        }
        batch(|| {
            self.entry_focus_pending.replace(loading);
            // A followed row can arrive after the grid mounts. Keep the ruler at Now.
            self.request_pan((!open_hub).then_some(focus.anchor));
            self.focus.set(focus);
            if matches!(self.pane(), Pane::Controls(SportsControl::Refresh)) {
                self.panel.set(Pane::Grid);
            }
        });
        true
    }

    /// Whether the snapshot is the answer of a read made after the wish.
    fn entry_may_spend(self) -> bool {
        let after = self.entry_focus_after.get();
        self.snapshot
            .with(|snapshot| snapshot.request == 0 || snapshot.request > after)
    }

    fn reconcile(self) {
        if self.entry_focus_pending.get() && self.entry_may_spend() && self.focus_on_entry() {
            return;
        }
        let mut focus = self.focus.get_untracked();
        if !self.groups().contains(&focus.group) {
            focus = Focus::new(GroupKey::Today, self.now.get_untracked());
        }
        let mut events = self.group_events(&focus.group);
        let mut absences = self.absences(&focus.group);
        let has_focused_row = |events: &[Event], absences: &[Absence]| {
            self.rows(events, absences)
                .iter()
                .any(|row| Some(&row.key) == focus.row.as_ref())
        };
        if focus.group == GroupKey::Today
            && self.saved_matchday_row(&focus)
            && !has_focused_row(&events, &absences)
        {
            let following = GroupKey::Following;
            let games = self.group_events(&following);
            let idle = self.absences(&following);
            if has_focused_row(&games, &idle) {
                focus.group = following;
                events = games;
                absences = idle;
            }
        }
        let reveal = focus.event.is_none() && matches!(focus.group, GroupKey::League(_));
        if reveal {
            focus.anchor = group_anchor(&focus.group, &events, self.now.get_untracked());
        }
        let snapshot = self.snapshot();
        let rows = self.rows(&events, &absences);
        let retained = self.retained_finals(&snapshot);
        if focus.event.is_none()
            && let Some(RowKey::Team(team)) = &focus.row
            && let Some(key) = retained.get(team)
            && let Some(row) = rows.iter().find(|row| Some(&row.key) == focus.row.as_ref())
            && let Some(event) = row.events.iter().find(|event| &event.key == *key)
        {
            focus.select(row, event);
        } else {
            focus.reconcile_with_links(&rows, &snapshot.links);
        }
        batch(|| {
            if reveal && focus.event.is_some() {
                self.request_pan(None);
            }
            let recovered = focus.row.is_some();
            self.focus.set(focus);
            match self.pane() {
                Pane::ClubGuide
                    if !self.focused_absence().is_some_and(|absence| {
                        self.cup_airing(&absence)
                            .is_some_and(|cup| cup.airing.contains(self.now()))
                    }) =>
                {
                    self.panel.set(Pane::Grid)
                }
                Pane::Grid
                    if !recovered && (self.fixture_failure() || self.load_state().guide_failed) =>
                {
                    self.panel.set(Pane::Controls(SportsControl::Refresh));
                }
                _ => {}
            }
            if recovered && matches!(self.pane(), Pane::Controls(SportsControl::Refresh)) {
                self.panel.set(Pane::Grid);
            }
        });
    }

    fn saved_matchday_row(self, focus: &Focus) -> bool {
        matches!(focus.row.as_ref(), Some(RowKey::Team(team))
            if team.league().is_some_and(|league| Schedule::for_league(league).followed_matchday)
                && self.snapshot.with(|snapshot| snapshot.follows.teams.contains(team)))
    }

    fn move_game(self, direction: Move) {
        let mut focus = self.focus.get_untracked();
        let (events, absences) = (self.group_events(&focus.group), self.absences(&focus.group));
        let rows = self.rows(&events, &absences);
        if crate::kit::layout::sports_spotlight() {
            let games = Self::spotlight_games(&rows);
            let current = games
                .iter()
                .position(|(_, event)| Some(&event.key) == focus.event.as_ref());
            let cols = crate::kit::layout::sports_columns();
            let matchday = crate::kit::layout::sports_matchday();
            if crate::kit::layout::sports_timeline() {
                let slots = crate::kit::layout::sports_slots(
                    games.iter().map(|(_, e)| *e),
                    self.now.get_untracked(),
                    cols,
                );
                let next = current
                    .and_then(|i| {
                        let (r, c) = slots[i];
                        slots
                            .iter()
                            .enumerate()
                            .filter_map(|(j, &(y, x))| {
                                let allowed = match direction {
                                    Move::Up => y < r,
                                    Move::Down => y > r,
                                    Move::Left => y == r && x < c,
                                    Move::Right => y == r && x > c,
                                };
                                allowed.then_some((r.abs_diff(y), c.abs_diff(x), j))
                            })
                            .min()
                            .map(|(_, _, j)| j)
                    })
                    .or_else(|| current.is_none().then_some(0));
                if let Some(&(row, event)) = next.and_then(|i| games.get(i)) {
                    focus.select(row, event);
                    self.focus.set(focus);
                } else if direction == Move::Up {
                    self.panel.set(
                        self.controls()
                            .into_iter()
                            .next()
                            .map_or(Pane::Groups, Pane::Controls),
                    );
                } else if direction == Move::Left {
                    self.panel.set(Pane::Groups);
                }
                return;
            }
            let next = match direction {
                Move::Left if matchday && current.is_some_and(|i| i % cols == 0) => return,
                Move::Right if matchday && current.is_some_and(|i| i % cols == cols - 1) => return,
                Move::Down if matchday => current.and_then(|i| {
                    let row = (i / cols + 1) * cols;
                    (row < games.len()).then(|| (i + cols).min(games.len() - 1))
                }),
                Move::Left => current.and_then(|i| i.checked_sub(1)),
                Move::Right => Some(current.map_or(0, |i| i + 1)),
                Move::Up if cols > 0 => current.and_then(|i| i.checked_sub(cols)),
                Move::Down if cols > 0 => current.map(|i| i + cols),
                _ => None,
            };
            if let Some(&(row, event)) = next.and_then(|i| games.get(i)) {
                focus.select(row, event);
                self.focus.set(focus);
            } else if direction == Move::Up {
                if let Some(control) = self.controls().into_iter().next() {
                    self.panel.set(Pane::Controls(control));
                } else {
                    self.panel.set(Pane::Groups);
                }
            } else if direction == Move::Left {
                self.panel.set(Pane::Groups);
            }
            return;
        }
        if focus.step(&rows, direction) {
            self.focus.set(focus);
        } else if direction == Move::Right
            && self.focused_absence().is_some_and(|absence| {
                self.cup_airing(&absence)
                    .is_some_and(|cup| cup.airing.contains(self.now()))
            })
        {
            self.panel.set(Pane::ClubGuide);
        } else if direction == Move::Up {
            if let Some(control) = self.controls().into_iter().next() {
                self.panel.set(Pane::Controls(control));
            }
        } else if direction == Move::Left {
            self.panel.set(Pane::Groups);
        }
    }

    pub(crate) fn control(self, control: SportsControl) {
        self.entry_focus_pending.replace(false);
        match control {
            SportsControl::Now => batch(|| {
                self.schedule_day.set(None);
                let group = self.focus.get_untracked().group;
                let events = self.group_events(&group);
                self.focus_group(group, &events, self.now.get_untracked(), false);
                self.request_pan(None);
            }),
            SportsControl::Search => self.surfaces.open(Surface::Search),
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
            SportsControl::Refresh if self.fixture_failure() => {
                self.entry_focus_pending.replace(true);
                self.entry_focus_after
                    .replace(self.fixture_requests.get_untracked().generation);
                self.panel.set(Pane::Grid);
                self.reload();
            }
            SportsControl::Refresh if self.exploring() => self.reload(),
            SportsControl::Refresh => self.refresh_guide(),
            SportsControl::Next(key) => self.jump_to_next(&key),
        }
    }

    /// Focuses `key` (on the focused row, when it holds the game) and pans to it.
    fn jump_to_next(self, key: &EventKey) {
        if let Some((league, event)) = self.next_schedule_day()
            && event.key == *key
            && let Some(day) = event.interval.and_then(|game| {
                crate::kit::clock::sports_windows(game.start(), Schedule::for_league(&league.0))
                    .map(|(day, _)| day)
            })
        {
            batch(|| {
                self.schedule_day.set(Some(day));
                let group = GroupKey::League(league);
                self.focus_group(
                    group.clone(),
                    &self.group_events(&group),
                    event.interval.map_or(day.start(), Interval::start),
                    false,
                );
                self.request_pan(event.interval.map(Interval::start));
            });
            return;
        }
        let focus = self.focus.get_untracked();
        let events = self.group_events(&focus.group);
        let rows = self.rows(&events, &[]);
        let holds = |row: &&sports::Row<'_>| row.events.iter().any(|event| &event.key == key);
        if let Some(row) = rows
            .iter()
            .filter(holds)
            .find(|row| Some(&row.key) == focus.row.as_ref())
            .or_else(|| rows.iter().find(holds))
            && let Some(event) = self.event(key)
        {
            batch(|| {
                self.focus.update(|focus| focus.select(row, &event));
                self.request_pan(event.interval.map(Interval::start));
                self.panel.set(Pane::Grid);
            });
        }
    }

    /// Header facts for the focused game or saved club.
    pub(crate) fn hub_header(self) -> HubHeader {
        let event = self.focus().event.and_then(|key| self.event(&key));
        let club = self.focused_absence();
        let absence = club
            .as_ref()
            .filter(|absence| !self.fixture_row_loading(absence));
        let mut channels = event
            .as_ref()
            .map(|event| self.channel_facts(&event.key, ChoiceOrder::PANEL));
        let hint = if let Some(event) = event.as_ref() {
            Some(if event.status == EventStatus::Final {
                if channels
                    .as_ref()
                    .is_some_and(|channels| channels.first.is_some())
                {
                    HubHint::Replay
                } else {
                    HubHint::Channels
                }
            } else {
                self.hub_hint(event)
            })
        } else if self.pane() == Pane::ClubGuide {
            Some(HubHint::WatchCup)
        } else if absence.is_some_and(|absence| self.fixture_row_failed(absence)) {
            None
        } else if absence.is_some_and(|absence| {
            self.panel_rows(&Panel::Absence(absence.clone()))
                .is_some_and(|panel| {
                    panel.rows.iter().any(|(row, _)| {
                        matches!(
                            row,
                            Row::Action {
                                item: MenuItem::Sports(
                                    SportsItem::Remind
                                        | SportsItem::CancelReminder
                                        | SportsItem::EnableReminderNotifications
                                ),
                                enabled: true,
                            }
                        )
                    })
                })
        }) {
            Some(HubHint::Reminder)
        } else if let Some(absence) = absence
            && Schedule::for_league(&absence.league.0).next_fixture_for_idle_club
        {
            Some(
                if self
                    .cup_airing(absence)
                    .is_some_and(|cup| cup.airing.contains(self.now()))
                {
                    HubHint::ClubGuide
                } else {
                    HubHint::ClubOptions
                },
            )
        } else {
            None
        };
        let (absence_line, absence_next) = absence.map_or((None, None), |absence| {
            let words = self.absence_text(absence);
            if Schedule::for_league(&absence.league.0).next_fixture_for_idle_club {
                (Some(words.title), None)
            } else {
                (Some(words.status), words.next)
            }
        });
        HubHeader {
            event,
            absence_line,
            absence_next,
            club: club.map(|absence| absence.team),
            load: self.load_state(),
            candidate_count: channels.as_ref().map_or(0, |channels| channels.candidates),
            channel_notice: channels.as_ref().and_then(|channels| channels.notice),
            replay_retention: channels
                .as_mut()
                .and_then(|channels| channels.replay_retention.take()),
            channel: channels.and_then(|channels| channels.first),
            hint,
            next_schedule: self.next_schedule_day(),
            generic_caption: preview_caption_generic(&self.hub_facts()),
        }
    }

    /// The channel's own name. A lineup's free-form name can carry a score:
    /// while this game's score is hidden, such a name shows its number.
    fn channel_label(self, option: &WatchOption) -> String {
        if self.scores_for(&option.event) == Scores::Visible {
            return option.name.clone();
        }
        crate::kit::sports_words::score_safe_channel(&option.name, || {
            self.choices(&option.event, ChoiceOrder::SNAPSHOT)
                .into_iter()
                .find(|choice| &choice.option == option)
                .and_then(|choice| choice.number)
        })
    }

    fn hub_hint(self, event: &Event) -> HubHint {
        let playing = self.hooks.with(|hooks| Rc::clone(&hooks.playing));
        if self
            .choices(&event.key, ChoiceOrder::SNAPSHOT)
            .iter()
            .any(|choice| playing(&choice.option).is_some())
        {
            return HubHint::FullScreen;
        }
        if let Some(choice) = self.preferred_live_choice(&event.key) {
            return if self.offers_watch_question(&choice) {
                HubHint::WatchOrReplay
            } else {
                HubHint::Preview
            };
        }
        match self.details_actions(&event.key, None).first() {
            Some(DetailsAction::Reminder(_)) => HubHint::Reminder,
            Some(DetailsAction::FromKickoff(_)) => HubHint::Replay,
            _ => HubHint::Channels,
        }
    }

    fn focused_absence(self) -> Option<Absence> {
        let focus = self.focus();
        let row = focus.row.filter(|_| focus.event.is_none())?;
        self.absences(&focus.group)
            .into_iter()
            .find(|absence| absence.row_key() == row)
    }

    fn activate_focused(self) {
        let Some(event) = self.focus.get_untracked().event else {
            if self.focus.get_untracked().row.is_none()
                && let Some((_, next)) = self.next_schedule_day()
            {
                self.control(SportsControl::Next(next.key));
                return;
            }
            if self.fixture_failure() {
                self.control(SportsControl::Refresh);
                return;
            }
            self.open_absence();
            return;
        };
        if crate::kit::layout::sports_spotlight() {
            if let Some(message) = self.activate_spotlight(&event) {
                crate::kit::toast::notify(&message);
            }
            return;
        }
        if self
            .event(&event)
            .is_some_and(|event| event.status == EventStatus::Final)
        {
            self.show_details(event, false);
            return;
        }
        let snapshot = self.snapshot();
        let live = self.preferred_live_choice(&event);
        let playing = self.hooks.with(|hooks| Rc::clone(&hooks.playing));
        if let Some((choice, action)) = snapshot
            .options
            .iter()
            .filter(|choice| choice.option.event == event)
            .find_map(|choice| playing(&choice.option).map(|action| (choice, action)))
        {
            self.play(choice.option.clone(), action, false);
        } else if let Some(choice) = live {
            self.choose_live(&choice, false);
        } else {
            self.show_details(event, false);
        }
    }

    /// Prefer a verified feed, then an eligible candidate, then the game guide.
    fn activate_spotlight(self, key: &EventKey) -> Option<String> {
        use crate::kit::sports_words::event_time_for_league;

        let event = self.event(key)?;
        let now = self.now();
        if !sports::live_now(event.status, event.interval, now) {
            self.cancel_playback();
            return Some(event_time_for_league(&event, Scores::Hidden, now));
        }
        if let Some(choice) = self.preferred_live_choice(key) {
            let playing = self.hooks.with(|hooks| Rc::clone(&hooks.playing));
            if let Some(intent) = playing(&choice.option) {
                self.play(choice.option, intent, true);
            } else {
                self.choose_live(&choice, true);
            }
            return None;
        }

        let possible = self
            .choices(key, ChoiceOrder::PANEL)
            .into_iter()
            .find(|choice| {
                sports::candidate(
                    &choice.option,
                    choice.in_schedule,
                    choice.start_over,
                    now,
                    sports::Try::Now,
                )
            });
        if let Some(choice) = possible {
            self.play(choice.option, PlaybackIntent::Live, true);
        } else {
            self.details_action(DetailsAction::Guide(event.key));
        }
        None
    }

    /// Opens the game's panel on the shared context menu. `failed` says the
    /// chosen airing could not play.
    pub(crate) fn show_details(self, event: EventKey, failed: bool) {
        let team = if self.agenda.get_untracked() {
            None
        } else {
            self.focus.with_untracked(|focus| match &focus.row {
                Some(RowKey::Team(team)) if focus.event.as_ref() == Some(&event) => {
                    Some(team.clone())
                }
                _ => None,
            })
        };
        self.open_details(event, failed, team);
    }

    fn open_details(self, event: EventKey, failed: bool, team: Option<TeamKey>) {
        if !self.is_open_untracked() {
            return;
        }
        self.cancel_playback();
        self.failed_game.set(failed.then(|| event.clone()));
        self.failed_event
            .set(failed.then(|| self.event(&event)).flatten());
        if matches!(self.panel.get_untracked(), Pane::StartOver(..)) {
            self.panel.set(Pane::Grid);
        }
        self.open_panel(Panel::Game {
            event,
            team,
            channel_page: 0,
        });
    }

    /// Opens a panel on the context menu. One opened in the hub's grid while
    /// a game from a search is open belongs to that game: dismissing it
    /// leaves the game.
    fn open_panel(self, panel: Panel) {
        if self.pane() == Pane::Grid && self.surfaces.game_untracked().is_some() {
            self.surfaces.open_panel_with_game(panel, false);
        } else {
            self.surfaces.open_panel(panel, false);
        }
    }

    fn open_absence(self) {
        if let Some(absence) = untracked(|| self.focused_absence()).filter(|absence| {
            !self.fixture_row_loading(absence) && !self.fixture_row_failed(absence)
        }) {
            self.cancel_playback();
            self.open_panel(Panel::Absence(absence));
        }
    }

    fn press_absence(self, team: &TeamKey) -> bool {
        let group = self.focus.get_untracked().group;
        let events = self.group_events(&group);
        let absences = self.absences(&group);
        if let Some(row) = self
            .rows(&events, &absences)
            .into_iter()
            .find(|row| row.key.team() == Some(team) && row.absence.is_some())
        {
            self.entry_focus_pending.replace(false);
            self.focus.update(|focus| focus.select_row(&row));
            self.activate_focused();
            true
        } else {
            false
        }
    }

    pub(crate) fn absences(self, group: &GroupKey) -> Vec<Absence> {
        let snapshot = self.snapshot();
        snapshot
            .directory
            .keys()
            .flat_map(|league| self.league_absences(group, league, Schedule::for_league(&league.0)))
            .collect()
    }

    fn fixture_row_uncertified(self, absence: &Absence) -> bool {
        Schedule::for_league(&absence.league.0).followed_matchday
            && !self.snapshot.with(|snapshot| {
                snapshot
                    .evidence()
                    .covers(&absence.league, absence.interval)
            })
    }

    fn fixture_row_loading(self, absence: &Absence) -> bool {
        self.fixture_row_uncertified(absence)
            && self
                .fixture_requests
                .with(|requests| requests.pending.contains(&absence.league))
    }

    fn fixture_row_awaiting_entry(self, absence: &Absence) -> bool {
        self.fixture_row_loading(absence)
            || (!self.is_open_untracked()
                && self.fixture_enabled()
                && self.fixture_row_uncertified(absence))
    }

    /// A cached event from an earlier window can satisfy initial entry focus
    /// before the reopened hub's fixture refresh lands; keep entry focus
    /// pending until that refresh completes so an intermediate local-guide
    /// publish cannot strand focus on an expired final.
    fn fixture_event_awaiting_entry(self, event: &Event, snapshot: &Snapshot) -> bool {
        let schedule = Schedule::for_league(&event.league.0);
        let tracked =
            schedule.followed_matchday || snapshot.fixture_leagues.contains(&event.league);
        if !tracked || snapshot.evidence().covers(&event.league, self.window.get()) {
            return false;
        }
        self.fixture_requests
            .with(|requests| requests.pending.contains(&event.league))
            || (!self.is_open_untracked() && self.fixture_enabled())
    }

    fn fixture_row_failed(self, absence: &Absence) -> bool {
        self.fixture_row_uncertified(absence)
            && self
                .fixture_requests
                .with(|requests| requests.failed.contains(&absence.league))
    }

    fn league_absences(
        self,
        group: &GroupKey,
        league: &LeagueKey,
        schedule: Schedule,
    ) -> Vec<Absence> {
        let follows_only = match (group, schedule.empty_rows) {
            (GroupKey::League(selected), EmptyRows::AllTeams) if selected == league => false,
            (GroupKey::League(selected), EmptyRows::FollowedTeams) if selected == league => true,
            (
                GroupKey::Today | GroupKey::Following,
                EmptyRows::AllTeams | EmptyRows::FollowedTeams,
            ) => true,
            _ => return Vec::new(),
        };
        let interval = self.absence_window(group, schedule);
        let snapshot = self.snapshot();
        let preferences = self.organization.get();
        let certified = snapshot.evidence().covers(league, interval);
        let positive = snapshot.events.iter().any(|event| {
            event.league == *league && snapshot.fresh_fixture_events.contains(&event.key)
        });
        let keep_loading = schedule.followed_matchday
            && self
                .fixture_requests
                .with(|requests| requests.pending.contains(league));
        if (!certified
            && ((!schedule.next_fixture_for_idle_club && !keep_loading)
                || (!self.fixture_enabled()
                    && !positive
                    && !keep_loading
                    && snapshot.cup_airings.is_empty())))
            || preferences
                .as_ref()
                .is_some_and(|preferences| preferences.hidden_leagues.contains(league))
        {
            return Vec::new();
        }
        let Some(roster) = snapshot.directory.get(league) else {
            return Vec::new();
        };
        let playing = snapshot.evidence().playing_teams(league, interval);
        let reason = schedule.absence_reason;
        roster
            .iter()
            .filter(|team| {
                (!follows_only || snapshot.follows.teams.contains(&team.key))
                    && preferences
                        .as_ref()
                        .is_none_or(|preferences| !preferences.hidden_teams.contains_key(&team.key))
                    && !playing.contains(&team.key)
            })
            .map(|team| Absence {
                team: team.clone(),
                league: league.clone(),
                interval,
                reason,
            })
            .collect()
    }

    fn absence_window(self, group: &GroupKey, schedule: Schedule) -> Interval {
        if let Some(day) = self.schedule_day.get() {
            day
        } else if schedule.absence_reason == AbsenceReason::NoGameTonight
            && (*group == GroupKey::Today || self.agenda.get())
        {
            self.today.get()
        } else {
            self.displayed_window(schedule)
        }
    }

    fn absence_is_current(self, absence: &Absence) -> bool {
        let schedule = Schedule::for_league(&absence.league.0);
        let group = self.focus.get().group;
        if self.absence_window(&group, schedule) != absence.interval
            || schedule.absence_reason != absence.reason
        {
            return false;
        }
        if schedule.next_fixture_for_idle_club {
            return !self.fixture_row_loading(absence) && self.absences(&group).contains(absence);
        }
        self.snapshot.with(|snapshot| {
            (schedule.empty_rows != EmptyRows::FollowedTeams
                || snapshot.follows.teams.contains(&absence.team.key))
                && snapshot
                    .directory
                    .get(&absence.league)
                    .is_some_and(|roster| roster.iter().any(|team| team.key == absence.team.key))
                && snapshot.evidence().certifies_absence(
                    &absence.league,
                    absence.interval,
                    &absence.team.key,
                )
        })
    }

    fn certified_club_week(self, absence: &Absence) -> bool {
        let schedule = Schedule::for_league(&absence.league.0);
        let Some(week) = self.league_week(schedule) else {
            return false;
        };
        self.snapshot.with(|snapshot| {
            snapshot
                .evidence()
                .certifies_absence(&absence.league, week, &absence.team.key)
        })
    }

    fn cup_airing(self, absence: &Absence) -> Option<GuideCupAiring> {
        let week = self.league_week(Schedule::for_league(&absence.league.0))?;
        self.snapshot.with(|snapshot| {
            snapshot
                .cup_airings
                .get(&absence.team.key)?
                .iter()
                .filter(|cup| cup.airing.end() > self.now() && cup.airing.overlaps(week))
                .filter(|cup| self.channel_availability(&cup.channel) == Some(true))
                .min_by_key(|cup| cup.airing.start())
                .cloned()
        })
    }

    /// A game's title: the fixture's own label, else its teams.
    fn display_title(self, event: &Event) -> String {
        self.snapshot.with(|snapshot| {
            let roles = snapshot
                .venue_roles
                .get(&event.key)
                .map_or(&[][..], |r| &r[..]);
            let label = snapshot.fixture_labels.get(&event.key).map(String::as_str);
            crate::kit::sports_fit::full_title(event, roles, label)
        })
    }

    fn channel_availability(self, channel: &Identity) -> Option<bool> {
        self.hooks.with(|hooks| (hooks.channel_available)(channel))
    }

    fn choice_available(self, choice: &Choice) -> bool {
        choice.option.status != WatchStatus::Restricted
            && self
                .channel_availability(&choice.option.channel)
                .unwrap_or(!choice.in_schedule)
    }

    fn eligible_feed(self, feed: &iptv_runtime::sports::TeamFeed, team: &TeamKey) -> bool {
        feed.team.as_ref().is_none_or(|known| known == team)
            && self.channel_availability(&feed.channel) == Some(true)
    }

    /// The team's feed among `choices`, saved or detected, and whether it was
    /// saved. `row` is the team row asking, which breaks a tie between teams.
    fn preferred_feed(
        self,
        key: &EventKey,
        choices: &[Choice],
        row: Option<&TeamKey>,
    ) -> Option<(Identity, bool)> {
        let snapshot = self.snapshot();
        let event = self.event(key)?;
        let preferences = self.organization.get();
        event
            .participants
            .iter()
            .filter_map(|team| {
                let team = schedule_team_key(&event.league, team);
                let saved = preferences
                    .as_ref()
                    .and_then(|prefs| prefs.team_channels.get(&team))
                    .filter(|id| {
                        snapshot
                            .team_feeds
                            .iter()
                            .any(|feed| &feed.channel == *id && self.eligible_feed(feed, &team))
                    });
                let feed = saved.or_else(|| snapshot.detected_channels.get(&team))?;
                let trusted = choices
                    .iter()
                    .filter(|c| &c.option.channel == feed)
                    .map(|c| {
                        channel_row::trusted(c.option.status, || {
                            self.hooks.with(|hooks| (hooks.confirmed)(&c.option))
                        })
                    })
                    .max()?;
                Some((team, feed, saved.is_some(), trusted))
            })
            .min_by_key(|(team, _, saved, confirmed)| {
                (
                    !confirmed,
                    row != Some(team),
                    !snapshot.follows.teams.contains(team),
                    !saved,
                )
            })
            .map(|(_, feed, saved, _)| (feed.clone(), saved))
    }

    /// Reads raw snapshot choices or ranks the channels currently visible in the panel.
    pub(crate) fn choices(self, key: &EventKey, order: ChoiceOrder) -> Vec<Choice> {
        // Only the ranked order reads the hub's focus.
        let row = (order != ChoiceOrder::SNAPSHOT)
            .then(|| self.focus().row)
            .flatten();
        self.choices_for(key, order, row.as_ref().and_then(RowKey::team))
    }

    /// A live game's lineup at `now`, for a picker with no team row: the
    /// verified feed that leads, if any, then the channels nobody verified in
    /// the hub's order (owner decision 2).
    pub(crate) fn lineup(self, key: &EventKey, now: i64) -> Vec<Choice> {
        let candidates = self
            .choices_for(key, ChoiceOrder::PANEL, None)
            .into_iter()
            .filter(|choice| {
                sports::candidate(
                    &choice.option,
                    choice.in_schedule,
                    choice.start_over,
                    now,
                    sports::Try::Now,
                )
            });
        self.live_choice(key, now, None)
            .into_iter()
            .chain(candidates)
            .collect()
    }

    fn choices_for(self, key: &EventKey, order: ChoiceOrder, row: Option<&TeamKey>) -> Vec<Choice> {
        let mut choices = self.snapshot.with(|snapshot| {
            let key = snapshot.canonical(key);
            snapshot
                .options
                .iter()
                .filter(|choice| &choice.option.event == key)
                .cloned()
                .collect::<Vec<_>>()
        });
        if order == ChoiceOrder::SNAPSHOT {
            return choices;
        }
        choices.retain(|choice| self.choice_available(choice));
        if let Some(event) = self.event(key) {
            let confirmed = self
                .hooks
                .with(|hooks| (hooks.confirmed_guide_channels)(&event));
            for choice in confirmed {
                if self.choice_available(&choice)
                    && !choices.iter().any(|entry| {
                        entry.option.channel == choice.option.channel
                            && (self.watchable(entry) || !self.watchable(&choice))
                    })
                {
                    choices.push(choice);
                }
            }
        }
        let preferred = self.preferred_feed(key, &choices, row);
        let snapshot = self.snapshot();
        let event = self.event(key);
        let teams: Vec<_> = event
            .iter()
            .flat_map(|e| {
                e.participants
                    .iter()
                    .map(|t| schedule_team_key(&e.league, t))
            })
            .collect();
        self.hooks.with(|hooks| {
            sports::rank_channels(&mut choices, |choice| sports::ChannelRank {
                trusted: channel_row::trusted(choice.option.status, || {
                    (hooks.confirmed)(&choice.option)
                }),
                preferred: preferred
                    .as_ref()
                    .is_some_and(|(id, _)| id == &choice.option.channel),
                pinned: preferred
                    .as_ref()
                    .is_some_and(|(id, saved)| *saved && id == &choice.option.channel),
                mapping: event.as_ref().and_then(|e| {
                    mapping_priority(&snapshot, &choice.option.channel, &e.league, &teams)
                }),
                favorite: (hooks.favorite_channel)(&choice.option),
                plays: choice.plays,
                number: choice.number,
            });
        });
        choices
    }

    /// Whether a channel row plays: a live game's airing on a channel in
    /// the current guide, or a verified channel before an upcoming game.
    fn watchable(self, choice: &Choice) -> bool {
        let now = self.now();
        let key = &choice.option.event;
        channel_row::plays(self.listing_at(choice, now), || {
            self.event(key)
                .is_some_and(|event| is_upcoming(&event, now))
        })
    }

    fn listing_at(self, choice: &Choice, now: i64) -> channel_row::Listing {
        channel_row::Listing {
            status: choice.option.status,
            in_schedule: choice.in_schedule,
            confirms_now: choice.option.confirms_live(&choice.option.event, now),
            on_air: choice.option.airing.contains(now),
        }
    }

    /// What a channel's row offers now.
    fn offer(self, choice: &Choice) -> channel_row::Offer {
        let plays = self.watchable(choice);
        let listing = self.listing_at(choice, self.now());
        channel_row::offer(plays, listing.in_schedule, listing.confirms_now)
    }

    fn reminder_for(self, key: &EventKey) -> Option<Reminder> {
        let snapshot = self.snapshot();
        self.hooks
            .with(|hooks| (hooks.reminders)())
            .into_iter()
            .find(|reminder| {
                snapshot.canonical(&reminder.event) == key
                    && !self
                        .unscheduled_reminders
                        .with(|removed| removed.contains_key(&reminder.key))
            })
    }

    fn details_actions(self, key: &EventKey, team: Option<&TeamKey>) -> Vec<DetailsAction> {
        let now = self.now();
        let snapshot = self.snapshot();
        let key = snapshot.canonical(key);
        let event = self.event(key);
        let finished = event
            .as_ref()
            .is_some_and(|event| event.status == EventStatus::Final);
        let mut actions = Vec::new();
        // An upcoming game's reminder comes first.
        let reminder = self.reminder_for(key);
        if let Some(event) = &event {
            if let Some(reminder) = reminder {
                actions.push(DetailsAction::Reminder(ReminderEdit::Cancel(reminder.key)));
            } else if snapshot.reminder_events.contains(key)
                && self.hooks.with(|hooks| (hooks.reminder_delivery)()) != Delivery::Unavailable
                && let Some(time) = snapshot.reminder_time(event)
                && time.interval().start() >= now
                && channel_row::still_to_be_played(event.status)
            {
                actions.push(DetailsAction::Reminder(ReminderEdit::Add(
                    event.key.clone(),
                    event.league.clone(),
                    time,
                )));
            }
        }
        let channels = self.choices(key, ChoiceOrder::PANEL);
        actions.extend(
            channels
                .iter()
                .find(|choice| choice.in_schedule && choice.start_over)
                .map(|choice| DetailsAction::FromKickoff(choice.option.clone())),
        );
        if !finished {
            for choice in &channels {
                match self.offer(choice) {
                    channel_row::Offer::Watch => {
                        actions.push(DetailsAction::Watch(choice.option.clone()));
                    }
                    channel_row::Offer::Switch => {
                        actions.push(DetailsAction::Switch(choice.option.clone()));
                    }
                    channel_row::Offer::Info => {}
                }
            }
        }
        actions.extend(
            channels
                .iter()
                .filter(|choice| {
                    choice.in_schedule
                        && choice.option.confirms_live(key, now)
                        && (!choice.start_over || self.scores_for(key) == Scores::Visible)
                        && self
                            .hooks
                            .with(|hooks| (hooks.can_multiview)(&choice.option))
                })
                .map(|choice| DetailsAction::Multiview(choice.option.clone())),
        );
        actions.extend(
            channels
                .first()
                .filter(|choice| {
                    choice.in_schedule
                        && choice.option.confirms_live(key, now)
                        && self.hooks.with(|hooks| (hooks.can_record)(&choice.option))
                })
                .map(|choice| DetailsAction::Record(choice.option.clone())),
        );
        if let Some(event) = &event {
            let participants = &event.participants;
            let followed = &snapshot.follows.teams;
            // A game stays listed while one of its teams is shown, so the
            // menu of a layout that names no team must not pick a hidden one.
            let preferences = self.organization.get();
            let shown = |entry: &&iptv_core::sports::Team| {
                preferences
                    .as_ref()
                    .is_none_or(|preferences| !preferences.hidden_teams.contains_key(&entry.key))
            };
            let target = team
                .and_then(|key| participants.iter().find(|entry| &entry.key == key))
                .or_else(|| {
                    participants
                        .iter()
                        .filter(shown)
                        .find(|entry| followed.contains(&entry.key))
                })
                .or_else(|| participants.iter().find(shown))
                .or_else(|| participants.first());
            if let Some(target) = target {
                let state = toggle_follow(followed.contains(&target.key));
                actions.push(DetailsAction::Follow(
                    SportsFollow::Team(target.key.clone()),
                    state,
                ));
                actions.push(DetailsAction::TeamOptions(target.key.clone()));
            }
        }
        if channels.is_empty() {
            actions.push(DetailsAction::Guide(key.clone()));
        }
        if self.exploring() {
            actions.push(DetailsAction::AddPlaylist);
        }
        // Showing the score is always last.
        if event.as_ref().is_some_and(|event| {
            reveal_offered(
                &self.hub_facts(),
                &self.event_facts(key),
                matches!(event.status, EventStatus::Live | EventStatus::Final),
            )
        }) {
            actions.push(DetailsAction::Score(key.clone()));
        }
        actions
    }

    fn details_action(self, action: DetailsAction) {
        match action {
            DetailsAction::Watch(option) => {
                if self
                    .choices(&option.event, ChoiceOrder::PANEL)
                    .iter()
                    .any(|choice| choice.option == option && self.watchable(choice))
                {
                    self.watch(option, PlaybackIntent::Live);
                }
            }
            DetailsAction::FromKickoff(option) => {
                if self
                    .choices(&option.event, ChoiceOrder::SNAPSHOT)
                    .iter()
                    .any(|choice| choice.option == option && choice.start_over)
                {
                    self.watch(option, PlaybackIntent::StartOver);
                }
            }
            DetailsAction::Switch(option) => {
                self.cancel_playback();
                let switch = self.hooks.with(|hooks| Rc::clone(&hooks.switch));
                switch(option);
            }
            DetailsAction::Follow(follow, state) => self.follow(follow, state),
            DetailsAction::TeamOptions(team) => self.open_team_options(team),
            DetailsAction::Multiview(option) => {
                self.panel.set(Pane::Grid);
                self.hooks.with(|hooks| (hooks.add_multiview)(option));
            }
            DetailsAction::Record(option) => self.hooks.with(|hooks| (hooks.record)(option)),
            DetailsAction::Reminder(edit) => self.hooks.with(|hooks| (hooks.edit_reminder)(edit)),
            DetailsAction::Score(event) => self.toggle_score(&event),
            DetailsAction::Guide(key) => {
                // A failed game the hub no longer lists keeps its panel (and
                // its Guide row): open the guide from the retained event.
                let event = self.event(&key).or_else(|| {
                    self.failed_event
                        .get_untracked()
                        .filter(|failed| failed.key == key)
                });
                if let Some(event) = event {
                    self.leave();
                    let open_guide = self.hooks.with(|hooks| Rc::clone(&hooks.open_guide));
                    open_guide(event);
                }
            }
            DetailsAction::AddPlaylist => self.control(SportsControl::AddPlaylist),
        }
    }

    fn follow(self, follow: SportsFollow, state: FollowState) {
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

    /// Watches full screen at once: a panel's row acts on its own.
    fn watch(self, option: WatchOption, intent: PlaybackIntent) {
        self.panel.set(Pane::Grid);
        let watch = self.hooks.with(|hooks| Rc::clone(&hooks.watch));
        watch(option, intent);
    }

    /// The verified live choice used by the match's OK action and hint.
    fn preferred_live_choice(self, key: &EventKey) -> Option<Choice> {
        let focus = self.focus();
        let row = focus.row.as_ref().and_then(RowKey::team);
        self.live_choice(key, self.now(), row)
    }

    /// The verified feed of a live game that leads at `now`: the hub's order,
    /// which every picker follows. `row` is the team row asking.
    fn live_choice(self, key: &EventKey, now: i64, row: Option<&TeamKey>) -> Option<Choice> {
        let event = self.event(key)?;
        let live =
            |choice: &Choice| choice.in_schedule && choice.option.confirms_live(&event.key, now);
        let mut ranked = self.choices_for(key, ChoiceOrder::PANEL, row);
        ranked.retain(live);
        let asks: Vec<bool> = ranked.iter().map(|c| self.asks_at(c, now)).collect();
        let mut ranked: Vec<Choice> = sports::contenders(&asks)
            .into_iter()
            .map(|at| ranked[at].clone())
            .collect();
        let preferred = self.preferred_feed(key, &ranked, row);
        let snapshot = self.snapshot();
        let teams: Vec<_> = event
            .participants
            .iter()
            .map(|t| schedule_team_key(&event.league, t))
            .collect();
        let feeds: Vec<sports::Feed> = ranked
            .iter()
            .map(|choice| {
                let team_feed = preferred
                    .as_ref()
                    .filter(|(channel, _)| channel == &choice.option.channel);
                sports::Feed {
                    pinned: team_feed.is_some_and(|(_, saved)| *saved),
                    mapped: mapping_priority(
                        &snapshot,
                        &choice.option.channel,
                        &event.league,
                        &teams,
                    )
                    .is_some(),
                    preferred: team_feed.is_some(),
                }
            })
            .collect();
        sports::lead(&feeds).map(|at| ranked.swap_remove(at))
    }

    fn choose_live(self, choice: &Choice, fullscreen: bool) {
        if self.offers_watch_question(choice) {
            self.cancel_playback();
            let title = self.event(&choice.option.event).map_or_else(
                || {
                    choice
                        .listing
                        .as_deref()
                        .filter(|title| {
                            !title.trim().is_empty()
                                && !self.snapshot().programme_teams.hides(title)
                        })
                        .unwrap_or_else(|| crate::kit::i18n::tr("Sports airing"))
                        .to_owned()
                },
                |event| self.display_title(&event),
            );
            self.panel.set(Pane::StartOver(
                Rc::new(choice.option.clone()),
                1,
                false, // This choice originates from a card, outside the details panel.
                title,
            ));
        } else {
            self.play(choice.option.clone(), PlaybackIntent::Live, fullscreen);
        }
    }

    /// The same decision used by OK and its hint in the hub.
    fn offers_watch_question(self, choice: &Choice) -> bool {
        self.asks_at(choice, self.now())
    }

    fn asks_at(self, choice: &Choice, now: i64) -> bool {
        if !choice.start_over || self.scores(None) != Scores::Hidden {
            return false;
        }
        let kickoff = self
            .event(&choice.option.event)
            .and_then(|event| event.interval)
            .map_or(choice.option.airing.start(), Interval::start);
        now.saturating_sub(kickoff) >= 10 * 60
    }

    fn fullscreen(self) {
        let fullscreen = self.hooks.with(|hooks| Rc::clone(&hooks.fullscreen));
        fullscreen();
    }

    /// Only the displayed question can play or dismiss. A new opening for
    /// the very same airing gets its own allocation. Focus moves keep it.
    pub(crate) fn answer_watch(
        self,
        question: &Rc<WatchOption>,
        intent: Option<PlaybackIntent>,
    ) -> bool {
        let Some(Pane::StartOver(active, ..)) = untracked(|| self.panel.try_get()) else {
            return false;
        };
        if !Rc::ptr_eq(&active, question) {
            return false;
        }
        if let Some(intent) = intent {
            self.play((*active).clone(), intent, true);
        } else {
            self.back();
        }
        true
    }

    fn play(self, option: WatchOption, intent: PlaybackIntent, fullscreen: bool) {
        self.panel.set(Pane::Grid);
        let play = self.hooks.with(|hooks| Rc::clone(&hooks.play));
        play(option, intent, fullscreen);
    }

    /// Back in the hub. The hub is a section with its own page: Back from its
    /// content goes to its left panel, with Sports selected and the page
    /// still shown (#1231), and Back from the panel is what Back from the
    /// guide's rail is: `false` where it leaves the app (the shell asks first
    /// where the host does). Live TV is reached by choosing it in the panel.
    pub(crate) fn back(self) -> bool {
        self.cancel_playback();
        match self.pane() {
            Pane::Grid if self.surfaces.game_untracked().is_some() => self.leave_game(),
            Pane::Grid | Pane::Controls(_) | Pane::Groups | Pane::Rail(_) if self.exploring() => {
                self.close();
            }
            // A hub opened over a search is a layer on it: Back returns there.
            Pane::Grid | Pane::Controls(_) | Pane::Groups | Pane::Rail(_)
                if self.surfaces.contains_untracked(&Surface::Search) =>
            {
                self.leave();
            }
            Pane::Grid | Pane::Controls(_) if crate::kit::layout::sports_matchday() => {
                self.drawer_return.set(self.pane());
                self.panel.set(Pane::Groups);
            }
            Pane::Grid | Pane::Controls(_) | Pane::Groups => {
                self.panel.set(Pane::Rail(RailItem::Sports));
            }
            Pane::Rail(_) if crate::kit::layout::sports_matchday() => {
                self.panel.set(self.drawer_return.get_untracked())
            }
            Pane::Rail(_) => return false,
            Pane::ClubGuide | Pane::StartOver(_, _, false, _) => self.panel.set(Pane::Grid),
            Pane::StartOver(option, _, true, _) => self.show_details(option.event.clone(), false),
            Pane::FixtureConsent(..) => self.close(),
        }
        true
    }

    /// A game's route went while the store did not close it: the viewer
    /// dismissed its panel, and the game went with it. Leave as Back from
    /// the game would.
    fn follow_game(self, game: Option<EventKey>) {
        let hub = self.surfaces.contains_untracked(&Surface::Sports);
        let seen = self
            .game_seen
            .replace(game.clone().map(|event| (event, hub)));
        let Some((_, hub_was_open)) = seen.filter(|_| game.is_none()) else {
            return;
        };
        if !hub_was_open {
            return;
        }
        if hub {
            if !self.exploring() {
                self.drop_search_without_library();
            }
        } else {
            // The hub was opened to host the game and went with it.
            self.close();
        }
    }

    /// Back from a game opened from a search. A hub opened only to host the
    /// game goes with it; one the search was opened from stays.
    fn leave_game(self) {
        let Some(event) = self.surfaces.game_untracked() else {
            return;
        };
        self.game_seen.replace(None);
        if self.surfaces.below(&Surface::Game(event)) == Some(Surface::Sports) {
            self.close();
        } else {
            if !self.exploring() {
                self.drop_search_without_library();
            }
            self.surfaces.close_game();
        }
    }

    pub(crate) fn key(self, action: Action) {
        self.entry_focus_pending.replace(false);
        let pane = self.pane();
        match (action, &pane) {
            (Action::Back, _) => {
                self.back();
                return;
            }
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
                    } else {
                        self.open_absence();
                    }
                }
                Action::Select => self.activate_focused(),
                Action::ShowGroups | Action::ToggleGroups => self.panel.set(Pane::Groups),
                _ => {}
            },
            Pane::ClubGuide => match action {
                Action::Select => {
                    if let Some(absence) = self.focused_absence() {
                        self.play_cup(&absence);
                    }
                }
                Action::MoveLeft => self.panel.set(Pane::Grid),
                Action::MoveUp | Action::MoveDown => {
                    self.panel.set(Pane::Grid);
                    self.move_game(if action == Action::MoveUp {
                        Move::Up
                    } else {
                        Move::Down
                    });
                }
                _ => {}
            },
            Pane::Groups => match action {
                Action::MoveUp | Action::MoveDown if crate::kit::layout::sports_matchday() => {
                    let tabs = self.tabs();
                    let current = (self.focus.get_untracked().group, self.spotlight_time());
                    if let Some(at) = tabs.iter().position(|t| t == &current) {
                        let (group, time) =
                            tabs[neighbor(at, tabs.len(), action == Action::MoveDown)].clone();
                        self.select_tab(group, time);
                        self.drawer_return.set(Pane::Grid);
                        self.panel.set(Pane::Groups);
                    }
                }
                Action::MoveLeft if crate::kit::layout::sports_matchday() && !self.exploring() => {
                    self.panel.set(Pane::Rail(RailItem::Sports))
                }
                Action::MoveRight | Action::Select if crate::kit::layout::sports_matchday() => {
                    self.panel.set(Pane::Grid)
                }
                Action::MoveDown if crate::kit::layout::sports_spotlight() => {
                    self.panel.set(Pane::Grid)
                }
                Action::MoveLeft | Action::MoveRight if crate::kit::layout::sports_spotlight() => {
                    let tabs = self.tabs();
                    let current = (self.focus.get_untracked().group, self.spotlight_time());
                    if let Some(at) = tabs.iter().position(|t| t == &current) {
                        if at == 0 && action == Action::MoveLeft {
                            self.panel.set(Pane::Rail(RailItem::Sports));
                        } else {
                            let (group, time) =
                                tabs[neighbor(at, tabs.len(), action == Action::MoveRight)].clone();
                            self.select_tab(group, time);
                            self.panel.set(Pane::Groups);
                        }
                    }
                }
                Action::MoveUp if crate::kit::layout::sports_spotlight() => {}
                Action::ShowMenu => {
                    self.open_group_options(self.focus().group);
                }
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
                Action::MoveLeft if self.exploring() => self.close(),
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
                Action::MoveRight if crate::kit::layout::sports_matchday() => {
                    self.panel.set(Pane::Groups)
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
                    Action::MoveUp if crate::kit::layout::sports_spotlight() => {
                        self.panel.set(Pane::Groups)
                    }
                    Action::MoveDown => self.panel.set(Pane::Grid),
                    Action::Select if controls.contains(&selected) => self.control(selected),
                    _ => {}
                }
            }
            Pane::StartOver(option, at, details, title) => match action {
                Action::MoveLeft | Action::MoveRight => self.panel.set(Pane::StartOver(
                    option,
                    neighbor(at, 2, action == Action::MoveRight),
                    details,
                    title,
                )),
                Action::Select => {
                    self.answer_watch(
                        &option,
                        Some(if at == 0 {
                            PlaybackIntent::StartOver
                        } else {
                            PlaybackIntent::Live
                        }),
                    );
                }
                _ => {}
            },
            Pane::FixtureConsent(opening, at) => match action {
                Action::MoveLeft | Action::MoveRight => self.panel.set(Pane::FixtureConsent(
                    opening,
                    neighbor(at, 2, action == Action::MoveRight),
                )),
                Action::Select => {
                    self.answer_fixture_consent(&opening, at == 1);
                }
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

/// How strongly a saved Sports mapping rule names `channel` for the game.
fn mapping_priority(
    snapshot: &Snapshot,
    channel: &Identity,
    league: &LeagueKey,
    teams: &[TeamKey],
) -> Option<iptv_core::sports::mappings::Priority> {
    iptv_core::sports::mappings::priority(snapshot.feed_rules.get(channel)?, &league.0, teams)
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

fn neighbor(at: usize, count: usize, forward: bool) -> usize {
    let last = count.saturating_sub(1);
    if forward {
        at.saturating_add(1).min(last)
    } else {
        at.saturating_sub(1).min(last)
    }
}

fn counts_as_kickoff(event: &Event) -> bool {
    !event.status.is_called_off()
}

fn is_upcoming(event: &Event, now: i64) -> bool {
    channel_row::before_kickoff(event.status, event.interval.map(Interval::start), now)
}

#[cfg(test)]
mod channel_row_tests;
#[cfg(test)]
mod tests;
