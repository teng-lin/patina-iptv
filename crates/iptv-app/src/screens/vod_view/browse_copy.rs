//! VOD browse controls and copy transport for opt-in `mixed-screens`.
//!
//! Projects non-virtualized browse controls (navigation rail, category heading,
//! source switcher, search/sort tools) and localized empty/heading copy into one
//! typed `Renderer<VodBrowseFrame>`, while keeping virtualized category/poster
//! lists, search input, VOD detail, and all business policy native in Rust.

use std::cell::Cell;

#[cfg(feature = "mixed-screens")]
use iptv_core::vod::{Key, Kind, Sort};
#[cfg(feature = "mixed-screens")]
use iptv_presentation::browse::RailItem;
#[cfg(feature = "mixed-screens")]
use iptv_presentation::vod::{Control, Destination};
use nsh_core::element::ImageSrc;
use nsh_core::prelude::*;

#[cfg(feature = "mixed-screens")]
use crate::kit::facts::{Kit, TouchHook};
#[cfg(feature = "mixed-screens")]
use crate::kit::i18n::tr;
use crate::kit::{fonts, scale::Scale, ui_kit};
#[cfg(feature = "mixed-screens")]
use crate::stores::vod::{VodCatalogView, VodStore};
use crate::theme;

#[cfg(feature = "mixed-screens")]
pub(crate) const ACTION_CLOSE: u32 = 1;
#[cfg(feature = "mixed-screens")]
pub(crate) const ACTION_OPEN_CATEGORIES: u32 = 2;
#[cfg(feature = "mixed-screens")]
pub(crate) const ACTION_CYCLE_SOURCE: u32 = 3;
#[cfg(feature = "mixed-screens")]
pub(crate) const ACTION_SEARCH: u32 = 4;
#[cfg(feature = "mixed-screens")]
pub(crate) const ACTION_SORT: u32 = 5;
#[cfg(feature = "mixed-screens")]
pub(crate) const ACTION_DEST_LIVE: u32 = 10;
#[cfg(feature = "mixed-screens")]
pub(crate) const ACTION_DEST_SPORTS: u32 = 11;
#[cfg(feature = "mixed-screens")]
pub(crate) const ACTION_DEST_MOVIES: u32 = 12;
#[cfg(feature = "mixed-screens")]
pub(crate) const ACTION_DEST_SHOWS: u32 = 13;
#[cfg(feature = "mixed-screens")]
pub(crate) const ACTION_DEST_RECORDINGS: u32 = 14;

#[cfg(feature = "mixed-screens")]
const DESTINATIONS: [(Destination, RailItem, u32); 5] = [
    (Destination::Live, RailItem::Tv, ACTION_DEST_LIVE),
    (Destination::Sports, RailItem::Sports, ACTION_DEST_SPORTS),
    (Destination::Movies, RailItem::Movies, ACTION_DEST_MOVIES),
    (Destination::Shows, RailItem::Shows, ACTION_DEST_SHOWS),
    (
        Destination::Recordings,
        RailItem::Recordings,
        ACTION_DEST_RECORDINGS,
    ),
];

#[cfg(feature = "mixed-screens")]
fn dest_label(destination: Destination) -> &'static str {
    match destination {
        Destination::Live => tr("Live TV"),
        Destination::Sports => tr("Sports"),
        Destination::Movies => tr("Movies"),
        Destination::Shows => tr("Shows"),
        Destination::Recordings => tr("Recordings"),
    }
}

#[cfg(feature = "mixed-screens")]
fn dest_id(destination: Destination) -> &'static str {
    match destination {
        Destination::Live => "vod-nav-live",
        Destination::Sports => "vod-nav-sports",
        Destination::Movies => "vod-nav-movies",
        Destination::Shows => "vod-nav-shows",
        Destination::Recordings => "vod-nav-recordings",
    }
}

#[cfg(feature = "mixed-screens")]
fn dest_for_action(action: u32) -> Option<Destination> {
    DESTINATIONS
        .iter()
        .find_map(|&(d, _, code)| (code == action).then_some(d))
}

#[cfg(feature = "mixed-screens")]
fn all_label(kind: Kind) -> &'static str {
    if kind == Kind::Series {
        tr("All shows")
    } else {
        tr("All movies")
    }
}

