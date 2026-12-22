//! Feature-local model for the VOD detail header/info and ordinary detail
//! buttons in the opt-in `mixed-screens` surface.
//!
//! Owns all [`VodStore`] access so the NSH transport only handles versioned
//! display frames and typed action indices. Video, backdrop images, episode
//! lists, and lifecycle stay in Rust.

use iptv_core::vod::Key;
use iptv_presentation::vod::{Control, Operation};
use nsh_core::prelude::*;

use crate::kit::facts::{Kit, TouchHook};
use crate::kit::scale::Scale;
use crate::stores::vod::{VodDetailsView, VodStore};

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
}

impl DetailActionTarget {
    fn read(store: VodStore, details: &VodDetailsView, control: Control) -> Option<Self> {
        let target = details.target.as_ref()?;
        let intent = match control {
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
        };
        Some(Self {
            generation: target.generation,
            authorization_intent: store.authorization_intent(),
            item: target.item.clone(),
            incarnation: target.incarnation.clone(),
            intent,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct DetailAction {
    control: Control,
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
}

#[derive(Clone, Copy)]
pub(crate) struct Model {
    store: VodStore,
    kit: Option<Kit>,
    size: Option<Scale>,
    covered: Memo<bool>,
    versions: Stored<ActionVersions>,
    touch: Option<TouchHook>,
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
        }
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
            || self.store.chrome().busy
            || DetailActionTarget::read(self.store, &self.store.details(), action.control)
                != Some(action.target)
        {
            return false;
        }
        if let Some(touch) = self.touch {
            touch.notify();
        }
        super::apply_detail_action(self.store, action.control)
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
        let mut actions = Vec::with_capacity(specs.len());
        let mut action_items = Vec::with_capacity(specs.len());
        for spec in specs {
            let index = if !covered && !chrome.busy {
                DetailActionTarget::read(self.store, &details, spec.control)
                    .map(|target| {
                        let action = DetailAction {
                            control: spec.control,
                            target,
                        };
                        let id = self.versions.with(|versions| versions.version(&action));
                        actions.push((id, action));
                        id
                    })
                    .unwrap_or(0)
            } else {
                0
            };
            let selected = chrome.control == spec.control;
            action_items.push(VodActionItem {
                id: spec.id.to_owned(),
                title: spec.label,
                selected,
                highlighted: selected && keys_shown,
                action: index,
            });
        }
        self.versions
            .with(|versions| versions.active = actions.clone());
        Projection {
            frame: VodFrame {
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
            },
            actions,
        }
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
