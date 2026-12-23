//! Feature-local model for the VOD detail header/info and ordinary detail
//! buttons in the opt-in `mixed-screens` surface.
//!
//! Owns all [`VodStore`] access so the NSH transport only handles versioned
//! display frames and typed action indices. Video, backdrop images and
//! lifecycle stay in Rust. The native page also keeps its episode list; a
//! full-screen renderer receives one bounded page of it instead.

use iptv_core::vod::{Key, Kind};
use iptv_nav::Action;
use iptv_presentation::vod::{Control, Operation};
use nsh_core::prelude::*;

use crate::kit::facts::{Kit, TouchHook};
use crate::kit::i18n::tr;
use crate::kit::scale::Scale;
use crate::stores::vod::{VodDetailsView, VodStore};

/// The most seasons or episodes one full-screen frame lists.
const PAGE: usize = 12;

/// What a full-screen or ordinary detail button asks for. Positions are only
/// hints: the target recorded with them decides whether they still apply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Command {
    Control(Control),
    Back,
    Season(u32),
    FocusEpisode(usize),
    /// Previous and Next: the destination, from the focus they were shown for.
    StepSeason(u32),
    StepEpisodes(usize),
    PlayEpisode(usize),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct DetailActionTarget {
    generation: u64,
    authorization_intent: u64,
    item: Key,
    incarnation: String,
    intent: DetailIntent,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum DetailIntent {
    Play {
        key: Key,
        resumes: bool,
    },
    Restart(Key),
    Next {
        selected: Key,
        next: Key,
    },
    Block(bool),
    Season {
        current: u32,
        offered: Vec<u32>,
    },
    Trailer(String),
    Retry {
        generation: u64,
        operation: Operation,
    },
    Leave,
    OfferedSeason,
    Episode(Key),
    SeasonStep {
        from: u32,
    },
    EpisodeStep {
        from: Key,
        to: Key,
    },
}

impl DetailActionTarget {
    fn read(store: VodStore, details: &VodDetailsView, command: Command) -> Option<Self> {
        let target = details.target.as_ref()?;
        let intent =
            match command {
                Command::Control(control) => Self::control(store, details, control)?,
                Command::Back => DetailIntent::Leave,
                Command::Season(number) => store
                    .detail_seasons()
                    .contains(&number)
                    .then_some(DetailIntent::OfferedSeason)?,
                Command::FocusEpisode(index) | Command::PlayEpisode(index) => {
                    DetailIntent::Episode(store.episode_at(index)?.episode.key)
                }
                // A step belongs to the focus it left. Once that moves, a repeated
                // or delayed press no longer matches.
                Command::StepSeason(number) => store.detail_seasons().contains(&number).then_some(
                    DetailIntent::SeasonStep {
                        from: details.season,
                    },
                )?,
                Command::StepEpisodes(index) => DetailIntent::EpisodeStep {
                    from: details.selected_episode.clone()?,
                    to: store.episode_at(index)?.episode.key,
                },
            };
        Some(Self {
            generation: target.generation,
            authorization_intent: store.authorization_intent(),
            item: target.item.clone(),
            incarnation: target.incarnation.clone(),
            intent,
        })
    }

    fn control(
        store: VodStore,
        details: &VodDetailsView,
        control: Control,
    ) -> Option<DetailIntent> {
        let target = details.target.as_ref()?;
        Some(match control {
            Control::Play => DetailIntent::Play {
                key: target.play.clone()?,
                resumes: details.resumes,
            },
            Control::Restart => DetailIntent::Restart(target.play.clone()?),
            Control::Next => DetailIntent::Next {
                selected: details.selected_episode.clone()?,
                next: target.next.clone()?,
            },
            Control::Block => DetailIntent::Block(details.is_blocked),
            Control::Seasons if details.is_series => DetailIntent::Season {
                current: details.season,
                offered: store.detail_seasons(),
            },
            Control::Trailer => DetailIntent::Trailer(target.trailer.clone()?),
            Control::Retry => {
                let (generation, operation) = target.retry.clone()?;
                DetailIntent::Retry {
                    generation,
                    operation,
                }
            }
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct DetailAction {
    command: Command,
    target: DetailActionTarget,
}

#[derive(Clone, Default, PartialEq)]
pub(crate) struct Projection {
    pub(crate) frame: VodFrame,
    actions: Vec<(u32, DetailAction)>,
}

impl Projection {
    pub(crate) fn resolve(&self, id: u32) -> Option<impl FnOnce(Model) -> bool + use<>> {
        let action = self
            .actions
            .iter()
            .find(|(token, _)| *token == id)?
            .1
            .clone();
        Some(move |model: Model| model.apply(action))
    }
}

// An action token survives visual changes while its exact target is offered.
// Removing the action, covering the detail page, or starting a busy operation retires the token.
#[derive(Default)]
struct ActionVersions {
    active: Vec<(u32, DetailAction)>,
    next: u32,
}

impl ActionVersions {
    fn version(&mut self, action: &DetailAction) -> u32 {
        if let Some((id, _)) = self.active.iter().find(|(_, old)| old == action) {
            return *id;
        }
        self.next = self
            .next
            .checked_add(1)
            .expect("VOD action version exhausted");
        self.next
    }
}

/// The actions one projection offers, each with its own token.
struct Offers<'a> {
    model: Model,
    details: &'a VodDetailsView,
    covered: bool,
    busy: bool,
    actions: Vec<(u32, DetailAction)>,
}

impl Offers<'_> {
    /// The token for `command`, or 0 while it cannot run.
    fn offer(&mut self, command: Command) -> u32 {
        if self.covered || (self.busy && command != Command::Back) {
            return 0;
        }
        let Some(target) = DetailActionTarget::read(self.model.store, self.details, command) else {
            return 0;
        };
        let action = DetailAction { command, target };
        let id = self
            .model
            .versions
            .with(|versions| versions.version(&action));
        self.actions.push((id, action));
        id
    }
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct VodSeasonItem {
    pub number: u32,
    pub title: String,
    pub selected: bool,
    pub highlighted: bool,
    pub action: u32,
}

/// An episode of the shown season. `select` only moves the native focus;
/// `play` does what a press on the native row does.
#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct VodEpisodeItem {
    pub index: u32,
    pub number: u32,
    pub title: String,
    pub completed: bool,
    pub position_secs: Option<u32>,
    pub duration_secs: Option<u32>,
    pub selected: bool,
    pub highlighted: bool,
    pub select: u32,
    pub play: u32,
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct VodActionItem {
    pub id: String,
    pub title: String,
    pub selected: bool,
    pub highlighted: bool,
    pub action: u32,
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct VodFrame {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub visible: bool,
    pub title: String,
    pub metadata: String,
    pub plot: String,
    pub title_size: f32,
    pub body_size: f32,
    pub gap: f32,
    pub title_padding_right: f32,
    pub button_height: f32,
    pub button_padding_x: f32,
    pub button_radius: f32,
    pub button_text_size: f32,
    pub is_series: bool,
    pub season_only: bool,
    pub actions: Vec<VodActionItem>,
    /// The renderer owns the whole page. The fields below are empty otherwise.
    pub full_screen: bool,
    /// The input in use expects a visible Close. `back` works either way.
    pub show_back: bool,
    pub back: u32,
    pub status: String,
    /// `loading`, `error`, `notice` or empty.
    pub status_kind: String,
    /// Where the arrow keys are: `actions`, `seasons` or `episodes`.
    pub focus_area: String,
    /// A movie's own progress. A series reports it per episode.
    pub completed: bool,
    pub position_secs: Option<u32>,
    pub duration_secs: Option<u32>,
    pub seasons: Vec<VodSeasonItem>,
    pub seasons_offset: u32,
    pub seasons_total: u32,
    pub previous_season: u32,
    pub next_season: u32,
    pub episodes: Vec<VodEpisodeItem>,
    pub episodes_offset: u32,
    pub episodes_total: u32,
    pub previous_episodes: u32,
    pub next_episodes: u32,
}

fn seconds(ms: u64) -> Option<u32> {
    u32::try_from(ms / 1000).ok()
}

/// First index of the page holding `at`.
fn page_start(at: usize) -> usize {
    at / PAGE * PAGE
}

fn count(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

/// Moves the focused season or episode the way the arrow keys do, so the
/// store keeps its own rules for what a move changes.
fn step(store: VodStore, from: usize, to: usize) {
    let action = if to < from {
        Action::MoveLeft
    } else {
        Action::MoveRight
    };
    for _ in 0..from.abs_diff(to) {
        store.key(action);
    }
}

fn select_season(store: VodStore, number: u32) -> bool {
    let seasons = store.detail_seasons();
    let at = |number| seasons.iter().position(|season| *season == number);
    let (Some(from), Some(to)) = (at(store.details().season), at(number)) else {
        return false;
    };
    nsh_core::element::batch(|| {
        store.set_control(Control::Seasons);
        step(store, from, to);
    });
    store.details().season == number
}

fn focus_episode(store: VodStore, index: usize) -> bool {
    let Some(from) = store.details().chosen_episode_index else {
        return false;
    };
    nsh_core::element::batch(|| {
        store.set_control(Control::Episodes);
        step(store, from, index);
    });
    store.details().chosen_episode_index == Some(index)
}

#[derive(Clone, Copy)]
pub(crate) struct Model {
    store: VodStore,
    kit: Option<Kit>,
    size: Option<Scale>,
    covered: Memo<bool>,
    versions: Stored<ActionVersions>,
    touch: Option<TouchHook>,
    full_screen: bool,
}

impl Model {
    pub(crate) fn mount(store: VodStore, kit: Kit, size: Scale, covered: Memo<bool>) -> Self {
        Self {
            store,
            kit: Some(kit),
            size: Some(size),
            covered,
            versions: stored(ActionVersions::default()),
            touch: None,
            full_screen: false,
        }
    }

    #[cfg(test)]
    pub(crate) fn mount_unscaled(store: VodStore, covered: Memo<bool>) -> Self {
        Self {
            store,
            kit: None,
            size: None,
            covered,
            versions: stored(ActionVersions::default()),
            touch: None,
            full_screen: false,
        }
    }

    /// The renderer replaces the whole page, so the frame also carries Back,
    /// status, seasons and episodes.
    pub(crate) fn with_full_screen(mut self) -> Self {
        self.full_screen = true;
        self
    }

    pub(crate) fn with_touch(mut self, touch: TouchHook) -> Self {
        self.touch = Some(touch);
        self
    }

    pub(crate) fn visible(self) -> bool {
        let visible = self.store.is_open() && self.store.chrome().has_details;
        if !visible {
            self.versions.with(|versions| versions.active.clear());
        }
        visible
    }

    fn apply(self, action: DetailAction) -> bool {
        if !self.visible()
            || self.covered.get_untracked()
            || (self.store.chrome().busy && action.command != Command::Back)
            || DetailActionTarget::read(self.store, &self.store.details(), action.command)
                != Some(action.target)
        {
            return false;
        }
        if let Some(touch) = self.touch {
            touch.notify();
        }
        match action.command {
            Command::Control(control) => super::apply_detail_action(self.store, control),
            Command::Back => self.store.back(),
            Command::Season(number) | Command::StepSeason(number) => {
                select_season(self.store, number)
            }
            Command::FocusEpisode(index) | Command::StepEpisodes(index) => {
                focus_episode(self.store, index)
            }
            Command::PlayEpisode(index) => {
                let Some(row) = self.store.episode_at(index) else {
                    return false;
                };
                self.store.select_and_play_episode(&row);
                true
            }
        }
    }

    fn fill_page(
        self,
        frame: &mut VodFrame,
        offers: &mut Offers<'_>,
        control: Control,
        keys_shown: bool,
    ) {
        let details = offers.details;
        frame.full_screen = true;
        frame.show_back = self.kit.is_none_or(Kit::back_controls);
        frame.back = offers.offer(Command::Back);
        frame.focus_area = match control {
            Control::Seasons => "seasons",
            Control::Episodes => "episodes",
            _ => "actions",
        }
        .to_owned();
        if !details.is_series {
            if let Some(card) = self
                .store
                .hero()
                .card
                .filter(|card| card.key.kind == Kind::Movie)
            {
                frame.completed = card.progress.completed;
                frame.position_secs = seconds(card.progress.position_ms);
                frame.duration_secs = card
                    .progress
                    .duration_ms
                    .and_then(seconds)
                    .or(card.duration_secs)
                    .filter(|secs| *secs > 0);
            }
            return;
        }

        let seasons = self.store.detail_seasons();
        frame.seasons_total = count(seasons.len());
        if let Some(at) = seasons.iter().position(|number| *number == details.season) {
            let start = page_start(at);
            frame.seasons_offset = count(start);
            frame.seasons = seasons
                .iter()
                .skip(start)
                .take(PAGE)
                .map(|&number| {
                    let selected = number == details.season;
                    VodSeasonItem {
                        number,
                        title: format!("{} {number}", tr("Season")),
                        selected,
                        highlighted: selected && keys_shown && control == Control::Seasons,
                        action: offers.offer(Command::Season(number)),
                    }
                })
                .collect();
            let mut neighbour = |at: Option<usize>| {
                at.and_then(|at| seasons.get(at))
                    .map_or(0, |number| offers.offer(Command::StepSeason(*number)))
            };
            frame.previous_season = neighbour(at.checked_sub(1));
            frame.next_season = neighbour(Some(at + 1));
        }

        let total = details.season_episodes_len;
        frame.episodes_total = count(total);
        let chosen = details.chosen_episode_index.unwrap_or_default();
        let start = page_start(chosen);
        frame.episodes_offset = count(start);
        frame.episodes = (start..total)
            .take(PAGE)
            .filter_map(|index| {
                let episode = self.store.episode_at(index)?.episode;
                let selected = details.chosen_episode_index == Some(index);
                Some(VodEpisodeItem {
                    index: count(index),
                    number: episode.number,
                    title: episode.title,
                    completed: episode.progress.completed,
                    position_secs: seconds(episode.progress.position_ms),
                    duration_secs: episode
                        .progress
                        .duration_ms
                        .and_then(seconds)
                        .or(episode.duration_secs)
                        .filter(|secs| *secs > 0),
                    selected,
                    highlighted: selected && keys_shown && control == Control::Episodes,
                    select: offers.offer(Command::FocusEpisode(index)),
                    play: offers.offer(Command::PlayEpisode(index)),
                })
            })
            .collect();
        // Another page follows the focus, exactly as far as this one moved.
        if start > 0 {
            frame.previous_episodes = offers.offer(Command::StepEpisodes(chosen - PAGE));
        }
        if start + PAGE < total {
            frame.next_episodes =
                offers.offer(Command::StepEpisodes((chosen + PAGE).min(total - 1)));
        }
    }

    pub(crate) fn project(self) -> Projection {
        if !self.visible() {
            return Projection::default();
        }
        let hero = self.store.hero();
        let details = self.store.details();
        let chrome = self.store.chrome();
        let covered = self.covered.get();
        let title = hero
            .card
            .as_ref()
            .map(|c| c.name.clone())
            .unwrap_or_default();
        let metadata = super::browser::hero_summary(self.store);
        let plot = hero
            .card
            .as_ref()
            .and_then(|c| c.plot.clone())
            .unwrap_or_default();
        let (
            title_size,
            body_size,
            gap,
            title_padding_right,
            button_height,
            button_padding_x,
            button_text_size,
        ) = match self.size {
            Some(size) => (
                size.text_px(crate::kit::fonts::LIBRARY_TITLE).0,
                size.text_px(crate::kit::fonts::LIST_SECONDARY).0,
                size.of(12.0),
                size.of(130.0),
                size.whole(crate::kit::ui_kit::TOUCH),
                size.of(20.0),
                size.text_px(crate::kit::ui_kit::BUTTON).0,
            ),
            None => (
                crate::kit::fonts::LIBRARY_TITLE,
                crate::kit::fonts::LIST_SECONDARY,
                12.0,
                130.0,
                crate::kit::ui_kit::TOUCH,
                20.0,
                crate::kit::ui_kit::BUTTON,
            ),
        };
        let keys_shown = self.kit.is_none_or(Kit::keys_shown);
        let specs = super::detail_action_specs(self.store);
        let mut offers = Offers {
            model: self,
            details: &details,
            covered,
            busy: chrome.busy,
            actions: Vec::with_capacity(specs.len()),
        };
        let action_items = specs
            .into_iter()
            // A full-screen page has its own season controls.
            .filter(|spec| !self.full_screen || spec.control != Control::Seasons)
            .map(|spec| {
                let selected = chrome.control == spec.control;
                VodActionItem {
                    id: spec.id.to_owned(),
                    title: spec.label,
                    selected,
                    highlighted: selected && keys_shown,
                    action: offers.offer(Command::Control(spec.control)),
                }
            })
            .collect();
        let mut frame = VodFrame {
            visible: true,
            title,
            metadata,
            plot,
            title_size,
            body_size,
            gap,
            title_padding_right,
            button_height,
            button_padding_x,
            button_radius: crate::theme::RADIUS,
            button_text_size,
            is_series: details.is_series,
            actions: action_items,
            ..VodFrame::default()
        };
        if self.full_screen {
            frame.status = super::format_status(chrome.status);
            frame.status_kind = super::status_kind(chrome.status).to_owned();
            self.fill_page(&mut frame, &mut offers, chrome.control, keys_shown);
        }
        let actions = offers.actions;
        self.versions
            .with(|versions| versions.active = actions.clone());
        Projection { frame, actions }
    }
}

#[cfg(test)]
pub(crate) use test_support::{VodHarness, sample_movie, sample_series};

#[cfg(test)]
mod test_support {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;
    use std::task::{Context, Poll, Waker};

    use iptv_core::vod::{Card, Key, Kind, Progress};
    use iptv_presentation::vod::SourceVod;
    use nsh_core::element::create_root;
    use nsh_core::prelude::{Owner, Signal, computed, signal};

    use super::Model;
    use crate::kit::facts::TouchHook;
    use crate::stores::fakes::parental::{
        FakeParentalPort, FakeParentalState, LogNotices, NoKeyboard,
    };
    use crate::stores::fakes::vod::{FakeVodPort, FakeVodState};
    use crate::stores::parental::{ParentalHooks, ParentalStore};
    use crate::stores::ports::{BoxFuture, TaskPort};
    use crate::stores::vod::{VodHooks, VodStore};

    #[derive(Clone, Default)]
    struct TestTasks(Rc<RefCell<Vec<BoxFuture<()>>>>);
    impl TaskPort for TestTasks {
        fn spawn(&self, mut task: BoxFuture<()>) {
            if task.as_mut().poll(&mut Context::from_waker(Waker::noop())) == Poll::Pending {
                self.0.borrow_mut().push(task);
            }
        }
    }

    pub(crate) struct VodHarness {
        pub(crate) owner: Owner,
        pub(crate) store: VodStore,
        pub(crate) model: Model,
        pub(crate) state: Rc<RefCell<FakeVodState>>,
        pub(crate) blocked_toggles: Rc<Cell<usize>>,
        pub(crate) covered: Signal<bool>,
        tasks: TestTasks,
        pub(crate) parental: ParentalStore,
        pub(crate) parental_state: Rc<FakeParentalState>,
    }

    impl VodHarness {
        pub(crate) fn open(cards: Vec<Card>, select_index: Option<usize>) -> Self {
            Self::open_with_trailer(cards, select_index, None)
        }

        pub(crate) fn open_with_trailer(
            cards: Vec<Card>,
            select_index: Option<usize>,
            trailer: Option<String>,
        ) -> Self {
            let state = Rc::new(RefCell::new(FakeVodState {
                cards,
                trailer,
                ..Default::default()
            }));
            let state_for_root = Rc::clone(&state);
            let blocked_toggles = Rc::new(Cell::new(0usize));
            let blocked_for_hook = Rc::clone(&blocked_toggles);
            let tasks = TestTasks::default();
            let tasks_for_root = tasks.clone();
            let parental_state = Rc::new(FakeParentalState::default());
            let state_for_parental = Rc::clone(&parental_state);
            let (owner, (store, covered, model, parental)) = create_root(move || {
                let parental = ParentalStore::new(
                    FakeParentalPort {
                        state: Rc::clone(&state_for_parental),
                    },
                    tasks_for_root.clone(),
                    LogNotices(state_for_parental),
                    NoKeyboard,
                    ParentalHooks::default(),
                );
                let store = VodStore::new(
                    0,
                    FakeVodPort(Rc::clone(&state_for_root)),
                    tasks_for_root,
                    VodHooks {
                        request_parental: Rc::new(move |target, current, done| {
                            parental.request_if(target, current, done)
                        }),
                        source_vods: Rc::new(|_| {
                            vec![SourceVod {
                                source: 1,
                                eligible: true,
                                imports_enabled: true,
                                has_titles: true,
                                ..Default::default()
                            }]
                        }),
                        block_parental: Rc::new(move |_, _| {
                            blocked_for_hook.set(blocked_for_hook.get() + 1);
                        }),
                        ..Default::default()
                    },
                );
                store.open(Kind::Movie);
                if let Some(idx) = select_index
                    && let Some(card) = store.card_at(idx)
                {
                    store.select(card.key);
                }
                let covered = signal(false);
                let model = Model::mount_unscaled(store, computed(move || covered.get()));
                (store, covered, model, parental)
            });
            Self {
                owner,
                store,
                model,
                covered,
                state,
                blocked_toggles,
                tasks,
                parental,
                parental_state,
            }
        }

        pub(crate) fn finish_pending(&self) {
            let tasks = std::mem::take(&mut *self.tasks.0.borrow_mut());
            for mut task in tasks {
                assert!(
                    task.as_mut()
                        .poll(&mut Context::from_waker(Waker::noop()))
                        .is_ready()
                );
            }
            assert!(self.tasks.0.borrow().is_empty());
        }

        pub(crate) fn select_card(&self, key: Key) {
            self.store.select(key);
        }

        pub(crate) fn back(&self) {
            self.store.back();
        }

        pub(crate) fn close(&self) {
            self.store.close();
        }

        pub(crate) fn touch_hook() -> (TouchHook, Rc<Cell<usize>>) {
            let count = Rc::new(Cell::new(0usize));
            let c = Rc::clone(&count);
            (TouchHook::new(move || c.set(c.get() + 1)), count)
        }

        pub(crate) fn dispose(self) {
            assert!(self.tasks.0.borrow().is_empty());
            self.owner.dispose();
        }
    }

    pub(crate) fn sample_movie(id: &str, name: &str, plot: &str) -> Card {
        Card {
            key: Key {
                source: 1,
                kind: Kind::Movie,
                id: id.into(),
            },
            name: name.into(),
            source_name: "Synthetic".into(),
            year: Some(2025),
            rating_x10: Some(84),
            duration_secs: Some(6_900),
            poster: Some("https://secret.example.invalid/poster.jpg?token=abc".into()),
            plot: Some(plot.into()),
            categories: Vec::new(),
            progress: Progress::default(),
        }
    }

    pub(crate) fn sample_series(id: &str, name: &str, plot: &str) -> Card {
        Card {
            key: Key {
                source: 1,
                kind: Kind::Series,
                id: id.into(),
            },
            name: name.into(),
            source_name: "Synthetic".into(),
            year: Some(2023),
            rating_x10: Some(91),
            duration_secs: None,
            poster: Some("https://secret.example.invalid/series.jpg?token=xyz".into()),
            plot: Some(plot.into()),
            categories: Vec::new(),
            progress: Progress::default(),
        }
    }
}

#[cfg(test)]
mod full_screen_tests {
    use iptv_core::vod::{Details, Episode, Key, Kind, Progress};
    use iptv_nav::Action;
    use iptv_presentation::vod::Control;
    use nsh_core::element::Runtime;

    use super::{Model, PAGE, VodFrame, VodHarness, sample_movie, sample_series};

    fn episode(season: u32, number: u32) -> Episode {
        Episode {
            key: Key {
                source: 1,
                kind: Kind::Episode,
                id: format!("private-{season}-{number}"),
            },
            season,
            number,
            title: format!("Generated {season}x{number}"),
            plot: None,
            duration_secs: Some(1_800),
            progress: Progress::default(),
        }
    }

    /// A series whose seasons hold `lengths` episodes, focused on the first.
    fn series(lengths: &[u32]) -> VodHarness {
        let item = sample_series("series", "Generated series", "Generated plot");
        let episodes: Vec<_> = lengths
            .iter()
            .zip(1..)
            .flat_map(|(length, season)| (1..=*length).map(move |number| episode(season, number)))
            .collect();
        let first = episodes[0].key.clone();
        let harness = VodHarness::open(vec![item.clone()], None);
        harness.store.return_from_player(
            Details {
                item,
                incarnation: "synthetic".into(),
                backdrop: None,
                trailer: None,
                episodes,
                resume_episode: None,
            },
            &first,
            false,
        );
        harness.store.set_control(Control::Play);
        harness
    }

    fn page(model: Model) -> VodFrame {
        model.project().frame
    }

    /// Sends `token` the way the transport does: only if it is still offered.
    fn send(model: Model, token: u32) -> bool {
        token != 0
            && model
                .project()
                .resolve(token)
                .is_some_and(|apply| apply(model))
    }

    #[test]
    fn episode_pages_follow_native_focus_and_reject_old_pages() {
        let rt = Runtime::default();
        let _entered = rt.enter();
        let harness = series(&[30]);
        let model = harness.model.with_full_screen();

        let first = page(model);
        assert!(first.full_screen && first.is_series);
        assert_eq!((first.episodes_offset, first.episodes_total), (0, 30));
        assert_eq!(first.episodes.len(), PAGE);
        assert_eq!(first.previous_episodes, 0);
        assert!(first.episodes[0].selected);
        assert!(!format!("{first:?}").contains("private-"), "no episode ids");

        assert!(send(model, first.next_episodes));
        let second = page(model);
        assert_eq!(second.episodes_offset, 12);
        assert!(second.episodes[0].selected);
        assert_eq!(second.focus_area, "episodes");
        assert_eq!(harness.store.chrome().control, Control::Episodes);
        assert!(
            !send(model, first.next_episodes),
            "a repeated press is stale"
        );
        assert_eq!(harness.store.details().chosen_episode_index, Some(12));
        assert!(!send(model, first.episodes[3].play), "that row is gone");

        assert!(send(model, second.episodes[11].select));
        let end = page(model);
        assert_eq!(end.episodes_offset, 12);
        assert!(send(model, end.next_episodes));
        let last = page(model);
        assert_eq!((last.episodes_offset, last.episodes.len()), (24, 6));
        assert_eq!(harness.store.details().chosen_episode_index, Some(29));
        assert_eq!(last.next_episodes, 0);

        // Remote input and the page share one focus.
        harness.store.key(Action::MoveLeft);
        assert!(page(model).episodes[4].selected);
        assert!(send(model, page(model).previous_episodes));
        assert_eq!(harness.store.details().chosen_episode_index, Some(16));
        assert!(harness.state.borrow().plays.is_empty());
        harness.dispose();
    }

    #[test]
    fn seasons_are_all_reachable_and_retire_the_previous_seasons_rows() {
        let rt = Runtime::default();
        let _entered = rt.enter();
        let harness = series(&[2; 14]);
        let model = harness.model.with_full_screen();

        let first = page(model);
        assert_eq!((first.seasons.len(), first.seasons_total), (PAGE, 14));
        assert_eq!(first.previous_season, 0);
        assert!(first.actions.iter().all(|item| item.id != "vod-season"));
        assert_eq!(page(model), first, "tokens are stable while nothing moves");

        assert!(send(model, first.seasons[11].action));
        let twelfth = page(model);
        assert!(send(model, twelfth.next_season));
        let later = page(model);
        assert!(
            !send(model, twelfth.next_season),
            "a repeated press is stale"
        );
        assert_eq!(harness.store.details().season, 13);
        assert_eq!((later.seasons_offset, later.seasons.len()), (12, 2));
        assert!(later.seasons[0].selected);
        assert_eq!(later.focus_area, "seasons");
        assert_eq!(later.episodes[0].title, "Generated 13x1");
        assert!(!send(model, first.episodes[0].play), "season 1 row");
        assert!(harness.state.borrow().plays.is_empty());

        assert!(send(model, later.previous_season));
        assert_eq!(harness.store.details().season, 12);
        page(model);
        assert!(
            !send(model, twelfth.next_season),
            "returning to the same season does not revive an old press"
        );
        assert_eq!(harness.store.details().season, 12);

        // A step already taken from the frame rechecks the live focus itself.
        let delayed = model.project().resolve(page(model).next_season).unwrap();
        harness.store.set_control(Control::Seasons);
        harness.store.key(Action::MoveLeft);
        assert!(!delayed(model));
        assert_eq!(harness.store.details().season, 11);
        harness.dispose();
    }

    #[test]
    fn an_episode_plays_itself_and_a_pending_play_leaves_only_back() {
        let rt = Runtime::default();
        let _entered = rt.enter();
        let harness = series(&[3]);
        let model = harness.model.with_full_screen();
        let (reply, pending) = futures_channel::oneshot::channel();
        harness.state.borrow_mut().play_reply = Some(pending);

        let before = page(model);
        assert!(send(model, before.episodes[1].play));
        assert_eq!(
            harness.state.borrow().plays,
            [(episode(1, 2).key, false)],
            "the pressed row, not the focused one"
        );
        let busy = page(model);
        assert_eq!(busy.status_kind, "loading");
        assert!(!busy.status.is_empty());
        assert!(busy.actions.iter().all(|item| item.action == 0));
        assert!(
            busy.episodes
                .iter()
                .all(|row| row.play == 0 && row.select == 0)
        );
        assert!(busy.seasons.iter().all(|season| season.action == 0));
        assert!(!send(model, before.episodes[2].play));

        assert!(send(model, busy.back));
        assert!(harness.store.is_open());
        assert!(harness.store.chrome().in_browser);
        assert!(!page(model).visible);
        assert!(
            !send(model, busy.back),
            "Back must not also close the shelf"
        );
        assert!(harness.store.is_open());
        drop(reply);
        harness.finish_pending();
        harness.dispose();
    }

    #[test]
    fn a_covered_page_offers_nothing_and_retires_earlier_presses() {
        let rt = Runtime::default();
        let _entered = rt.enter();
        let harness = series(&[13]);
        let model = harness.model.with_full_screen();
        let before = page(model);
        let queued = model.project().resolve(before.back).unwrap();

        harness.covered.set(true);
        let covered = page(model);
        assert!(covered.visible);
        assert_eq!(
            (covered.back, covered.next_episodes, covered.next_season),
            (0, 0, 0)
        );
        assert!(!queued(model));
        assert!(harness.store.chrome().has_details);

        harness.covered.set(false);
        assert!(!send(model, before.back));
        assert!(send(model, page(model).back));
        assert!(!harness.store.chrome().has_details);
        harness.dispose();
    }

    #[test]
    fn movies_report_progress_and_the_ordinary_frame_is_unchanged() {
        let rt = Runtime::default();
        let _entered = rt.enter();
        let mut movie = sample_movie("movie", "Generated movie", "Generated plot");
        movie.progress.position_ms = 61_000;
        let harness = VodHarness::open(vec![movie], Some(0));
        let full = page(harness.model.with_full_screen());
        assert!(!full.is_series && full.episodes.is_empty() && full.seasons.is_empty());
        assert_eq!(full.position_secs, Some(61));
        assert_eq!(full.duration_secs, Some(6_900));
        assert_eq!(full.focus_area, "actions");
        harness.dispose();

        let harness = series(&[13]);
        let ordinary = page(harness.model);
        assert!(!ordinary.full_screen);
        assert_eq!((ordinary.back, ordinary.episodes_total), (0, 0));
        assert!(ordinary.seasons.is_empty() && ordinary.episodes.is_empty());
        assert!(ordinary.actions.iter().any(|item| item.id == "vod-season"));
        harness.dispose();
    }
}