#[cfg(feature = "mixed-screens")]
fn sort_label(sort: Sort) -> String {
    format!(
        "{} · {}",
        tr("Sort"),
        match sort {
            Sort::Name => tr("Name"),
            Sort::Newest => tr("Recently added"),
            Sort::Year => tr("Year"),
            Sort::Rating => tr("Rating"),
        }
    )
}

#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct VodBrowseTab {
    pub id: String,
    pub label: String,
    pub icon: ImageSrc,
    pub selected: bool,
    pub focused: bool,
    pub action: u32,
}

#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct VodBrowseTool {
    pub id: String,
    pub label: String,
    pub icon: ImageSrc,
    pub focused: bool,
    pub action: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, JsObject)]
pub struct VodBrowseCard {
    pub title: String,
    pub is_series: bool,
    pub focused: bool,
    pub position_secs: Option<u32>,
    pub duration_secs: Option<u32>,
    pub completed: bool,
    pub action: u32,
}

#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct VodBrowseFrame {
    pub part: String,
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub text: String,
    pub source_label: String,
    pub font_family: String,
    pub font_size: f32,
    pub color: String,
    pub focused_color: String,
    pub focused_bg: String,
    pub panel_bg: String,
    pub touch_size: f32,
    pub radius: f32,
    pub scale: f32,
    pub action: u32,
    pub source_action: u32,
    pub source_focused: bool,
    pub show_close: bool,
    pub close_label: String,
    pub close_icon: ImageSrc,
    pub close_action: u32,
    pub nav_expanded: bool,
    pub nav_width: f32,
    pub tabs: Vec<VodBrowseTab>,
    pub tools: Vec<VodBrowseTool>,
    pub catalog: Vec<VodBrowseCard>,
}

impl Default for VodBrowseFrame {
    fn default() -> Self {
        Self {
            part: String::new(),
            surface: 0,
            mount: 0,
            version: 0,
            text: String::new(),
            source_label: String::new(),
            font_family: fonts::SANS.to_owned(),
            font_size: 16.0,
            color: format!("#{:06X}", theme::LIST_TEXT),
            focused_color: format!("#{:06X}", theme::FOCUSED_TEXT),
            focused_bg: format!("#{:06X}", theme::FOCUSED_CELL),
            panel_bg: format!("#{:06X}", theme::Theme::default().background.panel),
            touch_size: ui_kit::TOUCH,
            radius: theme::RADIUS,
            scale: 1.0,
            action: 0,
            source_action: 0,
            source_focused: false,
            show_close: false,
            close_label: String::new(),
            close_icon: ui_kit::icons::src(ui_kit::icons::Icon::Close),
            close_action: 0,
            nav_expanded: false,
            nav_width: 70.0,
            tabs: Vec::new(),
            tools: Vec::new(),
            catalog: Vec::new(),
        }
    }
}

#[cfg(feature = "mixed-screens")]
const PAGE_SIZE: usize = 6;
#[cfg(feature = "mixed-screens")]
const ACTION_CARD_BASE: u32 = 100;

#[cfg(feature = "mixed-screens")]
fn card_action(index: usize) -> u32 {
    ACTION_CARD_BASE + (index % PAGE_SIZE) as u32
}

// Only the slot action crosses the bridge. Keep both index and key in the
// stamped projection so even same-title replacements invalidate pending taps.
#[cfg(feature = "mixed-screens")]
#[derive(Clone, PartialEq, Eq)]
struct CatalogEntry {
    index: usize,
    key: Key,
    card: VodBrowseCard,
}

/// Semantic command projection for VOD browse controls. Focus and paint-only
/// visual highlights are excluded here and applied in `paint()` so pointer
/// presses survive keyboard-to-pointer focus changes without retiring the stamp.
#[cfg(feature = "mixed-screens")]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct BrowseProjection {
    catalog: Vec<CatalogEntry>,
    generation: u64,
    authorization_intent: u64,
    kind: Kind,
    one_pane: bool,
    shows_navigation: bool,
    shows_categories: bool,
    back_controls: bool,
    destinations: Vec<Destination>,
    sort: Sort,
    source_id: Option<i64>,
    source_ids: Vec<i64>,
    source_name: Option<String>,
    search_visible: bool,
    search_text: String,
    continue_watching: bool,
    chosen_category_index: usize,
    active_category: Option<(i64, String)>,
    active_category_name: Option<String>,
    scale_bits: u32,
    font_size_bits: u32,
}

