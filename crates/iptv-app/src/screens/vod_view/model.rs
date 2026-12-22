//! Feature-local model for the VOD detail header/info and ordinary detail
//! buttons in the opt-in `mixed-screens` surface.
//!
//! Owns all [`VodStore`] access so the NSH transport only handles versioned
//! display frames and typed action indices. Video, backdrop images, episode
//! lists, and lifecycle stay in Rust.

use iptv_core::vod::Key;
use iptv_presentation::vod::Control;
use nsh_core::prelude::*;

use crate::kit::facts::Kit;
use crate::kit::scale::Scale;
use crate::stores::vod::VodStore;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DetailAction {
    pub(crate) item_key: Option<Key>,
    pub(crate) control: Control,
}

#[derive(Clone, Default, PartialEq)]
pub(crate) struct Projection {
    pub(crate) frame: VodFrame,
    item_key: Option<Key>,
    actions: Vec<DetailAction>,
}

impl Projection {
    pub(crate) fn resolve(&self, index: u32) -> Option<impl FnOnce(Model) -> bool + use<>> {
        let action = self.actions.get(index.checked_sub(1)? as usize)?.clone();
        Some(move |model: Model| model.apply(action))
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
    pub actions: Vec<VodActionItem>,
}

#[derive(Clone, Copy)]
pub(crate) struct Model {
    store: VodStore,
    kit: Option<Kit>,
    size: Option<Scale>,
}

impl Model {
    pub(crate) fn mount(store: VodStore, kit: Kit, size: Scale) -> Self {
        Self {
            store,
            kit: Some(kit),
            size: Some(size),
        }
    }

    #[cfg(test)]
    pub(crate) fn mount_unscaled(store: VodStore) -> Self {
        Self {
            store,
            kit: None,
            size: None,
        }
    }

    pub(crate) fn visible(self) -> bool {
        self.store.is_open() && self.store.chrome().has_details
    }

    pub(crate) fn apply(self, action: DetailAction) -> bool {
        if !self.visible() {
            return false;
        }
        // Delayed item check: reject commands captured for an earlier title.
        let current_key = self.store.hero().card.as_ref().map(|c| c.key.clone());
        if current_key != action.item_key {
            return false;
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
        let item_key = hero.card.as_ref().map(|c| c.key.clone());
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
            actions.push(DetailAction {
                item_key: item_key.clone(),
                control: spec.control,
            });
            let index = u32::try_from(actions.len()).expect("vod action count fits in u32");
            let selected = chrome.control == spec.control;
            action_items.push(VodActionItem {
                id: spec.id.to_owned(),
                title: spec.label.to_owned(),
                selected,
                highlighted: selected && keys_shown,
                action: index,
            });
        }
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
            item_key,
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
    use std::task::{Context, Waker};

    use iptv_core::vod::{Card, Key, Kind, Progress};
    use iptv_presentation::vod::SourceVod;
    use nsh_core::element::create_root;
    use nsh_core::prelude::Owner;

    use super::Model;
    use crate::kit::facts::TouchHook;
    use crate::stores::fakes::vod::{FakeVodPort, FakeVodState};
    use crate::stores::ports::{BoxFuture, TaskPort};
    use crate::stores::vod::{VodHooks, VodStore};

    struct ReadyTasks;
    impl TaskPort for ReadyTasks {
        fn spawn(&self, mut task: BoxFuture<()>) {
            let _ = task.as_mut().poll(&mut Context::from_waker(Waker::noop()));
        }
    }

    pub(crate) struct VodHarness {
        pub(crate) owner: Owner,
        pub(crate) store: VodStore,
        pub(crate) model: Model,
        pub(crate) state: Rc<RefCell<FakeVodState>>,
        pub(crate) blocked_toggles: Rc<Cell<usize>>,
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
            let (owner, store) = create_root(move || {
                let store = VodStore::new(
                    0,
                    FakeVodPort(Rc::clone(&state_for_root)),
                    ReadyTasks,
                    VodHooks {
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
                store
            });
            Self {
                owner,
                store,
                model: Model::mount_unscaled(store),
                state,
                blocked_toggles,
            }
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