#[cfg(feature = "mixed-screens")]
#[derive(Clone, Copy)]
pub(crate) struct BrowseModel {
    store: VodStore,
    catalog: Memo<VodCatalogView>,
    kit: Kit,
    size: Scale,
    covered: Memo<bool>,
    touch: Option<TouchHook>,
}

#[cfg(feature = "mixed-screens")]
impl BrowseModel {
    pub(crate) fn mount(store: VodStore, kit: Kit, size: Scale, covered: Memo<bool>) -> Self {
        Self {
            store,
            // Share the native focus lookup between projection and paint.
            catalog: computed(move || store.catalog()),
            kit,
            size,
            covered,
            touch: None,
        }
    }

    pub(crate) fn with_touch(self, touch: TouchHook) -> Self {
        Self {
            touch: Some(touch),
            ..self
        }
    }

    pub(crate) fn visible(self) -> bool {
        self.store.is_open() && self.store.chrome().in_browser && !self.covered.get()
    }

    pub(crate) fn project(self) -> BrowseProjection {
        let chrome = self.store.chrome();
        let catalog = self.catalog.get();
        let start = catalog.focused_index.unwrap_or_default() / PAGE_SIZE * PAGE_SIZE;
        let page = (start..catalog.cards_len)
            .take(PAGE_SIZE)
            .filter_map(|index| {
                let card = self.store.card_at(index)?;
                if card.key.kind == Kind::Episode {
                    return None;
                }
                let seconds = |ms: u64| u32::try_from(ms / 1000).ok();
                Some(CatalogEntry {
                    index,
                    card: VodBrowseCard {
                        title: card.name,
                        is_series: card.key.kind == Kind::Series,
                        focused: false,
                        position_secs: seconds(card.progress.position_ms),
                        duration_secs: card
                            .progress
                            .duration_ms
                            .and_then(seconds)
                            .filter(|&s| s > 0)
                            .or(card.duration_secs.filter(|&s| s > 0)),
                        completed: card.progress.completed,
                        action: card_action(index),
                    },
                    key: card.key,
                })
            })
            .collect();
        BrowseProjection {
            catalog: page,
            generation: catalog.generation,
            authorization_intent: self.store.authorization_intent(),
            kind: chrome.kind,
            one_pane: chrome.one_pane,
            shows_navigation: chrome.shows_navigation,
            shows_categories: chrome.shows_categories,
            back_controls: self.kit.back_controls(),
            destinations: chrome.destinations,
            sort: chrome.sort,
            source_id: catalog.source_id,
            source_ids: catalog.source_ids,
            source_name: catalog.source_name,
            search_visible: catalog.search_visible,
            search_text: catalog.search_text,
            continue_watching: catalog.continue_watching,
            chosen_category_index: catalog.chosen_category_index,
            active_category: catalog.active_category,
            active_category_name: catalog.active_category_name,
            scale_bits: self.size.of(1.0).to_bits(),
            font_size_bits: self.size.text_px(fonts::LIST_ITEM).0.to_bits(),
        }
    }

    pub(crate) fn frame(
        p: &BrowseProjection,
        surface: u32,
        mount: u32,
        version: u32,
    ) -> VodBrowseFrame {
        let scale = f32::from_bits(p.scale_bits);
        let heading = if p.continue_watching {
            tr("Continue watching").to_owned()
        } else {
            p.active_category_name
                .clone()
                .unwrap_or_else(|| all_label(p.kind).to_owned())
        };
        let source_label = p
            .source_name
            .clone()
            .unwrap_or_else(|| tr("All playlists").to_owned());
        let tabs = DESTINATIONS
            .iter()
            .filter(|(dest, _, _)| p.destinations.contains(dest))
            .map(|&(dest, item, code)| VodBrowseTab {
                id: dest_id(dest).to_owned(),
                label: dest_label(dest).to_owned(),
                icon: ui_kit::icons::rail(item),
                selected: match dest {
                    Destination::Movies => p.kind == Kind::Movie,
                    Destination::Shows => p.kind == Kind::Series,
                    _ => false,
                },
                focused: false,
                action: code,
            })
            .collect();
        let tools = vec![
            VodBrowseTool {
                id: "vod-tool-search".to_owned(),
                label: tr("Search").to_owned(),
                icon: ui_kit::icons::rail(RailItem::Search),
                focused: false,
                action: ACTION_SEARCH,
            },
            VodBrowseTool {
                id: "vod-tool-sort".to_owned(),
                label: sort_label(p.sort),
                icon: ui_kit::icons::src(ui_kit::icons::Icon::Sort),
                focused: false,
                action: ACTION_SORT,
            },
        ];
        VodBrowseFrame {
            part: String::new(),
            surface,
            mount,
            version,
            text: heading,
            source_label,
            font_family: fonts::SANS.to_owned(),
            font_size: f32::from_bits(p.font_size_bits),
            color: format!("#{:06X}", theme::LIST_TEXT),
            focused_color: format!("#{:06X}", theme::FOCUSED_TEXT),
            focused_bg: format!("#{:06X}", theme::FOCUSED_CELL),
            panel_bg: format!("#{:06X}", theme::Theme::default().background.panel),
            touch_size: ui_kit::TOUCH * scale,
            radius: theme::RADIUS * scale,
            scale,
            action: ACTION_OPEN_CATEGORIES,
            source_action: ACTION_CYCLE_SOURCE,
            source_focused: false,
            show_close: p.back_controls,
            close_label: tr("Close").to_owned(),
            close_icon: ui_kit::icons::src(ui_kit::icons::Icon::Close),
            close_action: ACTION_CLOSE,
            nav_expanded: false,
            nav_width: 70.0 * scale,
            tabs,
            tools,
            catalog: p.catalog.iter().map(|entry| entry.card.clone()).collect(),
        }
    }

    pub(crate) fn paint(self, frame: &mut VodBrowseFrame) {
        let chrome = self.store.chrome();
        let expanded = chrome.control == Control::Navigation && !chrome.one_pane;
        frame.nav_expanded = expanded;
        frame.nav_width = self.size.of(if expanded { 275.0 } else { 70.0 });
        frame.panel_bg = format!("#{:06X}", self.kit.with_theme(|t| t.background.panel));
        frame.source_focused = chrome.control == Control::Source;
        let focused = self
            .catalog
            .with(|catalog| catalog.focused_index.map(card_action));
        for card in &mut frame.catalog {
            card.focused = chrome.control == Control::Catalog && Some(card.action) == focused;
        }
        for tab in &mut frame.tabs {
            tab.focused = chrome.control == Control::Navigation
                && dest_for_action(tab.action) == Some(chrome.destination);
        }
        for tool in &mut frame.tools {
            tool.focused = (tool.action == ACTION_SEARCH && chrome.control == Control::Search)
                || (tool.action == ACTION_SORT && chrome.control == Control::Sort);
        }
    }

    fn apply(self, action: BrowseAction) -> bool {
        if !self.store.is_open() || !self.store.chrome().in_browser || self.covered.get_untracked()
        {
            return false;
        }
        let notify = || {
            if let Some(touch) = self.touch {
                touch.notify();
            }
        };
        match action {
            BrowseAction::Select { index, key } => {
                if self.store.card_at(index).is_none_or(|card| card.key != key) {
                    return false;
                }
                notify();
                self.store.select(key);
                true
            }
            BrowseAction::Close => {
                notify();
                self.store.close();
                true
            }
            BrowseAction::Destination(dest) => {
                if !self.store.chrome().destinations.contains(&dest) {
                    return false;
                }
                notify();
                self.store.choose_destination(dest);
                true
            }
            BrowseAction::OpenCategories => {
                if self.store.chrome().one_pane {
                    return false;
                }
                notify();
                self.store.open_categories();
                true
            }
            BrowseAction::CycleSource => {
                if !self.store.chrome().shows_categories {
                    return false;
                }
                notify();
                self.store.set_control(Control::Source);
                self.store.cycle_source();
                true
            }
            BrowseAction::Search => {
                notify();
                self.store.activate_control(Control::Search);
                true
            }
            BrowseAction::Sort => {
                notify();
                self.store.activate_control(Control::Sort);
                true
            }
        }
    }
}

#[cfg(feature = "mixed-screens")]
enum BrowseAction {
    Select { index: usize, key: Key },
    Close,
    Destination(Destination),
    OpenCategories,
    CycleSource,
    Search,
    Sort,
}

#[cfg(feature = "mixed-screens")]
impl BrowseProjection {
    pub(crate) fn resolve(&self, action: u32) -> Option<impl FnOnce(BrowseModel) -> bool + use<>> {
        let resolved = match action {
            ACTION_CLOSE if self.shows_navigation && self.back_controls => BrowseAction::Close,
            ACTION_OPEN_CATEGORIES if !self.one_pane => BrowseAction::OpenCategories,
            ACTION_CYCLE_SOURCE if self.shows_categories => BrowseAction::CycleSource,
            ACTION_SEARCH => BrowseAction::Search,
            ACTION_SORT => BrowseAction::Sort,
            code if code >= ACTION_CARD_BASE => {
                let entry = self
                    .catalog
                    .iter()
                    .find(|entry| entry.card.action == code)?;
                BrowseAction::Select {
                    index: entry.index,
                    key: entry.key.clone(),
                }
            }
            code => {
                let dest = dest_for_action(code)?;
                if !self.shows_navigation || !self.destinations.contains(&dest) {
                    return None;
                }
                BrowseAction::Destination(dest)
            }
        };
        Some(move |model: BrowseModel| model.apply(resolved))
    }
}

#[derive(Clone, Copy)]
pub(super) enum Part {
    Heading,
    Navigation,
    Source,
    Tools,
}

impl Part {
    fn tag(self) -> &'static str {
        match self {
            Self::Heading => "heading",
            Self::Navigation => "navigation",
            Self::Source => "source",
            Self::Tools => "tools",
        }
    }
}

#[derive(Default)]
struct Mounts(Cell<u64>);

#[derive(Clone, Copy, Default)]
pub(super) struct BrowseCopy {
    renderer: Option<Prop<Option<Renderer<VodBrowseFrame>>>>,
    controls: Option<Memo<VodBrowseFrame>>,
    mount: u64,
}

impl BrowseCopy {
    pub(super) fn new(
        renderer: Option<Prop<Option<Renderer<VodBrowseFrame>>>>,
        controls: Option<Memo<VodBrowseFrame>>,
    ) -> Self {
        let mount = renderer.map_or(0, |_| {
            global::<Mounts>().with_untracked(|mounts| {
                let next = mounts
                    .0
                    .get()
                    .checked_add(1)
                    .expect("VOD browse mount exhausted");
                mounts.0.set(next);
                next
            })
        });
        Self {
            renderer,
            controls,
            mount,
        }
    }

    pub(super) fn control<F, E>(self, part: Part, native: F) -> AnyElement
    where
        F: Fn() -> E + Copy + 'static,
        E: IntoElement + 'static,
    {
        let (Some(renderer), Some(controls)) = (self.renderer, self.controls) else {
            return native().into_element();
        };
        when(
            move || renderer.get().is_some(),
            move || {
                let tag = part.tag();
                let key: SharedString = format!("{}:{tag}", self.mount).into();
                let frame = computed(move || {
                    let mut frame = controls.get();
                    frame.part = tag.to_owned();
                    if !matches!(part, Part::Tools) {
                        frame.catalog.clear();
                    }
                    frame
                });
                dynamic(move || Some(renderer.get()?.render(key.clone(), frame.get())))
            },
        )
        .otherwise(native)
        .into_element()
    }

    pub(super) fn empty_text(
        self,
        size: Scale,
        text: impl Fn() -> SharedString + Copy + 'static,
    ) -> AnyElement {
        let native = move || ui_kit::body(size, text).test_id("vod-browse-empty-native");
        let Some(renderer) = self.renderer else {
            return native().into_element();
        };
        when(
            move || renderer.get().is_some(),
            move || {
                let key: SharedString = format!("{}:empty", self.mount).into();
                let frame = computed(move || VodBrowseFrame {
                    part: "empty".to_owned(),
                    text: text().to_string(),
                    font_family: fonts::SANS.to_owned(),
                    font_size: size.text_px(fonts::LIST_SECONDARY).0,
                    color: format!("#FFFFFF{:02X}", theme::TEXT_SECONDARY_ALPHA),
                    ..VodBrowseFrame::default()
                });
                dynamic(move || Some(renderer.get()?.render(key.clone(), frame.get())))
            },
        )
        .otherwise(native)
        .into_element()
    }
}
